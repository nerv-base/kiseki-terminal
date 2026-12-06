//! Pure-Rust font discovery and Font Catalog ID resolution (RFC-0001 §6).
//!
//! `ttf-parser` reads the OpenType `name` table directly, so no `osascript`,
//! `fc-list`, `system_profiler` or `fc-cache` subprocess is ever needed. Scans
//! are cached per directory and invalidated by that directory's mtime.

use std::collections::{BTreeMap, BTreeSet};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use kiseki_types::OsKind;
use serde::{Deserialize, Serialize};

/// Embedded catalog of officially recommended fonts.
const CATALOG_JSON: &str = include_str!("../font-catalog.json");

/// Family names per platform, because vendors ship different spellings.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FontFamilies {
    #[serde(default)]
    pub macos: Vec<String>,
    #[serde(default)]
    pub windows: Vec<String>,
    #[serde(default)]
    pub linux: Vec<String>,
}

impl FontFamilies {
    pub fn for_os(&self, os: OsKind) -> &[String] {
        match os {
            OsKind::MacOs => &self.macos,
            OsKind::Windows => &self.windows,
            OsKind::Linux => &self.linux,
        }
    }
}

/// A downloadable upstream or trimmed mirror release.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FontDownload {
    pub url: String,
    pub file_name: String,
    pub sha256: String,
    /// Relative path on Kiseki CDN mirrors (e.g. `fonts/packs/<sha256>.zip`)
    /// when a trimmed subset pack is published by `nerv-base/kiseki-themes`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pack_path: Option<String>,
    /// Exact byte size of the trimmed pack when known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size_bytes: Option<u64>,
    /// Optional fallback upstream URL when the primary download is a trimmed pack.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub upstream_url: Option<String>,
    /// Optional fallback upstream SHA-256.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub upstream_sha256: Option<String>,
}

/// One entry in `font-catalog.json` (embedded or remotely merged from `fonts/catalog.json`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FontCatalogEntry {
    pub id: String,
    pub display_name: String,
    pub license: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub license_url: Option<String>,
    pub version: String,
    /// True for the 4 core fonts bundled with the default standalone installer.
    #[serde(default)]
    pub core: bool,
    /// Regex matching the safe `.ttf`/`.otf` faces to extract from an archive.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filename_pattern: Option<String>,
    pub families: FontFamilies,
    #[serde(default)]
    pub post_script_names: Vec<String>,
    #[serde(default)]
    pub download: Option<FontDownload>,
}

/// The whole catalog (embedded baseline + optional remote community extensions).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FontCatalog {
    pub version: u32,
    #[serde(default)]
    pub generated_at: Option<String>,
    pub fonts: Vec<FontCatalogEntry>,
}

impl FontCatalog {
    /// Looks up a font entry by exact catalog ID (case-insensitive).
    pub fn resolve_id(&self, id: &str) -> Option<&FontCatalogEntry> {
        self.fonts
            .iter()
            .find(|entry| entry.id.eq_ignore_ascii_case(id))
    }

    /// Looks up a font entry by catalog ID, display name, or any OS family alias.
    pub fn resolve_id_or_family(&self, requested: &str, os: OsKind) -> Option<&FontCatalogEntry> {
        if let Some(entry) = self.resolve_id(requested) {
            return Some(entry);
        }
        self.fonts.iter().find(|entry| {
            entry.display_name.eq_ignore_ascii_case(requested)
                || entry
                    .families
                    .for_os(os)
                    .iter()
                    .any(|fam| fam.eq_ignore_ascii_case(requested))
                || entry
                    .post_script_names
                    .iter()
                    .any(|ps| ps.eq_ignore_ascii_case(requested))
        })
    }

    /// Merges a remote `fonts/catalog.json` over this catalog.
    ///
    /// Existing IDs inherit updated `download` / `filename_pattern` / `version`
    /// metadata (so core fonts automatically upgrade to trimmed packs), and newly
    /// accepted community PR fonts are appended immediately without a CLI update.
    pub fn merged_with(&self, remote: FontCatalog) -> FontCatalog {
        let mut fonts = self.fonts.clone();
        for entry in remote.fonts {
            if let Some(existing) = fonts
                .iter_mut()
                .find(|cur| cur.id.eq_ignore_ascii_case(&entry.id))
            {
                let preserve_core = existing.core || entry.core;
                *existing = entry;
                existing.core = preserve_core;
            } else {
                fonts.push(entry);
            }
        }
        FontCatalog {
            version: remote.version.max(self.version),
            generated_at: remote.generated_at.or_else(|| self.generated_at.clone()),
            fonts,
        }
    }
}

/// Returns the embedded catalog, parsed once.
pub fn catalog() -> &'static FontCatalog {
    static CATALOG: OnceLock<FontCatalog> = OnceLock::new();
    CATALOG.get_or_init(|| {
        serde_json::from_str(CATALOG_JSON).expect("embedded font-catalog.json must be valid")
    })
}

/// Looks a Font Catalog ID up by its stable identifier.
pub fn resolve_font_id(id: &str) -> Option<&'static FontCatalogEntry> {
    catalog().fonts.iter().find(|entry| entry.id == id)
}

/// One installed face discovered on disk.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FontFaceInfo {
    pub family: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub aliases: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub post_script_name: Option<String>,
    pub path: PathBuf,
}

impl FontFaceInfo {
    fn matches_family(&self, family: &str) -> bool {
        self.family.eq_ignore_ascii_case(family)
            || self
                .aliases
                .iter()
                .any(|alias| alias.eq_ignore_ascii_case(family))
    }
}

/// Every face found in the scanned directories.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FontInventory {
    pub faces: Vec<FontFaceInfo>,
    pub families: BTreeSet<String>,
    pub post_script_names: BTreeSet<String>,
    pub scanned_dirs: usize,
    pub unreadable_files: usize,
}

impl FontInventory {
    fn absorb(&mut self, faces: Vec<FontFaceInfo>) {
        for face in faces {
            if !self.families.contains(&face.family) {
                self.families.insert(face.family.clone());
            }
            for alias in &face.aliases {
                if !self.families.contains(alias) {
                    self.families.insert(alias.clone());
                }
            }
            if let Some(post_script) = &face.post_script_name {
                self.post_script_names.insert(post_script.clone());
            }
            self.faces.push(face);
        }
    }

    /// Case-insensitive family lookup.
    pub fn has_family(&self, family: &str) -> bool {
        self.families
            .iter()
            .any(|candidate| candidate.eq_ignore_ascii_case(family))
    }

    /// Finds the concrete installed spelling of a family name.
    pub fn canonical_family(&self, family: &str) -> Option<&str> {
        self.families
            .iter()
            .find(|candidate| candidate.eq_ignore_ascii_case(family))
            .map(String::as_str)
    }

