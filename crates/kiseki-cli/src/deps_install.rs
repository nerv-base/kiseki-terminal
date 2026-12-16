//! Native parallel dependency installer (`kiseki deps install` / `kiseki fonts install`).
//!
//! Fetches and SHA-256-verifies the tagged release's `deps.tsv` manifest against
//! `checksums.txt`, skips already-installed tools and fonts (including ZIP font
//! families via per-family receipts), downloads remaining assets concurrently
//! across a bounded synchronous thread pool (`ureq` + `rustls`, zero `tokio`),
//! renders a live multi-line progress UI on interactive terminals, verifies
//! every download before extraction, and installs atomically.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fs::{self, File};
use std::io::{self, IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use kiseki_platform::{
    deps, font_status_with_catalog, FontCatalog, FontCatalogEntry, FontInventory, KisekiPaths,
    Platform,
};
use kiseki_types::{KisekiError, Lang, OsKind, Result};
use regex::Regex;
use serde::Serialize;

use crate::release_net::{
    atomic_install_file, atomic_install_file_io, copy_bounded_entry, fetch_release_asset,
    fetch_small_bytes, is_executable_file, is_loopback_only, paint, render_bar,
    render_indeterminate_bar, replace_file, resolve_latest_tag, set_executable, short_host,
    stream_download_chunked_or_resume, strip_scheme, validate_https_or_loopback, DownloadEvent,
    IoTimeouts, DEFAULT_RANGE_CHUNK_SIZE, SPINNER,
};
pub use crate::release_net::{
    build_mirror_origins, format_bytes, format_eta, format_speed, has_unsafe_zip_path,
    is_sha256_hex, lookup_release_checksum, normalize_origin, normalize_release_tag, sha256_bytes,
    sha256_file, CN_ORIGIN, DEFAULT_REPO, GLOBAL_ORIGIN,
};

pub const DEFAULT_CONCURRENCY: usize = 8;

const MAX_CONCURRENCY: usize = 16;
const MAX_LICENSE_BYTES: u64 = 1024 * 1024;
const MAX_CATALOG_BYTES: u64 = 2 * 1024 * 1024;
const FONT_CATALOG_CACHE_TTL_SECS: u64 = 3600;
const FALLBACK_REMOTE_FONT_CATALOG_URL: &str =
    "https://nerv-base.github.io/kiseki-themes/fonts-catalog.json";
const MAX_SINGLE_EXTRACTED_BYTES: u64 = 128 * 1024 * 1024;
const MAX_TOTAL_EXTRACTED_BYTES: u64 = 512 * 1024 * 1024;
const ZERO_SHA256: &str = "0000000000000000000000000000000000000000000000000000000000000000";
const FONT_OFL_LICENSES: &[(&str, &str)] = &[
    ("jetbrains-mono-nf", "OFL-JetBrainsMono.txt"),
    ("departure-mono-nf", "OFL-DepartureMono.txt"),
    ("maple-mono-nf-cn", "OFL-MapleMono.txt"),
    ("fusion-pixel-12-zh", "OFL-FusionPixel.txt"),
];

/// Configuration for running the parallel dependency installer.
#[derive(Debug, Clone)]
pub struct DepsInstallOptions {
    /// Explicit release tag (e.g. `v2.0.0-beta.1`). When `None`, tries the
    /// current binary's tag first and falls back to the latest published v2 tag.
    pub version: Option<String>,
    /// GitHub repository (`owner/repo`) used as final upstream fallback.
    pub repo: String,
    /// Explicit mirror origin(s) (comma-separated URLs) taking highest priority.
    pub dl_base: Option<String>,
    /// Mirror preference (`"cn"` or `"global"`).
    pub mirror: Option<String>,
    /// Skip all font assets (`font` and `font-raw`).
    pub skip_fonts: bool,
    /// Install only font assets.
    pub only_fonts: bool,
    /// Install only tool assets.
    pub only_tools: bool,
    /// Restrict font installation to these specific font catalog IDs.
    pub fonts: Vec<String>,
    /// Force re-download and re-installation even when receipts/checksums match.
    pub force: bool,
    /// Maximum number of concurrent downloads (clamped to `1..=8`).
    pub concurrency: usize,
    /// Optional local `deps.tsv` manifest file (skips remote manifest fetch).
    pub manifest_file: Option<PathBuf>,
    /// Optional local `checksums.txt` file (skips remote checksums fetch).
    pub checksums_file: Option<PathBuf>,
    /// Plan without downloading or modifying any files.
    pub dry_run: bool,
    /// Suppress interactive progress UI (JSON output is handled by caller).
    pub json: bool,
    /// Suppress human-readable output.
    pub quiet: bool,
    /// Display language for progress UI and status lines.
    pub lang: Lang,
}

impl Default for DepsInstallOptions {
    fn default() -> Self {
        Self {
            version: None,
            repo: DEFAULT_REPO.to_string(),
            dl_base: None,
            mirror: None,
            skip_fonts: false,
            only_fonts: false,
            only_tools: false,
            fonts: Vec::new(),
            force: false,
            concurrency: DEFAULT_CONCURRENCY,
            manifest_file: None,
            checksums_file: None,
            dry_run: false,
            json: false,
            quiet: false,
            lang: Lang::Zh,
        }
    }
}

/// Machine-readable report returned by [`install_dependencies`].
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DepsInstallReport {
    pub ok: bool,
    pub tag: String,
    pub platform: String,
    pub dry_run: bool,
    pub mirrors: Vec<String>,
    pub summary: DepsInstallSummary,
    pub items: Vec<DepItemOutcome>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DepsInstallSummary {
    pub total: usize,
    pub installed: usize,
    pub up_to_date: usize,
    pub planned: usize,
    pub failed: usize,
    pub downloaded_bytes: u64,
    pub elapsed_ms: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DepItemOutcome {
    pub id: String,
    pub kind: String,
    pub dest: String,
    /// `"installed"` | `"up-to-date"` | `"planned"` | `"failed"`
    pub status: String,
    pub bytes: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mirror: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<PathBuf>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Kind of dependency row in `deps.tsv`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DepKind {
    Tool,
    FontRaw,
    FontZip,
}

impl DepKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Tool => "tool",
            Self::FontRaw => "font-raw",
            Self::FontZip => "font",
        }
    }

    pub const fn is_font(self) -> bool {
        matches!(self, Self::FontRaw | Self::FontZip)
    }
}

/// One validated row parsed from `deps.tsv`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DepRow {
    pub kind: DepKind,
    pub platform: String,
    pub url: String,
    pub sha256: String,
    pub dest: String,
    pub mode: String,
}

/// Parsed `deps.tsv` manifest.
#[derive(Debug, Clone)]
pub struct DepManifest {
    pub font_dirs: BTreeMap<String, String>,
    pub font_patterns: BTreeMap<String, String>,
    pub rows: Vec<DepRow>,
}

/// One installed font file and metadata for Windows font registration and
/// deferred cleanup when replacing locked in-use fonts.
#[derive(Debug, Clone)]
struct InstalledFontFile {
    /// Actual file path on disk (normally `canonical_path`, or `<stem>_<N>.<ext>`
    /// when a Windows side-by-side slot was allocated because the canonical path
    /// was locked by another process or the Windows FontCache service).
    path: PathBuf,
    /// Canonical destination path requested by the manifest or font archive.
    canonical_path: PathBuf,
    /// Superseded font paths (e.g. a locked canonical file or older `_<N>` slots)
    /// that should be unregistered from `HKCU\...\Fonts` and cleaned up once unlocked.
    superseded_paths: Vec<PathBuf>,
    #[cfg_attr(not(windows), allow(dead_code))]
    written_on_disk: bool,
    /// True when a Windows side-by-side slot had to be allocated during this run.
    used_side_by_side_slot: bool,
}

/// One download candidate URL paired with its expected SHA-256 digest.
///
/// Allowing per-candidate SHA-256 lets a job prefer a small trimmed font pack
/// hosted on CDN mirrors while transparently falling back to the full upstream
/// archive if the trimmed pack is unavailable.
#[derive(Debug, Clone)]
struct CandidateSource {
    url: String,
    mirror_label: String,
    expected_sha256: String,
}

/// Resolved target asset to install (or skip).
#[derive(Debug, Clone)]
struct PlannedJob {
    /// Human-friendly display label (e.g. `oh-my-posh`, `maple-mono-nf-cn`, `JetBrainsMonoNF-Regular`).
    label: String,
    /// Catalog ID for fonts (e.g. `jetbrains-mono-nf`, `fira-code-nf`), or tool ID (`oh-my-posh`).
    id: String,
    row: DepRow,
    /// Ordered download candidates (trimmed packs first when available, then mirrors & upstream).
    candidates: Vec<CandidateSource>,
    font_pattern: Option<String>,
    /// True if already verified on disk and `!force`.
    up_to_date: bool,
    /// Existing verified files when `up_to_date` is true.
    existing_files: Vec<VerifiedFile>,
}

#[derive(Debug, Clone)]
struct VerifiedFile {
    path: PathBuf,
    // A cached Windows font can live in a numbered slot after a locked-file update.
    canonical_path: PathBuf,
}

impl PlannedJob {
    fn existing_paths(&self) -> Vec<PathBuf> {
        self.existing_files.iter().map(|f| f.path.clone()).collect()
    }
}

/// Summary returned by [`auto_install_theme_fonts`] after installing a community theme.
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AutoThemeFontsReport {
    pub installed: Vec<String>,
    pub already_installed: Vec<String>,
    pub unmatched: Vec<String>,
    pub failed: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
}

/// Loads the embedded font catalog merged with the cached or remote
/// `fonts/catalog.json` (from Kiseki CDN mirrors / `nerv-base/kiseki-themes`).
///
/// Never fails offline: falls back cleanly to stale cache or the embedded catalog.
pub fn load_effective_font_catalog(
    _platform: &dyn Platform,
    paths: &KisekiPaths,
    mirrors: &[String],
    loopback_only: bool,
    timeouts: IoTimeouts,
    force_refresh: bool,
    dry_run: bool,
) -> FontCatalog {
    let embedded = kiseki_platform::catalog().clone();
    let cache_path = paths.font_catalog_cache_file();

    if !force_refresh {
        if let Some((cached, fresh)) = read_cached_font_catalog(&cache_path) {
            if fresh {
                return embedded.merged_with(cached);
            }
        }
    }

    let agent = timeouts.meta_agent();
    let mut urls: Vec<String> = mirrors
        .iter()
        .map(|origin| format!("{origin}/fonts/catalog.json"))
        .collect();
    if !loopback_only {
        urls.push(FALLBACK_REMOTE_FONT_CATALOG_URL.to_string());
    }

    for url in &urls {
        if validate_https_or_loopback(url).is_err() {
            continue;
        }
        if let Ok(bytes) = fetch_small_bytes(&agent, url, MAX_CATALOG_BYTES) {
            if let Ok(remote) = serde_json::from_slice::<FontCatalog>(&bytes) {
                if !dry_run {
                    if let Some(parent) = cache_path.parent() {
                        let _ = fs::create_dir_all(parent);
                    }
                    let _ = fs::write(&cache_path, &bytes);
                }
                return embedded.merged_with(remote);
            }
        }
    }

    // Offline fallback: reuse stale cache if present, else embedded catalog.
    if let Some((cached, _)) = read_cached_font_catalog(&cache_path) {
        return embedded.merged_with(cached);
    }
    embedded
}

/// Loads the embedded catalog merged with any already-cached remote catalog
/// without performing network I/O (safe for hot paths like `fonts status`).
pub fn load_cached_font_catalog(paths: &KisekiPaths) -> FontCatalog {
    let embedded = kiseki_platform::catalog().clone();
    if let Some((cached, _)) = read_cached_font_catalog(&paths.font_catalog_cache_file()) {
        return embedded.merged_with(cached);
    }
    embedded
}

fn read_cached_font_catalog(path: &Path) -> Option<(FontCatalog, bool)> {
    let meta = fs::metadata(path).ok()?;
    let bytes = fs::read(path).ok()?;
    let cat: FontCatalog = serde_json::from_slice(&bytes).ok()?;
    let fresh = meta
        .modified()
        .ok()
        .and_then(|m| m.elapsed().ok())
        .is_some_and(|age| age.as_secs() < FONT_CATALOG_CACHE_TTL_SECS);
    Some((cat, fresh))
}

fn is_real_sha256(s: &str) -> bool {
    is_sha256_hex(s) && !s.eq_ignore_ascii_case(ZERO_SHA256)
}

fn effective_range_chunk_size(platform: &dyn Platform) -> u64 {
    platform
        .env_var("KISEKI_TEST_RANGE_CHUNK_BYTES")
        .and_then(|v| v.parse::<u64>().ok())
        .filter(|&v| v >= 64 * 1024)
        .unwrap_or(DEFAULT_RANGE_CHUNK_SIZE)
}

/// Automatically detects and installs any missing catalog fonts required by a
/// newly installed theme pack so community themes work out-of-the-box without
/// requiring an extra manual `kiseki fonts install` step.
pub fn auto_install_theme_fonts(
    platform: &dyn Platform,
    paths: &KisekiPaths,
    families: &[String],
    inventory: &FontInventory,
    options: &DepsInstallOptions,
) -> AutoThemeFontsReport {
    let mut report = AutoThemeFontsReport::default();
    if families.is_empty() {
        return report;
    }

    let os = platform.os();
    let timeouts = IoTimeouts::from_env(platform);
    let mirrors = build_mirror_origins(
        options.dl_base.as_deref(),
        options.mirror.as_deref(),
        platform,
    );
    let loopback_only = is_loopback_only(options.dl_base.as_deref());

    // Fast path: check cached + embedded catalog first; if every declared family
    // is already installed on disk, exit immediately with zero network traffic.
    let mut effective_catalog = load_cached_font_catalog(paths);
    let initial_statuses = font_status_with_catalog(families, inventory, os, &effective_catalog);
    if initial_statuses.iter().all(|s| s.installed) {
        report.already_installed = initial_statuses
            .into_iter()
            .map(|s| s.catalog_id.unwrap_or(s.requested))
            .collect();
        return report;
    }

    // Refresh remote catalog when any missing font is not yet known locally
    // (covers brand-new community fonts merged in `nerv-base/kiseki-themes`).
    let has_unrecognized = initial_statuses
        .iter()
        .any(|s| !s.installed && s.catalog_id.is_none());
    let has_placeholder_hash = initial_statuses.iter().any(|s| {
        !s.installed
            && s.catalog_id.as_deref().is_some_and(|id| {
                effective_catalog
                    .resolve_id(id)
                    .and_then(|e| e.download.as_ref())
                    .is_none_or(|d| !is_real_sha256(&d.sha256))
            })
    });
    if has_unrecognized || has_placeholder_hash {
        effective_catalog = load_effective_font_catalog(
            platform,
            paths,
            &mirrors,
            loopback_only,
            timeouts,
            has_unrecognized,
            options.dry_run,
        );
    }

    let statuses = font_status_with_catalog(families, inventory, os, &effective_catalog);
    let mut missing_ids = Vec::new();
    for st in statuses {
        if st.installed {
            report
                .already_installed
                .push(st.catalog_id.unwrap_or(st.requested));
        } else if let Some(id) = st.catalog_id {
            if !missing_ids.contains(&id) {
                missing_ids.push(id);
            }
        } else {
            report.unmatched.push(st.requested);
        }
    }

    if missing_ids.is_empty() {
        return report;
    }

    let mut install_opts = options.clone();
    install_opts.only_fonts = true;
    install_opts.only_tools = false;
    install_opts.skip_fonts = false;
    install_opts.fonts = missing_ids.clone();

    match install_dependencies(platform, paths, &install_opts) {
        Ok(dep_report) => {
            for item in dep_report.items {
                match item.status.as_str() {
                    "installed" if !report.installed.contains(&item.id) => {
                        report.installed.push(item.id);
                    }
                    "up-to-date" if !report.already_installed.contains(&item.id) => {
                        report.already_installed.push(item.id);
                    }
                    "failed" => {
                        report.failed.push(item.id);
                        if let Some(err) = item.error {
                            report.warnings.push(err);
                        }
                    }
                    _ => {}
                }
            }
            report.warnings.extend(dep_report.warnings);
        }
        Err(err) => {
            report.failed = missing_ids;
            report.warnings.push(err.to_string());
        }
    }

    report
}

