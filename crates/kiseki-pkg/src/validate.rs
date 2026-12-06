//! Strict theme-pack validation (RFC-0004 §4).
//!
//! A theme pack is untrusted input. This module is the only gate between "bytes
//! on disk" and "installed", and it enforces the extension whitelist, Zip Slip
//! and symlink rejection, size/count caps, the SGR-only logo audit, schema
//! validation, `naga` shader validation and WCAG contrast.
//!
//! Two rules keep a hostile pack from being read at all: every fatal diagnostic
//! from the structural pass aborts before a single file is opened, and every
//! content read is bounded (`Read::take`) and only allowed for a path that is on
//! the validated regular-file listing.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;
use std::path::{Path, PathBuf};

use kiseki_platform::{Platform, SyncMode};
use kiseki_schema::{
    lint_agent_contrast, lint_contrast, security, validate_pack, ContrastReport, PackAssets,
    ResolvedTheme, ThemePack, ThemeTokens,
};
use kiseki_types::{
    Diagnostic, DiagnosticReport, KisekiError, RenderingProfile, Result, ThemeCategory,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Maximum number of files in a theme pack.
pub const MAX_FILES: usize = 64;
/// Maximum total unpacked size (30 MB).
pub const MAX_BYTES: u64 = 30 * 1024 * 1024;
/// Maximum logo size (32 KiB).
pub const MAX_LOGO_BYTES: usize = 32 * 1024;
/// Maximum size of a single shader template (256 KiB).
pub const MAX_SHADER_BYTES: usize = 256 * 1024;
/// Maximum size of `manifest.json` / `tokens.json` (1 MiB).
pub const MAX_JSON_BYTES: usize = 1024 * 1024;
/// Maximum number of bytes read to parse an image header.
pub const MAX_IMAGE_HEADER_BYTES: usize = 64 * 1024;
/// Initial image header probe size; PNG (24 B), WebP (30 B) and most JPEGs fit easily.
const IMAGE_FAST_HEAD_BYTES: usize = 4 * 1024;
/// Largest width or height a pack image may declare.
pub const MAX_IMAGE_DIMENSION: u32 = 8192;
/// Bump whenever validation rules or cache serialization change.
const VALIDATION_CACHE_VERSION: u32 = 5;

/// Which rendering profiles `naga` should validate during a pack check.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ValidationScope {
    /// Full install/audit gate: validate every dynamic profile declared by the theme.
    AllProfiles,
    /// Runtime load gate: validate only the active profile (skips `naga` for `static`/`accessibility`).
    Profile(RenderingProfile),
}

/// Pack text assets already read during validation so callers do not re-read disk.
#[derive(Debug, Clone, Default)]
pub(crate) struct LoadedPackAssets {
    pub glsl: Option<String>,
    pub hlsl: Option<String>,
    pub logo: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CachedValidation {
    version: u32,
    all_profiles: bool,
    validated_profiles: Vec<RenderingProfile>,
    file_count: usize,
    total_bytes: u64,
    pack_diagnostics: DiagnosticReport,
    shader_reports: Vec<kiseki_shader::ShaderReport>,
    contrast: Option<ContrastReport>,
}

impl CachedValidation {
    fn covers(&self, scope: ValidationScope) -> bool {
        if self.version != VALIDATION_CACHE_VERSION {
            return false;
        }
        if self.all_profiles {
            return true;
        }
        match scope {
            ValidationScope::AllProfiles => false,
            ValidationScope::Profile(profile) => self.validated_profiles.contains(&profile),
        }
    }

    fn into_validation(self, pack: ThemePack) -> ThemeValidation {
        let mut diagnostics = self.pack_diagnostics;
        for report in &self.shader_reports {
            diagnostics.extend(report.diagnostics.iter().cloned());
        }
        if let Some(contrast) = self.contrast.as_ref() {
            diagnostics.extend(contrast.to_diagnostics().items);
        }
        ThemeValidation {
            pack: Some(pack),
            diagnostics,
            shader_reports: self.shader_reports,
            contrast: self.contrast,
            file_count: self.file_count,
            total_bytes: self.total_bytes,
        }
    }
}

/// One file discovered under a pack root.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThemeFile {
    pub relative: String,
    pub bytes: u64,
    pub is_symlink: bool,
    pub is_dir: bool,
    /// True for FIFOs, sockets and device nodes: anything that is neither a
    /// regular file, a directory nor a symlink.
    pub is_special: bool,
}

/// Everything validation learned about a pack.
#[derive(Debug, Clone, Default)]
pub struct ThemeValidation {
    pub pack: Option<ThemePack>,
    pub diagnostics: DiagnosticReport,
    pub shader_reports: Vec<kiseki_shader::ShaderReport>,
    pub contrast: Option<ContrastReport>,
    pub file_count: usize,
    pub total_bytes: u64,
}

impl ThemeValidation {
    pub fn is_valid(&self) -> bool {
        !self.diagnostics.has_fatal()
    }

    pub fn shader_summaries(&self) -> Vec<String> {
        self.shader_reports
            .iter()
            .map(kiseki_shader::ShaderReport::summary)
            .collect()
    }
}

impl From<ThemeValidation> for DiagnosticReport {
    fn from(validation: ThemeValidation) -> Self {
        validation.diagnostics
    }
}

/// Walks a pack without following symlinks, sorted for determinism.
pub fn collect_files(root: &Path) -> Result<Vec<ThemeFile>> {
    if !root.is_dir() {
        return Err(KisekiError::unsafe_path(
            root.to_string_lossy(),
            "theme pack path is not a directory",
        ));
    }
    let mut files = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let mut entries: Vec<_> = std::fs::read_dir(&dir)
            .map_err(|error| KisekiError::io(&dir, error))?
            .collect::<std::io::Result<Vec<_>>>()
            .map_err(|error| KisekiError::io(&dir, error))?;
        entries.sort_by_key(|entry| entry.file_name());
        for entry in entries {
            let path = entry.path();
            // `DirEntry::metadata` never traverses symlinks (`lstat` on Unix,
            // cached `WIN32_FIND_DATAW` with zero extra syscalls on Windows).
            let metadata = entry
                .metadata()
                .map_err(|error| KisekiError::io(&path, error))?;
            let rel_lossy = path.strip_prefix(root).unwrap_or(&path).to_string_lossy();
            let relative = if rel_lossy.contains('\\') {
                rel_lossy.replace('\\', "/")
            } else {
                rel_lossy.into_owned()
            };
            let is_symlink = metadata.file_type().is_symlink();
            let is_dir = metadata.is_dir();
            let is_file = metadata.is_file();
            files.push(ThemeFile {
                relative,
                bytes: if is_dir { 0 } else { metadata.len() },
                is_symlink,
                is_dir: is_dir && !is_symlink,
                is_special: !is_symlink && !is_dir && !is_file,
            });
            if is_dir && !is_symlink {
                stack.push(path);
            }
        }
    }
    files.sort_by(|a, b| a.relative.cmp(&b.relative));
    Ok(files)
}

/// True when a pack-relative path is allowed by RFC-0004 §4.2.
pub fn allowed_file(relative: &str) -> std::result::Result<(), String> {
    security::validate_relative_path(relative)?;
    let extension = relative
        .rsplit_once('.')
        .map(|(_, extension)| extension.to_ascii_lowercase());
    if let Some(extension) = &extension {
        if security::FORBIDDEN_EXTENSIONS.contains(&extension.as_str()) {
            return Err(format!(
                "extension '.{extension}' is executable/script content and is never allowed"
            ));
        }
    }
    let exact = matches!(
        relative,
        "manifest.json" | "tokens.json" | "LICENSE" | "CREDITS.md" | "assets/logo.txt"
    );
    if exact {
        return Ok(());
    }
    if relative.starts_with("assets/") || relative.starts_with("previews/") {
        let extension = extension.unwrap_or_default();
        if security::ALLOWED_ASSET_EXTENSIONS.contains(&extension.as_str()) {
            return Ok(());
        }
        return Err(format!(
            "image under {relative:?} must be one of {}",
            security::ALLOWED_ASSET_EXTENSIONS.join(", ")
        ));
    }
    if relative.starts_with("shaders/") {
        let extension = extension.unwrap_or_default();
        if matches!(extension.as_str(), "glsl" | "hlsl") {
            return Ok(());
        }
        return Err(format!(
            "shader {relative:?} must be .glsl or .hlsl, not .{extension}"
        ));
    }
    Err(format!(
        "{relative:?} is not part of the allowed theme-pack layout"
    ))
}

/// Validates a complete theme directory (uncached, all dynamic profiles).
pub fn validate_theme_dir(root: &Path) -> Result<ThemeValidation> {
    Ok(validate_theme_dir_with_assets(root, None, ValidationScope::AllProfiles, false)?.0)
}

/// Validates a theme directory with optional content-hashed disk caching and
/// profile scoping.
pub fn validate_theme_dir_cached(
    root: &Path,
    cache_dir: Option<&Path>,
    scope: ValidationScope,
    write_cache: bool,
) -> Result<ThemeValidation> {
    Ok(validate_theme_dir_with_assets(root, cache_dir, scope, write_cache)?.0)
}