    /// Case-insensitive PostScript name lookup.
    pub fn has_post_script_name(&self, name: &str) -> bool {
        self.post_script_names
            .iter()
            .any(|candidate| candidate.eq_ignore_ascii_case(name))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CacheEntry {
    modified_secs: Option<u64>,
    modified_nanos: Option<u32>,
    faces: Vec<FontFaceInfo>,
    #[serde(default)]
    subdirs: Vec<PathBuf>,
}

impl CacheEntry {
    fn stamp(time: Option<std::time::SystemTime>) -> (Option<u64>, Option<u32>) {
        let Some(duration) = time.and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()) else {
            return (None, None);
        };
        (Some(duration.as_secs()), Some(duration.subsec_nanos()))
    }

    fn matches(&self, time: Option<std::time::SystemTime>) -> bool {
        let (secs, nanos) = Self::stamp(time);
        self.modified_secs == secs && self.modified_nanos == nanos
    }
}

#[derive(Debug, Serialize, Deserialize)]
struct DiskFontCache {
    version: u32,
    entries: BTreeMap<PathBuf, CacheEntry>,
}

const FONT_CACHE_VERSION: u32 = 4;

/// Caches parsed faces per directory.
///
/// A cache hit costs one `metadata()` call per directory, which is what keeps
/// `kiseki use` inside its 120 ms hot-path budget on machines with thousands of
/// installed fonts.
#[derive(Debug, Default)]
pub struct FontScanner {
    cache: Mutex<BTreeMap<PathBuf, CacheEntry>>,
    parses: std::sync::atomic::AtomicUsize,
    hits: std::sync::atomic::AtomicUsize,
    dirty: std::sync::atomic::AtomicBool,
}

impl FontScanner {
    pub fn new() -> Self {
        Self::default()
    }

    /// Loads a previously persisted directory-mtime font cache from disk.
    ///
    /// Missing or corrupt cache files fall back silently to an empty scanner.
    pub fn load_cache(path: &Path) -> Self {
        let Ok(raw) = std::fs::read(path) else {
            return Self::default();
        };
        let Ok(disk) = serde_json::from_slice::<DiskFontCache>(&raw) else {
            return Self::default();
        };
        if disk.version != FONT_CACHE_VERSION {
            return Self::default();
        }
        Self {
            cache: Mutex::new(disk.entries),
            parses: std::sync::atomic::AtomicUsize::new(0),
            hits: std::sync::atomic::AtomicUsize::new(0),
            dirty: std::sync::atomic::AtomicBool::new(false),
        }
    }

    /// Persists the current directory-mtime font cache atomically to disk.
    pub fn save_cache(&self, path: &Path) {
        let entries = self.cache.lock().unwrap().clone();
        let disk = DiskFontCache {
            version: FONT_CACHE_VERSION,
            entries,
        };
        if let Ok(encoded) = serde_json::to_vec(&disk) {
            if let Some(parent) = path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let _ = crate::fs::write_preserving_symlinks_with_sync(
                path,
                &encoded,
                crate::fs::SyncMode::AtomicNoSync,
            );
        }
    }