/// Executes the parallel dependency installation pipeline.
pub fn install_dependencies(
    platform: &dyn Platform,
    paths: &KisekiPaths,
    options: &DepsInstallOptions,
) -> Result<DepsInstallReport> {
    let started = Instant::now();
    let timeouts = IoTimeouts::from_env(platform);
    let dep_platform = detect_dep_platform(platform)?;
    let font_os = font_os_key(&dep_platform);
    let mirrors = build_mirror_origins(
        options.dl_base.as_deref(),
        options.mirror.as_deref(),
        platform,
    );
    let loopback_only = is_loopback_only(options.dl_base.as_deref());
    let range_chunk_size = effective_range_chunk_size(platform);

    // Load merged embedded + remote font catalog (gives trimmed font packs for
    // core fonts AND on-demand downloads for community-cataloged open-source fonts).
    let wants_fonts = !options.skip_fonts && !options.only_tools;
    let effective_catalog = if wants_fonts && options.manifest_file.is_none() {
        load_effective_font_catalog(
            platform,
            paths,
            &mirrors,
            loopback_only,
            timeouts,
            options.force,
            options.dry_run,
        )
    } else {
        kiseki_platform::catalog().clone()
    };

    let vendor_bin_dir = deps::installer_bin(platform);
    let vendor_root = vendor_root_dir(platform, paths);
    let receipts_dir = vendor_root.join("receipts");

    // Fast path: when installing specific fonts that are ALL directly resolvable
    // from the remote/merged font catalog with verified hashes, skip fetching
    // release `checksums.txt` + `deps.tsv` completely!
    let catalog_only_fonts = options.only_fonts
        && !options.fonts.is_empty()
        && options.manifest_file.is_none()
        && options.fonts.iter().all(|id| {
            effective_catalog
                .resolve_id(id.trim())
                .is_some_and(catalog_entry_has_verified_download)
        });

    let (tag, font_dir, jobs) = if catalog_only_fonts {
        let fdir = resolve_default_font_dir(platform, font_os);
        let tag_label = options
            .version
            .as_deref()
            .and_then(|v| normalize_release_tag(v).ok())
            .unwrap_or_else(|| "font-catalog".to_string());
        let jobs = plan_catalog_font_jobs(
            &options.fonts,
            &effective_catalog,
            &dep_platform,
            &mirrors,
            fdir.as_deref(),
            &receipts_dir,
            options.force,
        )?;
        (tag_label, fdir, jobs)
    } else {
        let (tag, manifest_text) =
            resolve_tag_and_manifest(options, &mirrors, loopback_only, timeouts)?;
        let manifest = parse_deps_tsv(&manifest_text)?;
        let fdir = resolve_font_dir(platform, &manifest, font_os);
        let (filtered_rows, extra_catalog_ids) =
            select_rows(&manifest, &dep_platform, options, &effective_catalog)?;
        let mut jobs = plan_jobs(
            &filtered_rows,
            &manifest,
            &effective_catalog,
            &mirrors,
            options.manifest_file.is_none(),
            &vendor_bin_dir,
            fdir.as_deref(),
            &receipts_dir,
            options.force,
        )?;
        if !extra_catalog_ids.is_empty() {
            let extra = plan_catalog_font_jobs(
                &extra_catalog_ids,
                &effective_catalog,
                &dep_platform,
                &mirrors,
                fdir.as_deref(),
                &receipts_dir,
                options.force,
            )?;
            jobs.extend(extra);
        }
        (tag, fdir, jobs)
    };

    let mut warnings = Vec::new();
    let lang = options.lang;
    let wants_tools = !options.only_fonts && options.fonts.is_empty();
    if dep_platform == "linux-musl-arm64" && wants_tools {
        warnings.push(
            lang.pick(
                "Fastfetch 的上游发布暂无 Linux musl ARM64 二进制。",
                "Upstream Fastfetch does not publish a Linux musl ARM64 binary yet.",
            )
            .to_string(),
        );
    }

    if options.dry_run {
        let items: Vec<DepItemOutcome> = jobs
            .iter()
            .map(|job| DepItemOutcome {
                id: job.id.clone(),
                kind: job.row.kind.as_str().to_string(),
                dest: job.row.dest.clone(),
                status: if job.up_to_date {
                    "up-to-date".to_string()
                } else {
                    "planned".to_string()
                },
                bytes: 0,
                mirror: None,
                files: job.existing_paths(),
                error: None,
            })
            .collect();
        let up_to_date = items.iter().filter(|i| i.status == "up-to-date").count();
        let planned = items.iter().filter(|i| i.status == "planned").count();
        return Ok(DepsInstallReport {
            ok: true,
            tag,
            platform: dep_platform,
            dry_run: true,
            mirrors,
            summary: DepsInstallSummary {
                total: items.len(),
                installed: 0,
                up_to_date,
                planned,
                failed: 0,
                downloaded_bytes: 0,
                elapsed_ms: started.elapsed().as_millis() as u64,
            },
            items,
            warnings,
        });
    }

    // Best-effort deferred cleanup of previously locked font files superseded
    // via Windows side-by-side slots in earlier runs.
    if let Some(ref fdir) = font_dir {
        if stale_fonts_manifest_path(&receipts_dir).is_file() {
            if let Some(registered) = query_windows_hkcu_font_paths(platform) {
                let active: Vec<_> = jobs
                    .iter()
                    .filter(|job| job.row.kind.is_font())
                    .flat_map(PlannedJob::existing_paths)
                    .collect();
                reconcile_stale_fonts(&receipts_dir, fdir, &[], &active, &registered);
            }
        }
    }

    let concurrency = options.concurrency.clamp(1, MAX_CONCURRENCY);
    let show_ui = !options.json && !options.quiet;
    let is_tty = show_ui
        && io::stderr().is_terminal()
        && std::env::var_os("TERM").is_none_or(|t| t != "dumb");
    let use_color = is_tty && std::env::var_os("NO_COLOR").is_none();

    if show_ui {
        let primary = mirrors
            .first()
            .map(|m| strip_scheme(m))
            .unwrap_or("github.com");
        let pending_count = jobs.iter().filter(|j| !j.up_to_date).count();
        let active_workers = concurrency.min(pending_count.max(1));
        if use_color {
            match lang {
                Lang::Zh => eprintln!(
                    "\x1b[1;36m▸\x1b[0m \x1b[1mKiseki 依赖安装\x1b[0m \x1b[2m{tag} · {dep_platform} · 镜像 {primary} · 并发 {active_workers}\x1b[0m"
                ),
                Lang::En => eprintln!(
                    "\x1b[1;36m▸\x1b[0m \x1b[1mKiseki Dependencies\x1b[0m \x1b[2m{tag} · {dep_platform} · mirror {primary} · workers {active_workers}\x1b[0m"
                ),
            }
        } else {
            match lang {
                Lang::Zh => eprintln!(
                    "▸ Kiseki 依赖安装 ({tag} · {dep_platform} · 镜像 {primary} · 并发 {active_workers})"
                ),
                Lang::En => eprintln!(
                    "▸ Kiseki Dependencies ({tag} · {dep_platform} · mirror {primary} · workers {active_workers})"
                ),
            }
        }
    }

    // Build shared progress state for live multi-line UI & outcomes.
    let progress = Arc::new(Mutex::new(ProgressState::new(&jobs)));
    let outcomes: Arc<Mutex<Vec<Option<DepItemOutcome>>>> =
        Arc::new(Mutex::new(vec![None; jobs.len()]));

    // Pre-populate already up-to-date items and construct LPT-prioritized work queue
    // (heavy ZIP fonts first so they overlap completely with smaller tools/fonts).
    let mut queue_indices: Vec<usize> = Vec::new();
    for (idx, job) in jobs.iter().enumerate() {
        if job.up_to_date {
            {
                let mut st = progress.lock().unwrap();
                st.items[idx].phase = ItemPhase::UpToDate;
            }
            {
                let mut out = outcomes.lock().unwrap();
                out[idx] = Some(DepItemOutcome {
                    id: job.id.clone(),
                    kind: job.row.kind.as_str().to_string(),
                    dest: job.row.dest.clone(),
                    status: "up-to-date".to_string(),
                    bytes: 0,
                    mirror: None,
                    files: job.existing_paths(),
                    error: None,
                });
            }
            if show_ui && !is_tty {
                eprintln!(
                    "  ✓ {} {}",
                    job.label,
                    lang.pick("已就绪（跳过）", "ready (skipped)")
                );
            }
        } else {
            queue_indices.push(idx);
        }
    }
    queue_indices.sort_by_key(|&idx| match jobs[idx].row.kind {
        DepKind::FontZip => {
            if jobs[idx].id == "maple-mono-nf-cn" {
                0
            } else if jobs[idx].id == "fusion-pixel-12-zh" {
                1
            } else {
                2
            }
        }
        DepKind::Tool => 3,
        DepKind::FontRaw => 4,
    });

    let queue = Arc::new(Mutex::new(VecDeque::from(queue_indices)));
    let staging_root = tempfile::Builder::new()
        .prefix("kiseki-deps-")
        .tempdir()
        .map_err(|e| KisekiError::other(format!("failed to create staging dir: {e}")))?;

    let worker_count = concurrency.min(queue.lock().unwrap().len().max(1));
    let done_flag = Arc::new(AtomicBool::new(false));

    let newly_installed_fonts: Arc<Mutex<Vec<InstalledFontFile>>> =
        Arc::new(Mutex::new(Vec::new()));

    std::thread::scope(|scope| {
        // Spawn live multi-line renderer thread on interactive TTYs.
        let renderer_handle = if is_tty && !jobs.is_empty() {
            let progress_ref = Arc::clone(&progress);
            let done_ref = Arc::clone(&done_flag);
            Some(scope.spawn(move || {
                let mut renderer = LiveRenderer::new(use_color, lang);
                while !done_ref.load(Ordering::Relaxed) {
                    {
                        let st = progress_ref.lock().unwrap();
                        renderer.render(&st, false);
                    }
                    std::thread::sleep(Duration::from_millis(80));
                }
                let st = progress_ref.lock().unwrap();
                renderer.render(&st, true);
            }))
        } else {
            None
        };

        // Spawn bounded download/extract worker threads.
        let chunk_workers = if concurrency >= 2 {
            concurrency.clamp(4, 8)
        } else {
            1
        };
        let mut workers = Vec::with_capacity(worker_count);
        for _ in 0..worker_count {
            let queue_ref = Arc::clone(&queue);
            let progress_ref = Arc::clone(&progress);
            let outcomes_ref = Arc::clone(&outcomes);
            let fonts_ref = Arc::clone(&newly_installed_fonts);
            let jobs_ref = &jobs;
            let vendor_bin_ref = &vendor_bin_dir;
            let vendor_root_ref = &vendor_root;
            let font_dir_ref = font_dir.as_deref();
            let receipts_ref = &receipts_dir;
            let staging_path = staging_root.path();
            let os = platform.os();
            workers.push(scope.spawn(move || {
                let agent = timeouts.stream_agent();
                loop {
                    let Some(idx) = queue_ref.lock().unwrap().pop_front() else {
                        break;
                    };
                    let job = &jobs_ref[idx];
                    let job_dir = staging_path.join(format!("job-{idx}"));
                    let _ = fs::create_dir_all(&job_dir);
                    if show_ui && !is_tty {
                        match lang {
                            Lang::Zh => eprintln!("  ↓ 下载 {}...", job.label),
                            Lang::En => eprintln!("  ↓ Downloading {}...", job.label),
                        }
                    }
                    let (outcome, font_records) = execute_job(
                        idx,
                        job,
                        timeouts,
                        &agent,
                        chunk_workers,
                        range_chunk_size,
                        os,
                        vendor_bin_ref,
                        vendor_root_ref,
                        font_dir_ref,
                        receipts_ref,
                        &job_dir,
                        lang,
                        &progress_ref,
                    );
                    let _ = fs::remove_dir_all(&job_dir);
                    if outcome.status == "installed" && job.row.kind.is_font() {
                        fonts_ref.lock().unwrap().extend(font_records);
                    }
                    if show_ui && !is_tty {
                        match outcome.status.as_str() {
                            "installed" => match lang {
                                Lang::Zh => eprintln!(
                                    "  ✓ {} 已安装 ({})",
                                    job.label,
                                    format_bytes(outcome.bytes)
                                ),
                                Lang::En => eprintln!(
                                    "  ✓ {} installed ({})",
                                    job.label,
                                    format_bytes(outcome.bytes)
                                ),
                            },
                            "failed" => match lang {
                                Lang::Zh => eprintln!(
                                    "  ✗ {} 安装失败: {}",
                                    job.label,
                                    outcome.error.as_deref().unwrap_or("unknown error")
                                ),
                                Lang::En => eprintln!(
                                    "  ✗ {} failed: {}",
                                    job.label,
                                    outcome.error.as_deref().unwrap_or("unknown error")
                                ),
                            },
                            _ => {}
                        }
                    }
                    outcomes_ref.lock().unwrap()[idx] = Some(outcome);
                }
            }));
        }

        for worker in workers {
            let _ = worker.join();
        }
        done_flag.store(true, Ordering::Relaxed);
        if let Some(handle) = renderer_handle {
            let _ = handle.join();
        }
    });

    let mut items: Vec<DepItemOutcome> = outcomes
        .lock()
        .unwrap()
        .iter_mut()
        .filter_map(Option::take)
        .collect();

    // Post-parallel serialized finalization (OFL license, fc-cache, Windows registry).
    let installed_font_files = fonts_for_finalization(
        platform.os(),
        &jobs,
        newly_installed_fonts.lock().unwrap().clone(),
    );
    let any_font_ready = wants_fonts
        && items
            .iter()
            .any(|i| (i.kind == "font" || i.kind == "font-raw") && i.status != "failed");

    if any_font_ready {
        let font_ids: BTreeSet<String> = items
            .iter()
            .filter(|item| {
                (item.kind == "font" || item.kind == "font-raw") && item.status != "failed"
            })
            .map(|item| item.id.clone())
            .collect();
        warnings.extend(download_font_ofl_licenses(
            &mirrors,
            &vendor_root.join("licenses"),
            &font_ids,
            timeouts,
            lang,
        ));
    }

    let mut fonts_changed = installed_font_files.iter().any(|file| file.written_on_disk);
    if !installed_font_files.is_empty() {
        if let Some(ref fdir) = font_dir {
            match finalize_platform_fonts(
                platform,
                fdir,
                &installed_font_files,
                options.force,
                lang,
            ) {
                Ok(result) => {
                    fonts_changed |= result.changed;
                    warnings.extend(record_font_failures(
                        &mut items,
                        &result.failures,
                        &receipts_dir,
                        lang,
                    ));
                }
                Err(warning) => warnings.push(warning),
            }
            let newly_superseded: Vec<PathBuf> = installed_font_files
                .iter()
                .flat_map(|f| f.superseded_paths.iter().cloned())
                .collect();
            let active_installed: Vec<PathBuf> = installed_font_files
                .iter()
                .map(|f| f.path.clone())
                .collect();
            if !newly_superseded.is_empty() {
                if let Some(registered) = query_windows_hkcu_font_paths(platform) {
                    reconcile_stale_fonts(
                        &receipts_dir,
                        fdir,
                        &newly_superseded,
                        &active_installed,
                        &registered,
                    );
                }
            }
            let slot_used_names: Vec<String> = installed_font_files
                .iter()
                .filter(|f| f.used_side_by_side_slot)
                .filter_map(|f| {
                    f.canonical_path
                        .file_name()
                        .and_then(|s| s.to_str())
                        .map(str::to_string)
                })
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect();
            if !slot_used_names.is_empty() {
                warnings.push(match lang {
                    Lang::Zh => format!(
                        "以下字体正被其他程序占用，已通过安全槽位完成更新（重启相关浏览器/终端后生效，旧文件将在解锁后自动清理）: {}",
                        slot_used_names.join(", ")
                    ),
                    Lang::En => format!(
                        "Updated in-use font(s) via side-by-side slot (restart apps/terminals using them to load the update; locked old files will be cleaned up automatically): {}",
                        slot_used_names.join(", ")
                    ),
                });
            }
        }
    }
    if fonts_changed {
        // Invalidate persisted font scan cache so subsequent `kiseki fonts status`
        // and `kiseki use` immediately see newly installed families.
        let _ = platform.remove_file(&paths.cache_dir().join("font-cache.json"));
        let _ = platform.remove_file(&paths.font_cache_file());
    }

    let installed = items.iter().filter(|i| i.status == "installed").count();
    let up_to_date = items.iter().filter(|i| i.status == "up-to-date").count();
    let failed = items.iter().filter(|i| i.status == "failed").count();
    let downloaded_bytes: u64 = items.iter().map(|i| i.bytes).sum();
    let elapsed_ms = started.elapsed().as_millis() as u64;

    if show_ui {
        if !is_tty {
            match lang {
                Lang::Zh => eprintln!(
                    "  完成: {} 新安装 · {} 已就绪 · {} 失败 · 下载 {} · 用时 {:.1}s",
                    installed,
                    up_to_date,
                    failed,
                    format_bytes(downloaded_bytes),
                    elapsed_ms as f64 / 1000.0
                ),
                Lang::En => eprintln!(
                    "  Done: {} installed · {} ready · {} failed · {} downloaded · {:.1}s",
                    installed,
                    up_to_date,
                    failed,
                    format_bytes(downloaded_bytes),
                    elapsed_ms as f64 / 1000.0
                ),
            }
        }
        for w in &warnings {
            eprintln!("  · {w}");
        }
    }

    Ok(DepsInstallReport {
        ok: failed == 0,
        tag,
        platform: dep_platform,
        dry_run: false,
        mirrors,
        summary: DepsInstallSummary {
            total: items.len(),
            installed,
            up_to_date,
            planned: 0,
            failed,
            downloaded_bytes,
            elapsed_ms,
        },
        items,
        warnings,
    })
}

// ---------------------------------------------------------------------------
// Tag & manifest resolution
// ---------------------------------------------------------------------------

fn resolve_tag_and_manifest(
    options: &DepsInstallOptions,
    mirrors: &[String],
    loopback_only: bool,
    timeouts: IoTimeouts,
) -> Result<(String, String)> {
    // Fast path: caller provided a local `deps.tsv` directly.
    if let Some(manifest_path) = options.manifest_file.as_deref() {
        let bytes = fs::read(manifest_path).map_err(|e| {
            KisekiError::other(format!(
                "failed to read manifest `{}`: {e}",
                manifest_path.display()
            ))
        })?;
        if let Some(cs_path) = options.checksums_file.as_deref() {
            let cs_text = fs::read_to_string(cs_path).map_err(|e| {
                KisekiError::other(format!(
                    "failed to read checksums `{}`: {e}",
                    cs_path.display()
                ))
            })?;
            verify_manifest_bytes(&bytes, &cs_text)?;
        }
        let text = String::from_utf8(bytes)
            .map_err(|e| KisekiError::other(format!("deps.tsv is not valid UTF-8: {e}")))?;
        let tag = match options.version.as_deref() {
            Some(v) => normalize_release_tag(v)?,
            None => format!("v{}", env!("CARGO_PKG_VERSION")),
        };
        return Ok((tag, text));
    }

    let agent = timeouts.meta_agent();

    // Determine release tag: explicit `--version` wins; otherwise try binary's
    // own tag first and fall back to latest published v2 release if unpublished.
    let explicit_tag = match options.version.as_deref() {
        Some(v) if v.eq_ignore_ascii_case("latest") => None,
        Some(v) => Some(normalize_release_tag(v)?),
        None => None,
    };

    let candidate_tags = if let Some(tag) = explicit_tag {
        vec![tag]
    } else {
        let mut tags = vec![format!("v{}", env!("CARGO_PKG_VERSION"))];
        if let Ok(latest) = resolve_latest_tag(&agent, mirrors, &options.repo, loopback_only) {
            if !tags.contains(&latest) {
                tags.push(latest);
            }
        }
        tags
    };

    let mut last_err = None;
    for tag in candidate_tags {
        match fetch_verified_manifest(
            &agent,
            &tag,
            mirrors,
            &options.repo,
            loopback_only,
            options.checksums_file.as_deref(),
        ) {
            Ok(text) => return Ok((tag, text)),
            Err(err) => last_err = Some(err),
        }
    }

    Err(last_err.unwrap_or_else(|| KisekiError::other("could not resolve release manifest")))
}

fn fetch_verified_manifest(
    agent: &ureq::Agent,
    tag: &str,
    mirrors: &[String],
    repo: &str,
    loopback_only: bool,
    local_checksums: Option<&Path>,
) -> Result<String> {
    let checksums_text = if let Some(cs_path) = local_checksums {
        fs::read_to_string(cs_path).map_err(|e| {
            KisekiError::other(format!(
                "failed to read checksums `{}`: {e}",
                cs_path.display()
            ))
        })?
    } else {
        let bytes = fetch_release_asset(agent, tag, "checksums.txt", mirrors, repo, loopback_only)?;
        String::from_utf8(bytes)
            .map_err(|e| KisekiError::other(format!("checksums.txt is not valid UTF-8: {e}")))?
    };

    let manifest_bytes = fetch_release_asset(agent, tag, "deps.tsv", mirrors, repo, loopback_only)?;
    verify_manifest_bytes(&manifest_bytes, &checksums_text)?;
    String::from_utf8(manifest_bytes)
        .map_err(|e| KisekiError::other(format!("deps.tsv is not valid UTF-8: {e}")))
}