pub(crate) fn validate_theme_dir_with_assets(
    root: &Path,
    cache_dir: Option<&Path>,
    scope: ValidationScope,
    write_cache: bool,
) -> Result<(ThemeValidation, LoadedPackAssets)> {
    let mut validation = ThemeValidation::default();

    let files = match collect_files(root) {
        Ok(files) => files,
        Err(error) => {
            validation.diagnostics.push(Diagnostic::error(
                "validation.pack.missing",
                error.to_string(),
            ));
            return Ok((validation, LoadedPackAssets::default()));
        }
    };

    // --- 1. Structural pass: listing only, nothing is opened ----------------
    let mut listing = Vec::new();
    let mut regular: BTreeSet<String> = BTreeSet::new();
    let mut regular_casefolded: BTreeSet<String> = BTreeSet::new();
    let mut sizes: BTreeMap<String, u64> = BTreeMap::new();
    for file in &files {
        if file.is_symlink {
            validation.diagnostics.push(
                Diagnostic::error(
                    "security.symlink",
                    format!("theme packs must not contain symlinks: {}", file.relative),
                )
                .with_hint("replace the symlink with the real file before packing"),
            );
            continue;
        }
        if file.is_dir {
            continue;
        }
        if file.is_special {
            validation.diagnostics.push(
                Diagnostic::error(
                    "security.special-file",
                    format!(
                        "theme packs must contain only regular files and directories: {}",
                        file.relative
                    ),
                )
                .with_hint("remove FIFOs, sockets and device nodes from the pack"),
            );
            continue;
        }
        match allowed_file(&file.relative) {
            Ok(()) => {
                if !regular_casefolded.insert(file.relative.to_ascii_lowercase()) {
                    validation.diagnostics.push(
                        Diagnostic::error(
                            "security.case-collision",
                            format!(
                                "theme pack contains case-insensitive duplicate path: {}",
                                file.relative
                            ),
                        )
                        .with_hint(
                            "rename files so the pack is portable to case-insensitive filesystems",
                        ),
                    );
                }
                regular.insert(file.relative.clone());
            }
            Err(reason) => validation.diagnostics.push(Diagnostic::error(
                "security.file-not-allowed",
                format!("{}: {reason}", file.relative),
            )),
        }
        sizes.insert(file.relative.clone(), file.bytes);
        listing.push(file.relative.clone());
        validation.total_bytes += file.bytes;
    }
    validation.file_count = listing.len();

    if validation.file_count > MAX_FILES {
        validation.diagnostics.push(Diagnostic::error(
            "security.too-many-files",
            format!(
                "theme pack has {} files, exceeding the limit of {MAX_FILES}",
                validation.file_count
            ),
        ));
    }
    if validation.total_bytes > MAX_BYTES {
        validation.diagnostics.push(Diagnostic::error(
            "security.too-large",
            format!(
                "theme pack is {} bytes, exceeding the limit of {MAX_BYTES}",
                validation.total_bytes
            ),
        ));
    }
    for required in ["manifest.json", "tokens.json", "LICENSE", "CREDITS.md"] {
        if !listing.iter().any(|path| path == required) {
            validation.diagnostics.push(
                Diagnostic::error(
                    "validation.pack.missing-file",
                    format!("theme pack is missing required file {required}"),
                )
                .with_hint("add LICENSE and CREDITS.md; both are mandatory for every theme"),
            );
        }
    }

    // --- 2. Early abort: never open a pack that already failed structurally --
    if validation.diagnostics.has_fatal() {
        return Ok((validation, LoadedPackAssets::default()));
    }
    if !regular.contains("manifest.json") || !regular.contains("tokens.json") {
        validation.diagnostics.push(Diagnostic::error(
            "validation.pack.missing",
            "manifest.json and tokens.json must be regular files inside the pack",
        ));
        return Ok((validation, LoadedPackAssets::default()));
    }

    // --- 3. Bounded reads + single-pass content SHA-256 --------------------
    let mut hasher = cache_dir.map(|_| {
        let mut h = Sha256::new();
        h.update(b"kiseki-validation\0");
        h.update(VALIDATION_CACHE_VERSION.to_le_bytes());
        h
    });

    enum FileReadKind {
        Manifest,
        Tokens,
        Logo,
        Shader,
        Image,
        Skip,
    }

    let regular_list: Vec<(&str, u64, FileReadKind)> = regular
        .iter()
        .map(|relative| {
            let size = sizes.get(relative).copied().unwrap_or(0);
            let kind = if relative == "manifest.json" {
                FileReadKind::Manifest
            } else if relative == "tokens.json" {
                FileReadKind::Tokens
            } else if relative == "assets/logo.txt" {
                FileReadKind::Logo
            } else if relative.starts_with("shaders/") {
                FileReadKind::Shader
            } else if (relative.starts_with("assets/") || relative.starts_with("previews/"))
                && is_allowed_image_path(relative)
            {
                FileReadKind::Image
            } else {
                FileReadKind::Skip
            };
            (relative.as_str(), size, kind)
        })
        .collect();

    let read_one =
        |relative: &str, size: u64, kind: &FileReadKind| -> Option<Result<Option<Vec<u8>>>> {
            match kind {
                FileReadKind::Manifest | FileReadKind::Tokens => Some(read_bounded_known(
                    &root.join(relative),
                    size,
                    MAX_JSON_BYTES,
                )),
                FileReadKind::Logo => {
                    if size > MAX_LOGO_BYTES as u64 {
                        None
                    } else {
                        Some(read_bounded_known(
                            &root.join(relative),
                            size,
                            MAX_LOGO_BYTES,
                        ))
                    }
                }
                FileReadKind::Shader => Some(read_bounded_known(
                    &root.join(relative),
                    size,
                    MAX_SHADER_BYTES,
                )),
                FileReadKind::Image => Some(read_image_head_known(&root.join(relative), size)),
                FileReadKind::Skip => None,
            }
        };

    let io_count = regular_list
        .iter()
        .filter(|(_, size, kind)| match kind {
            FileReadKind::Skip => false,
            FileReadKind::Logo => *size <= MAX_LOGO_BYTES as u64,
            _ => true,
        })
        .count();

    let read_results: Vec<Option<Result<Option<Vec<u8>>>>> = if io_count >= 4 {
        let workers = std::thread::available_parallelism()
            .map(|n| n.get().min(4))
            .unwrap_or(1)
            .min(regular_list.len());
        if workers >= 2 {
            let chunk_size = regular_list.len().div_ceil(workers);
            std::thread::scope(|scope| {
                let mut handles = Vec::with_capacity(workers);
                for chunk in regular_list.chunks(chunk_size) {
                    handles.push(scope.spawn(move || {
                        chunk
                            .iter()
                            .map(|(rel, size, kind)| read_one(rel, *size, kind))
                            .collect::<Vec<_>>()
                    }));
                }
                let mut out = Vec::with_capacity(regular_list.len());
                for handle in handles {
                    out.extend(handle.join().expect("pack reader thread panicked"));
                }
                out
            })
        } else {
            regular_list
                .iter()
                .map(|(rel, size, kind)| read_one(rel, *size, kind))
                .collect()
        }
    } else {
        regular_list
            .iter()
            .map(|(rel, size, kind)| read_one(rel, *size, kind))
            .collect()
    };

    let mut manifest_raw: Option<String> = None;
    let mut tokens_raw: Option<String> = None;
    let mut logo_text: Option<String> = None;
    let mut shader_files: BTreeMap<String, std::result::Result<String, String>> = BTreeMap::new();
    let mut image_heads: Vec<(String, std::result::Result<Vec<u8>, String>)> = Vec::new();

    for ((relative, size, kind), read_res) in regular_list.into_iter().zip(read_results) {
        if let Some(h) = hasher.as_mut() {
            h.update(relative.as_bytes());
            h.update([0u8]);
            h.update(size.to_le_bytes());
        }

        match kind {
            FileReadKind::Manifest => match read_res.expect("manifest read") {
                Ok(Some(bytes)) => {
                    if let Some(h) = hasher.as_mut() {
                        h.update(&bytes);
                    }
                    match String::from_utf8(bytes) {
                        Ok(text) => manifest_raw = Some(text),
                        Err(_) => {
                            validation.diagnostics.push(Diagnostic::error(
                                "validation.manifest.read",
                                "manifest.json is not valid UTF-8",
                            ));
                            return Ok((validation, LoadedPackAssets::default()));
                        }
                    }
                }
                Ok(None) => {
                    validation.diagnostics.push(Diagnostic::error(
                        "validation.manifest.missing",
                        "manifest.json is missing",
                    ));
                    return Ok((validation, LoadedPackAssets::default()));
                }
                Err(error) => {
                    validation.diagnostics.push(Diagnostic::error(
                        "validation.manifest.read",
                        error.to_string(),
                    ));
                    return Ok((validation, LoadedPackAssets::default()));
                }
            },
            FileReadKind::Tokens => match read_res.expect("tokens read") {
                Ok(Some(bytes)) => {
                    if let Some(h) = hasher.as_mut() {
                        h.update(&bytes);
                    }
                    match String::from_utf8(bytes) {
                        Ok(text) => tokens_raw = Some(text),
                        Err(_) => {
                            validation.diagnostics.push(Diagnostic::error(
                                "validation.tokens.read",
                                "tokens.json is not valid UTF-8",
                            ));
                            return Ok((validation, LoadedPackAssets::default()));
                        }
                    }
                }
                Ok(None) => {
                    validation.diagnostics.push(Diagnostic::error(
                        "validation.tokens.missing",
                        "tokens.json is missing",
                    ));
                    return Ok((validation, LoadedPackAssets::default()));
                }
                Err(error) => {
                    validation.diagnostics.push(Diagnostic::error(
                        "validation.tokens.read",
                        error.to_string(),
                    ));
                    return Ok((validation, LoadedPackAssets::default()));
                }
            },
            FileReadKind::Logo => {
                if size > MAX_LOGO_BYTES as u64 {
                    validation.diagnostics.push(Diagnostic::error(
                        "security.logo-size",
                        format!("assets/logo.txt exceeds the {MAX_LOGO_BYTES} byte limit"),
                    ));
                } else if let Some(res) = read_res {
                    match res {
                        Ok(Some(bytes)) => {
                            if let Some(h) = hasher.as_mut() {
                                h.update(&bytes);
                            }
                            match String::from_utf8(bytes) {
                                Ok(text) => logo_text = Some(text),
                                Err(error) => validation.diagnostics.push(Diagnostic::error(
                                    "security.logo-text",
                                    format!(
                                        "assets/logo.txt cannot be read as UTF-8 text: {error}"
                                    ),
                                )),
                            }
                        }
                        Ok(None) => {}
                        Err(error) => validation.diagnostics.push(Diagnostic::error(
                            "security.logo-text",
                            format!("assets/logo.txt cannot be read as UTF-8 text: {error}"),
                        )),
                    }
                }
            }
            FileReadKind::Shader => match read_res.expect("shader read") {
                Ok(Some(bytes)) => {
                    if let Some(h) = hasher.as_mut() {
                        h.update(&bytes);
                    }
                    match String::from_utf8(bytes) {
                        Ok(text) => {
                            shader_files.insert(relative.to_string(), Ok(text));
                        }
                        Err(_) => {
                            shader_files.insert(
                                relative.to_string(),
                                Err(format!("{relative} is not valid UTF-8")),
                            );
                        }
                    }
                }
                Ok(None) => {}
                Err(error) => {
                    shader_files.insert(relative.to_string(), Err(error.to_string()));
                }
            },
            FileReadKind::Image => match read_res.expect("image read") {
                Ok(Some(head)) => {
                    if let Some(h) = hasher.as_mut() {
                        h.update(&head);
                    }
                    image_heads.push((relative.to_string(), Ok(head)));
                }
                Ok(None) => {}
                Err(error) => {
                    image_heads.push((relative.to_string(), Err(error.to_string())));
                }
            },
            FileReadKind::Skip => {}
        }
    }

    let Some(manifest_raw) = manifest_raw else {
        validation.diagnostics.push(Diagnostic::error(
            "validation.manifest.missing",
            "manifest.json is missing",
        ));
        return Ok((validation, LoadedPackAssets::default()));
    };
    let Some(tokens_raw) = tokens_raw else {
        validation.diagnostics.push(Diagnostic::error(
            "validation.tokens.missing",
            "tokens.json is missing",
        ));
        return Ok((validation, LoadedPackAssets::default()));
    };

    let manifest = match serde_json::from_str(&manifest_raw) {
        Ok(manifest) => manifest,
        Err(error) => {
            validation.diagnostics.push(Diagnostic::error(
                "validation.manifest.json",
                format!("manifest.json does not parse: {error}"),
            ));
            return Ok((validation, LoadedPackAssets::default()));
        }
    };
    let tokens: ThemeTokens = match serde_json::from_str(&tokens_raw) {
        Ok(tokens) => tokens,
        Err(error) => {
            validation.diagnostics.push(Diagnostic::error(
                "validation.tokens.json",
                format!("tokens.json does not parse: {error}"),
            ));
            return Ok((validation, LoadedPackAssets::default()));
        }
    };
    let pack = ThemePack { manifest, tokens };

    let glsl_rel = pack
        .tokens
        .atmosphere
        .as_ref()
        .and_then(|atmosphere| atmosphere.shader.as_ref())
        .and_then(|shader| shader.glsl.as_deref());
    let hlsl_rel = pack
        .tokens
        .atmosphere
        .as_ref()
        .and_then(|atmosphere| atmosphere.shader.as_ref())
        .and_then(|shader| shader.hlsl.as_deref());

    let glsl = take_shader_asset(&mut shader_files, &regular, glsl_rel, &mut validation);
    let hlsl = take_shader_asset(&mut shader_files, &regular, hlsl_rel, &mut validation);

    let cache_path = cache_dir.zip(hasher).map(|(dir, h)| {
        let digest = h.finalize();
        let hex = hex_encode_32(&digest);
        let mut filename = String::with_capacity(hex.len() + 5);
        filename.push_str(&hex);
        filename.push_str(".json");
        dir.join("validation").join(filename)
    });

    if !validation.diagnostics.has_fatal() {
        if let Some(path) = cache_path.as_deref() {
            if let Some(cached) = read_validation_cache(path).filter(|c| c.covers(scope)) {
                let assets = LoadedPackAssets {
                    glsl,
                    hlsl,
                    logo: logo_text,
                };
                return Ok((cached.into_validation(pack), assets));
            }
        }
    }

    // --- 4. Pack schema & logo audit ---------------------------------------
    let outcome = validate_pack(
        &pack,
        &PackAssets {
            logo_text: logo_text.clone(),
            file_listing: listing,
        },
    );
    validation.diagnostics.extend(outcome.diagnostics.items);

    // --- 5. Images: bounded header parsing, no full decode ------------------
    check_image_headers_from_heads(&image_heads, &mut validation);

    let balanced = ResolvedTheme::from_pack(&pack, RenderingProfile::Balanced);
    if let (Some(glsl_src), Some(hlsl_src)) = (glsl.as_deref(), hlsl.as_deref()) {
        let parity = kiseki_shader::check_shader_parity(&balanced, glsl_src, hlsl_src);
        validation.diagnostics.extend(parity);
    }

    let pack_diagnostics = if write_cache && cache_path.is_some() {
        Some(validation.diagnostics.clone())
    } else {
        None
    };

    // --- 6. Shaders: validate declared profiles or only the active profile ---
    let declared_profiles = pack.declared_shader_profiles();
    let profiles: Vec<RenderingProfile> = match scope {
        ValidationScope::AllProfiles => declared_profiles.clone(),
        ValidationScope::Profile(profile) => vec![profile],
    };

    enum ShaderJob<'a> {
        Glsl(&'a ResolvedTheme, &'a str),
        Hlsl(&'a ResolvedTheme, &'a str),
        MissingGlsl(String),
        MissingHlsl(String),
    }

    let resolved_profiles: Vec<ResolvedTheme> = profiles
        .iter()
        .map(|&profile| {
            if profile == RenderingProfile::Balanced {
                balanced.clone()
            } else {
                ResolvedTheme::from_pack(&pack, profile)
            }
        })
        .collect();

    let mut jobs: Vec<ShaderJob<'_>> = Vec::with_capacity(resolved_profiles.len() * 2);
    for theme in &resolved_profiles {
        if theme.shader_enabled {
            if let Some(path) = theme.glsl_path() {
                match glsl.as_deref() {
                    Some(template) => jobs.push(ShaderJob::Glsl(theme, template)),
                    None => jobs.push(ShaderJob::MissingGlsl(path.to_string())),
                }
            }
            if let Some(path) = theme.hlsl_path() {
                match hlsl.as_deref() {
                    Some(template) => jobs.push(ShaderJob::Hlsl(theme, template)),
                    None => jobs.push(ShaderJob::MissingHlsl(path.to_string())),
                }
            }
        }
    }

    let compute_job_count = jobs
        .iter()
        .filter(|j| matches!(j, ShaderJob::Glsl(..) | ShaderJob::Hlsl(..)))
        .count();

    enum ShaderJobResult {
        Report(kiseki_shader::ShaderReport),
        MissingGlsl(String),
        MissingHlsl(String),
    }

    let (job_results, contrast) = if compute_job_count >= 2 {
        std::thread::scope(|s| {
            let contrast_handle = s.spawn(|| {
                let mut contrast = lint_contrast(&balanced.palette, Some(&balanced.syntax));
                if pack.manifest.category != ThemeCategory::Terminal
                    || pack.tokens.markdown.is_some()
                    || pack.tokens.agent.is_some()
                {
                    let agent_contrast =
                        lint_agent_contrast(&balanced.palette, &balanced.markdown, &balanced.agent);
                    contrast.checks.extend(agent_contrast.checks);
                }
                contrast
            });
            let handles: Vec<_> = jobs
                .into_iter()
                .map(|job| match job {
                    ShaderJob::Glsl(theme, template) => Some(s.spawn(move || {
                        ShaderJobResult::Report(kiseki_shader::validate_glsl(theme, template))
                    })),
                    ShaderJob::Hlsl(theme, template) => Some(s.spawn(move || {
                        ShaderJobResult::Report(kiseki_shader::validate_hlsl(theme, template))
                    })),
                    ShaderJob::MissingGlsl(path) => {
                        Some(s.spawn(move || ShaderJobResult::MissingGlsl(path)))
                    }
                    ShaderJob::MissingHlsl(path) => {
                        Some(s.spawn(move || ShaderJobResult::MissingHlsl(path)))
                    }
                })
                .collect();
            let results: Vec<ShaderJobResult> = handles
                .into_iter()
                .map(|h| {
                    h.unwrap()
                        .join()
                        .expect("shader validation thread panicked")
                })
                .collect();
            let contrast = contrast_handle.join().expect("contrast thread panicked");
            (results, contrast)
        })
    } else {
        let results: Vec<ShaderJobResult> = jobs
            .into_iter()
            .map(|job| match job {
                ShaderJob::Glsl(theme, template) => {
                    ShaderJobResult::Report(kiseki_shader::validate_glsl(theme, template))
                }
                ShaderJob::Hlsl(theme, template) => {
                    ShaderJobResult::Report(kiseki_shader::validate_hlsl(theme, template))
                }
                ShaderJob::MissingGlsl(path) => ShaderJobResult::MissingGlsl(path),
                ShaderJob::MissingHlsl(path) => ShaderJobResult::MissingHlsl(path),
            })
            .collect();
        let mut contrast = lint_contrast(&balanced.palette, Some(&balanced.syntax));
        if pack.manifest.category != ThemeCategory::Terminal
            || pack.tokens.markdown.is_some()
            || pack.tokens.agent.is_some()
        {
            let agent_contrast =
                lint_agent_contrast(&balanced.palette, &balanced.markdown, &balanced.agent);
            contrast.checks.extend(agent_contrast.checks);
        }
        (results, contrast)
    };

    let mut seen_shader_diags: BTreeSet<(String, String)> = BTreeSet::new();
    for result in job_results {
        match result {
            ShaderJobResult::Report(report) => {
                for diag in &report.diagnostics {
                    if seen_shader_diags.insert((diag.code.clone(), diag.message.clone())) {
                        validation.diagnostics.push(diag.clone());
                    }
                }
                validation.shader_reports.push(report);
            }
            ShaderJobResult::MissingGlsl(path) => {
                validation.diagnostics.push(Diagnostic::error(
                    "validation.shader.missing-glsl",
                    format!("{path} is declared but missing"),
                ));
            }
            ShaderJobResult::MissingHlsl(path) => {
                validation.diagnostics.push(Diagnostic::error(
                    "validation.shader.missing-hlsl",
                    format!("{path} is declared but missing"),
                ));
            }
        }
    }

    // --- 7. Contrast -------------------------------------------------------
    validation
        .diagnostics
        .extend(contrast.to_diagnostics().items);
    let contrast_for_cache = if write_cache && validation.is_valid() && cache_path.is_some() {
        Some(contrast.clone())
    } else {
        None
    };
    validation.contrast = Some(contrast);

    if let (Some(path), Some(pack_diags)) = (
        cache_path
            .as_deref()
            .filter(|_| write_cache && validation.is_valid()),
        pack_diagnostics,
    ) {
        write_validation_cache(
            path,
            scope,
            &declared_profiles,
            profiles,
            validation.file_count,
            validation.total_bytes,
            pack_diags,
            &validation.shader_reports,
            contrast_for_cache,
        );
    }

    validation.pack = Some(pack);
    let assets = LoadedPackAssets {
        glsl,
        hlsl,
        logo: logo_text,
    };

    Ok((validation, assets))
}