    /// Number of font files actually parsed (test/diagnostic hook).
    pub fn parses(&self) -> usize {
        self.parses.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// True when any scanned directory missed the cache and updated its entry.
    pub fn is_dirty(&self) -> bool {
        self.dirty.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// Number of directory cache hits.
    pub fn cache_hits(&self) -> usize {
        self.hits.load(std::sync::atomic::Ordering::Relaxed)
    }

    pub fn cache_entries(&self) -> usize {
        self.cache.lock().unwrap().len()
    }

    /// Scans every directory, reusing cached parses where the mtime matches.
    pub fn scan(&self, dirs: &[PathBuf]) -> FontInventory {
        let mut inventory = FontInventory::default();
        let mut visited = std::collections::HashSet::new();
        for dir in dirs {
            inventory.scanned_dirs += 1;
            let faces = self.scan_dir(dir, &mut inventory, &mut visited);
            inventory.absorb(faces);
        }
        inventory
    }

    fn scan_dir(
        &self,
        dir: &Path,
        inventory: &mut FontInventory,
        visited: &mut std::collections::HashSet<PathBuf>,
    ) -> Vec<FontFaceInfo> {
        let Ok(metadata) = std::fs::metadata(dir) else {
            return Vec::new();
        };
        if !metadata.is_dir() {
            return Vec::new();
        }
        let visit_key = std::fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());
        if !visited.insert(visit_key) {
            return Vec::new();
        }
        let modified = metadata.modified().ok();
        let cached = {
            let cache = self.cache.lock().unwrap();
            cache
                .get(dir)
                .filter(|entry| entry.matches(modified))
                .map(|entry| (entry.faces.clone(), entry.subdirs.clone()))
        };
        if let Some((mut faces, subdirs)) = cached {
            self.hits.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            for subdir in subdirs {
                faces.extend(self.scan_dir(&subdir, inventory, visited));
            }
            return faces;
        }

        self.dirty.store(true, std::sync::atomic::Ordering::Relaxed);
        let mut subdirs = Vec::new();
        let mut font_paths = Vec::new();
        let Ok(entries) = std::fs::read_dir(dir) else {
            return Vec::new();
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            let (is_dir, is_file) = if file_type.is_symlink() {
                match std::fs::metadata(&path) {
                    Ok(meta) => (meta.is_dir(), meta.is_file()),
                    Err(_) => continue,
                }
            } else {
                (file_type.is_dir(), file_type.is_file())
            };
            if is_dir {
                subdirs.push(path);
                continue;
            }
            if is_file && is_font_file(&path) {
                font_paths.push(path);
            }
        }

        let mut direct_faces = Vec::with_capacity(font_paths.len());
        if font_paths.len() >= 8 {
            let workers = std::thread::available_parallelism()
                .map(|n| n.get().min(8))
                .unwrap_or(1)
                .min(font_paths.len());
            if workers >= 2 {
                let chunk_size = font_paths.len().div_ceil(workers);
                let parsed: Vec<(Vec<FontFaceInfo>, usize)> = std::thread::scope(|scope| {
                    let mut handles = Vec::with_capacity(workers);
                    for chunk in font_paths.chunks(chunk_size) {
                        handles.push(scope.spawn(move || {
                            let mut faces = Vec::with_capacity(chunk.len());
                            let mut unreadable = 0usize;
                            for path in chunk {
                                match parse_face(path) {
                                    Some(face) => faces.push(face),
                                    None => unreadable += 1,
                                }
                            }
                            (faces, unreadable)
                        }));
                    }
                    handles
                        .into_iter()
                        .map(|h| h.join().expect("font scanner worker panicked"))
                        .collect()
                });
                for (faces, unreadable) in parsed {
                    self.parses
                        .fetch_add(faces.len(), std::sync::atomic::Ordering::Relaxed);
                    inventory.unreadable_files += unreadable;
                    direct_faces.extend(faces);
                }
            } else {
                for path in &font_paths {
                    match parse_face(path) {
                        Some(face) => {
                            self.parses
                                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                            direct_faces.push(face);
                        }
                        None => inventory.unreadable_files += 1,
                    }
                }
            }
        } else {
            for path in &font_paths {
                match parse_face(path) {
                    Some(face) => {
                        self.parses
                            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        direct_faces.push(face);
                    }
                    None => inventory.unreadable_files += 1,
                }
            }
        }
        subdirs.sort();

        let (modified_secs, modified_nanos) = CacheEntry::stamp(modified);
        self.cache.lock().unwrap().insert(
            dir.to_path_buf(),
            CacheEntry {
                modified_secs,
                modified_nanos,
                faces: direct_faces.clone(),
                subdirs: subdirs.clone(),
            },
        );
        let mut all_faces = direct_faces;
        for subdir in subdirs {
            all_faces.extend(self.scan_dir(&subdir, inventory, visited));
        }
        all_faces
    }
}

fn is_font_file(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|ext| {
            ext.eq_ignore_ascii_case("ttf")
                || ext.eq_ignore_ascii_case("otf")
                || ext.eq_ignore_ascii_case("ttc")
                || ext.eq_ignore_ascii_case("otc")
        })
}

/// Reads the family (preferring OpenType Typographic Family ID 16 as DirectWrite
/// does, falling back to legacy Family ID 1) and PostScript names out of a font file.
///
/// The fast path reads the SFNT/TTC header + table directory in a single 512-byte
/// `read()` syscall and then reads only the `name` table.
fn parse_face(path: &Path) -> Option<FontFaceInfo> {
    parse_face_fast(path).or_else(|| parse_face_slow(path))
}

fn read_prefix(file: &mut std::fs::File, buf: &mut [u8]) -> Option<usize> {
    let mut filled = 0;
    while filled < buf.len() {
        match file.read(&mut buf[filled..]) {
            Ok(0) => break,
            Ok(n) => filled += n,
            Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => return None,
        }
    }
    Some(filled)
}

fn parse_face_fast(path: &Path) -> Option<FontFaceInfo> {
    let mut file = std::fs::File::open(path).ok()?;
    // 512 bytes holds the 12-byte SFNT offset table plus up to 31 table records
    // (12 + 31*16 = 508), covering ~99% of TTF/OTF/TTC headers in a single read.
    let mut head = [0u8; 512];
    let n = read_prefix(&mut file, &mut head)?;
    if n < 12 {
        return None;
    }

    let face_offset: usize = if &head[0..4] == b"ttcf" {
        if n < 16 {
            return None;
        }
        let face_count = be_u32(&head[8..12])?;
        if face_count == 0 {
            return None;
        }
        be_u32(&head[12..16])? as usize
    } else {
        0
    };

    let (table_count, records_start_in_head, extra_records) =
        if face_offset.checked_add(12).is_some_and(|end| end <= n) {
            let table_count = be_u16(&head[face_offset + 4..face_offset + 6])? as usize;
            let records_start = face_offset + 12;
            let needed_end = records_start.checked_add(table_count.checked_mul(16)?)?;
            if needed_end <= n {
                (table_count, Some(records_start), None)
            } else {
                let mut dir = vec![0u8; table_count * 16];
                let already = n.saturating_sub(records_start);
                if already > 0 {
                    dir[..already].copy_from_slice(&head[records_start..n]);
                }
                if n < records_start {
                    file.seek(SeekFrom::Start(records_start as u64)).ok()?;
                }
                file.read_exact(&mut dir[already..]).ok()?;
                (table_count, None, Some(dir))
            }
        } else {
            file.seek(SeekFrom::Start(face_offset as u64)).ok()?;
            let mut table_header = [0u8; 12];
            file.read_exact(&mut table_header).ok()?;
            let table_count = be_u16(&table_header[4..6])? as usize;
            let mut dir = vec![0u8; table_count.checked_mul(16)?];
            file.read_exact(&mut dir).ok()?;
            (table_count, None, Some(dir))
        };

    let records: &[u8] = if let Some(start) = records_start_in_head {
        &head[start..start + table_count * 16]
    } else {
        extra_records.as_deref()?
    };

    let mut name_table: Option<(u64, u32)> = None;
    for chunk in records.chunks_exact(16) {
        if &chunk[0..4] == b"name" {
            name_table = Some((u64::from(be_u32(&chunk[8..12])?), be_u32(&chunk[12..16])?));
            break;
        }
    }
    let (offset, length) = name_table?;
    if length == 0 || length > 4 * 1024 * 1024 {
        return None;
    }
    if let Some(end) = (offset as usize).checked_add(length as usize) {
        if offset <= n as u64 && end <= n {
            return parse_name_table(&head[offset as usize..end])?.into_face_info(path);
        }
    }
    file.seek(SeekFrom::Start(offset)).ok()?;
    let mut data = vec![0u8; length as usize];
    file.read_exact(&mut data).ok()?;
    parse_name_table(&data)?.into_face_info(path)
}

fn be_u16(bytes: &[u8]) -> Option<u16> {
    Some(u16::from_be_bytes([*bytes.first()?, *bytes.get(1)?]))
}

fn be_u32(bytes: &[u8]) -> Option<u32> {
    Some(u32::from_be_bytes([
        *bytes.first()?,
        *bytes.get(1)?,
        *bytes.get(2)?,
        *bytes.get(3)?,
    ]))
}

#[derive(Default)]
struct FaceNames {
    typographic_en_us: Option<String>,
    typographic_any: Option<String>,
    legacy_en_us: Option<String>,
    legacy_any: Option<String>,
    all_names: Vec<String>,
    post_script: Option<String>,
}

impl FaceNames {
    fn push(&mut self, name_id: u16, text: String, is_en_us: bool) {
        match name_id {
            16 => {
                if is_en_us && self.typographic_en_us.is_none() {
                    self.typographic_en_us = Some(text.clone());
                }
                if self.typographic_any.is_none() {
                    self.typographic_any = Some(text.clone());
                }
                self.all_names.push(text);
            }
            1 => {
                if is_en_us && self.legacy_en_us.is_none() {
                    self.legacy_en_us = Some(text.clone());
                }
                if self.legacy_any.is_none() {
                    self.legacy_any = Some(text.clone());
                }
                self.all_names.push(text);
            }
            6 if self.post_script.is_none() || is_en_us => {
                self.post_script = Some(text);
            }
            _ => {}
        }
    }