fn verify_manifest_bytes(manifest_bytes: &[u8], checksums_text: &str) -> Result<()> {
    let expected = lookup_release_checksum(checksums_text, "deps.tsv").ok_or_else(|| {
        KisekiError::other("checksum entry for `deps.tsv` not found in checksums.txt")
    })?;
    let actual = sha256_bytes(manifest_bytes);
    if actual != expected {
        return Err(KisekiError::other(format!(
            "SHA-256 mismatch for deps.tsv (expected {expected}, got {actual})"
        )));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Manifest parsing & platform detection
// ---------------------------------------------------------------------------

pub fn parse_deps_tsv(text: &str) -> Result<DepManifest> {
    let mut font_dirs = BTreeMap::new();
    let mut font_patterns = BTreeMap::new();
    let mut rows = Vec::new();

    for (line_no, raw_line) in text.lines().enumerate() {
        let line = raw_line.trim_end_matches('\r');
        if line.is_empty() {
            continue;
        }
        if line.starts_with('#') {
            let fields: Vec<&str> = line.split('\t').collect();
            if fields.len() >= 3 {
                match fields[0] {
                    "# font-dir" => {
                        font_dirs.insert(fields[1].to_string(), fields[2].to_string());
                    }
                    "# font" => {
                        font_patterns.insert(fields[1].to_string(), fields[2].to_string());
                    }
                    _ => {}
                }
            }
            continue;
        }
        let fields: Vec<&str> = line.split('\t').collect();
        if fields.len() != 6 {
            return Err(KisekiError::other(format!(
                "malformed deps.tsv line {}: expected 6 columns, got {}",
                line_no + 1,
                fields.len()
            )));
        }
        let kind = match fields[0] {
            "tool" => DepKind::Tool,
            "font-raw" => DepKind::FontRaw,
            "font" => DepKind::FontZip,
            other => {
                return Err(KisekiError::other(format!(
                    "unknown dependency kind `{other}` on line {}",
                    line_no + 1
                )));
            }
        };
        let sha256 = fields[3].to_ascii_lowercase();
        if !is_sha256_hex(&sha256) {
            return Err(KisekiError::other(format!(
                "invalid SHA-256 digest on line {}: `{}`",
                line_no + 1,
                fields[3]
            )));
        }
        rows.push(DepRow {
            kind,
            platform: fields[1].to_string(),
            url: fields[2].to_string(),
            sha256,
            dest: fields[4].to_string(),
            mode: fields[5].to_string(),
        });
    }

    Ok(DepManifest {
        font_dirs,
        font_patterns,
        rows,
    })
}

pub fn detect_dep_platform(platform: &dyn Platform) -> Result<String> {
    if let Some(override_plat) = platform
        .env_var("KISEKI_DEP_PLATFORM")
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
    {
        return Ok(override_plat);
    }

    let arch = match std::env::consts::ARCH {
        "aarch64" => "arm64",
        "x86_64" => "amd64",
        other => {
            return Err(KisekiError::other(format!(
                "unsupported CPU architecture `{other}`"
            )));
        }
    };

    let plat = match platform.os() {
        OsKind::MacOs => format!("darwin-{arch}"),
        OsKind::Windows => format!("windows-{arch}"),
        OsKind::Linux => {
            let musl_only = is_musl_only_linux(arch);
            if musl_only {
                format!("linux-musl-{arch}")
            } else {
                format!("linux-{arch}")
            }
        }
    };
    Ok(plat)
}

fn is_musl_only_linux(arch: &str) -> bool {
    let glibc_present = std::process::Command::new("getconf")
        .arg("GNU_LIBC_VERSION")
        .output()
        .is_ok_and(|o| o.status.success());
    if glibc_present {
        return false;
    }
    let loader = match arch {
        "arm64" => "/lib/ld-musl-aarch64.so.1",
        "amd64" => "/lib/ld-musl-x86_64.so.1",
        _ => return false,
    };
    Path::new(loader).exists()
}

fn font_os_key(dep_platform: &str) -> &'static str {
    if dep_platform.starts_with("darwin-") {
        "macos"
    } else if dep_platform.starts_with("windows-") {
        "windows"
    } else {
        "linux"
    }
}

fn resolve_default_font_dir(platform: &dyn Platform, font_os: &str) -> Option<PathBuf> {
    if let Some(override_dir) = platform
        .env_var("KISEKI_FONT_DIR")
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
    {
        return Some(PathBuf::from(override_dir));
    }
    let raw = match font_os {
        "macos" => deps::FONT_TARGET_DIRS.macos,
        "windows" => deps::FONT_TARGET_DIRS.windows,
        _ => deps::FONT_TARGET_DIRS.linux,
    };
    expand_font_dir_template(platform, raw)
}

fn expand_font_dir_template(platform: &dyn Platform, raw: &str) -> Option<PathBuf> {
    if let Some(rest) = raw.strip_prefix("~/") {
        let home = platform
            .env_var("HOME")
            .or_else(|| platform.env_var("USERPROFILE"))?;
        return Some(PathBuf::from(home).join(rest));
    }
    if raw.contains("%LOCALAPPDATA%") {
        let local = platform.env_var("LOCALAPPDATA")?;
        let expanded = raw.replace("%LOCALAPPDATA%", &local);
        return Some(PathBuf::from(expanded));
    }
    Some(PathBuf::from(raw))
}

fn resolve_font_dir(
    platform: &dyn Platform,
    manifest: &DepManifest,
    font_os: &str,
) -> Option<PathBuf> {
    if let Some(override_dir) = platform
        .env_var("KISEKI_FONT_DIR")
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
    {
        return Some(PathBuf::from(override_dir));
    }
    let raw = manifest.font_dirs.get(font_os)?;
    expand_font_dir_template(platform, raw)
}

fn vendor_root_dir(platform: &dyn Platform, paths: &KisekiPaths) -> PathBuf {
    if platform.os() == OsKind::Windows {
        if let Some(install_dir) = platform
            .env_var("KISEKI_INSTALL_DIR")
            .filter(|v| !v.is_empty())
        {
            return PathBuf::from(install_dir).join("vendor");
        }
        if let Some(local) = platform.env_var("LOCALAPPDATA").filter(|v| !v.is_empty()) {
            return PathBuf::from(local).join("Programs/kiseki/vendor");
        }
    }
    paths.config_dir().join("vendor")
}

/// Maps a `deps.tsv` row to its stable tool or font catalog ID.
pub fn catalog_id_for_row(row: &DepRow) -> String {
    match row.kind {
        DepKind::Tool => Path::new(&row.dest)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or(&row.dest)
            .to_string(),
        DepKind::FontZip => row
            .dest
            .strip_prefix("fonts/")
            .unwrap_or(&row.dest)
            .to_string(),
        DepKind::FontRaw => {
            let file_name = row.dest.strip_prefix("fonts/").unwrap_or(&row.dest);
            for font in deps::FONTS {
                if let deps::FontSource::RawFiles { files, .. } = font.source {
                    if files.contains(&file_name) {
                        return font.id.to_string();
                    }
                }
            }
            file_name.to_string()
        }
    }
}

fn display_label_for_row(row: &DepRow) -> String {
    match row.kind {
        DepKind::Tool => catalog_id_for_row(row),
        DepKind::FontZip => row
            .dest
            .strip_prefix("fonts/")
            .unwrap_or(&row.dest)
            .to_string(),
        DepKind::FontRaw => {
            let name = row.dest.strip_prefix("fonts/").unwrap_or(&row.dest);
            let stem = name
                .strip_suffix(".ttf")
                .or_else(|| name.strip_suffix(".otf"))
                .unwrap_or(name);
            stem.replace("NerdFont", "NF")
        }
    }
}

fn catalog_entry_has_verified_download(entry: &FontCatalogEntry) -> bool {
    let Some(dl) = entry.download.as_ref() else {
        return false;
    };
    is_real_sha256(&dl.sha256)
}

fn catalog_trimmed_candidates(
    entry: &FontCatalogEntry,
    mirrors: &[String],
) -> Vec<CandidateSource> {
    let Some(dl) = entry.download.as_ref() else {
        return Vec::new();
    };
    if !is_real_sha256(&dl.sha256) {
        return Vec::new();
    }
    let mut out = Vec::new();
    if let Some(pack_path) = dl
        .pack_path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let rel = pack_path.trim_start_matches('/');
        for origin in mirrors {
            out.push(CandidateSource {
                url: format!("{origin}/{rel}"),
                mirror_label: short_host(origin),
                expected_sha256: dl.sha256.to_ascii_lowercase(),
            });
        }
    }
    if !dl.url.trim().is_empty() && !out.iter().any(|c| c.url == dl.url) {
        out.push(CandidateSource {
            url: dl.url.clone(),
            mirror_label: short_host(&dl.url),
            expected_sha256: dl.sha256.to_ascii_lowercase(),
        });
    }
    if let (Some(up_url), Some(up_sha)) =
        (dl.upstream_url.as_deref(), dl.upstream_sha256.as_deref())
    {
        if !up_url.trim().is_empty() && is_real_sha256(up_sha) {
            out.push(CandidateSource {
                url: up_url.to_string(),
                mirror_label: short_host(up_url),
                expected_sha256: up_sha.to_ascii_lowercase(),
            });
        }
    }
    out
}

fn plan_catalog_font_jobs(
    requested_ids: &[String],
    catalog: &FontCatalog,
    dep_platform: &str,
    mirrors: &[String],
    font_dir: Option<&Path>,
    receipts_dir: &Path,
    force: bool,
) -> Result<Vec<PlannedJob>> {
    let fdir = font_dir.ok_or_else(|| {
        KisekiError::other("could not determine user font directory for this platform")
    })?;
    let mut seen = BTreeSet::new();
    let mut jobs = Vec::new();
    for raw_id in requested_ids {
        let id = raw_id.trim().to_ascii_lowercase();
        if id.is_empty() || !seen.insert(id.clone()) {
            continue;
        }
        let entry = catalog.resolve_id(&id).ok_or_else(|| {
            let valid: Vec<&str> = catalog.fonts.iter().map(|f| f.id.as_str()).collect();
            KisekiError::other(format!(
                "unknown font ID `{id}`; available font IDs: {}",
                valid.join(", ")
            ))
        })?;
        let candidates = catalog_trimmed_candidates(entry, mirrors);
        if candidates.is_empty() {
            return Err(KisekiError::other(format!(
                "font `{id}` has no published trimmed pack yet in fonts/catalog.json (try again later or install `{}` manually)",
                entry.display_name
            )));
        }
        let primary = &candidates[0];
        let is_raw = primary.url.to_ascii_lowercase().ends_with(".ttf")
            || primary.url.to_ascii_lowercase().ends_with(".otf");
        let accepted_hashes: Vec<&str> = candidates
            .iter()
            .map(|c| c.expected_sha256.as_str())
            .collect();

        if is_raw {
            let file_name = entry
                .download
                .as_ref()
                .map(|d| d.file_name.as_str())
                .unwrap_or("font.ttf");
            if !is_safe_font_filename(file_name) {
                return Err(KisekiError::other(format!(
                    "unsafe catalog font filename `{file_name}`"
                )));
            }
            let dest_file = fdir.join(file_name);
            let matched = if force {
                None
            } else {
                find_matching_font_slot(&dest_file, &accepted_hashes)
            };
            let ready = matched.is_some();
            let row = DepRow {
                kind: DepKind::FontRaw,
                platform: dep_platform.to_string(),
                url: primary.url.clone(),
                sha256: primary.expected_sha256.clone(),
                dest: format!("fonts/{file_name}"),
                mode: "0644".to_string(),
            };
            jobs.push(PlannedJob {
                label: display_label_for_row(&row),
                id: entry.id.clone(),
                row,
                candidates,
                font_pattern: None,
                up_to_date: ready,
                existing_files: matched
                    .map(|path| VerifiedFile {
                        path,
                        canonical_path: dest_file,
                    })
                    .into_iter()
                    .collect(),
            });
        } else {
            let pattern = entry
                .filename_pattern
                .clone()
                .unwrap_or_else(|| r"\.(ttf|otf)$".to_string());
            let (ready, files) = if force {
                (false, Vec::new())
            } else {
                check_font_zip_receipt_any(receipts_dir, &entry.id, &accepted_hashes, fdir)
            };
            let row = DepRow {
                kind: DepKind::FontZip,
                platform: dep_platform.to_string(),
                url: primary.url.clone(),
                sha256: primary.expected_sha256.clone(),
                dest: format!("fonts/{}", entry.id),
                mode: "0644".to_string(),
            };
            jobs.push(PlannedJob {
                label: entry.id.clone(),
                id: entry.id.clone(),
                row,
                candidates,
                font_pattern: Some(pattern),
                up_to_date: ready,
                existing_files: files,
            });
        }
    }
    Ok(jobs)
}

fn select_rows(
    manifest: &DepManifest,
    dep_platform: &str,
    options: &DepsInstallOptions,
    catalog: &FontCatalog,
) -> Result<(Vec<DepRow>, Vec<String>)> {
    let font_filter: BTreeSet<String> = options
        .fonts
        .iter()
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .collect();

    let mut extra_catalog_ids = Vec::new();
    if !font_filter.is_empty() {
        let manifest_font_ids: BTreeSet<String> = manifest
            .rows
            .iter()
            .filter(|r| r.platform == dep_platform && r.kind.is_font())
            .map(catalog_id_for_row)
            .collect();
        let known_deps: BTreeSet<&str> = deps::FONTS.iter().map(|f| f.id).collect();
        for requested in &font_filter {
            if manifest_font_ids.contains(requested) || known_deps.contains(requested.as_str()) {
                continue;
            }
            if catalog.resolve_id(requested).is_some() {
                extra_catalog_ids.push(requested.clone());
            } else {
                let mut valid: BTreeSet<&str> = known_deps.clone();
                for entry in &catalog.fonts {
                    valid.insert(entry.id.as_str());
                }
                let list: Vec<&str> = valid.into_iter().collect();
                return Err(KisekiError::other(format!(
                    "unknown font ID `{requested}`; available font IDs: {}",
                    list.join(", ")
                )));
            }
        }
    }

    let mut selected = Vec::new();
    for row in &manifest.rows {
        if row.platform != dep_platform {
            continue;
        }
        if !font_filter.is_empty() {
            if !row.kind.is_font() {
                continue;
            }
            let id = catalog_id_for_row(row);
            if !font_filter.contains(&id) {
                continue;
            }
        } else {
            if options.only_fonts && !row.kind.is_font() {
                continue;
            }
            if (options.only_tools || options.skip_fonts) && row.kind.is_font() {
                continue;
            }
        }
        selected.push(row.clone());
    }
    Ok((selected, extra_catalog_ids))
}

#[allow(clippy::too_many_arguments)]
fn plan_jobs(
    rows: &[DepRow],
    manifest: &DepManifest,
    catalog: &FontCatalog,
    mirrors: &[String],
    allow_trimmed_packs: bool,
    vendor_bin_dir: &Path,
    font_dir: Option<&Path>,
    receipts_dir: &Path,
    force: bool,
) -> Result<Vec<PlannedJob>> {
    let mut jobs = Vec::with_capacity(rows.len());
    for row in rows {
        validate_row_security(row)?;
        let id = catalog_id_for_row(row);
        let label = display_label_for_row(row);

        let mut candidates = Vec::new();
        // Upgrade ZIP fonts (e.g. 159.5 MB maple-mono-nf-cn, 50.9 MB fusion-pixel-12-zh)
        // to trimmed subset packs hosted on CDN mirrors when published in `fonts/catalog.json`,
        // keeping the verified `deps.tsv` mirrors & upstream archive as fallback!
        if allow_trimmed_packs && row.kind == DepKind::FontZip {
            if let Some(entry) = catalog.resolve_id(&id) {
                candidates.extend(catalog_trimmed_candidates(entry, mirrors));
            }
        }
        for origin in mirrors {
            candidates.push(CandidateSource {
                url: format!("{origin}/deps/{}", row.sha256),
                mirror_label: short_host(origin),
                expected_sha256: row.sha256.clone(),
            });
        }
        candidates.push(CandidateSource {
            url: row.url.clone(),
            mirror_label: short_host(&row.url),
            expected_sha256: row.sha256.clone(),
        });

        let accepted_hashes: Vec<&str> = candidates
            .iter()
            .map(|c| c.expected_sha256.as_str())
            .collect();

        let (font_pattern, up_to_date, existing_files) = match row.kind {
            DepKind::Tool => {
                let file_name = Path::new(&row.dest)
                    .file_name()
                    .and_then(|s| s.to_str())
                    .ok_or_else(|| {
                        KisekiError::other(format!("invalid tool dest `{}`", row.dest))
                    })?;
                let dest = vendor_bin_dir.join(file_name);
                let is_archive = tool_asset_format(&row.url) != ToolAssetFormat::RawBinary;
                let ready = if force {
                    false
                } else if is_archive {
                    let receipt = tool_receipt_path(&dest);
                    is_executable_file(&dest)
                        && fs::read_to_string(&receipt)
                            .map(|s| s.trim() == row.sha256)
                            .unwrap_or(false)
                } else {
                    is_executable_file(&dest) && sha256_file(&dest).is_ok_and(|h| h == row.sha256)
                };
                let files = if ready {
                    vec![VerifiedFile {
                        path: dest.clone(),
                        canonical_path: dest,
                    }]
                } else {
                    Vec::new()
                };
                (None, ready, files)
            }
            DepKind::FontRaw => {
                let fdir = font_dir.ok_or_else(|| {
                    KisekiError::other("could not determine user font directory for this platform")
                })?;
                let file_name = row.dest.strip_prefix("fonts/").unwrap_or(&row.dest);
                let dest = fdir.join(file_name);
                let matched = if force {
                    None
                } else {
                    find_matching_font_slot(&dest, &[row.sha256.as_str()])
                };
                let ready = matched.is_some();
                let files = matched
                    .map(|path| VerifiedFile {
                        path,
                        canonical_path: dest,
                    })
                    .into_iter()
                    .collect();
                (None, ready, files)
            }
            DepKind::FontZip => {
                let fdir = font_dir.ok_or_else(|| {
                    KisekiError::other("could not determine user font directory for this platform")
                })?;
                let pattern = manifest.font_patterns.get(&id).cloned().ok_or_else(|| {
                    KisekiError::other(format!("missing `# font` pattern metadata for `{id}`"))
                })?;
                let (ready, files) = if force {
                    (false, Vec::new())
                } else {
                    check_font_zip_receipt_any(receipts_dir, &id, &accepted_hashes, fdir)
                };
                (Some(pattern), ready, files)
            }
        };
        jobs.push(PlannedJob {
            label,
            id,
            row: row.clone(),
            candidates,
            font_pattern,
            up_to_date,
            existing_files,
        });
    }
    Ok(jobs)
}