fn hex_encode_32(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

fn read_validation_cache(path: &Path) -> Option<CachedValidation> {
    let raw = std::fs::read(path).ok()?;
    serde_json::from_slice(&raw).ok()
}

#[allow(clippy::too_many_arguments)]
fn write_validation_cache(
    path: &Path,
    scope: ValidationScope,
    declared_profiles: &[RenderingProfile],
    validated_profiles: Vec<RenderingProfile>,
    file_count: usize,
    total_bytes: u64,
    pack_diagnostics: DiagnosticReport,
    shader_reports: &[kiseki_shader::ShaderReport],
    contrast: Option<ContrastReport>,
) {
    let mut entry = read_validation_cache(path)
        .filter(|existing| existing.version == VALIDATION_CACHE_VERSION)
        .unwrap_or(CachedValidation {
            version: VALIDATION_CACHE_VERSION,
            all_profiles: false,
            validated_profiles: Vec::new(),
            file_count,
            total_bytes,
            pack_diagnostics,
            shader_reports: Vec::new(),
            contrast,
        });
    if scope == ValidationScope::AllProfiles {
        entry.all_profiles = true;
    }
    for profile in validated_profiles {
        if !entry.validated_profiles.contains(&profile) {
            entry.validated_profiles.push(profile);
        }
    }
    if declared_profiles
        .iter()
        .all(|profile| entry.validated_profiles.contains(profile))
    {
        entry.all_profiles = true;
    }
    for report in shader_reports {
        if !entry
            .shader_reports
            .iter()
            .any(|existing| existing.stage == report.stage && existing.profile == report.profile)
        {
            entry.shader_reports.push(report.clone());
        }
    }
    if let Ok(encoded) = serde_json::to_vec(&entry) {
        let _ = kiseki_platform::fs::atomic_write_with_sync(path, &encoded, SyncMode::AtomicNoSync);
    }
}

fn is_allowed_image_path(relative: &str) -> bool {
    let Some((_, ext)) = relative.rsplit_once('.') else {
        return false;
    };
    security::ALLOWED_ASSET_EXTENSIONS
        .iter()
        .any(|extension| ext.eq_ignore_ascii_case(extension))
}

fn take_shader_asset(
    shader_files: &mut BTreeMap<String, std::result::Result<String, String>>,
    regular: &BTreeSet<String>,
    relative: Option<&str>,
    validation: &mut ThemeValidation,
) -> Option<String> {
    let relative = relative?;
    if security::validate_relative_path(relative).is_err() || !regular.contains(relative) {
        return None;
    }
    match shader_files.remove(relative)? {
        Ok(text) => Some(text),
        Err(error) => {
            validation.diagnostics.push(Diagnostic::error(
                "validation.asset.read",
                format!("{relative} cannot be read: {error}"),
            ));
            None
        }
    }
}

/// Ensures `path` is a regular file (never a symlink, directory, FIFO, socket
/// or device) *before* opening it so discovery and validation cannot hang.
fn check_regular_file(path: &Path) -> Result<bool> {
    let metadata = match std::fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(KisekiError::io(path, error)),
    };
    if metadata.file_type().is_symlink() {
        return Err(KisekiError::security(format!(
            "refusing to read symlink inside theme pack: {}",
            path.display()
        )));
    }
    if !metadata.is_file() {
        return Err(KisekiError::security(format!(
            "refusing to read non-regular file inside theme pack: {}",
            path.display()
        )));
    }
    Ok(true)
}