    fn into_face_info(self, path: &Path) -> Option<FontFaceInfo> {
        let family = self
            .typographic_en_us
            .or(self.typographic_any)
            .or(self.legacy_en_us)
            .or(self.legacy_any)?;
        let mut aliases = Vec::new();
        for candidate in self.all_names {
            if !candidate.eq_ignore_ascii_case(&family)
                && !aliases
                    .iter()
                    .any(|existing: &String| existing.eq_ignore_ascii_case(&candidate))
            {
                aliases.push(candidate);
            }
        }
        Some(FontFaceInfo {
            family,
            aliases,
            post_script_name: self.post_script,
            path: path.to_path_buf(),
        })
    }
}

fn parse_name_table(data: &[u8]) -> Option<FaceNames> {
    if data.len() < 6 {
        return None;
    }
    let count = be_u16(&data[2..4])? as usize;
    let storage_offset = usize::from(be_u16(&data[4..6])?);
    let mut names = FaceNames::default();
    for index in 0..count {
        let start = 6 + index * 12;
        let end = start + 12;
        if end > data.len() {
            break;
        }
        let name_id = be_u16(&data[start + 6..start + 8])?;
        if !matches!(name_id, 1 | 6 | 16) {
            continue;
        }
        let platform = be_u16(&data[start..start + 2])?;
        let encoding = be_u16(&data[start + 2..start + 4])?;
        let language = be_u16(&data[start + 4..start + 6])?;
        let length = be_u16(&data[start + 8..start + 10])? as usize;
        let string_offset = be_u16(&data[start + 10..start + 12])? as usize;
        if length == 0 {
            continue;
        }
        let Some(text_start) = storage_offset.checked_add(string_offset) else {
            continue;
        };
        let Some(text_end) = text_start.checked_add(length) else {
            continue;
        };
        let Some(raw) = data.get(text_start..text_end) else {
            continue;
        };
        let Some(text) = decode_font_name(platform, encoding, raw) else {
            continue;
        };
        let trimmed = text.trim();
        if trimmed.is_empty() {
            continue;
        }
        let owned = if trimmed.len() == text.len() {
            text
        } else {
            trimmed.to_string()
        };
        names.push(name_id, owned, language == 0x0409);
    }
    Some(names)
}

fn decode_font_name(platform: u16, _encoding: u16, raw: &[u8]) -> Option<String> {
    match platform {
        0 | 3 => {
            if raw.len() < 2 {
                return None;
            }
            let unit_count = raw.len() / 2;
            if unit_count <= 128 {
                let mut stack = [0u16; 128];
                for (dst, chunk) in stack[..unit_count].iter_mut().zip(raw.chunks_exact(2)) {
                    *dst = u16::from_be_bytes([chunk[0], chunk[1]]);
                }
                String::from_utf16(&stack[..unit_count]).ok()
            } else {
                let units: Vec<u16> = raw
                    .chunks_exact(2)
                    .map(|chunk| u16::from_be_bytes([chunk[0], chunk[1]]))
                    .collect();
                String::from_utf16(&units).ok()
            }
        }
        // Macintosh Roman names are ASCII for the fonts we care about.  The
        // fast path is only an optimization; non-ASCII Mac names fall through
        // to the full ttf-parser reader when decoding fails.
        1 => {
            if raw.is_ascii() {
                std::str::from_utf8(raw).ok().map(str::to_string)
            } else {
                None
            }
        }
        _ => None,
    }
}

fn parse_face_slow(path: &Path) -> Option<FontFaceInfo> {
    let data = std::fs::read(path).ok()?;
    // Collections contain several faces; index 0 is the regular weight in every
    // font we ship, and it keeps the scan cost flat.
    let face = ttf_parser::Face::parse(&data, 0).ok()?;
    let mut typographic_en_us: Option<String> = None;
    let mut typographic_any: Option<String> = None;
    let mut legacy_en_us: Option<String> = None;
    let mut legacy_any: Option<String> = None;
    let mut all_names: Vec<String> = Vec::new();
    let mut post_script: Option<String> = None;
    for name in face.names() {
        if !name.is_unicode() {
            continue;
        }
        let is_en_us = name.language_id == 0x0409;
        match name.name_id {
            ttf_parser::name_id::TYPOGRAPHIC_FAMILY => {
                if let Some(text) = name.to_string().filter(|s| !s.trim().is_empty()) {
                    if is_en_us && typographic_en_us.is_none() {
                        typographic_en_us = Some(text.clone());
                    }
                    if typographic_any.is_none() {
                        typographic_any = Some(text.clone());
                    }
                    all_names.push(text);
                }
            }
            ttf_parser::name_id::FAMILY => {
                if let Some(text) = name.to_string().filter(|s| !s.trim().is_empty()) {
                    if is_en_us && legacy_en_us.is_none() {
                        legacy_en_us = Some(text.clone());
                    }
                    if legacy_any.is_none() {
                        legacy_any = Some(text.clone());
                    }
                    all_names.push(text);
                }
            }
            ttf_parser::name_id::POST_SCRIPT_NAME if post_script.is_none() || is_en_us => {
                if let Some(text) = name.to_string().filter(|s| !s.trim().is_empty()) {
                    post_script = Some(text);
                }
            }
            _ => {}
        }
    }
    let family = typographic_en_us
        .or(typographic_any)
        .or(legacy_en_us)
        .or(legacy_any)?;
    let mut aliases = Vec::new();
    for candidate in all_names {
        if !candidate.eq_ignore_ascii_case(&family)
            && !aliases
                .iter()
                .any(|existing: &String| existing.eq_ignore_ascii_case(&candidate))
        {
            aliases.push(candidate);
        }
    }
    Some(FontFaceInfo {
        family,
        aliases,
        post_script_name: post_script,
        path: path.to_path_buf(),
    })
}

/// Conventional font directories for the host.
pub fn default_font_dirs(
    os: OsKind,
    home: Option<&Path>,
    env: &dyn Fn(&str) -> Option<String>,
) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    match os {
        OsKind::MacOs => {
            dirs.push(PathBuf::from("/System/Library/Fonts"));
            dirs.push(PathBuf::from("/Library/Fonts"));
            if let Some(home) = home {
                dirs.push(home.join("Library").join("Fonts"));
            }
        }
        OsKind::Linux => {
            if let Some(home) = home {
                dirs.push(home.join(".local").join("share").join("fonts"));
                dirs.push(home.join(".fonts"));
            }
            if let Some(data_home) = env("XDG_DATA_HOME") {
                dirs.push(PathBuf::from(data_home).join("fonts"));
            }
            dirs.push(PathBuf::from("/usr/share/fonts"));
            dirs.push(PathBuf::from("/usr/local/share/fonts"));
        }
        OsKind::Windows => {
            if let Some(windir) = env("WINDIR") {
                dirs.push(PathBuf::from(windir).join("Fonts"));
            } else {
                dirs.push(PathBuf::from("C:\\Windows\\Fonts"));
            }
            if let Some(local) = env("LOCALAPPDATA") {
                dirs.push(
                    PathBuf::from(local)
                        .join("Microsoft")
                        .join("Windows")
                        .join("Fonts"),
                );
            }
        }
    }
    dirs
}

/// Resolution result for one `typography.families` entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FontStatus {
    /// The string the theme declared (catalog ID or literal family).
    pub requested: String,
    /// The catalog ID, when the request matched one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub catalog_id: Option<String>,
    /// The concrete family name to write into terminal configs.
    pub resolved_family: String,
    /// True when the family (or a catalog alias) exists on disk.
    pub installed: bool,
    /// Where the family was found, when it was.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<PathBuf>,
}

impl FontStatus {
    /// The value terminal configs should use.
    pub fn config_family(&self) -> &str {
        &self.resolved_family
    }
}

/// Resolves each declared family against the embedded catalog and installed fonts.
pub fn font_status(families: &[String], inventory: &FontInventory, os: OsKind) -> Vec<FontStatus> {
    font_status_with_catalog(families, inventory, os, catalog())
}