fn validate_row_security(row: &DepRow) -> Result<()> {
    match row.kind {
        DepKind::Tool => {
            let allowed = row.dest.strip_prefix("vendor/bin/").is_some_and(|file| {
                !file.contains('/')
                    && !file.contains('\\')
                    && deps::TOOLS.iter().any(|tool| {
                        tool.installer_asset
                            && (file == tool.id || file == format!("{}.exe", tool.id))
                    })
            });
            if !allowed || row.mode != "0755" {
                return Err(KisekiError::other(format!(
                    "unexpected tool destination or mode: {} {}",
                    row.dest, row.mode
                )));
            }
        }
        DepKind::FontRaw => {
            let Some(name) = row.dest.strip_prefix("fonts/") else {
                return Err(KisekiError::other(format!(
                    "unexpected font-raw destination: {}",
                    row.dest
                )));
            };
            if row.mode != "0644" || !is_safe_font_filename(name) || !name.ends_with(".ttf") {
                return Err(KisekiError::other(format!(
                    "unsafe font-raw destination or mode: {} {}",
                    row.dest, row.mode
                )));
            }
        }
        DepKind::FontZip => {
            let Some(family) = row.dest.strip_prefix("fonts/") else {
                return Err(KisekiError::other(format!(
                    "unexpected font destination: {}",
                    row.dest
                )));
            };
            let valid_id = !family.is_empty()
                && family
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
            if row.mode != "0644" || !valid_id {
                return Err(KisekiError::other(format!(
                    "unsafe font destination or mode: {} {}",
                    row.dest, row.mode
                )));
            }
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Per-job execution: mirrored streaming download + Range resume + install
// ---------------------------------------------------------------------------

#[allow(clippy::too_many_arguments)]
fn execute_job(
    idx: usize,
    job: &PlannedJob,
    timeouts: IoTimeouts,
    agent: &ureq::Agent,
    chunk_workers: usize,
    range_chunk_size: u64,
    os: OsKind,
    vendor_bin_dir: &Path,
    vendor_root: &Path,
    font_dir: Option<&Path>,
    receipts_dir: &Path,
    job_dir: &Path,
    lang: Lang,
    progress: &Arc<Mutex<ProgressState>>,
) -> (DepItemOutcome, Vec<InstalledFontFile>) {
    let asset_path = job_dir.join("asset.part");

    let mut download_result: Option<(u64, String, String)> = None;
    let mut errors = Vec::new();

    for cand in &job.candidates {
        {
            let mut st = progress.lock().unwrap();
            st.items[idx].phase = ItemPhase::Downloading;
            st.items[idx].mirror = cand.mirror_label.clone();
            st.items[idx].downloaded = 0;
            st.items[idx].total = None;
            st.items[idx].speed_bps = 0.0;
        }
        let _ = fs::remove_file(&asset_path);
        match download_with_chunking(
            timeouts,
            agent,
            &cand.url,
            &asset_path,
            &cand.expected_sha256,
            chunk_workers,
            range_chunk_size,
            idx,
            progress,
        ) {
            Ok(bytes) => {
                download_result = Some((
                    bytes,
                    cand.mirror_label.clone(),
                    cand.expected_sha256.clone(),
                ));
                break;
            }
            Err(err) => {
                errors.push(format!("{}: {err}", cand.mirror_label));
            }
        }
    }

    let Some((downloaded_bytes, used_mirror, verified_sha256)) = download_result else {
        let msg = errors.join("; ");
        {
            let mut st = progress.lock().unwrap();
            st.items[idx].phase = ItemPhase::Failed(msg.clone());
        }
        return (
            DepItemOutcome {
                id: job.id.clone(),
                kind: job.row.kind.as_str().to_string(),
                dest: job.row.dest.clone(),
                status: "failed".to_string(),
                bytes: 0,
                mirror: None,
                files: Vec::new(),
                error: Some(msg),
            },
            Vec::new(),
        );
    };

    // Extract & install atomically.
    {
        let mut st = progress.lock().unwrap();
        st.items[idx].phase = ItemPhase::Installing;
    }

    let install_res: Result<(Vec<PathBuf>, Vec<InstalledFontFile>)> = match job.row.kind {
        DepKind::Tool => install_tool_asset(job, &asset_path, vendor_bin_dir, job_dir, os)
            .map(|files| (files, Vec::new())),
        DepKind::FontRaw => {
            let fdir = font_dir.expect("validated during planning");
            install_raw_font_asset(job, &asset_path, fdir, lang).map(|records| {
                let files = records.iter().map(|r| r.path.clone()).collect();
                (files, records)
            })
        }
        DepKind::FontZip => {
            let fdir = font_dir.expect("validated during planning");
            let pattern = job
                .font_pattern
                .as_deref()
                .expect("validated during planning");
            install_zip_font_asset(
                job,
                &asset_path,
                &verified_sha256,
                pattern,
                fdir,
                receipts_dir,
                vendor_root,
                job_dir,
                lang,
            )
            .map(|records| {
                let files = records.iter().map(|r| r.path.clone()).collect();
                (files, records)
            })
        }
    };

    match install_res {
        Ok((files, font_records)) => {
            {
                let mut st = progress.lock().unwrap();
                st.items[idx].phase = ItemPhase::Done {
                    files_count: files.len(),
                    bytes: downloaded_bytes,
                };
            }
            (
                DepItemOutcome {
                    id: job.id.clone(),
                    kind: job.row.kind.as_str().to_string(),
                    dest: job.row.dest.clone(),
                    status: "installed".to_string(),
                    bytes: downloaded_bytes,
                    mirror: Some(used_mirror),
                    files,
                    error: None,
                },
                font_records,
            )
        }
        Err(err) => {
            let msg = err.to_string();
            {
                let mut st = progress.lock().unwrap();
                st.items[idx].phase = ItemPhase::Failed(msg.clone());
            }
            (
                DepItemOutcome {
                    id: job.id.clone(),
                    kind: job.row.kind.as_str().to_string(),
                    dest: job.row.dest.clone(),
                    status: "failed".to_string(),
                    bytes: downloaded_bytes,
                    mirror: Some(used_mirror),
                    files: Vec::new(),
                    error: Some(msg),
                },
                Vec::new(),
            )
        }
    }
}

/// Downloads a candidate URL using parallel multi-Range chunks when supported
/// (to maximize throughput even under per-connection CDN throttles), falling
/// back transparently to single-stream Range-resumable download otherwise.
#[allow(clippy::too_many_arguments)]
fn download_with_chunking(
    timeouts: IoTimeouts,
    agent: &ureq::Agent,
    url: &str,
    dest_path: &Path,
    expected_sha256: &str,
    chunk_workers: usize,
    range_chunk_size: u64,
    idx: usize,
    progress: &Arc<Mutex<ProgressState>>,
) -> Result<u64> {
    stream_download_chunked_or_resume(
        timeouts,
        agent,
        url,
        dest_path,
        expected_sha256,
        chunk_workers,
        range_chunk_size,
        |ev| {
            let mut st = progress.lock().unwrap();
            let item = &mut st.items[idx];
            match ev {
                DownloadEvent::Started { offset, total } => {
                    item.phase = ItemPhase::Downloading;
                    item.downloaded = offset;
                    item.total = total;
                }
                DownloadEvent::Progress {
                    downloaded,
                    total,
                    speed_bps,
                } => {
                    item.downloaded = downloaded;
                    if total.is_some() {
                        item.total = total;
                    }
                    item.speed_bps = speed_bps;
                }
                DownloadEvent::Retrying { attempt, max } => {
                    item.phase = ItemPhase::Retrying { attempt, max };
                }
                DownloadEvent::Verifying { total } => {
                    item.phase = ItemPhase::Verifying;
                    item.total = Some(total);
                    item.downloaded = total;
                }
            }
        },
    )
}

// ---------------------------------------------------------------------------
// Extraction & atomic file installation
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ToolAssetFormat {
    RawBinary,
    Zip,
    TarGz,
}

fn tool_asset_format(url: &str) -> ToolAssetFormat {
    let path = url
        .split(['?', '#'])
        .next()
        .unwrap_or(url)
        .to_ascii_lowercase();
    if path.ends_with(".zip") {
        ToolAssetFormat::Zip
    } else if path.ends_with(".tar.gz") || path.ends_with(".tgz") {
        ToolAssetFormat::TarGz
    } else {
        ToolAssetFormat::RawBinary
    }
}

fn retry_executable_busy<T>(mut run: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    for delay_ms in [5, 10, 20, 40, 80] {
        match run() {
            Err(err) if err.kind() == io::ErrorKind::ExecutableFileBusy => {
                std::thread::sleep(Duration::from_millis(delay_ms));
            }
            result => return result,
        }
    }
    run()
}

fn install_tool_asset(
    job: &PlannedJob,
    asset_path: &Path,
    vendor_bin_dir: &Path,
    job_dir: &Path,
    os: OsKind,
) -> Result<Vec<PathBuf>> {
    let file_name = Path::new(&job.row.dest)
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(|| KisekiError::other("invalid tool filename"))?;
    let dest = vendor_bin_dir.join(file_name);
    let staged_bin = job_dir.join(file_name);
    let format = tool_asset_format(&job.row.url);

    match format {
        ToolAssetFormat::Zip => extract_tool_from_zip(asset_path, &staged_bin, file_name)?,
        ToolAssetFormat::TarGz => extract_tool_from_tar_gz(asset_path, &staged_bin, file_name)?,
        ToolAssetFormat::RawBinary => {
            fs::copy(asset_path, &staged_bin)
                .map_err(|e| KisekiError::other(format!("copy staged tool: {e}")))?;
        }
    }

    set_executable(&staged_bin)?;

    // Health check before replacing any existing live binary.
    let mut check = std::process::Command::new(&staged_bin);
    check
        .arg("--version")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    let status = retry_executable_busy(|| check.status())
        .map_err(|e| KisekiError::other(format!("failed running `{file_name} --version`: {e}")))?;
    if !status.success() {
        return Err(KisekiError::other(format!(
            "`{file_name} --version` failed with status {status}"
        )));
    }

    atomic_install_file(&staged_bin, &dest, true)?;

    if format != ToolAssetFormat::RawBinary {
        let receipt = tool_receipt_path(&dest);
        let tmp_receipt = job_dir.join(format!("{file_name}.receipt"));
        let content = format!("{}\n", job.row.sha256);
        fs::write(&tmp_receipt, content)
            .map_err(|e| KisekiError::other(format!("write `{file_name}` receipt: {e}")))?;
        let _ = atomic_install_file(&tmp_receipt, &receipt, false);
    }
    let _ = os;
    Ok(vec![dest])
}

fn archive_entry_matches_tool_bin(raw_name: &str, bin_name: &str) -> bool {
    let normalized = raw_name.replace('\\', "/");
    let mut name = normalized.as_str();
    while let Some(rest) = name.strip_prefix("./") {
        name = rest;
    }
    if has_unsafe_zip_path(name) {
        return false;
    }
    let segs: Vec<&str> = name.split('/').collect();
    if segs.last().copied() != Some(bin_name) {
        return false;
    }
    match segs.as_slice() {
        [_] => true,
        [top, _] => !matches!(
            *top,
            "completions" | "autocomplete" | "man" | "doc" | "docs" | "share" | "etc"
        ),
        ["usr", "bin", _] => true,
        [_, "usr", "bin", _] => true,
        _ => false,
    }
}

fn extract_tool_from_zip(zip_path: &Path, out_path: &Path, bin_name: &str) -> Result<()> {
    let file = File::open(zip_path)
        .map_err(|e| KisekiError::other(format!("open `{bin_name}` zip: {e}")))?;
    let mut archive = zip::ZipArchive::new(file)
        .map_err(|e| KisekiError::other(format!("invalid `{bin_name}` zip: {e}")))?;

    for i in 0..archive.len() {
        let mut entry = archive
            .by_index(i)
            .map_err(|e| KisekiError::other(format!("read zip entry {i}: {e}")))?;
        if entry.is_dir()
            || entry
                .unix_mode()
                .is_some_and(|mode| (mode & 0o170000) == 0o120000)
        {
            continue;
        }
        if archive_entry_matches_tool_bin(entry.name(), bin_name) {
            copy_bounded_entry(&mut entry, out_path, MAX_SINGLE_EXTRACTED_BYTES)?;
            return Ok(());
        }
    }
    Err(KisekiError::other(format!(
        "`{bin_name}` executable not found inside zip archive"
    )))
}

fn extract_tool_from_tar_gz(tar_gz_path: &Path, out_path: &Path, bin_name: &str) -> Result<()> {
    let file = File::open(tar_gz_path)
        .map_err(|e| KisekiError::other(format!("open `{bin_name}` tar.gz: {e}")))?;
    let decoder = flate2::read::GzDecoder::new(file);
    let mut archive = tar::Archive::new(decoder);
    let entries = archive
        .entries()
        .map_err(|e| KisekiError::other(format!("invalid `{bin_name}` tar.gz: {e}")))?;

    for entry in entries {
        let mut entry =
            entry.map_err(|e| KisekiError::other(format!("read `{bin_name}` tar entry: {e}")))?;
        if !entry.header().entry_type().is_file() {
            continue;
        }
        let Ok(path) = entry.path() else {
            continue;
        };
        let name = path.to_string_lossy();
        if archive_entry_matches_tool_bin(&name, bin_name) {
            copy_bounded_entry(&mut entry, out_path, MAX_SINGLE_EXTRACTED_BYTES)?;
            return Ok(());
        }
    }
    Err(KisekiError::other(format!(
        "`{bin_name}` executable not found inside tar.gz archive"
    )))
}

const MAX_FONT_SLOTS: usize = 32;
const STALE_FONTS_RECEIPT: &str = "stale-fonts.txt";

/// Returns the `slot`-th side-by-side sibling path for `canonical_dest` (1-indexed):
/// `.../DepartureMonoNerdFont-Regular.otf` -> `.../DepartureMonoNerdFont-Regular_1.otf`.
fn font_slot_path(canonical_dest: &Path, slot: usize) -> Option<PathBuf> {
    let parent = canonical_dest.parent()?;
    let stem = canonical_dest.file_stem()?.to_str()?;
    let ext = canonical_dest.extension()?.to_str()?;
    Some(parent.join(format!("{stem}_{slot}.{ext}")))
}

/// Lists candidate paths for a canonical font destination: `canonical_dest` first,
/// followed by side-by-side slots `<stem>_1.<ext>` .. `<stem>_N.<ext>`.
fn font_slot_candidates(canonical_dest: &Path) -> Vec<PathBuf> {
    let mut out = Vec::with_capacity(MAX_FONT_SLOTS + 1);
    out.push(canonical_dest.to_path_buf());
    for slot in 1..=MAX_FONT_SLOTS {
        if let Some(p) = font_slot_path(canonical_dest, slot) {
            out.push(p);
        }
    }
    out
}

/// Returns the first existing canonical or side-by-side slot file whose SHA-256
/// matches one of `accepted_hashes`.
fn find_matching_font_slot(canonical_dest: &Path, accepted_hashes: &[&str]) -> Option<PathBuf> {
    font_slot_candidates(canonical_dest)
        .into_iter()
        .find(|candidate| {
            candidate.is_file()
                && sha256_file(candidate).is_ok_and(|h| accepted_hashes.iter().any(|exp| *exp == h))
        })
}

fn collect_other_existing_slots(candidates: &[PathBuf], chosen: &Path) -> Vec<PathBuf> {
    candidates
        .iter()
        .filter(|cand| cand.as_path() != chosen && cand.is_file())
        .cloned()
        .collect()
}

/// Returns `true` when `err` indicates an OS-level in-use file lock on Windows
/// (`ERROR_ACCESS_DENIED` = 5, `ERROR_SHARING_VIOLATION` = 32,
/// `ERROR_LOCK_VIOLATION` = 33, or generic `PermissionDenied`).
fn is_font_lock_error(err: &io::Error) -> bool {
    err.kind() == io::ErrorKind::PermissionDenied || matches!(err.raw_os_error(), Some(5 | 32 | 33))
}

fn format_font_install_error(
    dest: &Path,
    action: &str,
    err: &io::Error,
    lang: Lang,
) -> KisekiError {
    if is_font_lock_error(err) {
        return KisekiError::other(match lang {
            Lang::Zh => format!(
                "无法写入字体 `{}`: {err}（文件或字体目录可能被浏览器、终端或 Windows 字体缓存占用，请关闭相关程序后重试 `kiseki deps install`）",
                dest.display()
            ),
            Lang::En => format!(
                "failed to write font `{}`: {err} (file or font directory may be locked by a browser, terminal, or Windows FontCache; close apps using this font and retry `kiseki deps install`)",
                dest.display()
            ),
        });
    }
    KisekiError::other(format!("{action}: {err}"))
}

/// Installs a font file to `dest`, skipping in-place replacement when `dest`
/// (or an existing Windows side-by-side slot) already holds identical bytes.
///
/// Avoiding needless delete+rename churn on unchanged fonts prevents corrupting
/// the Windows `FontCache` service when a font file is already active. When
/// replacing an in-use font on Windows fails with `ERROR_ACCESS_DENIED` (5) or
/// `ERROR_SHARING_VIOLATION` (32), transparently allocates a sibling slot file
/// (`<stem>_<N>.<ext>`, matching Windows Settings' native font replacement
/// behavior) and records the locked old file for registry switchover and
/// deferred cleanup.
fn install_font_file(src: &Path, dest: &Path, lang: Lang) -> Result<InstalledFontFile> {
    install_font_file_with(src, dest, cfg!(windows), lang, |s, d| {
        atomic_install_file_io(s, d, false)
    })
}

fn install_font_file_with<F>(
    src: &Path,
    canonical_dest: &Path,
    allow_side_by_side: bool,
    lang: Lang,
    mut try_install: F,
) -> Result<InstalledFontFile>
where
    F: FnMut(&Path, &Path) -> std::result::Result<(), (String, io::Error)>,
{
    let candidates = font_slot_candidates(canonical_dest);
    let src_len = fs::metadata(src).ok().map(|m| m.len());
    let mut cached_src_hash: Option<String> = None;

    // 1. Idempotency check: reuse canonical_dest or any existing side-by-side slot
    // with byte-identical content to avoid needless disk/FontCache churn.
    if let Some(expected_len) = src_len {
        for cand in &candidates {
            if !cand.is_file() {
                continue;
            }
            let Ok(meta) = fs::metadata(cand) else {
                continue;
            };
            if meta.len() != expected_len {
                continue;
            }
            let src_hash = match cached_src_hash.as_deref() {
                Some(h) => h,
                None => match sha256_file(src) {
                    Ok(h) => cached_src_hash.insert(h).as_str(),
                    Err(_) => break,
                },
            };
            if sha256_file(cand).is_ok_and(|h| h == src_hash) {
                let superseded = collect_other_existing_slots(&candidates, cand);
                return Ok(InstalledFontFile {
                    path: cand.clone(),
                    canonical_path: canonical_dest.to_path_buf(),
                    superseded_paths: superseded,
                    written_on_disk: false,
                    used_side_by_side_slot: false,
                });
            }
        }
    }

    // 2. Primary path: unregister any active GDI resource and replace canonical_dest.
    if canonical_dest.is_file() {
        #[cfg(windows)]
        unregister_windows_font_resource(canonical_dest);
    }
    match try_install(src, canonical_dest) {
        Ok(()) => {
            let superseded = collect_other_existing_slots(&candidates, canonical_dest);
            Ok(InstalledFontFile {
                path: canonical_dest.to_path_buf(),
                canonical_path: canonical_dest.to_path_buf(),
                superseded_paths: superseded,
                written_on_disk: true,
                used_side_by_side_slot: false,
            })
        }
        Err((action, io_err)) => {
            // 3. Windows side-by-side fallback: leave the locked file intact so
            // running apps/FontCache keep their memory-mapped pages uncorrupted,
            // and install the updated bytes into the next free `<stem>_<N>.<ext>` slot.
            if allow_side_by_side && canonical_dest.is_file() && is_font_lock_error(&io_err) {
                let mut last_err = (action, io_err);
                for slot in 1..=MAX_FONT_SLOTS {
                    let Some(slot_path) = font_slot_path(canonical_dest, slot) else {
                        break;
                    };
                    let slot_existed = slot_path.is_file();
                    if slot_existed {
                        #[cfg(windows)]
                        unregister_windows_font_resource(&slot_path);
                    }
                    match try_install(src, &slot_path) {
                        Ok(()) => {
                            let superseded = collect_other_existing_slots(&candidates, &slot_path);
                            return Ok(InstalledFontFile {
                                path: slot_path,
                                canonical_path: canonical_dest.to_path_buf(),
                                superseded_paths: superseded,
                                written_on_disk: true,
                                used_side_by_side_slot: true,
                            });
                        }
                        Err((slot_action, slot_err)) => {
                            let keep_trying = slot_existed && is_font_lock_error(&slot_err);
                            last_err = (slot_action, slot_err);
                            if !keep_trying {
                                break;
                            }
                        }
                    }
                }
                return Err(format_font_install_error(
                    canonical_dest,
                    &last_err.0,
                    &last_err.1,
                    lang,
                ));
            }
            Err(format_font_install_error(
                canonical_dest,
                &action,
                &io_err,
                lang,
            ))
        }
    }
}

fn install_raw_font_asset(
    job: &PlannedJob,
    asset_path: &Path,
    font_dir: &Path,
    lang: Lang,
) -> Result<Vec<InstalledFontFile>> {
    let name = job
        .row
        .dest
        .strip_prefix("fonts/")
        .ok_or_else(|| KisekiError::other("invalid font-raw path"))?;
    if !is_safe_font_filename(name) {
        return Err(KisekiError::other(format!("unsafe font filename `{name}`")));
    }
    let dest = font_dir.join(name);
    let installed = install_font_file(asset_path, &dest, lang)?;
    Ok(vec![installed])
}

#[allow(clippy::too_many_arguments)]
fn install_zip_font_asset(
    job: &PlannedJob,
    asset_path: &Path,
    verified_sha256: &str,
    pattern_str: &str,
    font_dir: &Path,
    receipts_dir: &Path,
    vendor_root: &Path,
    job_dir: &Path,
    lang: Lang,
) -> Result<Vec<InstalledFontFile>> {
    let regex = Regex::new(pattern_str).map_err(|e| {
        KisekiError::other(format!(
            "invalid font regex `{pattern_str}` for `{}`: {e}",
            job.id
        ))
    })?;
    let file =
        File::open(asset_path).map_err(|e| KisekiError::other(format!("open font zip: {e}")))?;
    let mut archive = zip::ZipArchive::new(file)
        .map_err(|e| KisekiError::other(format!("invalid font zip for `{}`: {e}", job.id)))?;

    let mut installed_files = Vec::new();
    let mut seen_names = BTreeSet::new();
    let mut total_extracted: u64 = 0;

    for i in 0..archive.len() {
        let mut entry = archive
            .by_index(i)
            .map_err(|e| KisekiError::other(format!("read font zip entry {i}: {e}")))?;
        if entry.is_dir() {
            continue;
        }
        let raw_name = entry.name().replace('\\', "/");
        if has_unsafe_zip_path(&raw_name) {
            continue;
        }
        let base_name = raw_name.rsplit('/').next().unwrap_or(&raw_name).to_string();

        // Preserve bundled OFL/MIT license file shipped inside trimmed font packs.
        if base_name.eq_ignore_ascii_case("LICENSE.txt")
            || base_name.eq_ignore_ascii_case("OFL.txt")
        {
            let lic_stage = job_dir.join(format!("{}-LICENSE.txt", job.id));
            if copy_bounded_entry(&mut entry, &lic_stage, MAX_LICENSE_BYTES).is_ok() {
                let lic_dest = vendor_root
                    .join("licenses")
                    .join(format!("{}-LICENSE.txt", job.id));
                let _ = atomic_install_file(&lic_stage, &lic_dest, false);
                let _ = fs::remove_file(&lic_stage);
            }
            continue;
        }

        let lower = base_name.to_ascii_lowercase();
        let is_font_ext = lower.ends_with(".ttf") || lower.ends_with(".otf");
        if !is_font_ext || !is_safe_font_filename(&base_name) || !regex.is_match(&base_name) {
            continue;
        }
        if !seen_names.insert(base_name.clone()) {
            continue;
        }

        let staged_face = job_dir.join(&base_name);
        let written_bytes =
            copy_bounded_entry(&mut entry, &staged_face, MAX_SINGLE_EXTRACTED_BYTES)?;
        if written_bytes == 0 {
            return Err(KisekiError::other(format!(
                "extracted empty font file `{base_name}` from `{}`",
                job.id
            )));
        }
        total_extracted = total_extracted.saturating_add(written_bytes);
        if total_extracted > MAX_TOTAL_EXTRACTED_BYTES {
            return Err(KisekiError::other(format!(
                "font archive `{}` exceeded max total extracted size ({MAX_TOTAL_EXTRACTED_BYTES} bytes)",
                job.id
            )));
        }

        let dest = font_dir.join(&base_name);
        let installed = install_font_file(&staged_face, &dest, lang)?;
        let _ = fs::remove_file(&staged_face);
        installed_files.push(installed);
    }

    if installed_files.is_empty() {
        return Err(KisekiError::other(format!(
            "no font files matched pattern `{pattern_str}` in `{}`",
            job.id
        )));
    }

    write_font_zip_receipt(
        receipts_dir,
        &job.id,
        verified_sha256,
        &installed_files,
        job_dir,
    )?;
    Ok(installed_files)
}

pub fn is_safe_font_filename(name: &str) -> bool {
    if name.is_empty() || name.starts_with('.') || name.contains("..") {
        return false;
    }
    name.bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.' | b' '))
}

fn tool_receipt_path(dest: &Path) -> PathBuf {
    let mut os = dest.as_os_str().to_os_string();
    os.push(".asset-sha256");
    PathBuf::from(os)
}

fn font_zip_receipt_path(receipts_dir: &Path, family_id: &str) -> PathBuf {
    receipts_dir.join(format!("font-{family_id}.asset-sha256"))
}

#[cfg(test)]
fn check_font_zip_receipt(
    receipts_dir: &Path,
    family_id: &str,
    expected_sha256: &str,
    font_dir: &Path,
) -> (bool, Vec<VerifiedFile>) {
    check_font_zip_receipt_any(receipts_dir, family_id, &[expected_sha256], font_dir)
}

fn check_font_zip_receipt_any(
    receipts_dir: &Path,
    family_id: &str,
    accepted_sha256s: &[&str],
    font_dir: &Path,
) -> (bool, Vec<VerifiedFile>) {
    let receipt_path = font_zip_receipt_path(receipts_dir, family_id);
    let Ok(raw) = fs::read_to_string(&receipt_path) else {
        return (false, Vec::new());
    };
    let mut matched_hash = false;
    let mut files = Vec::new();
    let mut canonical_name = None;
    for line in raw.lines() {
        let trimmed = line.trim();
        if let Some(hash) = trimmed.strip_prefix("sha256:") {
            let h = hash.trim();
            if accepted_sha256s.contains(&h) {
                matched_hash = true;
            }
        } else if let Some(name) = trimmed.strip_prefix("canonical:") {
            canonical_name = Some(name);
        } else if let Some(fname) = trimmed.strip_prefix("file:") {
            let fname = fname.trim();
            // Older receipts have only the actual filename. Even a numbered slot can
            // be registered by its real path without guessing another face's name.
            let canonical = canonical_name.take().unwrap_or(fname);
            if !is_safe_font_filename(fname)
                || !is_font_extension(fname)
                || !is_safe_font_filename(canonical)
                || !is_font_extension(canonical)
            {
                return (false, Vec::new());
            }
            let p = font_dir.join(fname);
            let exists_non_empty = fs::metadata(&p)
                .map(|m| m.is_file() && m.len() > 0)
                .unwrap_or(false);
            if !exists_non_empty {
                return (false, Vec::new());
            }
            let canonical_path = font_dir.join(canonical);
            if p != canonical_path && !font_slot_candidates(&canonical_path).contains(&p) {
                return (false, Vec::new());
            }
            files.push(VerifiedFile {
                path: p,
                canonical_path,
            });
        }
    }
    if matched_hash && !files.is_empty() {
        (true, files)
    } else {
        (false, Vec::new())
    }
}

fn write_font_zip_receipt(
    receipts_dir: &Path,
    family_id: &str,
    sha256: &str,
    files: &[InstalledFontFile],
    job_dir: &Path,
) -> Result<()> {
    let mut body = format!("sha256:{sha256}\n");
    for file in files {
        if file.path != file.canonical_path {
            let canonical = file
                .canonical_path
                .file_name()
                .and_then(|n| n.to_str())
                .ok_or_else(|| KisekiError::other("invalid canonical font name"))?;
            body.push_str(&format!("canonical:{canonical}\n"));
        }
        let name = file
            .path
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| KisekiError::other("invalid installed font name"))?;
        body.push_str(&format!("file:{name}\n"));
    }
    let tmp = job_dir.join(format!("font-{family_id}.receipt"));
    fs::write(&tmp, body).map_err(|e| KisekiError::other(format!("write font receipt: {e}")))?;
    let dest = font_zip_receipt_path(receipts_dir, family_id);
    atomic_install_file(&tmp, &dest, false)
}

fn font_ofl_license_name(font_id: &str) -> Option<&'static str> {
    FONT_OFL_LICENSES
        .iter()
        .find_map(|(id, name)| (*id == font_id).then_some(*name))
}

fn download_font_ofl_licenses(
    mirrors: &[String],
    dest_dir: &Path,
    font_ids: &BTreeSet<String>,
    timeouts: IoTimeouts,
    lang: Lang,
) -> Vec<String> {
    let mut warnings = Vec::new();
    for font_id in font_ids {
        let Some(name) = font_ofl_license_name(font_id) else {
            warnings.push(format!(
                "{}{font_id}",
                lang.pick(
                    "字体缺少 OFL 许可证元数据：",
                    "Font is missing OFL license metadata: ",
                )
            ));
            continue;
        };
        let dest = dest_dir.join(name);
        if dest.is_file() {
            continue;
        }
        if let Err(error) = download_ofl_license(mirrors, &dest, timeouts) {
            warnings.push(format!(
                "{}{font_id} ({name}): {error}",
                lang.pick("无法下载字体许可证：", "Could not download font license: ",)
            ));
        }
    }
    warnings
}

fn download_ofl_license(mirrors: &[String], dest: &Path, timeouts: IoTimeouts) -> Result<()> {
    let agent = timeouts.meta_agent();
    let name = dest
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| KisekiError::other("invalid OFL license filename"))?;
    for origin in mirrors {
        let url = format!("{origin}/deps/licenses/{name}");
        if let Ok(bytes) = fetch_small_bytes(&agent, &url, MAX_LICENSE_BYTES) {
            if !bytes.is_empty() {
                if let Some(parent) = dest.parent() {
                    fs::create_dir_all(parent).map_err(|error| KisekiError::io(parent, error))?;
                }
                let tmp = dest.with_extension("txt.tmp");
                fs::write(&tmp, &bytes).map_err(|error| KisekiError::io(&tmp, error))?;
                if let Err(error) = replace_file(&tmp, dest) {
                    let _ = fs::remove_file(&tmp);
                    return Err(error);
                }
                return Ok(());
            }
        }
    }
    Err(KisekiError::other("OFL license unavailable"))
}