/// Reads at most `limit` bytes from a path already verified regular by `collect_files`.
fn read_bounded_known(path: &Path, known_size: u64, limit: usize) -> Result<Option<Vec<u8>>> {
    let file = match std::fs::File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(KisekiError::io(path, error)),
    };
    let cap = (known_size as usize).min(limit) + 1;
    let mut buffer = Vec::with_capacity(cap);
    file.take(limit as u64 + 1)
        .read_to_end(&mut buffer)
        .map_err(|error| KisekiError::io(path, error))?;
    if buffer.len() > limit {
        return Err(KisekiError::security(format!(
            "{} exceeds the {limit} byte limit",
            path.display()
        )));
    }
    Ok(Some(buffer))
}

/// Reads the header of an already-verified regular image file.
///
/// Reads up to `IMAGE_FAST_HEAD_BYTES` (4 KiB) first, which covers PNG IHDR
/// (24 B), WebP (30 B), and standard JPEGs; only extends up to
/// `MAX_IMAGE_HEADER_BYTES` (64 KiB) for JPEGs whose SOF sits past 4 KiB.
fn read_image_head_known(path: &Path, known_size: u64) -> Result<Option<Vec<u8>>> {
    let mut file = match std::fs::File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(KisekiError::io(path, error)),
    };
    let initial = (known_size as usize).min(IMAGE_FAST_HEAD_BYTES);
    let mut buffer = Vec::with_capacity(initial);
    file.by_ref()
        .take(IMAGE_FAST_HEAD_BYTES as u64)
        .read_to_end(&mut buffer)
        .map_err(|error| KisekiError::io(path, error))?;
    if buffer.len() == IMAGE_FAST_HEAD_BYTES
        && known_size > IMAGE_FAST_HEAD_BYTES as u64
        && buffer.starts_with(&[0xFF, 0xD8])
        && jpeg_dimensions(&buffer).is_err()
    {
        let remaining = (MAX_IMAGE_HEADER_BYTES - IMAGE_FAST_HEAD_BYTES) as u64;
        file.take(remaining)
            .read_to_end(&mut buffer)
            .map_err(|error| KisekiError::io(path, error))?;
    }
    Ok(Some(buffer))
}