/// Resolves each declared family against an explicit (e.g. merged remote) catalog.
pub fn font_status_with_catalog(
    families: &[String],
    inventory: &FontInventory,
    os: OsKind,
    cat: &FontCatalog,
) -> Vec<FontStatus> {
    families
        .iter()
        .map(|requested| resolve_one_with_catalog(requested, inventory, os, cat))
        .collect()
}

fn resolve_one_with_catalog(
    requested: &str,
    inventory: &FontInventory,
    os: OsKind,
    cat: &FontCatalog,
) -> FontStatus {
    if let Some(entry) = cat.resolve_id_or_family(requested, os) {
        for candidate in entry.families.for_os(os) {
            if let Some(canonical) = inventory.canonical_family(candidate) {
                return FontStatus {
                    requested: requested.to_string(),
                    catalog_id: Some(entry.id.clone()),
                    resolved_family: canonical.to_string(),
                    installed: true,
                    path: inventory
                        .faces
                        .iter()
                        .find(|face| face.matches_family(canonical))
                        .map(|face| face.path.clone()),
                };
            }
        }
        for post_script in &entry.post_script_names {
            if inventory.has_post_script_name(post_script) {
                let matched_face = inventory.faces.iter().find(|face| {
                    face.post_script_name
                        .as_deref()
                        .is_some_and(|ps| ps.eq_ignore_ascii_case(post_script))
                });
                return FontStatus {
                    requested: requested.to_string(),
                    catalog_id: Some(entry.id.clone()),
                    resolved_family: matched_face
                        .map(|face| face.family.clone())
                        .or_else(|| entry.families.for_os(os).first().cloned())
                        .unwrap_or_else(|| entry.display_name.clone()),
                    installed: true,
                    path: matched_face.map(|face| face.path.clone()),
                };
            }
        }
        return FontStatus {
            requested: requested.to_string(),
            catalog_id: Some(entry.id.clone()),
            resolved_family: entry
                .families
                .for_os(os)
                .first()
                .cloned()
                .unwrap_or_else(|| entry.display_name.clone()),
            installed: false,
            path: None,
        };
    }

    let installed = inventory.canonical_family(requested);
    FontStatus {
        requested: requested.to_string(),
        catalog_id: None,
        resolved_family: installed.unwrap_or(requested).to_string(),
        installed: installed.is_some(),
        path: installed.and_then(|canonical| {
            inventory
                .faces
                .iter()
                .find(|face| face.matches_family(canonical))
                .map(|face| face.path.clone())
        }),
    }
}

/// Config-ready family list: every entry resolved to a concrete name.
pub fn config_families(statuses: &[FontStatus]) -> Vec<String> {
    statuses
        .iter()
        .map(|status| status.resolved_family.clone())
        .collect()
}