fn fonts_for_finalization(
    os: OsKind,
    jobs: &[PlannedJob],
    mut installed: Vec<InstalledFontFile>,
) -> Vec<InstalledFontFile> {
    if os == OsKind::Windows {
        for job in jobs.iter().filter(|j| j.up_to_date && j.row.kind.is_font()) {
            installed.extend(job.existing_files.iter().map(|file| InstalledFontFile {
                path: file.path.clone(),
                canonical_path: file.canonical_path.clone(),
                superseded_paths: Vec::new(),
                written_on_disk: false,
                used_side_by_side_slot: false,
            }));
        }
    }
    installed
}

#[derive(Default)]
struct FontFinalization {
    changed: bool,
    failures: BTreeMap<PathBuf, FontRegistrationError>,
}

#[derive(Debug)]
#[cfg_attr(not(windows), allow(dead_code))]
enum FontRegistrationError {
    Activation,
    Registry(String),
}

fn record_font_failures(
    items: &mut [DepItemOutcome],
    failures: &BTreeMap<PathBuf, FontRegistrationError>,
    receipts_dir: &Path,
    lang: Lang,
) -> Vec<String> {
    let mut warnings = Vec::new();
    for item in items {
        let mut errors = Vec::new();
        let mut retry_archive = false;
        for path in &item.files {
            let Some(error) = failures.get(path) else {
                continue;
            };
            let detail = match error {
                FontRegistrationError::Activation => {
                    retry_archive = true;
                    "AddFontResourceW returned 0"
                }
                FontRegistrationError::Registry(message) => message,
            };
            errors.push(format!("{} ({detail})", path.display()));
        }
        if errors.is_empty() {
            continue;
        }
        // ZIP receipts verify the archive, but an extracted face may have been
        // damaged afterwards. Re-extract only this family on the next attempt.
        if retry_archive && item.kind == DepKind::FontZip.as_str() {
            let _ = fs::remove_file(font_zip_receipt_path(receipts_dir, &item.id));
        }
        let message = format!(
            "{} {}",
            lang.pick("字体注册失败：", "Font registration failed:"),
            errors.join(", ")
        );
        item.status = "failed".into();
        item.error = Some(message.clone());
        warnings.push(message);
    }
    warnings
}

fn finalize_platform_fonts(
    platform: &dyn Platform,
    font_dir: &Path,
    installed_files: &[InstalledFontFile],
    force_refresh: bool,
    lang: Lang,
) -> std::result::Result<FontFinalization, String> {
    match platform.os() {
        OsKind::MacOs => Ok(FontFinalization::default()),
        OsKind::Linux => {
            if platform.env_var("KISEKI_FONT_DIR").is_some() {
                // Hermetic test override: avoid polluting host fontconfig cache.
                return Ok(FontFinalization::default());
            }
            let status = std::process::Command::new("fc-cache")
                .arg("-f")
                .arg(font_dir)
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status();
            match status {
                Ok(s) if s.success() => Ok(FontFinalization {
                    changed: true,
                    ..Default::default()
                }),
                _ => Err(lang
                    .pick(
                        "无法刷新字体缓存，可手动运行 `fc-cache -f`。",
                        "Could not refresh font cache; run `fc-cache -f` manually.",
                    )
                    .to_string()),
            }
        }
        OsKind::Windows => {
            if platform.env_var("KISEKI_FONT_DIR").is_some() {
                return Ok(FontFinalization::default());
            }
            #[cfg(windows)]
            {
                Ok(register_windows_fonts(installed_files, force_refresh))
            }
            #[cfg(not(windows))]
            {
                let _ = (installed_files, force_refresh);
                Ok(FontFinalization::default())
            }
        }
    }
}

fn stale_fonts_manifest_path(receipts_dir: &Path) -> PathBuf {
    receipts_dir.join(STALE_FONTS_RECEIPT)
}

fn is_font_extension(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.ends_with(".ttf") || lower.ends_with(".otf")
}

/// Attempts best-effort deletion of previously superseded font files inside
/// `font_dir` that are neither active in this run nor referenced by Windows
/// `HKCU\...\Fonts`. Files still locked by running processes remain recorded in
/// `receipts/stale-fonts.txt` for automatic cleanup on a future run.
fn reconcile_stale_fonts(
    receipts_dir: &Path,
    font_dir: &Path,
    newly_superseded: &[PathBuf],
    active_paths: &[PathBuf],
    registered_paths_lower: &BTreeSet<String>,
) {
    let manifest_path = stale_fonts_manifest_path(receipts_dir);
    let existing_body = fs::read_to_string(&manifest_path).ok();
    let active_names_lower: BTreeSet<String> = active_paths
        .iter()
        .filter_map(|p| p.file_name().and_then(|s| s.to_str()))
        .map(|s| s.to_ascii_lowercase())
        .collect();

    let mut seen_lower: BTreeSet<String> = BTreeSet::new();
    let mut candidates: Vec<String> = Vec::new();
    let mut push_name = |raw: &str| {
        let trimmed = raw.trim();
        if trimmed.is_empty() || !is_safe_font_filename(trimmed) || !is_font_extension(trimmed) {
            return;
        }
        let low = trimmed.to_ascii_lowercase();
        if seen_lower.insert(low) {
            candidates.push(trimmed.to_string());
        }
    };

    if let Some(ref existing) = existing_body {
        for line in existing.lines() {
            push_name(line);
        }
    }
    for path in newly_superseded {
        if path.parent() == Some(font_dir) {
            if let Some(name) = path.file_name().and_then(|s| s.to_str()) {
                push_name(name);
            }
        }
    }

    if candidates.is_empty() {
        if existing_body.is_some() {
            let _ = fs::remove_file(&manifest_path);
        }
        return;
    }

    let mut remaining: Vec<String> = Vec::new();
    for name in candidates {
        let name_low = name.to_ascii_lowercase();
        if active_names_lower.contains(&name_low) {
            continue;
        }
        let full_path = font_dir.join(&name);
        let full_low = full_path.to_string_lossy().to_ascii_lowercase();
        if registered_paths_lower.contains(&full_low) {
            // Still actively referenced by HKCU\...\Fonts — never delete!
            continue;
        }
        match fs::remove_file(&full_path) {
            Ok(()) => {}
            Err(err) if err.kind() == io::ErrorKind::NotFound => {}
            Err(_) => {
                // Still locked in use (e.g. browser/FontCache); keep for next run.
                remaining.push(name);
            }
        }
    }

    if remaining.is_empty() {
        if existing_body.is_some() {
            let _ = fs::remove_file(&manifest_path);
        }
        return;
    }

    let mut new_body = String::new();
    for name in &remaining {
        new_body.push_str(name);
        new_body.push('\n');
    }
    if existing_body.as_deref() == Some(new_body.as_str()) {
        return;
    }
    if fs::create_dir_all(receipts_dir).is_err() {
        return;
    }
    let tmp = receipts_dir.join(format!(".{STALE_FONTS_RECEIPT}.tmp.{}", std::process::id()));
    if fs::write(&tmp, &new_body).is_ok() && replace_file(&tmp, &manifest_path).is_err() {
        let _ = fs::remove_file(&tmp);
    }
}

/// Pure, platform-independent plan for updating `HKCU\...\Fonts` and GDI font
/// resources without leaving duplicate registry entries or causing FontCache churn.
#[cfg_attr(not(windows), allow(dead_code))]
#[derive(Debug, Default, PartialEq, Eq)]
struct WindowsRegistryPlan {
    delete_value_names: Vec<String>,
    remove_font_paths: Vec<PathBuf>,
    register_entries: Vec<(String, PathBuf)>,
}