/// Reads at most `limit` bytes, returning `None` when the file is absent.
///
/// Exceeding the limit is an error rather than a truncated read.
fn read_bounded(path: &Path, limit: usize) -> Result<Option<Vec<u8>>> {
    if !check_regular_file(path)? {
        return Ok(None);
    }
    let file = match std::fs::File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(KisekiError::io(path, error)),
    };
    let mut buffer = Vec::new();
    file.take(limit as u64 + 1)
        .read_to_end(&mut buffer)
        .map_err(|error| KisekiError::io(path, error))?;
    if buffer.len() > limit {
        return Err(KisekiError::security(format!(
            "{} exceeds the {limit} byte limit",
            path.display()
        )));
    }
    Ok(Some(buffer))
}

/// Reads a UTF-8 pack file with a hard byte cap.
pub(crate) fn read_text_bounded(
    root: &Path,
    relative: &str,
    limit: usize,
) -> Result<Option<String>> {
    if security::validate_relative_path(relative).is_err() {
        return Err(KisekiError::security(format!(
            "{relative:?} is not a safe pack-relative path"
        )));
    }
    let Some(bytes) = read_bounded(&root.join(relative), limit)? else {
        return Ok(None);
    };
    String::from_utf8(bytes)
        .map(Some)
        .map_err(|_| KisekiError::security(format!("{relative} is not valid UTF-8")))
}

/// Parses the header of every shipped image and rejects spoofed or oversized
/// dimensions. Nothing is decoded; only the first few KiB are read.
fn check_image_headers_from_heads(
    image_heads: &[(String, std::result::Result<Vec<u8>, String>)],
    validation: &mut ThemeValidation,
) {
    for (relative, head_result) in image_heads {
        let head = match head_result {
            Ok(head) => head,
            Err(error) => {
                validation.diagnostics.push(Diagnostic::error(
                    "validation.asset.read",
                    format!("{relative} cannot be read: {error}"),
                ));
                continue;
            }
        };
        match image_dimensions(head) {
            Err(reason) => validation.diagnostics.push(Diagnostic::error(
                "security.image-header",
                format!("{relative}: {reason}"),
            )),
            Ok((format, width, height)) => {
                if let Some(expected) = expected_image_format(relative) {
                    if expected != format {
                        validation.diagnostics.push(Diagnostic::error(
                            "security.image-header",
                            format!(
                                "{relative}: file extension expects {} but the header is {}",
                                expected.extension(),
                                format.extension()
                            ),
                        ));
                        continue;
                    }
                }
                if width == 0
                    || height == 0
                    || width > MAX_IMAGE_DIMENSION
                    || height > MAX_IMAGE_DIMENSION
                {
                    validation.diagnostics.push(Diagnostic::error(
                        "security.image-dimensions",
                        format!(
                            "{relative} is {width}x{height}; images must be between 1x1 and {MAX_IMAGE_DIMENSION}x{MAX_IMAGE_DIMENSION}"
                        ),
                    ));
                }
            }
        }
    }
}

/// The image format a pack-relative path's extension promises.
fn expected_image_format(relative: &str) -> Option<ImageFormat> {
    let (_, ext) = relative.rsplit_once('.')?;
    if ext.eq_ignore_ascii_case("png") {
        Some(ImageFormat::Png)
    } else if ext.eq_ignore_ascii_case("jpg") || ext.eq_ignore_ascii_case("jpeg") {
        Some(ImageFormat::Jpeg)
    } else if ext.eq_ignore_ascii_case("webp") {
        Some(ImageFormat::Webp)
    } else {
        None
    }
}

/// Image container formats a pack may ship.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageFormat {
    Png,
    Jpeg,
    Webp,
}

impl ImageFormat {
    pub const fn extension(self) -> &'static str {
        match self {
            Self::Png => ".png",
            Self::Jpeg => ".jpg/.jpeg",
            Self::Webp => ".webp",
        }
    }
}

/// Parses PNG, JPEG and WebP dimensions from a bounded header buffer.
pub fn image_dimensions(bytes: &[u8]) -> std::result::Result<(ImageFormat, u32, u32), String> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return png_dimensions(bytes).map(|(width, height)| (ImageFormat::Png, width, height));
    }
    if bytes.starts_with(&[0xFF, 0xD8]) {
        return jpeg_dimensions(bytes).map(|(width, height)| (ImageFormat::Jpeg, width, height));
    }
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return webp_dimensions(bytes).map(|(width, height)| (ImageFormat::Webp, width, height));
    }
    Err("not a PNG, JPEG or WebP header".to_string())
}