/// The catalog entry IDs referenced by a family list.
pub fn referenced_catalog_ids(families: &[String]) -> Vec<&'static str> {
    let mut ids = BTreeSet::new();
    for family in families {
        if let Some(entry) = resolve_font_id(family) {
            ids.insert(entry.id.as_str());
        }
    }
    ids.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    /// Builds a minimal but valid TrueType file with one `name` record.
    fn minimal_ttf(family: &str, post_script: Option<&str>) -> Vec<u8> {
        fn be16(value: u16) -> [u8; 2] {
            value.to_be_bytes()
        }
        fn be32(value: u32) -> [u8; 4] {
            value.to_be_bytes()
        }

        let mut head = vec![0u8; 54];
        head[0..4].copy_from_slice(&be32(0x0001_0000));
        head[12..16].copy_from_slice(&be32(0x5F0F_3CF5));
        head[18..20].copy_from_slice(&be16(1000));

        let mut hhea = vec![0u8; 36];
        hhea[0..4].copy_from_slice(&be32(0x0001_0000));
        hhea[34..36].copy_from_slice(&be16(1));

        let mut maxp = vec![0u8; 6];
        maxp[0..4].copy_from_slice(&be32(0x0000_5000));
        maxp[4..6].copy_from_slice(&be16(1));

        let hmtx = vec![0u8; 4];

        let mut cmap_sub = vec![0u8; 32];
        cmap_sub[0..2].copy_from_slice(&be16(4));
        cmap_sub[2..4].copy_from_slice(&be16(32));
        cmap_sub[6..8].copy_from_slice(&be16(4));
        cmap_sub[14..16].copy_from_slice(&be16(0x20));
        cmap_sub[16..18].copy_from_slice(&be16(0xFFFF));
        cmap_sub[20..22].copy_from_slice(&be16(0x20));
        cmap_sub[22..24].copy_from_slice(&be16(0xFFFF));
        cmap_sub[26..28].copy_from_slice(&be16(1));
        let mut cmap = vec![0u8; 12];
        cmap[2..4].copy_from_slice(&be16(1));
        cmap[4..8].copy_from_slice(&be32(3));
        cmap[8..12].copy_from_slice(&be32(12));
        cmap.extend_from_slice(&cmap_sub);

        let mut records = Vec::new();
        let mut strings = Vec::new();
        for (name_id, text) in [(1u16, family), (6u16, post_script.unwrap_or(""))] {
            if text.is_empty() {
                continue;
            }
            let mut utf16 = Vec::new();
            for unit in text.encode_utf16() {
                utf16.extend_from_slice(&be16(unit));
            }
            records.extend_from_slice(&be16(3));
            records.extend_from_slice(&be16(1));
            records.extend_from_slice(&be16(0x0409));
            records.extend_from_slice(&be16(name_id));
            records.extend_from_slice(&be16(utf16.len() as u16));
            records.extend_from_slice(&be16(strings.len() as u16));
            strings.extend_from_slice(&utf16);
        }
        let mut name = vec![0u8; 6];
        name[2..4].copy_from_slice(&be16((records.len() / 12) as u16));
        name[4..6].copy_from_slice(&be16((6 + records.len()) as u16));
        name.extend_from_slice(&records);
        name.extend_from_slice(&strings);

        let tables: Vec<(&str, Vec<u8>)> = vec![
            ("cmap", cmap),
            ("head", head),
            ("hhea", hhea),
            ("hmtx", hmtx),
            ("maxp", maxp),
            ("name", name),
        ];
        let count = tables.len() as u16;
        let mut out = Vec::new();
        out.extend_from_slice(&be32(0x0001_0000));
        out.extend_from_slice(&be16(count));
        out.extend_from_slice(&be16(64));
        out.extend_from_slice(&be16(3));
        out.extend_from_slice(&be16(0));
        let mut offset = 12 + 16 * u32::from(count);
        let mut records_out = Vec::new();
        for (tag, data) in &tables {
            records_out.extend_from_slice(tag.as_bytes());
            records_out.extend_from_slice(&be32(0));
            records_out.extend_from_slice(&be32(offset));
            records_out.extend_from_slice(&be32(data.len() as u32));
            offset += data.len() as u32;
            offset += (4 - (data.len() % 4)) as u32 % 4;
        }
        out.extend_from_slice(&records_out);
        for (_, data) in &tables {
            out.extend_from_slice(data);
            let padding = (4 - (data.len() % 4)) % 4;
            out.resize(out.len() + padding, 0);
        }
        out
    }

    fn write_font(dir: &Path, file: &str, family: &str, post_script: Option<&str>) {
        let path = dir.join(file);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        let mut handle = std::fs::File::create(&path).unwrap();
        handle.write_all(&minimal_ttf(family, post_script)).unwrap();
    }

    #[test]
    fn catalog_is_valid_and_ids_are_stable() {
        let cat = catalog();
        assert!(cat.version >= 2);
        assert!(cat.fonts.len() >= 16);
        for id in [
            "jetbrains-mono-nf",
            "maple-mono-nf-cn",
            "departure-mono-nf",
            "fusion-pixel-12-zh",
        ] {
            let entry = resolve_font_id(id).unwrap();
            assert!(entry.core, "{id} must be marked core");
            assert!(!entry.families.for_os(OsKind::MacOs).is_empty());
            assert!(!entry.families.for_os(OsKind::Windows).is_empty());
            assert!(!entry.families.for_os(OsKind::Linux).is_empty());
        }
        for id in [
            "fira-code-nf",
            "caskaydia-cove-nf",
            "hack-nf",
            "meslo-lg-nf",
            "iosevka-nf",
            "victor-mono-nf",
            "geist-mono-nf",
            "monaspace-neon-nf",
            "ubuntu-mono-nf",
            "commit-mono-nf",
            "lxgw-wenkai-mono",
            "sarasa-term-sc",
            "maple-mono-cn",
            "openmono-nerd",
        ] {
            let entry = resolve_font_id(id).unwrap();
            assert!(!entry.core, "{id} should be on-demand non-core");
            assert!(!entry.families.for_os(OsKind::MacOs).is_empty());
        }
        assert!(resolve_font_id("nope").is_none());
        // Family-alias lookup resolves literal terminal family names back to catalog entries.
        assert_eq!(
            cat.resolve_id_or_family("FiraCode Nerd Font", OsKind::MacOs)
                .map(|e| e.id.as_str()),
            Some("fira-code-nf")
        );
    }

    #[test]
    fn catalog_merge_upgrades_core_and_appends_community_fonts() {
        let base = catalog();
        let remote = FontCatalog {
            version: 2,
            generated_at: Some("2026-11-29".to_string()),
            fonts: vec![
                FontCatalogEntry {
                    id: "maple-mono-nf-cn".to_string(),
                    display_name: "Maple Mono NF CN".to_string(),
                    license: "OFL-1.1".to_string(),
                    license_url: None,
                    version: "7.9".to_string(),
                    core: false, // merge must preserve core=true from embedded
                    filename_pattern: Some("-(Regular|Medium|Bold|Italic)\\.ttf$".to_string()),
                    families: base
                        .resolve_id("maple-mono-nf-cn")
                        .unwrap()
                        .families
                        .clone(),
                    post_script_names: vec![],
                    download: Some(FontDownload {
                        url: "https://dl.kisekiterm.dev/fonts/packs/abc.zip".to_string(),
                        file_name: "maple-trimmed.zip".to_string(),
                        sha256: "a".repeat(64),
                        pack_path: Some("fonts/packs/abc.zip".to_string()),
                        size_bytes: Some(38_000_000),
                        upstream_url: None,
                        upstream_sha256: None,
                    }),
                },
                FontCatalogEntry {
                    id: "fantasque-sans-nf".to_string(),
                    display_name: "FantasqueSansM Nerd Font".to_string(),
                    license: "OFL-1.1".to_string(),
                    license_url: None,
                    version: "3.3.0".to_string(),
                    core: false,
                    filename_pattern: Some("\\.ttf$".to_string()),
                    families: FontFamilies {
                        macos: vec!["FantasqueSansM Nerd Font".to_string()],
                        windows: vec!["FantasqueSansM Nerd Font".to_string()],
                        linux: vec!["FantasqueSansM Nerd Font".to_string()],
                    },
                    post_script_names: vec![],
                    download: None,
                },
            ],
        };
        let merged = base.merged_with(remote);
        let maple = merged.resolve_id("maple-mono-nf-cn").unwrap();
        assert!(maple.core);
        assert_eq!(
            maple.download.as_ref().and_then(|d| d.pack_path.as_deref()),
            Some("fonts/packs/abc.zip")
        );
        assert!(merged.resolve_id("fantasque-sans-nf").is_some());
    }

    /// Upstream renamed Fusion Pixel's family from "Monospaced" to "Mono" in
    /// 2026.11.x; the catalog must keep resolving the shipped faces.
    #[test]
    fn fusion_catalog_matches_shipped_family_names() {
        let entry = resolve_font_id("fusion-pixel-12-zh").unwrap();
        for os in [OsKind::MacOs, OsKind::Windows, OsKind::Linux] {
            let families = entry.families.for_os(os);
            assert!(families
                .iter()
                .any(|name| name == "Fusion Pixel 12px Mono zh-Hans"));
            assert!(families
                .iter()
                .any(|name| name == "Fusion Pixel 12px Mono ja"));
        }
        assert!(entry
            .post_script_names
            .iter()
            .any(|name| name == "Fusion-Pixel-12px-Mono-zh-Hans-Regular"));
    }

    #[test]
    fn scanner_reads_family_and_postscript_names() {
        let dir = tempfile::tempdir().unwrap();
        write_font(
            dir.path(),
            "TestMono.ttf",
            "Test Mono",
            Some("TestMono-Regular"),
        );
        let scanner = FontScanner::new();
        let inventory = scanner.scan(&[dir.path().to_path_buf()]);
        assert_eq!(inventory.faces.len(), 1);
        assert!(inventory.has_family("Test Mono"));
        assert!(inventory.has_family("test mono"));
        assert!(inventory.has_post_script_name("TestMono-Regular"));
        assert_eq!(inventory.canonical_family("test mono"), Some("Test Mono"));
    }

    #[test]
    fn scanner_cache_is_invalidated_by_mtime() {
        let dir = tempfile::tempdir().unwrap();
        write_font(dir.path(), "A.ttf", "Alpha", None);
        let scanner = FontScanner::new();
        let first = scanner.scan(&[dir.path().to_path_buf()]);
        assert_eq!(first.faces.len(), 1);
        assert_eq!(scanner.parses(), 1);

        let second = scanner.scan(&[dir.path().to_path_buf()]);
        assert_eq!(second.faces.len(), 1);
        assert_eq!(scanner.parses(), 1, "second scan must hit the cache");
        assert!(scanner.cache_hits() >= 1);

        // Change the directory mtime by adding a file (sleep past Windows ~15.6 ms NTFS tick).
        std::thread::sleep(std::time::Duration::from_millis(50));
        write_font(dir.path(), "B.ttf", "Beta", None);
        let third = scanner.scan(&[dir.path().to_path_buf()]);
        assert_eq!(third.faces.len(), 2);
        assert!(scanner.parses() >= 2);
    }

    #[test]
    fn disk_cache_persists_across_loads_and_invalidates_on_add_and_delete() {
        let dir = tempfile::tempdir().unwrap();
        let fonts_dir = dir.path().join("fonts");
        let nested_dir = fonts_dir.join("kiseki");
        let cache_file = dir.path().join("font-cache.json");

        write_font(&fonts_dir, "A.ttf", "Alpha", None);
        write_font(&nested_dir, "N.ttf", "Nested", None);

        let first_scanner = FontScanner::load_cache(&cache_file);
        let first = first_scanner.scan(std::slice::from_ref(&fonts_dir));
        assert!(first.has_family("Alpha"));
        assert!(first.has_family("Nested"));
        assert!(first_scanner.is_dirty());
        first_scanner.save_cache(&cache_file);

        // Reloading from disk hits every directory with zero font parses.
        let second_scanner = FontScanner::load_cache(&cache_file);
        let second = second_scanner.scan(std::slice::from_ref(&fonts_dir));
        assert!(second.has_family("Alpha"));
        assert!(second.has_family("Nested"));
        assert_eq!(second_scanner.parses(), 0);
        assert!(!second_scanner.is_dirty());
        assert_eq!(second_scanner.cache_hits(), 2);

        // Adding a font in the nested directory invalidates only that subdir.
        std::thread::sleep(std::time::Duration::from_millis(50));
        write_font(&nested_dir, "N2.ttf", "Nested Two", None);
        let third_scanner = FontScanner::load_cache(&cache_file);
        let third = third_scanner.scan(std::slice::from_ref(&fonts_dir));
        assert!(third.has_family("Nested Two"));
        assert!(third_scanner.is_dirty());
        assert!(third_scanner.parses() >= 1);
        third_scanner.save_cache(&cache_file);

        // Removing the last font in the nested directory still marks dirty and updates cache.
        std::thread::sleep(std::time::Duration::from_millis(50));
        std::fs::remove_file(nested_dir.join("N.ttf")).unwrap();
        std::fs::remove_file(nested_dir.join("N2.ttf")).unwrap();
        let fourth_scanner = FontScanner::load_cache(&cache_file);
        let fourth = fourth_scanner.scan(std::slice::from_ref(&fonts_dir));
        assert!(fourth.has_family("Alpha"));
        assert!(!fourth.has_family("Nested"));
        assert!(!fourth.has_family("Nested Two"));
        assert!(fourth_scanner.is_dirty());
    }

    #[test]
    fn nested_directories_are_scanned() {
        let dir = tempfile::tempdir().unwrap();
        write_font(&dir.path().join("nested"), "C.ttf", "Gamma", None);
        let scanner = FontScanner::new();
        let inventory = scanner.scan(&[dir.path().to_path_buf()]);
        assert!(inventory.has_family("Gamma"));
    }

    #[test]
    fn unreadable_and_non_font_files_are_ignored() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("broken.ttf"), b"not a font").unwrap();
        std::fs::write(dir.path().join("readme.txt"), b"hi").unwrap();
        let scanner = FontScanner::new();
        let inventory = scanner.scan(&[dir.path().to_path_buf()]);
        assert!(inventory.faces.is_empty());
        assert_eq!(inventory.unreadable_files, 1);
    }

    #[test]
    fn catalog_ids_resolve_to_installed_families() {
        let dir = tempfile::tempdir().unwrap();
        write_font(
            dir.path(),
            "JetBrains.ttf",
            "JetBrainsMono Nerd Font",
            Some("JetBrainsMonoNF-Regular"),
        );
        let scanner = FontScanner::new();
        let inventory = scanner.scan(&[dir.path().to_path_buf()]);

        let statuses = font_status(
            &["jetbrains-mono-nf".to_string(), "Missing Mono".to_string()],
            &inventory,
            OsKind::MacOs,
        );
        assert_eq!(statuses[0].catalog_id.as_deref(), Some("jetbrains-mono-nf"));
        assert!(statuses[0].installed);
        assert_eq!(statuses[0].resolved_family, "JetBrainsMono Nerd Font");
        assert_eq!(
            statuses[0].path.as_ref().unwrap().file_name().unwrap(),
            "JetBrains.ttf"
        );

        assert!(!statuses[1].installed);
        assert_eq!(statuses[1].resolved_family, "Missing Mono");
        assert_eq!(
            config_families(&statuses),
            vec!["JetBrainsMono Nerd Font", "Missing Mono"]
        );
    }

    #[test]
    fn catalog_fallback_uses_display_family_when_missing() {
        let inventory = FontInventory::default();
        let statuses = font_status(&["maple-mono-nf-cn".to_string()], &inventory, OsKind::Linux);
        assert!(!statuses[0].installed);
        assert_eq!(statuses[0].resolved_family, "Maple Mono NF CN");
    }

    #[test]
    fn referenced_ids_are_deduplicated_and_sorted() {
        let families = vec![
            "jetbrains-mono-nf".to_string(),
            "literal".to_string(),
            "jetbrains-mono-nf".to_string(),
            "departure-mono-nf".to_string(),
        ];
        assert_eq!(
            referenced_catalog_ids(&families),
            vec!["departure-mono-nf", "jetbrains-mono-nf"]
        );
    }

    #[test]
    fn default_dirs_match_the_platform_conventions() {
        let home = Path::new("/home/zz");
        let env = |key: &str| match key {
            "XDG_DATA_HOME" => Some("/home/zz/.data".to_string()),
            _ => None,
        };
        let macos = default_font_dirs(OsKind::MacOs, Some(home), &env);
        assert!(macos.contains(&PathBuf::from("/System/Library/Fonts")));
        assert!(macos.contains(&home.join("Library").join("Fonts")));

        let linux = default_font_dirs(OsKind::Linux, Some(home), &env);
        assert!(linux.contains(&home.join(".local").join("share").join("fonts")));
        assert!(linux.contains(&PathBuf::from("/usr/share/fonts")));
        assert!(linux.contains(&PathBuf::from("/home/zz/.data/fonts")));

        let windows = default_font_dirs(OsKind::Windows, Some(home), &env);
        assert!(!windows.is_empty());
    }

    #[test]
    fn scanner_prefers_typographic_family_id16_and_keeps_legacy_id1_alias() {
        fn be16(value: u16) -> [u8; 2] {
            value.to_be_bytes()
        }
        fn be32(value: u32) -> [u8; 4] {
            value.to_be_bytes()
        }

        let mut head = vec![0u8; 54];
        head[0..4].copy_from_slice(&be32(0x0001_0000));
        head[12..16].copy_from_slice(&be32(0x5F0F_3CF5));
        head[18..20].copy_from_slice(&be16(1000));

        let mut hhea = vec![0u8; 36];
        hhea[0..4].copy_from_slice(&be32(0x0001_0000));
        hhea[34..36].copy_from_slice(&be16(1));

        let mut maxp = vec![0u8; 6];
        maxp[0..4].copy_from_slice(&be32(0x0000_5000));
        maxp[4..6].copy_from_slice(&be16(1));

        let hmtx = vec![0u8; 4];

        let mut cmap_sub = vec![0u8; 32];
        cmap_sub[0..2].copy_from_slice(&be16(4));
        cmap_sub[2..4].copy_from_slice(&be16(32));
        cmap_sub[6..8].copy_from_slice(&be16(4));
        cmap_sub[14..16].copy_from_slice(&be16(0x20));
        cmap_sub[16..18].copy_from_slice(&be16(0xFFFF));
        cmap_sub[20..22].copy_from_slice(&be16(0x20));
        cmap_sub[22..24].copy_from_slice(&be16(0xFFFF));
        cmap_sub[26..28].copy_from_slice(&be16(1));
        let mut cmap = vec![0u8; 12];
        cmap[2..4].copy_from_slice(&be16(1));
        cmap[4..8].copy_from_slice(&be32(3));
        cmap[8..12].copy_from_slice(&be32(12));
        cmap.extend_from_slice(&cmap_sub);

        let mut records = Vec::new();
        let mut strings = Vec::new();
        for (lang_id, name_id, text) in [
            (0x0409u16, 1u16, "JetBrainsMono NF"),
            (0x0409u16, 6u16, "JetBrainsMonoNF-Regular"),
            (0x0409u16, 16u16, "JetBrainsMono Nerd Font"),
            (0x0809u16, 16u16, "JetBrainsMono NF"),
        ] {
            let mut utf16 = Vec::new();
            for unit in text.encode_utf16() {
                utf16.extend_from_slice(&be16(unit));
            }
            records.extend_from_slice(&be16(3));
            records.extend_from_slice(&be16(1));
            records.extend_from_slice(&be16(lang_id));
            records.extend_from_slice(&be16(name_id));
            records.extend_from_slice(&be16(utf16.len() as u16));
            records.extend_from_slice(&be16(strings.len() as u16));
            strings.extend_from_slice(&utf16);
        }
        let mut name = vec![0u8; 6];
        name[2..4].copy_from_slice(&be16((records.len() / 12) as u16));
        name[4..6].copy_from_slice(&be16((6 + records.len()) as u16));
        name.extend_from_slice(&records);
        name.extend_from_slice(&strings);

        let tables: Vec<(&str, Vec<u8>)> = vec![
            ("cmap", cmap),
            ("head", head),
            ("hhea", hhea),
            ("hmtx", hmtx),
            ("maxp", maxp),
            ("name", name),
        ];
        let count = tables.len() as u16;
        let mut out = Vec::new();
        out.extend_from_slice(&be32(0x0001_0000));
        out.extend_from_slice(&be16(count));
        out.extend_from_slice(&be16(64));
        out.extend_from_slice(&be16(3));
        out.extend_from_slice(&be16(0));
        let mut offset = 12 + 16 * u32::from(count);
        for (tag, data) in &tables {
            out.extend_from_slice(tag.as_bytes());
            out.extend_from_slice(&be32(0));
            out.extend_from_slice(&be32(offset));
            out.extend_from_slice(&be32(data.len() as u32));
            offset += data.len() as u32;
            offset += (4 - (data.len() % 4)) as u32 % 4;
        }
        for (_, data) in &tables {
            out.extend_from_slice(data);
            let padding = (4 - (data.len() % 4)) % 4;
            out.resize(out.len() + padding, 0);
        }

        let dir = tempfile::tempdir().unwrap();
        let font_path = dir.path().join("JetBrainsMonoNerdFont-Regular.ttf");
        std::fs::write(&font_path, &out).unwrap();

        let inventory = FontScanner::new().scan(&[dir.path().to_path_buf()]);
        assert_eq!(inventory.faces.len(), 1);
        assert_eq!(inventory.faces[0].family, "JetBrainsMono Nerd Font");
        assert!(inventory.faces[0]
            .aliases
            .iter()
            .any(|a| a == "JetBrainsMono NF"));
        assert!(inventory.has_family("JetBrainsMono Nerd Font"));
        assert!(inventory.has_family("JetBrainsMono NF"));

        let statuses = font_status(
            &["jetbrains-mono-nf".to_string()],
            &inventory,
            OsKind::Windows,
        );
        assert!(statuses[0].installed);
        assert_eq!(statuses[0].resolved_family, "JetBrainsMono Nerd Font");
        assert_eq!(statuses[0].path.as_deref(), Some(font_path.as_path()));
    }

    #[cfg(unix)]
    #[test]
    fn scanner_follows_symlinked_fonts_and_breaks_directory_cycles() {
        let store = tempfile::tempdir().unwrap();
        let real_font_dir = store.path().join("real-pack");
        std::fs::create_dir_all(&real_font_dir).unwrap();
        let real_font = real_font_dir.join("LinkedMono-Regular.ttf");
        // Reuse a minimal valid sfnt font by copying a system/built-in test font
        // built via the helper in `scanner_reads_family_and_postscript_names`?
        // Instead craft a valid 2-table sfnt with name table.
        let family = "LinkedMono";
        let utf16: Vec<u8> = family.encode_utf16().flat_map(u16::to_be_bytes).collect();
        let mut name_table = Vec::new();
        name_table.extend_from_slice(&0u16.to_be_bytes());
        name_table.extend_from_slice(&1u16.to_be_bytes());
        name_table.extend_from_slice(&(6u16 + 12).to_be_bytes());
        name_table.extend_from_slice(&3u16.to_be_bytes());
        name_table.extend_from_slice(&1u16.to_be_bytes());
        name_table.extend_from_slice(&0x0409u16.to_be_bytes());
        name_table.extend_from_slice(&1u16.to_be_bytes());
        name_table.extend_from_slice(&(utf16.len() as u16).to_be_bytes());
        name_table.extend_from_slice(&0u16.to_be_bytes());
        name_table.extend_from_slice(&utf16);
        let mut sfnt = Vec::new();
        sfnt.extend_from_slice(&[0x00, 0x01, 0x00, 0x00]);
        sfnt.extend_from_slice(&1u16.to_be_bytes());
        sfnt.extend_from_slice(&16u16.to_be_bytes());
        sfnt.extend_from_slice(&0u16.to_be_bytes());
        sfnt.extend_from_slice(&0u16.to_be_bytes());
        sfnt.extend_from_slice(b"name");
        sfnt.extend_from_slice(&0u32.to_be_bytes());
        sfnt.extend_from_slice(&28u32.to_be_bytes());
        sfnt.extend_from_slice(&(name_table.len() as u32).to_be_bytes());
        sfnt.extend_from_slice(&name_table);
        std::fs::write(&real_font, &sfnt).unwrap();

        let scan_root = tempfile::tempdir().unwrap();
        let linked_dir = scan_root.path().join("linked-dir");
        std::os::unix::fs::symlink(&real_font_dir, &linked_dir).unwrap();
        // Create a symlink cycle back to scan_root.
        let cycle = scan_root.path().join("cycle");
        std::os::unix::fs::symlink(scan_root.path(), &cycle).unwrap();

        let inventory = FontScanner::new().scan(&[scan_root.path().to_path_buf()]);
        assert!(
            inventory.has_family("LinkedMono"),
            "symlinked font directory should be scanned without looping"
        );
    }
}