#[cfg_attr(not(windows), allow(dead_code))]
fn plan_windows_font_registry_ops(
    existing: &[(String, String)],
    files: &[InstalledFontFile],
    force_refresh: bool,
) -> WindowsRegistryPlan {
    let mut plan = WindowsRegistryPlan::default();
    let mut seen_deletes: BTreeSet<String> = BTreeSet::new();
    let mut seen_removes: BTreeSet<String> = BTreeSet::new();

    for entry in files {
        let path = &entry.path;
        let canonical_path = &entry.canonical_path;
        let Some(canonical_name) = canonical_path.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        let canonical_stem = canonical_path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or(canonical_name);
        let format_label = if canonical_name.to_ascii_lowercase().ends_with(".otf") {
            "OpenType"
        } else {
            "TrueType"
        };
        let display_name = format!("{canonical_stem} ({format_label})");
        let norm_path = path.to_string_lossy().to_ascii_lowercase();
        let norm_name = display_name.to_ascii_lowercase();

        let slot_norm_name = if path != canonical_path {
            path.file_stem()
                .and_then(|s| s.to_str())
                .map(|s| format!("{s} ({format_label})").to_ascii_lowercase())
        } else {
            None
        };

        let mut superseded_norm: BTreeSet<String> = entry
            .superseded_paths
            .iter()
            .map(|p| p.to_string_lossy().to_ascii_lowercase())
            .collect();
        if canonical_path != path {
            superseded_norm.insert(canonical_path.to_string_lossy().to_ascii_lowercase());
        }
        superseded_norm.remove(&norm_path);

        let matched: Vec<(&str, &str)> = existing
            .iter()
            .filter(|(n, v)| {
                let v_low = v.to_ascii_lowercase();
                let n_low = n.to_ascii_lowercase();
                v_low == norm_path
                    || superseded_norm.contains(&v_low)
                    || n_low == norm_name
                    || slot_norm_name.as_deref() == Some(n_low.as_str())
            })
            .map(|(n, v)| (n.as_str(), v.as_str()))
            .collect();

        let has_stale_reg = matched
            .iter()
            .any(|(_, v)| v.to_ascii_lowercase() != norm_path);
        let already_registered_at_path = matched
            .iter()
            .any(|(_, v)| v.to_ascii_lowercase() == norm_path);

        if entry.written_on_disk || force_refresh || has_stale_reg {
            for &(existing_name, existing_val) in &matched {
                let old_name = existing_name.to_ascii_lowercase();
                if old_name != norm_name && seen_deletes.insert(old_name) {
                    plan.delete_value_names.push(existing_name.to_string());
                }
                let val_low = existing_val.to_ascii_lowercase();
                if !existing_val.is_empty() && val_low != norm_path && seen_removes.insert(val_low)
                {
                    plan.remove_font_paths.push(PathBuf::from(existing_val));
                }
            }
            for old_path in &entry.superseded_paths {
                let old_low = old_path.to_string_lossy().to_ascii_lowercase();
                if old_low != norm_path && seen_removes.insert(old_low) {
                    plan.remove_font_paths.push(old_path.clone());
                }
            }
            if canonical_path != path {
                let can_low = canonical_path.to_string_lossy().to_ascii_lowercase();
                if seen_removes.insert(can_low) {
                    plan.remove_font_paths.push(canonical_path.clone());
                }
            }
            plan.register_entries.push((display_name, path.clone()));
        } else if !already_registered_at_path {
            // File was already byte-identical on disk but missing from HKCU Fonts.
            plan.register_entries.push((display_name, path.clone()));
        }
    }

    plan
}

/// Apply a single face's plan. Keep previous HKCU values and resources until
/// GDI accepts the replacement and its new registry value has been written.
#[cfg(any(windows, test))]
fn apply_windows_font_plan(
    plan: &WindowsRegistryPlan,
    mut activate: impl FnMut(&Path) -> i32,
    mut set_value: impl FnMut(&str, &Path) -> std::result::Result<(), String>,
    mut delete_value: impl FnMut(&str) -> std::result::Result<(), String>,
    mut remove_resource: impl FnMut(&Path),
) -> std::result::Result<bool, FontRegistrationError> {
    for (name, path) in &plan.register_entries {
        if activate(path) == 0 {
            // AddFontResourceW documents no extended error information.
            return Err(FontRegistrationError::Activation);
        }
        if let Err(err) = set_value(name, path) {
            remove_resource(path);
            return Err(FontRegistrationError::Registry(err));
        }
    }
    for name in &plan.delete_value_names {
        delete_value(name).map_err(FontRegistrationError::Registry)?;
    }
    for old_path in &plan.remove_font_paths {
        remove_resource(old_path);
    }
    Ok(!plan.register_entries.is_empty()
        || !plan.delete_value_names.is_empty()
        || !plan.remove_font_paths.is_empty())
}

fn query_windows_hkcu_font_paths(platform: &dyn Platform) -> Option<BTreeSet<String>> {
    if platform.os() != OsKind::Windows || platform.env_var("KISEKI_FONT_DIR").is_some() {
        return Some(BTreeSet::new());
    }
    #[cfg(windows)]
    {
        // A registry read failure cannot prove that an old font is safe to delete.
        let values = read_windows_hkcu_font_values().ok()?;
        Some(
            values
                .into_iter()
                .map(|(_, v)| v.to_ascii_lowercase())
                .collect(),
        )
    }
    #[cfg(not(windows))]
    {
        None
    }
}

// ---------------------------------------------------------------------------
// Windows native font registration & timezone helper (zero extra crates)
// ---------------------------------------------------------------------------

#[cfg(windows)]
fn unregister_windows_font_resource(path: &Path) {
    use std::os::windows::ffi::OsStrExt;

    #[link(name = "gdi32")]
    extern "system" {
        fn RemoveFontResourceW(name: *const u16) -> i32;
    }

    let w_path: Vec<u16> = path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    unsafe {
        let _ = RemoveFontResourceW(w_path.as_ptr());
    }
}

#[cfg(windows)]
fn enum_windows_hkcu_font_values(hkey: isize) -> io::Result<Vec<(String, String)>> {
    const REG_SZ: u32 = 1;
    const REG_EXPAND_SZ: u32 = 2;
    const ERROR_MORE_DATA: i32 = 234;
    const ERROR_NO_MORE_ITEMS: i32 = 259;

    #[link(name = "advapi32")]
    extern "system" {
        fn RegEnumValueW(
            hkey: isize,
            index: u32,
            value_name: *mut u16,
            cch_value_name: *mut u32,
            reserved: *const u32,
            value_type: *mut u32,
            data: *mut u8,
            cb_data: *mut u32,
        ) -> i32;
    }

    let mut existing: Vec<(String, String)> = Vec::new();
    let mut name_buf = vec![0u16; 512];
    let mut data_buf = vec![0u8; 2048];
    let mut enum_idx: u32 = 0;
    loop {
        let mut cch_name = name_buf.len() as u32;
        let mut cb_data = data_buf.len() as u32;
        let mut val_type: u32 = 0;
        let er = unsafe {
            RegEnumValueW(
                hkey,
                enum_idx,
                name_buf.as_mut_ptr(),
                &mut cch_name,
                std::ptr::null(),
                &mut val_type,
                data_buf.as_mut_ptr(),
                &mut cb_data,
            )
        };
        if er == ERROR_NO_MORE_ITEMS {
            break;
        }
        if er == ERROR_MORE_DATA {
            let name_size = ((cch_name as usize).saturating_add(1))
                .max(name_buf.len() * 2)
                .min(32768);
            let data_size = (cb_data as usize).max(data_buf.len() * 2).min(65536);
            if name_size == name_buf.len() && data_size == data_buf.len() {
                return Err(io::Error::from_raw_os_error(er));
            }
            name_buf.resize(name_size, 0);
            data_buf.resize(data_size, 0);
            continue;
        }
        if er != 0 {
            return Err(io::Error::from_raw_os_error(er));
        }
        if val_type == REG_SZ || val_type == REG_EXPAND_SZ {
            let name = String::from_utf16_lossy(&name_buf[..cch_name as usize]);
            let units: Vec<u16> = data_buf[..cb_data as usize]
                .chunks_exact(2)
                .map(|c| u16::from_le_bytes([c[0], c[1]]))
                .collect();
            let trimmed_len = units.iter().rposition(|&u| u != 0).map_or(0, |i| i + 1);
            let value = String::from_utf16_lossy(&units[..trimmed_len]);
            existing.push((name, value));
        }
        enum_idx += 1;
    }
    Ok(existing)
}

#[cfg(windows)]
fn read_windows_hkcu_font_values() -> io::Result<Vec<(String, String)>> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;

    const HKEY_CURRENT_USER: isize = 0x80000001u32 as i32 as isize;
    const KEY_QUERY_VALUE: u32 = 0x0001;

    #[link(name = "advapi32")]
    extern "system" {
        fn RegOpenKeyExW(
            hkey: isize,
            subkey: *const u16,
            options: u32,
            sam: u32,
            result: *mut isize,
        ) -> i32;
        fn RegCloseKey(hkey: isize) -> i32;
    }

    let subkey: Vec<u16> = OsStr::new(r"Software\Microsoft\Windows NT\CurrentVersion\Fonts")
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let mut hkey: isize = 0;
    let rc = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            0,
            KEY_QUERY_VALUE,
            &mut hkey,
        )
    };
    if rc != 0 {
        return Err(io::Error::from_raw_os_error(rc));
    }
    let values = enum_windows_hkcu_font_values(hkey);
    unsafe {
        let _ = RegCloseKey(hkey);
    }
    values
}

#[cfg(windows)]
fn register_windows_fonts(files: &[InstalledFontFile], force_refresh: bool) -> FontFinalization {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;

    const HKEY_CURRENT_USER: isize = 0x80000001u32 as i32 as isize;
    const KEY_QUERY_VALUE: u32 = 0x0001;
    const KEY_SET_VALUE: u32 = 0x0002;
    const REG_SZ: u32 = 1;
    const HWND_BROADCAST: isize = 0xffff;
    const WM_FONTCHANGE: u32 = 0x001D;
    const SMTO_ABORTIFHUNG: u32 = 0x0002;

    #[link(name = "gdi32")]
    extern "system" {
        fn AddFontResourceW(name: *const u16) -> i32;
        fn RemoveFontResourceW(name: *const u16) -> i32;
    }
    #[link(name = "user32")]
    extern "system" {
        fn SendMessageTimeoutW(
            hwnd: isize,
            msg: u32,
            wparam: usize,
            lparam: isize,
            flags: u32,
            timeout: u32,
            result: *mut usize,
        ) -> isize;
    }
    #[link(name = "advapi32")]
    extern "system" {
        fn RegCreateKeyExW(
            hkey: isize,
            subkey: *const u16,
            reserved: u32,
            class: *const u16,
            options: u32,
            sam: u32,
            sec: *const std::ffi::c_void,
            result: *mut isize,
            disposition: *mut u32,
        ) -> i32;
        fn RegDeleteValueW(hkey: isize, value_name: *const u16) -> i32;
        fn RegSetValueExW(
            hkey: isize,
            value_name: *const u16,
            reserved: u32,
            value_type: u32,
            data: *const u8,
            cb_data: u32,
        ) -> i32;
        fn RegCloseKey(hkey: isize) -> i32;
    }

    fn wide(s: &OsStr) -> Vec<u16> {
        s.encode_wide().chain(std::iter::once(0)).collect()
    }

    fn broadcast_font_change() {
        let mut ignored: usize = 0;
        unsafe {
            let _ = SendMessageTimeoutW(
                HWND_BROADCAST,
                WM_FONTCHANGE,
                0,
                0,
                SMTO_ABORTIFHUNG,
                1000,
                &mut ignored,
            );
        }
    }

    let subkey = wide(OsStr::new(
        r"Software\Microsoft\Windows NT\CurrentVersion\Fonts",
    ));
    let mut hkey: isize = 0;
    let mut disp: u32 = 0;
    // RegCreateKeyExW opens the key if it exists without clearing existing values.
    let rc = unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            0,
            std::ptr::null(),
            0,
            KEY_QUERY_VALUE | KEY_SET_VALUE,
            std::ptr::null(),
            &mut hkey,
            &mut disp,
        )
    };
    let mut result = FontFinalization::default();
    if rc != 0 {
        let error = format!("RegCreateKeyExW: {}", io::Error::from_raw_os_error(rc));
        for file in files {
            result.failures.insert(
                file.path.clone(),
                FontRegistrationError::Registry(error.clone()),
            );
        }
        return result;
    }

    let existing = match enum_windows_hkcu_font_values(hkey) {
        Ok(entries) => entries,
        Err(err) => {
            unsafe {
                RegCloseKey(hkey);
            }
            for file in files {
                let error = FontRegistrationError::Registry(format!("RegEnumValueW: {err}"));
                result.failures.insert(file.path.clone(), error);
            }
            return result;
        }
    };
    for file in files {
        let plan =
            plan_windows_font_registry_ops(&existing, std::slice::from_ref(file), force_refresh);
        let applied = apply_windows_font_plan(
            &plan,
            |path| unsafe { AddFontResourceW(wide(path.as_os_str()).as_ptr()) },
            |name, path| {
                let name = wide(OsStr::new(name));
                let path = wide(path.as_os_str());
                let rc = unsafe {
                    RegSetValueExW(
                        hkey,
                        name.as_ptr(),
                        0,
                        REG_SZ,
                        path.as_ptr().cast(),
                        (path.len() * 2) as u32,
                    )
                };
                if rc == 0 {
                    Ok(())
                } else {
                    Err(format!(
                        "RegSetValueExW: {}",
                        io::Error::from_raw_os_error(rc)
                    ))
                }
            },
            |name| {
                let rc = unsafe { RegDeleteValueW(hkey, wide(OsStr::new(name)).as_ptr()) };
                // Another installer may already have removed this alias.
                if rc == 0 || rc == 2 {
                    Ok(())
                } else {
                    Err(format!(
                        "RegDeleteValueW: {}",
                        io::Error::from_raw_os_error(rc)
                    ))
                }
            },
            |path| unsafe {
                RemoveFontResourceW(wide(path.as_os_str()).as_ptr());
            },
        );
        match applied {
            Ok(changed) => result.changed |= changed,
            Err(error) => {
                result.failures.insert(file.path.clone(), error);
            }
        }
    }
    unsafe {
        RegCloseKey(hkey);
    }
    if result.changed {
        broadcast_font_change();
    }
    result
}

// ---------------------------------------------------------------------------
// Live multi-line progress bar UI (zero Nerd Font dependency)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
enum ItemPhase {
    Queued,
    Downloading,
    Retrying { attempt: usize, max: usize },
    Verifying,
    Installing,
    UpToDate,
    Done { files_count: usize, bytes: u64 },
    Failed(String),
}

#[derive(Debug, Clone)]
struct ItemProgress {
    label: String,
    kind: DepKind,
    phase: ItemPhase,
    downloaded: u64,
    total: Option<u64>,
    speed_bps: f64,
    mirror: String,
}

#[derive(Debug)]
struct ProgressState {
    started: Instant,
    items: Vec<ItemProgress>,
}

impl ProgressState {
    fn new(jobs: &[PlannedJob]) -> Self {
        let items = jobs
            .iter()
            .map(|job| ItemProgress {
                label: job.label.clone(),
                kind: job.row.kind,
                phase: ItemPhase::Queued,
                downloaded: 0,
                total: None,
                speed_bps: 0.0,
                mirror: String::new(),
            })
            .collect();
        Self {
            started: Instant::now(),
            items,
        }
    }
}

struct LiveRenderer {
    color: bool,
    lang: Lang,
    frame: usize,
    rendered_lines: usize,
    cursor_hidden: bool,
}

impl LiveRenderer {
    fn new(color: bool, lang: Lang) -> Self {
        Self {
            color,
            lang,
            frame: 0,
            rendered_lines: 0,
            cursor_hidden: false,
        }
    }

    fn render(&mut self, state: &ProgressState, is_final: bool) {
        let term_width = crossterm::terminal::size()
            .map(|(w, _)| w as usize)
            .unwrap_or(80)
            .max(40);
        let max_cols = term_width.saturating_sub(1);

        let lines = format_progress_frame(
            state, self.frame, term_width, self.color, is_final, self.lang,
        );
        self.frame = self.frame.wrapping_add(1);

        // Hide cursor only during the sub-millisecond frame rewrite and restore
        // it immediately in the same flush so Ctrl+C (SIGINT) can never strand
        // the user's terminal with a permanently invisible cursor.
        let mut stderr = io::stderr().lock();
        let _ = write!(stderr, "\x1b[?25l");
        if self.rendered_lines > 0 {
            let _ = write!(stderr, "\x1b[{}A", self.rendered_lines);
        }
        for line in &lines {
            let clamped = crate::release_net::truncate_ansi_to_width(line, max_cols);
            let _ = write!(stderr, "\r\x1b[2K{clamped}\n");
        }
        let _ = write!(stderr, "\x1b[?25h");
        let _ = stderr.flush();
        self.cursor_hidden = false;
        self.rendered_lines = lines.len();
    }
}

impl Drop for LiveRenderer {
    fn drop(&mut self) {
        if self.cursor_hidden {
            let mut stderr = io::stderr().lock();
            let _ = write!(stderr, "\x1b[?25h");
            let _ = stderr.flush();
            self.cursor_hidden = false;
        }
    }
}