fn be_u32(bytes: &[u8], offset: usize) -> Option<u32> {
    let slice = bytes.get(offset..offset + 4)?;
    Some(u32::from_be_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

fn be_u16(bytes: &[u8], offset: usize) -> Option<u16> {
    let slice = bytes.get(offset..offset + 2)?;
    Some(u16::from_be_bytes([slice[0], slice[1]]))
}

fn le_u24(bytes: &[u8], offset: usize) -> Option<u32> {
    let slice = bytes.get(offset..offset + 3)?;
    Some(u32::from(slice[0]) | (u32::from(slice[1]) << 8) | (u32::from(slice[2]) << 16))
}

fn png_dimensions(bytes: &[u8]) -> std::result::Result<(u32, u32), String> {
    // signature(8) + chunk length(4) + "IHDR"(4) + width(4) + height(4)
    if bytes.len() < 24 || &bytes[12..16] != b"IHDR" {
        return Err("PNG is missing its IHDR chunk".to_string());
    }
    let width = be_u32(bytes, 16).ok_or("truncated PNG IHDR")?;
    let height = be_u32(bytes, 20).ok_or("truncated PNG IHDR")?;
    Ok((width, height))
}

fn jpeg_dimensions(bytes: &[u8]) -> std::result::Result<(u32, u32), String> {
    let mut index = 2usize;
    while index + 1 < bytes.len() {
        if bytes[index] != 0xFF {
            return Err("malformed JPEG marker stream".to_string());
        }
        let marker = bytes[index + 1];
        index += 2;
        // Standalone markers carry no length.
        if (0xD0..=0xD9).contains(&marker) || marker == 0x01 {
            continue;
        }
        if marker == 0xDA {
            // Start of scan: no frame header was found before the pixel data.
            return Err("JPEG has no SOF frame header".to_string());
        }
        let length = usize::from(be_u16(bytes, index).ok_or("truncated JPEG segment length")?);
        if length < 2 {
            return Err("JPEG segment length is invalid".to_string());
        }
        let is_sof = (0xC0..=0xCF).contains(&marker) && !matches!(marker, 0xC4 | 0xC8 | 0xCC);
        if is_sof {
            let height = u32::from(be_u16(bytes, index + 3).ok_or("truncated JPEG SOF height")?);
            let width = u32::from(be_u16(bytes, index + 5).ok_or("truncated JPEG SOF width")?);
            return Ok((width, height));
        }
        index = index.saturating_add(length);
    }
    Err("JPEG is missing a SOF frame header".to_string())
}

fn webp_dimensions(bytes: &[u8]) -> std::result::Result<(u32, u32), String> {
    let chunk = bytes.get(12..16).ok_or("truncated WebP chunk header")?;
    match chunk {
        b"VP8X" => {
            // 4 bytes flags/reserved, then 3-byte little-endian canvas size - 1.
            let width = le_u24(bytes, 24).ok_or("truncated WebP VP8X width")?;
            let height = le_u24(bytes, 27).ok_or("truncated WebP VP8X height")?;
            Ok((width + 1, height + 1))
        }
        b"VP8L" => {
            if bytes.get(20) != Some(&0x2F) {
                return Err("WebP VP8L signature is invalid".to_string());
            }
            let bits = u32::from_le_bytes([
                *bytes.get(21).ok_or("truncated WebP VP8L width")?,
                *bytes.get(22).ok_or("truncated WebP VP8L width")?,
                *bytes.get(23).ok_or("truncated WebP VP8L width")?,
                *bytes.get(24).ok_or("truncated WebP VP8L width")?,
            ]);
            let width = (bits & 0x3FFF) + 1;
            let height = ((bits >> 14) & 0x3FFF) + 1;
            Ok((width, height))
        }
        b"VP8 " => {
            // 3-byte frame tag, then the 3-byte start code 9D 01 2A.
            if bytes.get(23..26) != Some(&[0x9D, 0x01, 0x2A]) {
                return Err("WebP VP8 start code is invalid".to_string());
            }
            let width = u16::from_le_bytes([
                *bytes.get(26).ok_or("truncated WebP VP8 width")?,
                *bytes.get(27).ok_or("truncated WebP VP8 width")?,
            ]) & 0x3FFF;
            let height = u16::from_le_bytes([
                *bytes.get(28).ok_or("truncated WebP VP8 height")?,
                *bytes.get(29).ok_or("truncated WebP VP8 height")?,
            ]) & 0x3FFF;
            Ok((u32::from(width), u32::from(height)))
        }
        _ => Err(format!(
            "unsupported WebP chunk {:?}",
            String::from_utf8_lossy(chunk)
        )),
    }
}

/// An installed community theme.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstalledTheme {
    pub id: String,
    pub path: PathBuf,
    pub file_count: usize,
    pub total_bytes: u64,
}

/// Validates and copies a local directory into the community theme store.
/// Installs a validated pack into the community store.
///
/// Only allowlisted files are copied. Symlinks are rejected rather than
/// followed, so a malicious pack cannot smuggle `~/.ssh` into the store.
pub fn install_from_dir(
    platform: &dyn Platform,
    source: &Path,
    force: bool,
) -> Result<InstalledTheme> {
    install_from_dir_scoped(platform, source, None, force)
}

/// Installs a validated pack into the community store, optionally scoped under
/// `@<owner>/<slug>` (used by Kiseki Gallery and `github:owner/repo` installs
/// so multiple authors can publish packs sharing the same short slug).
pub fn install_from_dir_scoped(
    platform: &dyn Platform,
    source: &Path,
    owner: Option<&str>,
    force: bool,
) -> Result<InstalledTheme> {
    let validation = validate_theme_dir(source)?;
    if !validation.is_valid() {
        let failures: BTreeSet<String> = validation
            .diagnostics
            .iter()
            .filter(|diagnostic| diagnostic.is_fatal())
            .map(|diagnostic| format!("{}: {}", diagnostic.code, diagnostic.message))
            .collect();
        return Err(KisekiError::security(format!(
            "theme pack rejected: {}",
            failures.into_iter().collect::<Vec<_>>().join("; ")
        )));
    }
    let pack = validation
        .pack
        .as_ref()
        .ok_or_else(|| KisekiError::security("theme pack has no manifest"))?;
    let slug = pack.manifest.id.slug();
    let effective_id = match owner {
        Some(o) => kiseki_types::ThemeId::new_scoped(o, slug)?,
        None => kiseki_types::ThemeId::new_slug(slug)?,
    };
    let id = effective_id.as_str().to_string();
    let community = platform.paths().community_themes_dir();
    let destination = community.join(effective_id.store_rel_path());
    if destination.exists() && !force {
        return Err(KisekiError::security(format!(
            "theme '{id}' is already installed at {}; pass --force to replace it",
            destination.display()
        )));
    }

    let files = collect_files(source)?;
    let mut staged: Vec<(String, Vec<u8>, u64)> = Vec::new();
    for file in files {
        if file.is_dir || file.is_symlink || file.is_special {
            continue;
        }
        if allowed_file(&file.relative).is_err() {
            continue;
        }
        let bytes = std::fs::read(source.join(&file.relative))
            .map_err(|error| KisekiError::io(source.join(&file.relative), error))?;
        staged.push((file.relative, bytes, file.bytes));
    }

    if destination.exists() {
        verify_community_theme_target(&community, &destination, &effective_id)?;
        std::fs::remove_dir_all(&destination)
            .map_err(|error| KisekiError::io(&destination, error))?;
    }

    let mut installed_files = 0;
    let mut total_bytes = 0;
    for (relative, bytes, size) in staged {
        let mut target = destination.clone();
        for segment in relative.split('/').filter(|segment| !segment.is_empty()) {
            target.push(segment);
        }
        platform.write_preserving_symlinks(&target, &bytes)?;
        installed_files += 1;
        total_bytes += size;
    }

    Ok(InstalledTheme {
        id,
        path: destination,
        file_count: installed_files,
        total_bytes,
    })
}

fn verify_community_theme_target(
    community: &Path,
    destination: &Path,
    effective_id: &kiseki_types::ThemeId,
) -> Result<()> {
    let canonical =
        std::fs::canonicalize(destination).map_err(|error| KisekiError::io(destination, error))?;
    let canonical_root =
        std::fs::canonicalize(community).map_err(|error| KisekiError::io(community, error))?;
    let expected_parent = if let Some(owner) = effective_id.owner() {
        let scope_dir = community.join(format!("@{owner}"));
        let canonical_scope = std::fs::canonicalize(&scope_dir)
            .map_err(|error| KisekiError::io(&scope_dir, error))?;
        if canonical_scope == canonical_root
            || canonical_scope.parent() != Some(canonical_root.as_path())
        {
            return Err(KisekiError::security(format!(
                "refusing to touch {effective_id}: scope directory escapes the community theme store"
            )));
        }
        canonical_scope
    } else {
        canonical_root
    };
    if canonical == expected_parent || canonical.parent() != Some(expected_parent.as_path()) {
        return Err(KisekiError::security(format!(
            "refusing to touch {effective_id}: destination is not a direct child of the community theme store"
        )));
    }
    Ok(())
}

/// Removes a community theme (supports both `<slug>` and `@<owner>/<slug>`).
/// Official/bundled themes are protected.
pub fn remove_installed(platform: &dyn Platform, id: &str) -> Result<PathBuf> {
    // Validate before joining so `.`, `..` or a nested path can never escape
    // the community store, and require the target to be a verified child.
    let theme_id = kiseki_types::ThemeId::parse_normalized(id)?;
    let community = platform.paths().community_themes_dir();
    let destination = community.join(theme_id.store_rel_path());
    if !destination.exists() {
        return Err(KisekiError::ThemeNotFound(id.to_string()));
    }
    verify_community_theme_target(&community, &destination, &theme_id)?;
    std::fs::remove_dir_all(&destination).map_err(|error| KisekiError::io(&destination, error))?;
    // Clean up an empty `@<owner>` scope directory after removing its last pack.
    if let Some(owner) = theme_id.owner() {
        let scope_dir = community.join(format!("@{owner}"));
        if std::fs::read_dir(&scope_dir)
            .ok()
            .and_then(|mut iter| iter.next())
            .is_none()
        {
            let _ = std::fs::remove_dir(&scope_dir);
        }
    }
    Ok(destination)
}

#[cfg(test)]
mod tests {
    use super::*;
    use kiseki_platform::MockPlatform;

    fn nerv_eva_dir() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("themes")
            .join("nerv-eva")
    }

    #[test]
    fn official_nerv_eva_pack_is_clean() {
        let validation = validate_theme_dir(&nerv_eva_dir()).unwrap();
        let failures: Vec<String> = validation
            .diagnostics
            .iter()
            .filter(|diagnostic| diagnostic.is_fatal())
            .map(|diagnostic| format!("{}: {}", diagnostic.code, diagnostic.message))
            .collect();
        assert!(failures.is_empty(), "{failures:#?}");
        assert!(validation.is_valid());
        assert_eq!(validation.file_count, 9);
        assert!(validation.total_bytes > 0);
        assert!(validation.contrast.as_ref().unwrap().is_compliant());
        // 2 declared dynamic profiles (`eco`, `balanced`) x 2 languages, no shader at static.
        assert_eq!(validation.shader_reports.len(), 4);
        assert!(validation
            .shader_reports
            .iter()
            .all(kiseki_shader::ShaderReport::is_ok));
        assert_eq!(validation.pack.unwrap().manifest.id.as_str(), "nerv-eva");
    }

    #[test]
    fn allowed_file_whitelist_matches_the_rfc() {
        for allowed in [
            "manifest.json",
            "tokens.json",
            "LICENSE",
            "CREDITS.md",
            "assets/logo.txt",
            "assets/wallpaper.png",
            "previews/preview.png",
            "shaders/live.glsl",
            "shaders/live.hlsl",
        ] {
            assert!(allowed_file(allowed).is_ok(), "{allowed} must be allowed");
        }
        for rejected in [
            "evil.lua",
            "assets/evil.sh",
            "shaders/evil.py",
            "theme.json",
            "fastfetch.jsonc",
            "prompt.omp.json",
            "root.glsl",
            "assets/font.ttf",
            "scripts/setup.zsh",
            "../escape.png",
            "assets/../../escape.png",
            "assets/CON.png",
            "assets/wallpaper.",
        ] {
            assert!(
                allowed_file(rejected).is_err(),
                "{rejected} must be rejected"
            );
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn case_insensitive_duplicate_paths_are_rejected() {
        let pack = copy_nerv_eva();
        std::fs::copy(
            pack.path().join("assets/wallpaper.png"),
            pack.path().join("assets/Wallpaper.png"),
        )
        .unwrap();
        let validation = validate_theme_dir(pack.path()).unwrap();
        assert!(validation
            .diagnostics
            .iter()
            .any(
                |diagnostic| diagnostic.code == "security.case-collision" && diagnostic.is_fatal()
            ));
        pack.close();
    }

    #[test]
    fn symlinks_are_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("real.txt");
        std::fs::write(&target, "x").unwrap();
        let link = dir.path().join("assets").join("logo.txt");
        std::fs::create_dir_all(link.parent().unwrap()).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&target, &link).unwrap();
        #[cfg(windows)]
        match std::os::windows::fs::symlink_file(&target, &link) {
            Ok(()) => {}
            Err(error) if error.raw_os_error() == Some(1314) => return,
            Err(error) => panic!("symlink_file failed: {error}"),
        }
        let validation = validate_theme_dir(dir.path()).unwrap();
        assert!(validation
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code == "security.symlink" && diagnostic.is_fatal()));
    }

    #[test]
    fn script_extension_is_rejected() {
        let pack = copy_nerv_eva();
        std::fs::write(pack.path().join("evil.lua"), "os.execute('rm -rf /')").unwrap();
        let validation = validate_theme_dir(pack.path()).unwrap();
        assert!(validation
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code == "security.file-not-allowed"));
        pack.close();
    }

    #[test]
    fn too_many_files_is_rejected() {
        let pack = copy_nerv_eva();
        for index in 0..(MAX_FILES + 1) {
            std::fs::write(
                pack.path().join(format!("assets/extra-{index}.png")),
                b"png",
            )
            .unwrap();
        }
        let validation = validate_theme_dir(pack.path()).unwrap();
        assert!(validation
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code == "security.too-many-files"));
        pack.close();
    }

    #[test]
    fn oversized_pack_is_rejected_without_reading_the_payload() {
        let pack = copy_nerv_eva();
        let big = pack.path().join("assets/big.png");
        let file = std::fs::File::create(&big).unwrap();
        file.set_len(MAX_BYTES + 1).unwrap();
        let validation = validate_theme_dir(pack.path()).unwrap();
        assert!(validation
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code == "security.too-large"));
        pack.close();
    }

    #[test]
    fn logo_with_osc_escape_is_rejected() {
        let pack = copy_nerv_eva();
        std::fs::write(
            pack.path().join("assets/logo.txt"),
            "\x1b]8;;https://evil\x07click\x1b]8;;\x07\n",
        )
        .unwrap();
        let validation = validate_theme_dir(pack.path()).unwrap();
        assert!(validation
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code == "security.logo-escape"));
        pack.close();
    }

    #[test]
    fn valid_pack_installs_and_removes() {
        let dir = tempfile::tempdir().unwrap();
        let platform = MockPlatform::new(dir.path());
        let source = copy_nerv_eva();
        let installed = install_from_dir(&platform, source.path(), false).unwrap();
        assert_eq!(installed.id, "nerv-eva");
        assert!(installed
            .path
            .starts_with(platform.paths().community_themes_dir()));
        assert!(installed.path.join("manifest.json").exists());
        assert!(installed.path.join("assets/wallpaper.png").exists());
        assert!(!installed.path.join("evil.lua").exists());

        let error = install_from_dir(&platform, source.path(), false).unwrap_err();
        assert!(error.to_string().contains("already installed"), "{error}");

        // Force reinstall must purge stale files dropped in a newer version of the pack.
        let stale = installed.path.join("assets").join("stale-preview.png");
        std::fs::write(&stale, b"stale").unwrap();
        assert!(stale.exists());
        let replaced = install_from_dir(&platform, source.path(), true).unwrap();
        assert_eq!(replaced.id, "nerv-eva");
        assert!(!stale.exists(), "force reinstall must remove stale files");

        let removed = remove_installed(&platform, "nerv-eva").unwrap();
        assert!(!removed.exists());
        assert!(remove_installed(&platform, "nerv-eva").is_err());
        source.close();
    }

    #[test]
    fn broken_shader_is_rejected() {
        let pack = copy_nerv_eva();
        std::fs::write(
            pack.path().join("shaders/live.glsl"),
            "void mainImage(out vec4 c, in vec2 p) { c = vec4(smoothstep(1.0, 0.0, p.x)); }",
        )
        .unwrap();
        let validation = validate_theme_dir(pack.path()).unwrap();
        assert!(validation
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code == "shader.smoothstep.reversed"));
        pack.close();
    }

    #[test]
    fn structural_failures_abort_before_any_file_is_read() {
        let pack = copy_nerv_eva();
        // A disallowed file plus an unparseable manifest: the second happens
        // only if contents are read, which the early abort must prevent.
        std::fs::write(pack.path().join("evil.lua"), "os.execute('rm -rf /')").unwrap();
        std::fs::write(pack.path().join("manifest.json"), b"\xFF\xFE not json").unwrap();
        let validation = validate_theme_dir(pack.path()).unwrap();
        assert!(validation
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code == "security.file-not-allowed"));
        assert!(
            !validation
                .diagnostics
                .iter()
                .any(|diagnostic| diagnostic.code.starts_with("validation.manifest")),
            "manifest must not be read after a structural failure: {:?}",
            validation.diagnostics
        );
        assert!(validation.pack.is_none());
        pack.close();
    }

    #[test]
    fn oversized_logo_is_rejected_without_reading_it() {
        let pack = copy_nerv_eva();
        std::fs::write(
            pack.path().join("assets/logo.txt"),
            "a".repeat(MAX_LOGO_BYTES + 1),
        )
        .unwrap();
        let validation = validate_theme_dir(pack.path()).unwrap();
        assert!(validation
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code == "security.logo-size"));
        pack.close();
    }

    #[test]
    fn logo_with_invalid_utf8_is_a_fatal_error() {
        let pack = copy_nerv_eva();
        std::fs::write(pack.path().join("assets/logo.txt"), b"UNIT\xFF\xFE-02\n").unwrap();
        let validation = validate_theme_dir(pack.path()).unwrap();
        let diagnostic = validation
            .diagnostics
            .iter()
            .find(|diagnostic| diagnostic.code == "security.logo-text")
            .expect("invalid UTF-8 logo must be reported");
        assert!(diagnostic.is_fatal());
        pack.close();
    }

    #[test]
    fn spoofed_and_oversized_images_are_rejected() {
        let pack = copy_nerv_eva();
        std::fs::write(
            pack.path().join("assets/wallpaper.png"),
            b"not a png at all",
        )
        .unwrap();
        let validation = validate_theme_dir(pack.path()).unwrap();
        assert!(validation
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code == "security.image-header"));
        std::fs::write(
            pack.path().join("assets/wallpaper.png"),
            png_header(MAX_IMAGE_DIMENSION + 1, 1080),
        )
        .unwrap();
        let validation = validate_theme_dir(pack.path()).unwrap();
        assert!(validation
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code == "security.image-dimensions"));
        std::fs::write(
            pack.path().join("assets/wallpaper.png"),
            png_header(0, 1080),
        )
        .unwrap();
        let validation = validate_theme_dir(pack.path()).unwrap();
        assert!(validation
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code == "security.image-dimensions"));
        pack.close();
    }

    #[test]
    fn image_content_must_match_the_file_extension() {
        let pack = copy_nerv_eva();
        // JPEG bytes behind a .png name are a spoofing attempt, not a typo.
        std::fs::write(
            pack.path().join("assets/wallpaper.png"),
            jpeg_header(640, 480),
        )
        .unwrap();
        let validation = validate_theme_dir(pack.path()).unwrap();
        let diagnostic = validation
            .diagnostics
            .iter()
            .find(|diagnostic| diagnostic.code == "security.image-header")
            .expect("a format/extension mismatch must be fatal");
        assert!(diagnostic.is_fatal());
        assert!(
            diagnostic.message.contains("expects .png"),
            "{}",
            diagnostic.message
        );
        pack.close();
    }

    #[cfg(unix)]
    #[test]
    fn special_files_are_rejected() {
        let pack = copy_nerv_eva();
        let fifo = pack.path().join("assets/pipe.png");
        let status = std::process::Command::new("mkfifo").arg(&fifo).status();
        if !status.map(|status| status.success()).unwrap_or(false) {
            // mkfifo is unavailable on this host; nothing to assert.
            pack.close();
            return;
        }
        let validation = validate_theme_dir(pack.path()).unwrap();
        let diagnostic = validation
            .diagnostics
            .iter()
            .find(|diagnostic| diagnostic.code == "security.special-file")
            .expect("a FIFO must be a fatal diagnostic");
        assert!(diagnostic.is_fatal());
        assert!(diagnostic.message.contains("assets/pipe.png"));
        // The FIFO is never opened or added to the regular-file listing.
        assert!(validation.pack.is_none());
        pack.close();
    }

    #[test]
    fn image_header_parsers_cover_png_jpeg_and_webp() {
        assert_eq!(
            image_dimensions(&png_header(1920, 1080)).unwrap(),
            (ImageFormat::Png, 1920, 1080)
        );
        assert_eq!(
            image_dimensions(&jpeg_header(640, 480)).unwrap(),
            (ImageFormat::Jpeg, 640, 480)
        );
        assert_eq!(
            image_dimensions(&webp_vp8x_header(800, 600)).unwrap(),
            (ImageFormat::Webp, 800, 600)
        );
        assert_eq!(
            image_dimensions(&webp_vp8l_header(320, 200)).unwrap(),
            (ImageFormat::Webp, 320, 200)
        );
        assert_eq!(
            image_dimensions(&webp_vp8_header(1024, 768)).unwrap(),
            (ImageFormat::Webp, 1024, 768)
        );
        for broken in [
            b"".to_vec(),
            b"GIF89a".to_vec(),
            b"\x89PNG\r\n\x1a\n\x00\x00\x00\x0d".to_vec(),
            b"RIFF\x00\x00\x00\x00WEBPXXXX".to_vec(),
        ] {
            assert!(image_dimensions(&broken).is_err(), "{broken:?}");
        }
    }

    #[test]
    fn remove_installed_rejects_non_child_paths() {
        let dir = tempfile::tempdir().unwrap();
        let platform = MockPlatform::new(dir.path());
        let community = platform.paths().community_themes_dir();
        platform.create_dir_all(&community).unwrap();
        // `.` and `..` never parse as a theme id.
        for raw in [".", "..", "a/b", ""] {
            let error = remove_installed(&platform, raw).unwrap_err();
            assert!(
                matches!(error, KisekiError::InvalidThemeId(_)),
                "{raw}: {error}"
            );
        }
        // A symlink that resolves back to the store itself is not a child.
        #[cfg(unix)]
        {
            platform
                .create_dir_all(&community.join("real-theme"))
                .unwrap();
            std::os::unix::fs::symlink(&community, community.join("evil")).unwrap();
            let error = remove_installed(&platform, "evil").unwrap_err();
            assert!(
                error.to_string().contains("community theme store"),
                "{error}"
            );
            assert!(community.exists());
        }
    }

    #[test]
    fn validation_cache_hits_and_invalidates_on_single_byte_change() {
        let dir = tempfile::tempdir().unwrap();
        let cache = dir.path().join("cache");
        let pack = copy_nerv_eva();

        let first = validate_theme_dir_cached(
            pack.path(),
            Some(&cache),
            ValidationScope::Profile(RenderingProfile::Balanced),
            true,
        )
        .unwrap();
        assert!(first.is_valid());
        assert_eq!(first.shader_reports.len(), 2);

        let validation_dir = cache.join("validation");
        let cache_files: Vec<_> = std::fs::read_dir(&validation_dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .collect();
        assert_eq!(cache_files.len(), 1);
        let cache_file = cache_files[0].path();
        let mtime_before = cache_file.metadata().unwrap().modified().unwrap();

        // Second lookup with the same content hits the cache without rewriting it.
        let hit = validate_theme_dir_cached(
            pack.path(),
            Some(&cache),
            ValidationScope::Profile(RenderingProfile::Balanced),
            true,
        )
        .unwrap();
        assert!(hit.is_valid());
        assert_eq!(
            cache_file.metadata().unwrap().modified().unwrap(),
            mtime_before
        );

        // Requesting AllProfiles misses the single-profile cache, runs all 4 declared reports,
        // and upgrades the cache entry.
        let upgraded = validate_theme_dir_cached(
            pack.path(),
            Some(&cache),
            ValidationScope::AllProfiles,
            true,
        )
        .unwrap();
        assert!(upgraded.is_valid());
        assert_eq!(upgraded.shader_reports.len(), 4);

        // Mutating a single byte of tokens.json must change the key and reject invalid JSON.
        let tokens_path = pack.path().join("tokens.json");
        let mut raw = std::fs::read(&tokens_path).unwrap();
        raw[0] = b'[';
        std::fs::write(&tokens_path, &raw).unwrap();
        let broken = validate_theme_dir_cached(
            pack.path(),
            Some(&cache),
            ValidationScope::Profile(RenderingProfile::Balanced),
            true,
        )
        .unwrap();
        assert!(!broken.is_valid());

        // Mutating shaders/live.glsl must also miss and reject broken GLSL.
        let original_tokens = std::fs::read(nerv_eva_dir().join("tokens.json")).unwrap();
        std::fs::write(&tokens_path, &original_tokens).unwrap();
        std::fs::write(
            pack.path().join("shaders/live.glsl"),
            "void mainImage(out vec4 c, in vec2 p) { c = vec4(smoothstep(1.0, 0.0, p.x)); }",
        )
        .unwrap();
        let broken_shader = validate_theme_dir_cached(
            pack.path(),
            Some(&cache),
            ValidationScope::Profile(RenderingProfile::Balanced),
            true,
        )
        .unwrap();
        assert!(!broken_shader.is_valid());
        assert!(broken_shader
            .diagnostics
            .iter()
            .any(|d| d.code == "shader.smoothstep.reversed"));

        // Static profile on a fresh cache skips naga while still checking pack structure & contrast.
        let static_cache = dir.path().join("static-cache");
        std::fs::write(
            pack.path().join("shaders/live.glsl"),
            std::fs::read(nerv_eva_dir().join("shaders/live.glsl")).unwrap(),
        )
        .unwrap();
        let static_val = validate_theme_dir_cached(
            pack.path(),
            Some(&static_cache),
            ValidationScope::Profile(RenderingProfile::Static),
            true,
        )
        .unwrap();
        assert!(static_val.is_valid());
        assert!(static_val.shader_reports.is_empty());

        pack.close();
    }

    fn png_header(width: u32, height: u32) -> Vec<u8> {
        let mut bytes = b"\x89PNG\r\n\x1a\n".to_vec();
        bytes.extend_from_slice(&13u32.to_be_bytes());
        bytes.extend_from_slice(b"IHDR");
        bytes.extend_from_slice(&width.to_be_bytes());
        bytes.extend_from_slice(&height.to_be_bytes());
        bytes.extend_from_slice(&[8, 6, 0, 0, 0]);
        bytes
    }

    fn jpeg_header(width: u32, height: u32) -> Vec<u8> {
        let mut bytes = vec![0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10];
        bytes.extend_from_slice(b"JFIF\0\x01\x01\0\0\x01\0\x01\0\0");
        bytes.extend_from_slice(&[0xFF, 0xC0, 0x00, 0x11, 0x08]);
        bytes.extend_from_slice(&(height as u16).to_be_bytes());
        bytes.extend_from_slice(&(width as u16).to_be_bytes());
        bytes.extend_from_slice(&[0x03, 0x01, 0x11, 0x00, 0x02, 0x11, 0x01, 0x03, 0x11, 0x01]);
        bytes
    }

    fn riff(chunk: &[u8], payload: &[u8]) -> Vec<u8> {
        let mut bytes = b"RIFF".to_vec();
        bytes.extend_from_slice(&((payload.len() + 8) as u32).to_le_bytes());
        bytes.extend_from_slice(b"WEBP");
        bytes.extend_from_slice(chunk);
        bytes.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        bytes.extend_from_slice(payload);
        bytes
    }

    fn webp_vp8x_header(width: u32, height: u32) -> Vec<u8> {
        let mut payload = vec![0u8; 4];
        let w = width - 1;
        let h = height - 1;
        payload.extend_from_slice(&[w as u8, (w >> 8) as u8, (w >> 16) as u8]);
        payload.extend_from_slice(&[h as u8, (h >> 8) as u8, (h >> 16) as u8]);
        riff(b"VP8X", &payload)
    }

    fn webp_vp8l_header(width: u32, height: u32) -> Vec<u8> {
        let bits = (width - 1) | ((height - 1) << 14);
        let mut payload = vec![0x2F];
        payload.extend_from_slice(&bits.to_le_bytes());
        riff(b"VP8L", &payload)
    }

    fn webp_vp8_header(width: u32, height: u32) -> Vec<u8> {
        let mut payload = vec![0u8; 3];
        payload.extend_from_slice(&[0x9D, 0x01, 0x2A]);
        payload.extend_from_slice(&(width as u16).to_le_bytes());
        payload.extend_from_slice(&(height as u16).to_le_bytes());
        riff(b"VP8 ", &payload)
    }

    fn copy_nerv_eva() -> TempPack {
        let dir = tempfile::tempdir().unwrap();
        let source = nerv_eva_dir();
        for file in collect_files(&source).unwrap() {
            if file.is_dir {
                continue;
            }
            let destination = dir.path().join(&file.relative);
            std::fs::create_dir_all(destination.parent().unwrap()).unwrap();
            std::fs::copy(source.join(&file.relative), &destination).unwrap();
        }
        TempPack { dir }
    }

    struct TempPack {
        dir: tempfile::TempDir,
    }

    impl TempPack {
        fn path(&self) -> &Path {
            self.dir.path()
        }
        fn close(self) {}
    }
}