fn format_progress_frame(
    state: &ProgressState,
    frame: usize,
    width: usize,
    color: bool,
    is_final: bool,
    lang: Lang,
) -> Vec<String> {
    let spinner = SPINNER[frame % SPINNER.len()];
    let bar_width: usize = if width >= 96 {
        16
    } else if width >= 76 {
        10
    } else {
        8
    };
    let label_width: usize = if width >= 76 { 24 } else { 18 };
    let show_mirror = width >= 108;

    let mut lines = Vec::with_capacity(state.items.len() + 2);

    for item in &state.items {
        let label = truncate_ascii_or_chars(&item.label, label_width);
        let padded_label = format!("{label:<label_width$}");
        let line = match &item.phase {
            ItemPhase::Queued => {
                format!(
                    "  {} {}  {}",
                    paint(color, "2", "○"),
                    paint(color, "2", &padded_label),
                    paint(color, "2", lang.pick("等待中…", "queued…"))
                )
            }
            ItemPhase::Downloading => {
                let icon = paint(color, "1;36", spinner);
                let progress_text = match item.total {
                    Some(total) if total > 0 => {
                        let ratio = (item.downloaded as f64 / total as f64).clamp(0.0, 1.0);
                        let pct = (ratio * 100.0).round() as u32;
                        let bar = render_bar(ratio, bar_width, color);
                        format!(
                            "{bar} {:>3}% {:>8}/{:<8}",
                            pct,
                            format_bytes(item.downloaded),
                            format_bytes(total)
                        )
                    }
                    _ => {
                        let bar = render_indeterminate_bar(frame, bar_width, color);
                        format!("{bar}  --- {:>8}", format_bytes(item.downloaded))
                    }
                };
                let speed = if item.speed_bps >= 1.0 {
                    format!(" {:>9}", format_speed(item.speed_bps))
                } else {
                    String::new()
                };
                let mirror = if show_mirror && !item.mirror.is_empty() {
                    format!(" {}", paint(color, "2", &item.mirror))
                } else {
                    String::new()
                };
                format!("  {icon} {padded_label} {progress_text}{speed}{mirror}")
            }
            ItemPhase::Retrying { attempt, max } => {
                let icon = paint(color, "1;33", spinner);
                let bar = match item.total {
                    Some(total) if total > 0 => render_bar(
                        (item.downloaded as f64 / total as f64).clamp(0.0, 1.0),
                        bar_width,
                        color,
                    ),
                    _ => render_indeterminate_bar(frame, bar_width, color),
                };
                let retry_msg = match lang {
                    Lang::Zh => format!("断点续传 ({attempt}/{max})…"),
                    Lang::En => format!("resuming ({attempt}/{max})…"),
                };
                format!(
                    "  {icon} {padded_label}  {bar}  {}",
                    paint(color, "1;33", &retry_msg)
                )
            }
            ItemPhase::Verifying => {
                let icon = paint(color, "1;36", spinner);
                let bar = render_bar(1.0, bar_width, color);
                format!(
                    "  {icon} {padded_label}  {bar}  {}",
                    paint(
                        color,
                        "1;36",
                        lang.pick("校验 SHA-256…", "verifying SHA-256…")
                    )
                )
            }
            ItemPhase::Installing => {
                let icon = paint(color, "1;36", spinner);
                let bar = render_bar(1.0, bar_width, color);
                let verb = if item.kind == DepKind::FontZip {
                    lang.pick("解压安装字体…", "extracting fonts…")
                } else {
                    lang.pick("安装中…", "installing…")
                };
                format!(
                    "  {icon} {padded_label}  {bar}  {}",
                    paint(color, "1;36", verb)
                )
            }
            ItemPhase::UpToDate => {
                format!(
                    "  {} {}  {}",
                    paint(color, "1;32", "✓"),
                    padded_label,
                    paint(color, "2", lang.pick("已就绪（跳过）", "ready (skipped)"))
                )
            }
            ItemPhase::Done { files_count, bytes } => {
                let detail = if item.kind == DepKind::FontZip && *files_count > 1 {
                    match lang {
                        Lang::Zh => {
                            format!("已安装 ({files_count} 个字重 · {})", format_bytes(*bytes))
                        }
                        Lang::En => format!(
                            "installed ({files_count} weights · {})",
                            format_bytes(*bytes)
                        ),
                    }
                } else {
                    match lang {
                        Lang::Zh => format!("已安装 ({})", format_bytes(*bytes)),
                        Lang::En => format!("installed ({})", format_bytes(*bytes)),
                    }
                };
                format!(
                    "  {} {}  {}",
                    paint(color, "1;32", "✓"),
                    padded_label,
                    paint(color, "32", &detail)
                )
            }
            ItemPhase::Failed(err) => {
                let short_err =
                    truncate_ascii_or_chars(err, width.saturating_sub(label_width + 14).max(16));
                let fail_msg = match lang {
                    Lang::Zh => format!("失败: {short_err}"),
                    Lang::En => format!("failed: {short_err}"),
                };
                format!(
                    "  {} {}  {}",
                    paint(color, "1;31", "✗"),
                    padded_label,
                    paint(color, "1;31", &fail_msg)
                )
            }
        };
        lines.push(line);
    }

    // Aggregate footer line.
    let total_items = state.items.len();
    let done_items = state
        .items
        .iter()
        .filter(|i| {
            matches!(
                i.phase,
                ItemPhase::Done { .. } | ItemPhase::UpToDate | ItemPhase::Failed(_)
            )
        })
        .count();
    let failed_items = state
        .items
        .iter()
        .filter(|i| matches!(i.phase, ItemPhase::Failed(_)))
        .count();
    let active_items = state
        .items
        .iter()
        .filter(|i| !matches!(i.phase, ItemPhase::UpToDate))
        .collect::<Vec<_>>();

    let total_downloaded: u64 = active_items
        .iter()
        .map(|i| match i.phase {
            ItemPhase::Done { bytes, .. } => bytes,
            _ => i.downloaded,
        })
        .sum();
    let known_total: u64 = active_items
        .iter()
        .filter_map(|i| match i.phase {
            ItemPhase::Done { bytes, .. } => Some(bytes),
            _ => i.total,
        })
        .sum();
    let all_totals_known = !active_items.is_empty()
        && active_items.iter().all(|i| {
            matches!(i.phase, ItemPhase::Done { .. } | ItemPhase::Failed(_)) || i.total.is_some()
        });
    let agg_speed: f64 = active_items
        .iter()
        .filter(|i| matches!(i.phase, ItemPhase::Downloading))
        .map(|i| i.speed_bps)
        .sum();

    let sep_len = width.min(72).saturating_sub(2);
    lines.push(format!("  {}", paint(color, "2", &"─".repeat(sep_len))));

    let elapsed = state.started.elapsed().as_secs_f64();
    if is_final {
        let installed = state
            .items
            .iter()
            .filter(|i| matches!(i.phase, ItemPhase::Done { .. }))
            .count();
        let skipped = state
            .items
            .iter()
            .filter(|i| matches!(i.phase, ItemPhase::UpToDate))
            .count();
        let badge = if failed_items == 0 {
            paint(color, "1;32", "✓")
        } else {
            paint(color, "1;33", "!")
        };
        lines.push(match lang {
            Lang::Zh => format!(
                "  {badge} 完成: {installed} 新安装 · {skipped} 已就绪 · {failed_items} 失败 · 共下载 {} · 用时 {elapsed:.1}s",
                format_bytes(total_downloaded)
            ),
            Lang::En => format!(
                "  {badge} Done: {installed} installed · {skipped} ready · {failed_items} failed · {} downloaded · {elapsed:.1}s",
                format_bytes(total_downloaded)
            ),
        });
    } else {
        let ratio = if all_totals_known && known_total > 0 {
            (total_downloaded as f64 / known_total as f64).clamp(0.0, 1.0)
        } else if total_items > 0 {
            (done_items as f64 / total_items as f64).clamp(0.0, 1.0)
        } else {
            1.0
        };
        let pct = (ratio * 100.0).round() as u32;
        let bar = render_bar(ratio, bar_width, color);
        let bytes_part = if known_total > 0 {
            format!(
                "{} / {}",
                format_bytes(total_downloaded),
                format_bytes(known_total)
            )
        } else {
            format_bytes(total_downloaded)
        };
        let eta_part = if all_totals_known && known_total > total_downloaded && agg_speed > 1024.0 {
            let secs = ((known_total - total_downloaded) as f64 / agg_speed).ceil() as u64;
            format!(" · ETA {}", format_eta(secs))
        } else {
            String::new()
        };
        let speed_part = if agg_speed >= 1.0 {
            format!(" · {}", format_speed(agg_speed))
        } else {
            String::new()
        };
        lines.push(match lang {
            Lang::Zh => format!(
                "  总进度  {bar} {:>3}%  ·  {bytes_part}{speed_part}{eta_part}  ·  {done_items}/{total_items}",
                pct
            ),
            Lang::En => format!(
                "  Total   {bar} {:>3}%  ·  {bytes_part}{speed_part}{eta_part}  ·  {done_items}/{total_items}",
                pct
            ),
        });
    }

    lines
}

fn truncate_ascii_or_chars(s: &str, max_chars: usize) -> String {
    let count = s.chars().count();
    if count <= max_chars {
        return s.to_string();
    }
    if max_chars <= 1 {
        return "…".to_string();
    }
    let mut out: String = s.chars().take(max_chars - 1).collect();
    out.push('…');
    out
}

// ---------------------------------------------------------------------------
// Unit tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use kiseki_platform::MockPlatform;

    #[test]
    fn every_bundled_font_has_an_ofl_license_mapping() {
        for font in deps::FONTS {
            assert!(
                font_ofl_license_name(font.id).is_some(),
                "missing OFL license mapping for {}",
                font.id
            );
        }
    }

    #[test]
    fn parses_deps_tsv_metadata_and_rows() {
        let sha = "a".repeat(64);
        let tsv = format!(
            "# kind\tplatform\turl\tsha256\tdest\tmode\n\
             # font-dir\tmacos\t~/Library/Fonts\n\
             # font-dir\tlinux\t~/.local/share/fonts/kiseki\n\
             # font\tmaple-mono-nf-cn\t-(Regular|Medium|Bold|Italic)\\.ttf$\n\
             tool\tdarwin-arm64\thttps://example.test/omp\t{sha}\tvendor/bin/oh-my-posh\t0755\n\
             font-raw\tdarwin-arm64\thttps://example.test/jb.ttf\t{sha}\tfonts/JetBrainsMonoNerdFont-Regular.ttf\t0644\n\
             font\tdarwin-arm64\thttps://example.test/maple.zip\t{sha}\tfonts/maple-mono-nf-cn\t0644\n"
        );
        let parsed = parse_deps_tsv(&tsv).unwrap();
        assert_eq!(
            parsed.font_dirs.get("macos").map(String::as_str),
            Some("~/Library/Fonts")
        );
        assert_eq!(
            parsed
                .font_patterns
                .get("maple-mono-nf-cn")
                .map(String::as_str),
            Some("-(Regular|Medium|Bold|Italic)\\.ttf$")
        );
        assert_eq!(parsed.rows.len(), 3);
        assert_eq!(catalog_id_for_row(&parsed.rows[0]), "oh-my-posh");
        assert_eq!(catalog_id_for_row(&parsed.rows[1]), "jetbrains-mono-nf");
        assert_eq!(catalog_id_for_row(&parsed.rows[2]), "maple-mono-nf-cn");
    }

    #[test]
    fn rejects_malformed_deps_tsv_rows() {
        let bad_cols = "tool\tdarwin-arm64\tonly-three\n";
        assert!(parse_deps_tsv(bad_cols).is_err());

        let bad_sha = "tool\tdarwin-arm64\thttps://x\tnot-a-sha\tvendor/bin/oh-my-posh\t0755\n";
        assert!(parse_deps_tsv(bad_sha).is_err());

        let bad_kind = format!(
            "weird\tdarwin-arm64\thttps://x\t{}\tvendor/bin/oh-my-posh\t0755\n",
            "0".repeat(64)
        );
        assert!(parse_deps_tsv(&bad_kind).is_err());
    }

    #[test]
    fn mirror_origin_ordering_and_loopback_isolation() {
        let dir = tempfile::tempdir().unwrap();
        let platform = MockPlatform::new(dir.path());

        let cn = build_mirror_origins(None, Some("cn"), &platform);
        assert_eq!(cn, vec![CN_ORIGIN, GLOBAL_ORIGIN]);

        let global = build_mirror_origins(None, Some("global"), &platform);
        assert_eq!(global, vec![GLOBAL_ORIGIN, CN_ORIGIN]);

        let custom = build_mirror_origins(
            Some("https://mirror.example.com/releases/"),
            Some("global"),
            &platform,
        );
        assert_eq!(
            custom,
            vec!["https://mirror.example.com", GLOBAL_ORIGIN, CN_ORIGIN]
        );

        let local = build_mirror_origins(
            Some("http://127.0.0.1:9001/,http://127.0.0.1:9002/releases"),
            Some("cn"),
            &platform,
        );
        assert_eq!(
            local,
            vec!["http://127.0.0.1:9001", "http://127.0.0.1:9002"]
        );
    }

    #[test]
    fn rejects_zip_slip_and_unsafe_font_names() {
        assert!(has_unsafe_zip_path("../evil.ttf"));
        assert!(has_unsafe_zip_path("foo/../../evil.ttf"));
        assert!(has_unsafe_zip_path("/etc/passwd"));
        assert!(has_unsafe_zip_path("font*.ttf"));
        assert!(has_unsafe_zip_path("C:evil.ttf"));
        assert!(!has_unsafe_zip_path("nested/MapleMono-NF-CN-Regular.ttf"));

        assert!(!is_safe_font_filename(".hidden.ttf"));
        assert!(!is_safe_font_filename("a..b.ttf"));
        assert!(!is_safe_font_filename("a/b.ttf"));
        assert!(is_safe_font_filename("MapleMono-NF-CN-Regular.ttf"));
    }

    #[test]
    fn validates_security_whitelist_on_rows() {
        let sha = "b".repeat(64);
        for allowed_dest in [
            "vendor/bin/oh-my-posh",
            "vendor/bin/fastfetch",
            "vendor/bin/bat",
            "vendor/bin/bat.exe",
            "vendor/bin/fzf",
            "vendor/bin/fzf.exe",
            "vendor/bin/zoxide",
            "vendor/bin/zoxide.exe",
        ] {
            let ok_tool = DepRow {
                kind: DepKind::Tool,
                platform: "darwin-arm64".into(),
                url: "https://example.test/tool.tar.gz".into(),
                sha256: sha.clone(),
                dest: allowed_dest.into(),
                mode: "0755".into(),
            };
            assert!(
                validate_row_security(&ok_tool).is_ok(),
                "{allowed_dest} should be accepted"
            );
        }

        for rejected_dest in ["vendor/bin/rm", "vendor/bin/eza", "vendor/bin/../bat"] {
            let evil_tool = DepRow {
                kind: DepKind::Tool,
                platform: "darwin-arm64".into(),
                url: "https://example.test/x".into(),
                sha256: sha.clone(),
                dest: rejected_dest.into(),
                mode: "0755".into(),
            };
            assert!(
                validate_row_security(&evil_tool).is_err(),
                "{rejected_dest} should be rejected"
            );
        }

        let evil_font = DepRow {
            kind: DepKind::FontRaw,
            platform: "darwin-arm64".into(),
            url: "https://example.test/x".into(),
            sha256: sha,
            dest: "fonts/../../etc/passwd.ttf".into(),
            mode: "0644".into(),
        };
        assert!(validate_row_security(&evil_font).is_err());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn tool_probe_recovers_when_the_last_writer_closes() {
        let dir = tempfile::tempdir().unwrap();
        let tool = dir.path().join("tool");
        fs::write(&tool, "#!/bin/sh\nexit 7\n").unwrap();
        set_executable(&tool).unwrap();
        let mut writer = Some(File::options().write(true).open(&tool).unwrap());
        let mut executions = 0;
        let status = retry_executable_busy(|| {
            let result = std::process::Command::new(&tool).arg("--version").status();
            if writer.take().is_some() {
                assert_eq!(
                    result.as_ref().unwrap_err().kind(),
                    io::ErrorKind::ExecutableFileBusy
                );
            }
            if result.is_ok() {
                executions += 1;
            }
            result
        })
        .unwrap();
        assert_eq!(executions, 1);
        assert_eq!(status.code(), Some(7));
    }

    #[test]
    fn tool_probe_bounds_busy_retries_and_propagates_other_errors_immediately() {
        for (kind, expected) in [
            (io::ErrorKind::ExecutableFileBusy, 6),
            (io::ErrorKind::PermissionDenied, 1),
            (io::ErrorKind::NotFound, 1),
        ] {
            let mut attempts = 0;
            let err = retry_executable_busy::<()>(|| {
                attempts += 1;
                assert!(attempts <= expected);
                Err(kind.into())
            })
            .unwrap_err();
            assert_eq!(attempts, expected);
            assert_eq!(err.kind(), kind);
        }
    }

    #[test]
    fn detects_tool_archive_format_and_matches_expected_binary_paths() {
        assert_eq!(
            tool_asset_format("https://example.test/posh-darwin-arm64"),
            ToolAssetFormat::RawBinary
        );
        assert_eq!(
            tool_asset_format("https://example.test/fastfetch-macos-universal.zip"),
            ToolAssetFormat::Zip
        );
        assert_eq!(
            tool_asset_format("https://example.test/bat-v0.27.0-aarch64-apple-darwin.tar.gz?x=1"),
            ToolAssetFormat::TarGz
        );
        assert_eq!(
            tool_asset_format("https://example.test/fzf.tgz"),
            ToolAssetFormat::TarGz
        );

        assert!(archive_entry_matches_tool_bin(
            "bat-v0.27.0-aarch64-apple-darwin/bat",
            "bat"
        ));
        assert!(archive_entry_matches_tool_bin(
            "bat-v0.27.0-x86_64-pc-windows-msvc/bat.exe",
            "bat.exe"
        ));
        assert!(archive_entry_matches_tool_bin("./fzf", "fzf"));
        assert!(archive_entry_matches_tool_bin("fzf.exe", "fzf.exe"));
        assert!(archive_entry_matches_tool_bin("zoxide", "zoxide"));
        assert!(archive_entry_matches_tool_bin("zoxide.exe", "zoxide.exe"));
        assert!(archive_entry_matches_tool_bin(
            "fastfetch-macos-universal/usr/bin/fastfetch",
            "fastfetch"
        ));
        assert!(archive_entry_matches_tool_bin(
            "usr/bin/fastfetch",
            "fastfetch"
        ));

        assert!(!archive_entry_matches_tool_bin("../bat", "bat"));
        assert!(!archive_entry_matches_tool_bin("/usr/bin/bat", "bat"));
        assert!(!archive_entry_matches_tool_bin("completions/bat", "bat"));
        assert!(!archive_entry_matches_tool_bin("autocomplete/bat", "bat"));
        assert!(!archive_entry_matches_tool_bin("man/zoxide", "zoxide"));
        assert!(!archive_entry_matches_tool_bin(
            "bat-v0.27.0-aarch64-apple-darwin/bat.1",
            "bat"
        ));
        assert!(!archive_entry_matches_tool_bin(
            "deep/nested/dir/bat",
            "bat"
        ));
    }

    #[test]
    fn checksum_lookup_handles_binary_star_and_plain_format() {
        let h1 = "1".repeat(64);
        let h2 = "2".repeat(64);
        let body =
            format!("{h1}  kiseki-v2.0.0-beta.1-aarch64-apple-darwin.tar.gz\n{h2} *deps.tsv\n");
        assert_eq!(
            lookup_release_checksum(&body, "deps.tsv").as_deref(),
            Some(h2.as_str())
        );
        assert_eq!(lookup_release_checksum(&body, "missing.txt"), None);
    }

    #[test]
    fn progress_formatting_and_helpers_are_stable() {
        assert_eq!(format_bytes(512), "512 B");
        assert_eq!(format_bytes(1536), "1.5 KB");
        assert_eq!(format_bytes(159 * 1024 * 1024), "159.0 MB");
        assert_eq!(format_speed(2.5 * 1024.0 * 1024.0), "2.5 MB/s");
        assert_eq!(format_eta(42), "42s");
        assert_eq!(format_eta(125), "2m05s");

        let sha = "c".repeat(64);
        let jobs = vec![PlannedJob {
            label: "maple-mono-nf-cn".into(),
            id: "maple-mono-nf-cn".into(),
            row: DepRow {
                kind: DepKind::FontZip,
                platform: "darwin-arm64".into(),
                url: "https://example.test/m.zip".into(),
                sha256: sha,
                dest: "fonts/maple-mono-nf-cn".into(),
                mode: "0644".into(),
            },
            candidates: Vec::new(),
            font_pattern: Some(r"\.ttf$".into()),
            up_to_date: false,
            existing_files: Vec::new(),
        }];
        let mut st = ProgressState::new(&jobs);
        st.items[0].phase = ItemPhase::Downloading;
        st.items[0].downloaded = 50 * 1024 * 1024;
        st.items[0].total = Some(100 * 1024 * 1024);
        st.items[0].speed_bps = 10.0 * 1024.0 * 1024.0;
        st.items[0].mirror = "kiseki-dl.nerv-base.com".into();

        let lines = format_progress_frame(&st, 0, 110, false, false, Lang::Zh);
        assert_eq!(lines.len(), 3);
        assert!(lines[0].contains("maple-mono-nf-cn"));
        assert!(lines[0].contains("50%"));
        assert!(lines[0].contains("10.0 MB/s"));
        assert!(lines[2].contains("ETA 5s"));
    }

    #[test]
    fn zip_font_receipt_requires_both_hash_and_non_empty_files() {
        let dir = tempfile::tempdir().unwrap();
        let font_dir = dir.path().join("fonts");
        let receipts_dir = dir.path().join("receipts");
        let job_dir = dir.path().join("job");
        fs::create_dir_all(&font_dir).unwrap();
        fs::create_dir_all(&job_dir).unwrap();

        let sha = "d".repeat(64);
        fs::write(font_dir.join("Face-Regular.ttf"), b"fake-ttf").unwrap();
        write_font_zip_receipt(
            &receipts_dir,
            "maple-mono-nf-cn",
            &sha,
            &[InstalledFontFile {
                path: font_dir.join("Face-Regular.ttf"),
                canonical_path: font_dir.join("Face-Regular.ttf"),
                superseded_paths: vec![],
                written_on_disk: true,
                used_side_by_side_slot: false,
            }],
            &job_dir,
        )
        .unwrap();

        let (ok, files) =
            check_font_zip_receipt(&receipts_dir, "maple-mono-nf-cn", &sha, &font_dir);
        assert!(ok);
        assert_eq!(files.len(), 1);

        // Hash change invalidates receipt.
        let (ok2, _) = check_font_zip_receipt(
            &receipts_dir,
            "maple-mono-nf-cn",
            &"e".repeat(64),
            &font_dir,
        );
        assert!(!ok2);

        // Missing font file invalidates receipt (auto-heals on rerun!).
        fs::remove_file(font_dir.join("Face-Regular.ttf")).unwrap();
        let (ok3, _) = check_font_zip_receipt(&receipts_dir, "maple-mono-nf-cn", &sha, &font_dir);
        assert!(!ok3);
    }

    #[test]
    fn install_font_file_skips_identical_bytes_and_updates_on_change() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("src.ttf");
        let dest = dir.path().join("fonts").join("Face-Regular.ttf");

        fs::write(&src, b"font-bytes-v1").unwrap();
        let r1 = install_font_file(&src, &dest, Lang::En).unwrap();
        assert!(r1.written_on_disk);
        assert_eq!(r1.path, dest);
        assert_eq!(r1.canonical_path, dest);
        assert!(!r1.used_side_by_side_slot);
        assert_eq!(fs::read(&dest).unwrap(), b"font-bytes-v1");

        // Re-installing byte-identical content skips the overwrite.
        let r2 = install_font_file(&src, &dest, Lang::En).unwrap();
        assert!(!r2.written_on_disk);
        assert_eq!(r2.path, dest);

        // Updated font bytes replace the destination cleanly.
        fs::write(&src, b"font-bytes-v2-updated").unwrap();
        let r3 = install_font_file(&src, &dest, Lang::En).unwrap();
        assert!(r3.written_on_disk);
        assert_eq!(r3.path, dest);
        assert!(!r3.used_side_by_side_slot);
        assert_eq!(fs::read(&dest).unwrap(), b"font-bytes-v2-updated");
    }

    #[test]
    fn install_font_file_falls_back_to_side_by_side_slot_when_locked() {
        let dir = tempfile::tempdir().unwrap();
        let font_dir = dir.path().join("fonts");
        fs::create_dir_all(&font_dir).unwrap();
        let canonical = font_dir.join("DepartureMonoNerdFont-Regular.otf");
        let slot1 = font_dir.join("DepartureMonoNerdFont-Regular_1.otf");
        let slot2 = font_dir.join("DepartureMonoNerdFont-Regular_2.otf");
        let src = dir.path().join("src.otf");

        // Pre-existing v1 font on disk.
        fs::write(&canonical, b"OLD-DEPARTURE-V1").unwrap();

        // Simulate Windows os error 5 (ERROR_ACCESS_DENIED) locking `canonical`.
        fs::write(&src, b"NEW-DEPARTURE-V2").unwrap();
        let r_v2 = install_font_file_with(&src, &canonical, true, Lang::Zh, |s, d| {
            if d == canonical {
                return Err((
                    format!("replace `{}`", d.display()),
                    io::Error::new(io::ErrorKind::PermissionDenied, "access denied"),
                ));
            }
            atomic_install_file_io(s, d, false)
        })
        .unwrap();
        assert!(r_v2.written_on_disk);
        assert!(r_v2.used_side_by_side_slot);
        assert_eq!(r_v2.path, slot1);
        assert_eq!(r_v2.canonical_path, canonical);
        assert_eq!(r_v2.superseded_paths, vec![canonical.clone()]);
        assert_eq!(fs::read(&canonical).unwrap(), b"OLD-DEPARTURE-V1");
        assert_eq!(fs::read(&slot1).unwrap(), b"NEW-DEPARTURE-V2");

        // Re-running with v2 while `canonical` is still locked reuses `_1.otf` without
        // rewriting or allocating `_2.otf`.
        let r_v2_repeat = install_font_file_with(&src, &canonical, true, Lang::Zh, |_, _| {
            panic!("byte-identical side-by-side slot should skip writing");
        })
        .unwrap();
        assert!(!r_v2_repeat.written_on_disk);
        assert!(!r_v2_repeat.used_side_by_side_slot);
        assert_eq!(r_v2_repeat.path, slot1);
        assert_eq!(r_v2_repeat.superseded_paths, vec![canonical.clone()]);
        assert!(!slot2.exists());

        // Upgrading to v3 while BOTH `canonical` and `_1.otf` are locked allocates `_2.otf`.
        fs::write(&src, b"NEW-DEPARTURE-V3").unwrap();
        let r_v3 = install_font_file_with(&src, &canonical, true, Lang::En, |s, d| {
            if d == canonical || d == slot1 {
                return Err((
                    format!("replace `{}`", d.display()),
                    io::Error::from_raw_os_error(32),
                ));
            }
            atomic_install_file_io(s, d, false)
        })
        .unwrap();
        assert!(r_v3.written_on_disk);
        assert!(r_v3.used_side_by_side_slot);
        assert_eq!(r_v3.path, slot2);
        assert_eq!(
            r_v3.superseded_paths,
            vec![canonical.clone(), slot1.clone()]
        );
        assert_eq!(fs::read(&slot2).unwrap(), b"NEW-DEPARTURE-V3");

        // Once `canonical` unlocks, upgrading to v4 returns cleanly to `canonical`
        // and marks both older slots as superseded for unregistration + cleanup.
        fs::write(&src, b"NEW-DEPARTURE-V4").unwrap();
        let r_v4 = install_font_file_with(&src, &canonical, true, Lang::En, |s, d| {
            atomic_install_file_io(s, d, false)
        })
        .unwrap();
        assert!(r_v4.written_on_disk);
        assert!(!r_v4.used_side_by_side_slot);
        assert_eq!(r_v4.path, canonical);
        assert_eq!(r_v4.superseded_paths, vec![slot1.clone(), slot2.clone()]);
        assert_eq!(fs::read(&canonical).unwrap(), b"NEW-DEPARTURE-V4");
    }

    #[test]
    fn install_font_file_reports_friendly_error_when_directory_unwritable() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("src.otf");
        let dest = dir.path().join("fonts").join("Face-Regular.otf");
        fs::write(&src, b"font-bytes").unwrap();

        let mut calls = 0usize;
        let err = install_font_file_with(&src, &dest, true, Lang::Zh, |_, d| {
            calls += 1;
            Err((
                format!("stage `{}`", d.display()),
                io::Error::new(io::ErrorKind::PermissionDenied, "access denied"),
            ))
        })
        .unwrap_err();
        // When `dest` does not exist yet, directory-level permission errors fail
        // immediately instead of retrying 32 slots.
        assert_eq!(calls, 1);
        let msg = err.to_string();
        assert!(msg.contains("无法写入字体"), "unexpected error: {msg}");
        assert!(
            msg.contains("kiseki deps install"),
            "unexpected error: {msg}"
        );
    }

    #[test]
    fn find_matching_font_slot_detects_canonical_and_side_by_side_raw_fonts() {
        let dir = tempfile::tempdir().unwrap();
        let canonical = dir.path().join("JetBrainsMonoNF-Regular.ttf");
        let slot1 = dir.path().join("JetBrainsMonoNF-Regular_1.ttf");

        let old_bytes = b"OLD-JB";
        let new_bytes = b"NEW-JB-V2";
        let new_sha = sha256_bytes(new_bytes);
        fs::write(&canonical, old_bytes).unwrap();
        assert!(find_matching_font_slot(&canonical, &[new_sha.as_str()]).is_none());

        fs::write(&slot1, new_bytes).unwrap();
        assert_eq!(
            find_matching_font_slot(&canonical, &[new_sha.as_str()]),
            Some(slot1)
        );
    }

    #[test]
    fn receipt_hits_repair_missing_windows_registrations_without_downloading() {
        let dir = tempfile::tempdir().unwrap();
        let fonts = dir.path();
        let raw = fonts.join("JetBrainsMonoNerdFont-Regular_1.ttf");
        let zip = fonts.join("Departure-Regular_2.otf");
        let bold = fonts.join("Departure-Bold.otf");
        fs::write(&raw, b"verified raw font").unwrap();
        fs::write(&zip, b"cached ZIP face").unwrap();
        fs::write(&bold, b"another face").unwrap();
        let raw_sha = sha256_file(&raw).unwrap();
        let zip_sha = "e".repeat(64);
        fs::write(
            font_zip_receipt_path(fonts, "departure-mono-nf"),
            format!("sha256:{zip_sha}\ncanonical:Departure-Regular.otf\nfile:Departure-Regular_2.otf\nfile:Departure-Bold.otf\n"),
        )
        .unwrap();
        let manifest = parse_deps_tsv(&format!(
            "# font\tdeparture-mono-nf\t\\.otf$\n\
             font-raw\twindows-x64\thttps://example.test/raw\t{raw_sha}\tfonts/JetBrainsMonoNerdFont-Regular.ttf\t0644\n\
             font\twindows-x64\thttps://example.test/zip\t{zip_sha}\tfonts/departure-mono-nf\t0644\n"
        ))
        .unwrap();
        let jobs = plan_jobs(
            &manifest.rows,
            &manifest,
            kiseki_platform::catalog(),
            &[],
            false,
            fonts,
            Some(fonts),
            fonts,
            false,
        )
        .unwrap();
        assert!(jobs.iter().all(|job| job.up_to_date));
        assert!(fonts_for_finalization(OsKind::Linux, &jobs, vec![]).is_empty());
        let ready = fonts_for_finalization(OsKind::Windows, &jobs, vec![]);
        let mut registry = vec![("Departure Bold".into(), bold.to_string_lossy().into_owned())];
        let plan = plan_windows_font_registry_ops(&registry, &ready, false);
        assert_eq!(
            plan.register_entries,
            vec![
                ("JetBrainsMonoNerdFont-Regular (TrueType)".into(), raw),
                ("Departure-Regular (OpenType)".into(), zip),
            ]
        );
        assert!(plan.delete_value_names.is_empty());
        assert!(plan.remove_font_paths.is_empty());
        registry.extend(
            plan.register_entries
                .into_iter()
                .map(|(n, p)| (n, p.to_string_lossy().into_owned())),
        );
        let noop = plan_windows_font_registry_ops(&registry, &ready, false);
        assert_eq!(noop, WindowsRegistryPlan::default());
        assert!(!apply_windows_font_plan(
            &noop,
            |_| panic!(),
            |_, _| panic!(),
            |_| panic!(),
            |_| panic!()
        )
        .unwrap());

        // A nonempty ZIP face can have been damaged after extraction. GDI failure
        // must fail the item and make its archive eligible for a verified retry.
        let mut items: Vec<_> = jobs
            .iter()
            .map(|job| DepItemOutcome {
                id: job.id.clone(),
                kind: job.row.kind.as_str().into(),
                dest: job.row.dest.clone(),
                status: "up-to-date".into(),
                bytes: 0,
                mirror: None,
                files: job.existing_paths(),
                error: None,
            })
            .collect();
        let failed_face = fonts.join("Departure-Regular_2.otf");
        let permission = BTreeMap::from([(
            failed_face.clone(),
            FontRegistrationError::Registry("access denied".into()),
        )]);
        let warnings = record_font_failures(&mut items, &permission, fonts, Lang::En);
        assert!(warnings[0].contains("access denied"));
        assert!(font_zip_receipt_path(fonts, "departure-mono-nf").is_file());
        let corrupt = BTreeMap::from([(failed_face, FontRegistrationError::Activation)]);
        let warnings = record_font_failures(&mut items, &corrupt, fonts, Lang::En);
        assert!(warnings[0].contains("AddFontResourceW returned 0"));
        assert_eq!(items[0].status, "up-to-date");
        assert_eq!(items[1].status, "failed");
        assert!(!font_zip_receipt_path(fonts, "departure-mono-nf").exists());
        assert!(bold.is_file());
    }

    #[test]
    fn plan_windows_font_registry_ops_switches_cleanly_from_locked_canonical_to_slot() {
        let font_dir = Path::new("Fonts");
        let canonical = font_dir.join("DepartureMonoNerdFont-Regular.otf");
        let slot1 = font_dir.join("DepartureMonoNerdFont-Regular_1.otf");

        let existing = vec![
            (
                "DepartureMono Nerd Font (OpenType)".to_string(),
                canonical.to_string_lossy().into_owned(),
            ),
            (
                "DepartureMonoNerdFont-Regular (OpenType)".to_string(),
                canonical.to_string_lossy().into_owned(),
            ),
            (
                "OtherFont (TrueType)".to_string(),
                font_dir
                    .join("OtherFont.ttf")
                    .to_string_lossy()
                    .into_owned(),
            ),
        ];

        let installed = vec![InstalledFontFile {
            path: slot1.clone(),
            canonical_path: canonical.clone(),
            superseded_paths: vec![canonical.clone()],
            written_on_disk: true,
            used_side_by_side_slot: true,
        }];

        let plan = plan_windows_font_registry_ops(&existing, &installed, false);
        // The target name is overwritten atomically. Only retired aliases and paths are removed.
        assert_eq!(
            plan.delete_value_names,
            vec!["DepartureMono Nerd Font (OpenType)"]
        );
        assert_eq!(plan.remove_font_paths, vec![canonical.clone()]);
        let err = apply_windows_font_plan(
            &plan,
            |path| {
                assert_eq!(path, slot1);
                0
            },
            |_, _| panic!("failed activation must not be recorded in HKCU"),
            |_| panic!("must retain working aliases on activation failure"),
            |_| panic!("must retain working resources on activation failure"),
        );
        assert!(matches!(err, Err(FontRegistrationError::Activation)));
        let err = apply_windows_font_plan(
            &plan,
            |_| 1,
            |_, _| Err("registry write denied".into()),
            |_| panic!("must retain existing registry values after a write failure"),
            |path| assert_eq!(path, slot1, "undo only the new GDI activation"),
        );
        assert!(matches!(err, Err(FontRegistrationError::Registry(_))));
        assert_eq!(
            plan.register_entries,
            vec![(
                "DepartureMonoNerdFont-Regular (OpenType)".to_string(),
                slot1.clone()
            )]
        );

        // Once registered at `_1.otf`, a byte-identical re-run produces an empty plan
        // (zero FontCache churn).
        let updated_existing = vec![
            (
                "DepartureMonoNerdFont-Regular (OpenType)".to_string(),
                slot1.to_string_lossy().into_owned(),
            ),
            existing[2].clone(),
        ];
        let unchanged = vec![InstalledFontFile {
            path: slot1.clone(),
            canonical_path: canonical.clone(),
            superseded_paths: vec![canonical.clone()],
            written_on_disk: false,
            used_side_by_side_slot: false,
        }];
        let noop_plan = plan_windows_font_registry_ops(&updated_existing, &unchanged, false);
        assert_eq!(noop_plan, WindowsRegistryPlan::default());

        // Switching back to canonical later unregisters `_1.otf` cleanly.
        let back_to_canonical = vec![InstalledFontFile {
            path: canonical.clone(),
            canonical_path: canonical.clone(),
            superseded_paths: vec![slot1.clone()],
            written_on_disk: true,
            used_side_by_side_slot: false,
        }];
        let restore_plan =
            plan_windows_font_registry_ops(&updated_existing, &back_to_canonical, false);
        assert!(restore_plan.delete_value_names.is_empty());
        assert_eq!(restore_plan.remove_font_paths, vec![slot1]);
        assert_eq!(
            restore_plan.register_entries,
            vec![(
                "DepartureMonoNerdFont-Regular (OpenType)".to_string(),
                canonical
            )]
        );
    }

    #[test]
    fn reconcile_stale_fonts_protects_registered_and_cleans_unreferenced_files() {
        let dir = tempfile::tempdir().unwrap();
        let font_dir = dir.path().join("fonts");
        let receipts_dir = dir.path().join("receipts");
        fs::create_dir_all(&font_dir).unwrap();
        fs::create_dir_all(&receipts_dir).unwrap();

        let stale_old = font_dir.join("DepartureMonoNerdFont-Regular.otf");
        let active_slot = font_dir.join("DepartureMonoNerdFont-Regular_1.otf");
        let still_registered = font_dir.join("StillRegistered.otf");
        let outside = dir.path().join("outside.otf");
        fs::write(&stale_old, b"old").unwrap();
        fs::write(&active_slot, b"active").unwrap();
        fs::write(&still_registered, b"reg").unwrap();
        fs::write(&outside, b"outside").unwrap();

        // Seed manifest with unsafe traversal line too; it must be ignored safely.
        fs::write(
            stale_fonts_manifest_path(&receipts_dir),
            "../outside.otf\nStillRegistered.otf\n",
        )
        .unwrap();

        let mut registered = BTreeSet::new();
        registered.insert(still_registered.to_string_lossy().to_ascii_lowercase());

        reconcile_stale_fonts(
            &receipts_dir,
            &font_dir,
            &[stale_old.clone(), active_slot.clone(), outside.clone()],
            std::slice::from_ref(&active_slot),
            &registered,
        );

        assert!(
            !stale_old.exists(),
            "unlocked superseded font should be deleted"
        );
        assert!(active_slot.is_file(), "active font must never be deleted");
        assert!(
            still_registered.is_file(),
            "font still referenced in HKCU Fonts must never be deleted"
        );
        assert!(
            outside.is_file(),
            "files outside font_dir must never be touched"
        );
        assert!(
            !stale_fonts_manifest_path(&receipts_dir).exists(),
            "empty stale-fonts manifest should be removed"
        );
    }
}
