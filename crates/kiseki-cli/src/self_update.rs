//! Transactional self-updater (`kiseki update`).
//!
//! Responsibilities:
//! 1. Classify how the running `kiseki` binary was installed (standalone,
//!    Homebrew, Nix, Cargo/binstall, local source build, or read-only prefix)
//!    so package-manager-owned binaries are never mutated behind their back.
//! 2. Resolve the target release tag for the active [`UpdateChannel`]
//!    (`stable` / `beta`) using R2/EdgeOne mirrors with GitHub API fallback,
//!    enforcing SemVer downgrade protection and strict HTTPS (outside loopback).
//! 3. Stream-download the platform archive (`.tar.gz` on Unix, `.zip` on
//!    Windows) with HTTP `Range` resume and on-the-fly SHA-256 verification
//!    against `checksums.txt`.
//! 4. Extract only the whitelisted binary (rejecting symlinks, traversal, and
//!    oversized entries), health-check `<staged> --version`, and perform an
//!    atomic replacement with automatic rollback on post-swap failure
//!    (Unix: sibling temp + `rename(2)` for a fresh inode; Windows: rename
//!    running `.exe` to `.kiseki.exe.old`, move new `.exe` in place).
//! 5. Update the sibling `.kiseki-release` receipt, invalidate caches, and
//!    invoke the newly installed binary to sync vendored tools (skipping fonts
//!    by default) and refresh official themes / `generated/` artifacts.

use std::fs::{self, File};
use std::io::{self, IsTerminal, Write};
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use flate2::read::GzDecoder;
use kiseki_platform::{deps, fs::is_protected_prefix, KisekiPaths, Platform, SyncMode};
use kiseki_state::UpdateChannel;
use kiseki_types::{KisekiError, Lang, OsKind, Result};
use semver::Version;
use serde::{Deserialize, Serialize};

use crate::release_net::{
    atomic_install_file, build_mirror_origins, copy_bounded_entry, fetch_release_asset,
    format_bytes, format_eta, format_speed, has_unsafe_zip_path, is_loopback_only,
    lookup_release_checksum, normalize_release_tag, paint, parse_release_version, render_bar,
    render_indeterminate_bar, resolve_channel_release, set_executable, sha256_file, short_host,
    stream_download_with_resume, strip_scheme, DownloadEvent, IoTimeouts, DEFAULT_REPO, SPINNER,
};

/// Maximum allowed uncompressed `kiseki` executable size (256 MiB, accommodating
/// unstripped debug binaries in CI while still blocking archive bombs).
const MAX_BINARY_BYTES: u64 = 256 * 1024 * 1024;
/// Sibling backup filename used for Windows running-exe swap (Plan 2A).
pub const WINDOWS_OLD_BINARY_NAME: &str = ".kiseki.exe.old";
/// Receipt written by `scripts/install.sh` and `scripts/install.ps1`.
pub const RELEASE_RECEIPT_NAME: &str = ".kiseki-release";
/// Cache filename under `paths.cache_dir()`.
const UPDATE_CACHE_FILE: &str = "update-check.json";
/// Lock filename under `paths.cache_dir()` to prevent concurrent self-updates.
const UPDATE_LOCK_FILE: &str = "update.lock";

/// Options controlling a `kiseki update` run.
#[derive(Debug, Clone)]
pub struct UpdateOptions {
    pub channel: UpdateChannel,
    pub version: Option<String>,
    pub repo: String,
    pub dl_base: Option<String>,
    pub mirror: Option<String>,
    pub check_only: bool,
    pub force: bool,
    pub skip_deps: bool,
    pub with_fonts: bool,
    pub no_refresh: bool,
    pub dry_run: bool,
    pub json: bool,
    pub quiet: bool,
    pub lang: Lang,
}

impl Default for UpdateOptions {
    fn default() -> Self {
        Self {
            channel: UpdateChannel::Stable,
            version: None,
            repo: DEFAULT_REPO.to_string(),
            dl_base: None,
            mirror: None,
            check_only: false,
            force: false,
            skip_deps: false,
            with_fonts: false,
            no_refresh: false,
            dry_run: false,
            json: false,
            quiet: false,
            lang: Lang::Zh,
        }
    }
}

/// How the currently running `kiseki` binary was installed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InstallSource {
    Standalone { has_receipt: bool },
    Homebrew { prefix: PathBuf },
    NixStore,
    Cargo,
    SourceBuild,
    ReadOnly { reason: String },
}

impl InstallSource {
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::Standalone { .. } => "standalone",
            Self::Homebrew { .. } => "homebrew",
            Self::NixStore => "nix",
            Self::Cargo => "cargo",
            Self::SourceBuild => "source",
            Self::ReadOnly { .. } => "read-only",
        }
    }

    pub const fn is_self_updatable(&self) -> bool {
        matches!(self, Self::Standalone { .. })
    }

    pub const fn is_managed(&self) -> bool {
        matches!(
            self,
            Self::Homebrew { .. } | Self::NixStore | Self::Cargo | Self::SourceBuild
        )
    }

    pub fn upgrade_hint(&self, lang: Lang) -> Option<String> {
        match self {
            Self::Standalone { .. } => None,
            Self::Homebrew { .. } => Some(
                lang.pick(
                    "当前由 Homebrew 管理安装，请运行 `brew update && brew upgrade nerv-base/tap/kiseki` 更新。",
                    "Installed via Homebrew; update with `brew update && brew upgrade nerv-base/tap/kiseki`.",
                )
                .to_string(),
            ),
            Self::NixStore => Some(
                lang.pick(
                    "当前位于只读 Nix Store，请通过 Nix flake / nixpkgs / Home Manager 更新。",
                    "Installed in the read-only Nix store; update via your Nix flake, nixpkgs, or Home Manager.",
                )
                .to_string(),
            ),
            Self::Cargo => Some(
                lang.pick(
                    "当前由 Cargo 管理安装，请运行 `cargo binstall --git https://github.com/nerv-base/kiseki-terminal kiseki-cli` 更新。",
                    "Installed via Cargo; update with `cargo binstall --git https://github.com/nerv-base/kiseki-terminal kiseki-cli`.",
                )
                .to_string(),
            ),
            Self::SourceBuild => Some(
                lang.pick(
                    "当前运行的是本地源码构建产物，请在仓库中运行 `git pull && cargo build --release -p kiseki-cli`。",
                    "Running from a local Cargo build directory; update with `git pull && cargo build --release -p kiseki-cli`.",
                )
                .to_string(),
            ),
            Self::ReadOnly { reason } => Some(match lang {
                Lang::Zh => format!(
                    "当前二进制路径不可写（{reason}）；请使用对应包管理器更新，或重新安装到用户可写目录。"
                ),
                Lang::En => format!(
                    "Current binary location is not writable ({reason}); update via your package manager or reinstall into a user-writable directory."
                ),
            }),
        }
    }
}

/// Summary of post-update synchronization executed via the new binary.
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PostUpdateSync {
    pub deps_ran: bool,
    pub deps_ok: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deps_error: Option<String>,
    pub refresh_ran: bool,
    pub refresh_ok: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refresh_error: Option<String>,
}

/// Structured report returned by [`run_self_update`].
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateReport {
    pub ok: bool,
    /// `"up-to-date"` | `"update-available"` | `"updated"` | `"managed"` |
    /// `"downgrade-blocked"` | `"read-only"`
    pub status: String,
    pub channel: String,
    pub current_version: String,
    pub target_tag: String,
    pub target_version: String,
    pub prerelease: bool,
    pub fallback_prerelease: bool,
    pub update_available: bool,
    pub downgrade: bool,
    pub dry_run: bool,
    pub check_only: bool,
    pub install_source: String,
    pub binary_path: PathBuf,
    pub target_triple: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub archive: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mirror: Option<String>,
    pub downloaded_bytes: u64,
    pub release_url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
    pub post_sync: PostUpdateSync,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
    pub elapsed_ms: u64,
}

/// Cached update-check payload persisted at `<kiseki_cache>/update-check.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateCache {
    pub checked_at: String,
    pub channel: String,
    pub latest_tag: String,
    pub latest_version: String,
    pub prerelease: bool,
    pub release_url: String,
}

/// Notice derived purely from local `<kiseki_cache>/update-check.json` (zero network).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CachedUpdateNotice {
    pub current_version: String,
    pub latest_version: String,
    pub latest_tag: String,
    pub channel: String,
    pub release_url: String,
}

// ---------------------------------------------------------------------------
// Public entry points
// ---------------------------------------------------------------------------

/// Runs the self-update check or apply pipeline.
pub fn run_self_update(
    platform: &dyn Platform,
    paths: &KisekiPaths,
    options: &UpdateOptions,
) -> Result<UpdateReport> {
    let started = Instant::now();
    let timeouts = IoTimeouts::from_env(platform);
    let mirrors = build_mirror_origins(
        options.dl_base.as_deref(),
        options.mirror.as_deref(),
        platform,
    );
    let loopback_only = is_loopback_only(options.dl_base.as_deref());
    let target_triple = current_release_target()?;
    let current_ver = current_binary_version(platform, loopback_only)?;
    let (raw_exe, canonical_exe) = current_executable_paths()?;
    let install_source = classify_install_source(&raw_exe, &canonical_exe, platform);

    // Opportunistically clean up a leftover `.kiseki.exe.old` from an earlier
    // Windows self-update whenever we are about to mutate disk.
    if !options.check_only && !options.dry_run && install_source.is_self_updatable() {
        let _ = cleanup_stale_old_binary(&canonical_exe);
    }

    let meta_agent = timeouts.meta_agent();
    let (target_tag, target_ver, prerelease, fallback_prerelease, release_url, mut warnings) =
        if let Some(raw_version) = options.version.as_deref() {
            let tag = normalize_release_tag(raw_version)?;
            let ver = parse_release_version(&tag)?;
            let is_pre = !ver.pre.is_empty();
            let url = format!("https://github.com/{}/releases/tag/{tag}", options.repo);
            (tag, ver, is_pre, false, url, Vec::new())
        } else {
            let ptr = resolve_channel_release(
                &meta_agent,
                options.channel,
                &mirrors,
                &options.repo,
                loopback_only,
            )?;
            let mut warns = Vec::new();
            if ptr.fallback_prerelease {
                warns.push(
                    options
                        .lang
                        .pick(
                            "当前尚无 v2 正式版，暂使用最新测试版；正式版发布后将自动切换。",
                            "No stable v2 release has been published yet; using the latest prerelease until GA.",
                        )
                        .to_string(),
                );
            }
            (
                ptr.tag,
                ptr.version,
                ptr.prerelease,
                ptr.fallback_prerelease,
                ptr.release_url,
                warns,
            )
        };

    // Persist check cache (unless `--dry-run` or explicit `--version` pin).
    if !options.dry_run && options.version.is_none() && platform.allow_cache_writes() {
        let cache = UpdateCache {
            checked_at: platform.now_rfc3339(),
            channel: options.channel.as_str().to_string(),
            latest_tag: target_tag.clone(),
            latest_version: target_ver.to_string(),
            prerelease,
            release_url: release_url.clone(),
        };
        save_update_cache(paths, &cache);
    }

    let update_available = target_ver > current_ver;
    let downgrade = target_ver < current_ver;
    let archive = archive_name(&target_tag, target_triple);

    let build_report = |ok: bool,
                        status: &str,
                        sha256: Option<String>,
                        mirror: Option<String>,
                        downloaded_bytes: u64,
                        hint: Option<String>,
                        post_sync: PostUpdateSync,
                        warnings: Vec<String>| UpdateReport {
        ok,
        status: status.to_string(),
        channel: options.channel.as_str().to_string(),
        current_version: current_ver.to_string(),
        target_tag: target_tag.clone(),
        target_version: target_ver.to_string(),
        prerelease,
        fallback_prerelease,
        update_available,
        downgrade,
        dry_run: options.dry_run,
        check_only: options.check_only,
        install_source: install_source.as_str().to_string(),
        binary_path: canonical_exe.clone(),
        target_triple: target_triple.to_string(),
        archive: Some(archive.clone()),
        sha256,
        mirror,
        downloaded_bytes,
        release_url: release_url.clone(),
        hint,
        post_sync,
        warnings,
        elapsed_ms: started.elapsed().as_millis() as u64,
    };

    // 1. `--check` mode: never touches disk or requires write permission.
    if options.check_only {
        let status = if update_available {
            "update-available"
        } else {
            "up-to-date"
        };
        let hint = if update_available {
            install_source.upgrade_hint(options.lang).or_else(|| {
                Some(
                    options
                        .lang
                        .pick(
                            "运行 `kiseki update` 立即更新。",
                            "Run `kiseki update` to install it.",
                        )
                        .to_string(),
                )
            })
        } else if downgrade {
            Some(ahead_of_channel_hint(
                &current_ver,
                &target_ver,
                options.channel,
                options.lang,
            ))
        } else {
            None
        };
        return Ok(build_report(
            true,
            status,
            None,
            None,
            0,
            hint,
            PostUpdateSync::default(),
            warnings,
        ));
    }

    // 2. Managed or read-only installations never mutate the binary in place.
    if !install_source.is_self_updatable() {
        let status = if install_source.is_managed() {
            "managed"
        } else {
            "read-only"
        };
        let hint = install_source.upgrade_hint(options.lang);
        return Ok(build_report(
            install_source.is_managed(),
            status,
            None,
            None,
            0,
            hint,
            PostUpdateSync::default(),
            warnings,
        ));
    }

    // 3. SemVer comparison & downgrade protection.
    if downgrade && !options.force {
        let hint = if options.version.is_some() {
            match options.lang {
                Lang::Zh => format!(
                    "目标版本 v{target_ver} 低于当前版本 v{current_ver}；如需显式降级，请附加 `--force`。"
                ),
                Lang::En => format!(
                    "Target v{target_ver} is older than current v{current_ver}; pass `--force` to allow downgrading."
                ),
            }
        } else {
            ahead_of_channel_hint(&current_ver, &target_ver, options.channel, options.lang)
        };
        // Explicit older `--version` without `--force` is a guarded refusal (`ok = false`);
        // simply being ahead of the `stable` channel (e.g. after switching beta -> stable)
        // is an informational up-to-date / downgrade-blocked state (`ok = true`).
        let ok = options.version.is_none();
        let status = if options.version.is_some() {
            "downgrade-blocked"
        } else {
            "up-to-date"
        };
        return Ok(build_report(
            ok,
            status,
            None,
            None,
            0,
            Some(hint),
            PostUpdateSync::default(),
            warnings,
        ));
    }

    if !update_available && !downgrade && !options.force {
        return Ok(build_report(
            true,
            "up-to-date",
            None,
            None,
            0,
            None,
            PostUpdateSync::default(),
            warnings,
        ));
    }

    // 4. Fetch checksums.txt to resolve expected SHA-256 of the platform archive.
    let checksums_bytes = fetch_release_asset(
        &meta_agent,
        &target_tag,
        "checksums.txt",
        &mirrors,
        &options.repo,
        loopback_only,
    )?;
    let checksums_text = String::from_utf8(checksums_bytes.clone())
        .map_err(|e| KisekiError::other(format!("checksums.txt is not valid UTF-8: {e}")))?;
    let expected_sha = lookup_release_checksum(&checksums_text, &archive).ok_or_else(|| {
        KisekiError::other(format!(
            "checksum entry for `{archive}` not found in checksums.txt for {target_tag}"
        ))
    })?;

    // 5. `--dry-run`: stop right before downloading the archive or mutating disk.
    if options.dry_run {
        return Ok(build_report(
            true,
            "update-available",
            Some(expected_sha),
            mirrors.first().map(|m| short_host(m)),
            0,
            None,
            PostUpdateSync::default(),
            warnings,
        ));
    }

    // 6. Acquire dedicated update lock so parallel `kiseki update` calls don't race.
    let _ = fs::create_dir_all(paths.cache_dir());
    let lock_path = paths.cache_dir().join(UPDATE_LOCK_FILE);
    let _lock = platform.acquire_lock(&lock_path, Duration::from_secs(5))?;

    // 7. Stream-download archive with mirror failover, Range resume & SHA-256 verification.
    let staging_dir = tempfile::Builder::new()
        .prefix("kiseki-update-")
        .tempdir()
        .map_err(|e| KisekiError::other(format!("failed to create staging dir: {e}")))?;
    let archive_path = staging_dir.path().join(&archive);
    let checksums_path = staging_dir.path().join("checksums.txt");
    fs::write(&checksums_path, &checksums_bytes)
        .map_err(|e| KisekiError::other(format!("write staging checksums.txt: {e}")))?;

    let mut candidates: Vec<(String, String)> = mirrors
        .iter()
        .map(|origin| {
            (
                format!("{origin}/releases/{target_tag}/{archive}"),
                short_host(origin),
            )
        })
        .collect();
    if !loopback_only {
        let gh_url = format!(
            "https://github.com/{}/releases/download/{target_tag}/{archive}",
            options.repo
        );
        candidates.push((gh_url, "github.com".to_string()));
    }

    let show_progress = !options.json && !options.quiet;
    let is_tty = show_progress
        && io::stderr().is_terminal()
        && std::env::var_os("TERM").is_none_or(|t| t != "dumb");
    let use_color = is_tty && std::env::var_os("NO_COLOR").is_none();

    if show_progress {
        let primary = mirrors
            .first()
            .map(|m| strip_scheme(m))
            .unwrap_or("github.com");
        match options.lang {
            Lang::Zh => eprintln!(
                "{} {} v{current_ver} → v{target_ver} ({target_triple} · 镜像 {primary})",
                paint(use_color, "1;36", "▸"),
                paint(use_color, "1", "Kiseki 更新"),
            ),
            Lang::En => eprintln!(
                "{} {} v{current_ver} → v{target_ver} ({target_triple} · mirror {primary})",
                paint(use_color, "1;36", "▸"),
                paint(use_color, "1", "Kiseki Update"),
            ),
        }
    }

    let stream_agent = timeouts.stream_agent();
    let mut download_ok: Option<(u64, String)> = None;
    let mut dl_errors = Vec::new();

    for (url, mirror_label) in &candidates {
        let _ = fs::remove_file(&archive_path);
        let mut bar = SingleProgressBar::new(
            &archive,
            mirror_label,
            show_progress,
            is_tty,
            use_color,
            options.lang,
        );
        match stream_download_with_resume(&stream_agent, url, &archive_path, &expected_sha, |ev| {
            bar.on_event(ev)
        }) {
            Ok(bytes) => {
                bar.finish_ok(bytes);
                download_ok = Some((bytes, mirror_label.clone()));
                break;
            }
            Err(err) => {
                bar.finish_err();
                dl_errors.push(format!("{mirror_label}: {err}"));
            }
        }
    }

    let (downloaded_bytes, used_mirror) = download_ok.ok_or_else(|| {
        KisekiError::other(format!(
            "failed to download {archive}: {}",
            dl_errors.join("; ")
        ))
    })?;

    // 8. Safely extract the executable into staging_dir and swap atomically.
    let extracted_bin = staging_dir.path().join(binary_file_name(target_triple));
    extract_binary_from_archive(&archive_path, &target_tag, target_triple, &extracted_bin)?;

    let has_receipt = matches!(
        install_source,
        InstallSource::Standalone { has_receipt: true }
    );
    let write_receipt = should_write_receipt(&canonical_exe, has_receipt, platform);

    replace_executable_atomically(
        &extracted_bin,
        &canonical_exe,
        &target_ver,
        &target_tag,
        write_receipt,
        staging_dir.path(),
    )?;

    // Invalidate dependency probe cache so the new binary probes cleanly.
    let deps_cache = paths.cache_dir().join("deps-cache.json");
    let _ = fs::remove_file(&deps_cache);

    // 9. Post-update sync using the NEW binary (Decision #1: sync vendored tools
    //    for standalone installs without surprise-downloading 212 MiB fonts, and
    //    refresh materialized official themes + `generated/` if initialized).
    let post_sync = run_post_update_sync(
        &canonical_exe,
        platform,
        paths,
        options,
        &target_tag,
        &checksums_path,
        has_receipt,
        &mut warnings,
    );

    Ok(build_report(
        true,
        "updated",
        Some(expected_sha),
        Some(used_mirror),
        downloaded_bytes,
        None,
        post_sync,
        warnings,
    ))
}

/// Removes a leftover Windows `.kiseki.exe.old` next to `exe_path` if present.
/// Returns `true` when a stale file was removed.
pub fn cleanup_stale_old_binary(exe_path: &Path) -> bool {
    let Some(parent) = exe_path.parent() else {
        return false;
    };
    let old = parent.join(WINDOWS_OLD_BINARY_NAME);
    if old.is_file() {
        fs::remove_file(&old).is_ok()
    } else {
        false
    }
}

/// Convenience wrapper cleaning up `.kiseki.exe.old` next to the current binary.
pub fn cleanup_current_stale_old_binary() -> bool {
    let Ok((_, canonical)) = current_executable_paths() else {
        return false;
    };
    cleanup_stale_old_binary(&canonical)
}

/// Returns a pure-local cached update notice (zero network, zero forks) when
/// `auto_update_check` is enabled and `<kiseki_cache>/update-check.json` holds
/// a version newer than the running binary.
pub fn cached_update_notice(
    platform: &dyn Platform,
    paths: &KisekiPaths,
    channel: UpdateChannel,
) -> Option<CachedUpdateNotice> {
    if platform.env_var("KISEKI_NO_UPDATE_CHECK").as_deref() == Some("1")
        || platform.env_var("CI").is_some_and(|v| !v.is_empty())
    {
        return None;
    }
    let cache = load_update_cache(paths)?;
    if cache.channel != channel.as_str() {
        return None;
    }
    let current = Version::parse(env!("CARGO_PKG_VERSION")).ok()?;
    let latest = parse_release_version(&cache.latest_version).ok()?;
    if latest > current {
        Some(CachedUpdateNotice {
            current_version: current.to_string(),
            latest_version: latest.to_string(),
            latest_tag: cache.latest_tag,
            channel: cache.channel,
            release_url: cache.release_url,
        })
    } else {
        None
    }
}

pub fn load_update_cache(paths: &KisekiPaths) -> Option<UpdateCache> {
    let raw = fs::read_to_string(paths.cache_dir().join(UPDATE_CACHE_FILE)).ok()?;
    serde_json::from_str(&raw).ok()
}

pub fn save_update_cache(paths: &KisekiPaths, cache: &UpdateCache) {
    let path = paths.cache_dir().join(UPDATE_CACHE_FILE);
    if let Ok(encoded) = serde_json::to_vec_pretty(cache) {
        let _ =
            kiseki_platform::fs::atomic_write_with_sync(&path, &encoded, SyncMode::AtomicNoSync);
    }
}

// ---------------------------------------------------------------------------
// Target & install-source detection
// ---------------------------------------------------------------------------

/// Maps the compiled binary's OS + architecture to the exact release target
/// triple produced by `.github/workflows/release.yml`.
pub fn current_release_target() -> Result<&'static str> {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("macos", "aarch64") => Ok("aarch64-apple-darwin"),
        ("macos", "x86_64") => Ok("x86_64-apple-darwin"),
        ("linux", "x86_64") => Ok("x86_64-unknown-linux-musl"),
        ("linux", "aarch64") => Ok("aarch64-unknown-linux-musl"),
        ("windows", "x86_64") => Ok("x86_64-pc-windows-msvc"),
        ("windows", "aarch64") => Ok("aarch64-pc-windows-msvc"),
        (os, arch) => Err(KisekiError::other(format!(
            "unsupported platform for self-update: {os}/{arch}"
        ))),
    }
}

pub fn archive_name(tag: &str, target: &str) -> String {
    if target.contains("windows") {
        format!("kiseki-{tag}-{target}.zip")
    } else {
        format!("kiseki-{tag}-{target}.tar.gz")
    }
}

fn binary_file_name(target: &str) -> &'static str {
    if target.contains("windows") {
        "kiseki.exe"
    } else {
        "kiseki"
    }
}

fn current_binary_version(platform: &dyn Platform, loopback_only: bool) -> Result<Version> {
    // Allow hermetic loopback integration tests to exercise upgrade/downgrade
    // transitions using the compiled test binary itself; strictly ignored
    // against public mirrors or GitHub.
    if loopback_only {
        if let Some(raw) = platform
            .env_var("KISEKI_TEST_CURRENT_VERSION")
            .filter(|s| !s.trim().is_empty())
        {
            return parse_release_version(&raw);
        }
    }
    parse_release_version(env!("CARGO_PKG_VERSION"))
}

pub fn current_executable_paths() -> Result<(PathBuf, PathBuf)> {
    let raw = std::env::current_exe().map_err(|e| {
        KisekiError::other(format!("could not determine current executable path: {e}"))
    })?;
    // On Linux `/proc/self/exe` can carry a `" (deleted)"` suffix if another
    // terminal already replaced the binary while this process was alive.
    let raw_str = raw.to_string_lossy();
    let cleaned = if let Some(stripped) = raw_str.strip_suffix(" (deleted)") {
        PathBuf::from(stripped)
    } else {
        raw
    };
    let canonical = fs::canonicalize(&cleaned).unwrap_or_else(|_| cleaned.clone());
    Ok((cleaned, canonical))
}

/// Pure, unit-testable install-source classifier inspecting both the symlink
/// path (`raw_exe`) and resolved binary path (`canonical_exe`).
pub fn classify_install_source(
    raw_exe: &Path,
    canonical_exe: &Path,
    platform: &dyn Platform,
) -> InstallSource {
    let raw_norm = normalize_slashes(raw_exe);
    let canon_norm = normalize_slashes(canonical_exe);
    let raw_lower = raw_norm.to_ascii_lowercase();
    let canon_lower = canon_norm.to_ascii_lowercase();

    // 1. Nix store (read-only by construction).
    if canon_norm.starts_with("/nix/store/") || raw_norm.starts_with("/nix/store/") {
        return InstallSource::NixStore;
    }

    // 2. Homebrew Cellar (macOS ARM/Intel, Linuxbrew, or custom $HOMEBREW_PREFIX).
    if let Some(prefix) = detect_homebrew_prefix(&canon_norm, &canon_lower, platform)
        .or_else(|| detect_homebrew_prefix(&raw_norm, &raw_lower, platform))
    {
        return InstallSource::Homebrew { prefix };
    }

    // 3. Local Cargo source build (`.../target/{debug,release}/kiseki`, including
    //    `ln -sf "$PWD/target/release/kiseki" ~/.local/bin/kiseki` from README).
    if is_cargo_target_build(canonical_exe) || is_cargo_target_build(raw_exe) {
        return InstallSource::SourceBuild;
    }

    // 4. Explicit standalone receipt (written by `scripts/install.sh` / `.ps1`).
    let has_receipt = canonical_exe
        .parent()
        .is_some_and(|dir| dir.join(RELEASE_RECEIPT_NAME).is_file());
    if has_receipt {
        return match check_binary_writable(canonical_exe) {
            Ok(()) => InstallSource::Standalone { has_receipt: true },
            Err(reason) => InstallSource::ReadOnly { reason },
        };
    }

    // 5. Cargo / `cargo-binstall` managed binary under `$CARGO_HOME/bin` or `~/.cargo/bin`.
    if is_in_cargo_bin(canonical_exe, platform) || is_in_cargo_bin(raw_exe, platform) {
        return InstallSource::Cargo;
    }

    // 6. System/protected prefix or non-writable directory vs user-writable standalone drop.
    match check_binary_writable(canonical_exe) {
        Ok(()) => InstallSource::Standalone { has_receipt: false },
        Err(reason) => InstallSource::ReadOnly { reason },
    }
}

pub fn detect_current_install_source(platform: &dyn Platform) -> Result<(PathBuf, InstallSource)> {
    let (raw, canonical) = current_executable_paths()?;
    let source = classify_install_source(&raw, &canonical, platform);
    Ok((canonical, source))
}

fn normalize_slashes(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

fn detect_homebrew_prefix(norm: &str, lower: &str, platform: &dyn Platform) -> Option<PathBuf> {
    if let Some(idx) = lower.find("/cellar/kiseki/") {
        let prefix = if idx == 0 { "/" } else { &norm[..idx] };
        return Some(PathBuf::from(prefix));
    }
    if let Some(hb) = platform
        .env_var("HOMEBREW_PREFIX")
        .filter(|v| !v.trim().is_empty())
    {
        let hb_norm = normalize_slashes(Path::new(&hb));
        let hb_trim = hb_norm.trim_end_matches('/');
        let cellar = format!("{hb_trim}/Cellar/");
        if norm.starts_with(&cellar) {
            return Some(PathBuf::from(hb_trim));
        }
    }
    for prefix in ["/opt/homebrew", "/usr/local", "/home/linuxbrew/.linuxbrew"] {
        let cellar = format!("{prefix}/Cellar/");
        if norm.starts_with(&cellar) {
            return Some(PathBuf::from(prefix));
        }
    }
    None
}

fn is_cargo_target_build(path: &Path) -> bool {
    let Some(profile_dir) = path.parent() else {
        return false;
    };
    let profile_name = profile_dir
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("");
    if !matches!(profile_name, "debug" | "release") {
        return false;
    }
    let Some(parent1) = profile_dir.parent() else {
        return false;
    };
    // Handles both `target/{debug,release}/kiseki` and
    // `target/<triple>/{debug,release}/kiseki`.
    let target_dir = if parent1.file_name().and_then(|s| s.to_str()) == Some("target") {
        parent1
    } else if let Some(parent2) = parent1.parent() {
        if parent2.file_name().and_then(|s| s.to_str()) == Some("target") {
            parent2
        } else {
            return false;
        }
    } else {
        return false;
    };
    target_dir
        .parent()
        .is_some_and(|repo_root| repo_root.join("Cargo.toml").is_file())
}

fn is_in_cargo_bin(path: &Path, platform: &dyn Platform) -> bool {
    let norm = normalize_slashes(path);
    let norm_cmp = if cfg!(windows) {
        norm.to_ascii_lowercase()
    } else {
        norm
    };

    let mut candidates = Vec::new();
    if let Some(cargo_home) = platform
        .env_var("CARGO_HOME")
        .filter(|v| !v.trim().is_empty())
    {
        candidates.push(PathBuf::from(cargo_home).join("bin"));
    }
    if let Some(home) = platform
        .env_var("HOME")
        .or_else(|| platform.env_var("USERPROFILE"))
        .filter(|v| !v.trim().is_empty())
    {
        candidates.push(PathBuf::from(home).join(".cargo").join("bin"));
    }

    for dir in candidates {
        let mut dir_norm = normalize_slashes(&dir);
        if !dir_norm.ends_with('/') {
            dir_norm.push('/');
        }
        let dir_cmp = if cfg!(windows) {
            dir_norm.to_ascii_lowercase()
        } else {
            dir_norm
        };
        if norm_cmp.starts_with(&dir_cmp) {
            return true;
        }
    }
    false
}

fn check_binary_writable(path: &Path) -> std::result::Result<(), String> {
    if is_protected_prefix(path) {
        return Err(format!("protected system prefix: {}", path.display()));
    }
    let Some(parent) = path.parent() else {
        return Err("missing parent directory".to_string());
    };
    if is_protected_prefix(parent) {
        return Err(format!("protected system directory: {}", parent.display()));
    }
    if let Ok(meta) = fs::metadata(path) {
        if meta.permissions().readonly() {
            return Err("executable file is marked read-only".to_string());
        }
    }
    // Same-directory rename requires write permission on the parent directory.
    match tempfile::NamedTempFile::new_in(parent) {
        Ok(_) => Ok(()),
        Err(err) => Err(format!(
            "directory `{}` is not writable: {err}",
            parent.display()
        )),
    }
}

fn should_write_receipt(dest: &Path, had_receipt: bool, platform: &dyn Platform) -> bool {
    if had_receipt {
        return true;
    }
    let Some(dest_dir) = dest.parent() else {
        return false;
    };
    let dest_norm = normalize_slashes(dest_dir);
    let matches_dir = |candidate: PathBuf| {
        let c = normalize_slashes(&candidate);
        if cfg!(windows) {
            dest_norm.eq_ignore_ascii_case(&c)
        } else {
            dest_norm == c
        }
    };
    if let Some(custom) = platform
        .env_var("KISEKI_INSTALL_DIR")
        .filter(|v| !v.trim().is_empty())
    {
        if matches_dir(PathBuf::from(custom)) {
            return true;
        }
    }
    match platform.os() {
        OsKind::Windows => platform
            .env_var("LOCALAPPDATA")
            .filter(|v| !v.trim().is_empty())
            .is_some_and(|local| matches_dir(PathBuf::from(local).join("Programs").join("kiseki"))),
        OsKind::MacOs | OsKind::Linux => platform
            .env_var("HOME")
            .filter(|v| !v.trim().is_empty())
            .is_some_and(|home| matches_dir(PathBuf::from(home).join(".local").join("bin"))),
    }
}

// ---------------------------------------------------------------------------
// Safe archive extraction (`.tar.gz` and `.zip`)
// ---------------------------------------------------------------------------

pub fn extract_binary_from_archive(
    archive_path: &Path,
    tag: &str,
    target: &str,
    out_path: &Path,
) -> Result<()> {
    let bin_name = binary_file_name(target);
    let expected_nested = format!("kiseki-{tag}-{target}/{bin_name}");
    if target.contains("windows") {
        extract_binary_from_zip(archive_path, &expected_nested, bin_name, out_path)
    } else {
        extract_binary_from_tar_gz(archive_path, &expected_nested, bin_name, out_path)
    }
}

fn extract_binary_from_tar_gz(
    archive_path: &Path,
    expected_nested: &str,
    bin_name: &str,
    out_path: &Path,
) -> Result<()> {
    let file = File::open(archive_path)
        .map_err(|e| KisekiError::other(format!("open release archive: {e}")))?;
    let decoder = GzDecoder::new(file);
    let mut archive = tar::Archive::new(decoder);

    let entries = archive
        .entries()
        .map_err(|e| KisekiError::other(format!("invalid tar.gz release archive: {e}")))?;

    for entry_res in entries {
        let mut entry =
            entry_res.map_err(|e| KisekiError::other(format!("corrupt tar entry: {e}")))?;
        let ty = entry.header().entry_type();
        if ty.is_pax_global_extensions()
            || ty.is_pax_local_extensions()
            || ty.is_gnu_longname()
            || ty.is_gnu_longlink()
        {
            continue;
        }
        let raw_path = entry
            .path()
            .map_err(|e| KisekiError::other(format!("unreadable tar path: {e}")))?
            .into_owned();
        let clean = sanitize_tar_rel_path(&raw_path)?;
        if !ty.is_dir() && !ty.is_file() {
            return Err(KisekiError::unsafe_path(
                raw_path.to_string_lossy(),
                "release archive contains a disallowed symlink, hardlink, or special file",
            ));
        }
        if ty.is_file() && (clean == expected_nested || clean == bin_name) {
            let written = copy_bounded_entry(&mut entry, out_path, MAX_BINARY_BYTES)?;
            if written == 0 {
                return Err(KisekiError::other(
                    "extracted empty binary from release archive",
                ));
            }
            return Ok(());
        }
    }

    Err(KisekiError::other(format!(
        "executable `{expected_nested}` not found inside release archive"
    )))
}

fn sanitize_tar_rel_path(path: &Path) -> Result<String> {
    let mut parts = Vec::new();
    for comp in path.components() {
        match comp {
            Component::CurDir => {}
            Component::Normal(os) => {
                let s = os.to_str().ok_or_else(|| {
                    KisekiError::unsafe_path(path.to_string_lossy(), "non-UTF-8 tar entry path")
                })?;
                if s.is_empty() || s.contains('\\') || s.chars().any(char::is_control) {
                    return Err(KisekiError::unsafe_path(
                        path.to_string_lossy(),
                        "illegal characters in release archive path",
                    ));
                }
                parts.push(s);
            }
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(KisekiError::unsafe_path(
                    path.to_string_lossy(),
                    "release archive path attempts directory traversal or uses an absolute root",
                ));
            }
        }
    }
    Ok(parts.join("/"))
}

fn extract_binary_from_zip(
    archive_path: &Path,
    expected_nested: &str,
    bin_name: &str,
    out_path: &Path,
) -> Result<()> {
    let file = File::open(archive_path)
        .map_err(|e| KisekiError::other(format!("open release zip: {e}")))?;
    let mut archive = zip::ZipArchive::new(file)
        .map_err(|e| KisekiError::other(format!("invalid release zip: {e}")))?;

    for i in 0..archive.len() {
        let mut entry = archive
            .by_index(i)
            .map_err(|e| KisekiError::other(format!("read zip entry {i}: {e}")))?;
        if entry.is_dir() {
            continue;
        }
        let name = entry.name().replace('\\', "/");
        if has_unsafe_zip_path(&name) {
            return Err(KisekiError::unsafe_path(
                &name,
                "release zip contains an unsafe path",
            ));
        }
        if let Some(mode) = entry.unix_mode() {
            if (mode & 0o170000) == 0o120000 {
                return Err(KisekiError::unsafe_path(
                    &name,
                    "release zip contains a disallowed symlink",
                ));
            }
        }
        if name == expected_nested || name == bin_name {
            let written = copy_bounded_entry(&mut entry, out_path, MAX_BINARY_BYTES)?;
            if written == 0 {
                return Err(KisekiError::other(
                    "extracted empty binary from release zip",
                ));
            }
            return Ok(());
        }
    }

    Err(KisekiError::other(format!(
        "executable `{expected_nested}` not found inside release zip"
    )))
}

// ---------------------------------------------------------------------------
// Atomic binary replacement, health check & rollback
// ---------------------------------------------------------------------------

fn verify_binary_health(bin_path: &Path, expected_version: &Version) -> Result<String> {
    let output = Command::new(bin_path)
        .arg("--version")
        .env_remove("KISEKI_TEST_CURRENT_VERSION")
        .stdin(Stdio::null())
        .output()
        .map_err(|e| {
            KisekiError::other(format!(
                "health check failed to execute `{}`: {e}",
                bin_path.display()
            ))
        })?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(KisekiError::other(format!(
            "health check `{} --version` exited with {} ({})",
            bin_path.display(),
            output.status,
            stderr.trim()
        )));
    }
    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
    let expected = expected_version.to_string();
    if !stdout.contains(&expected) {
        return Err(KisekiError::other(format!(
            "health check version mismatch: expected output containing `{expected}`, got `{stdout}`"
        )));
    }
    Ok(stdout)
}

fn replace_executable_atomically(
    extracted_bin: &Path,
    dest: &Path,
    expected_version: &Version,
    target_tag: &str,
    write_receipt: bool,
    staging_dir: &Path,
) -> Result<()> {
    let dest_dir = dest.parent().ok_or_else(|| {
        KisekiError::other(format!(
            "invalid destination binary path `{}`",
            dest.display()
        ))
    })?;
    let pid = std::process::id();
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.subsec_nanos())
        .unwrap_or(0);
    let ext = if cfg!(windows) { ".exe" } else { "" };

    // Copy into the destination directory first so every rename is same-FS atomic.
    let staged_new = dest_dir.join(format!(".kiseki.new.{pid}.{nanos}{ext}"));
    if let Err(err) = fs::copy(extracted_bin, &staged_new) {
        let _ = fs::remove_file(&staged_new);
        return Err(KisekiError::other(format!(
            "failed to stage new binary in `{}`: {err}",
            dest_dir.display()
        )));
    }
    if let Err(err) = set_executable(&staged_new) {
        let _ = fs::remove_file(&staged_new);
        return Err(err);
    }

    // Pre-swap health check on the staged copy (before touching the live binary).
    if let Err(err) = verify_binary_health(&staged_new, expected_version) {
        let _ = fs::remove_file(&staged_new);
        return Err(err);
    }

    // Platform-specific swap with post-swap verification & automatic rollback.
    #[cfg(unix)]
    {
        let backup = dest_dir.join(format!(".kiseki.bak.{pid}.{nanos}"));
        let backup_created = if dest.exists() {
            fs::hard_link(dest, &backup)
                .or_else(|_| fs::copy(dest, &backup).map(|_| ()))
                .is_ok()
        } else {
            false
        };

        // Single atomic POSIX rename(2): creates a fresh inode (required on macOS
        // ARM64 to avoid vnode code-signature SIGKILL) with zero ENOENT window.
        if let Err(err) = fs::rename(&staged_new, dest) {
            let _ = fs::remove_file(&staged_new);
            if backup_created {
                let _ = fs::remove_file(&backup);
            }
            return Err(KisekiError::other(format!(
                "failed to replace `{}`: {err}",
                dest.display()
            )));
        }

        if let Err(err) = verify_binary_health(dest, expected_version) {
            if backup_created {
                let _ = fs::rename(&backup, dest);
            }
            return Err(KisekiError::other(format!(
                "post-update verification failed (rolled back): {err}"
            )));
        }
        if backup_created {
            let _ = fs::remove_file(&backup);
        }
    }

    #[cfg(windows)]
    {
        // Plan 2A: Windows locks the running image against deletion/overwrite,
        // but allows renaming it within the same directory.
        let old_path = dest_dir.join(WINDOWS_OLD_BINARY_NAME);
        let _ = fs::remove_file(&old_path);

        let renamed_old = if dest.exists() {
            fs::rename(dest, &old_path).map_err(|err| {
                let _ = fs::remove_file(&staged_new);
                KisekiError::other(format!(
                    "failed to move current executable `{}` aside: {err}",
                    dest.display()
                ))
            })?;
            true
        } else {
            false
        };

        if let Err(err) = fs::rename(&staged_new, dest) {
            let _ = fs::remove_file(&staged_new);
            if renamed_old {
                let _ = fs::rename(&old_path, dest);
            }
            return Err(KisekiError::other(format!(
                "failed to install new executable `{}`: {err}",
                dest.display()
            )));
        }

        if let Err(err) = verify_binary_health(dest, expected_version) {
            let failed_tmp = dest_dir.join(format!(".kiseki.failed.{pid}.{nanos}.exe"));
            let _ = fs::rename(dest, &failed_tmp);
            if renamed_old {
                let _ = fs::rename(&old_path, dest);
            }
            let _ = fs::remove_file(&failed_tmp);
            return Err(KisekiError::other(format!(
                "post-update verification failed (rolled back): {err}"
            )));
        }
        // `.kiseki.exe.old` stays until the next `kiseki update` / `doctor --fix` /
        // `uninstall` because the current process image still points to it.
    }

    // Update sibling `.kiseki-release` receipt so `install.sh` / `install.ps1`
    // offline verification remains consistent.
    if write_receipt {
        if let Ok(bin_sha) = sha256_file(dest) {
            let tmp_receipt = staging_dir.join("core.receipt");
            if fs::write(&tmp_receipt, format!("{target_tag}\t{bin_sha}\n")).is_ok() {
                let _ =
                    atomic_install_file(&tmp_receipt, &dest_dir.join(RELEASE_RECEIPT_NAME), false);
            }
        }
    }

    Ok(())
}

// ---------------------------------------------------------------------------
// Post-update sync via the newly installed binary
// ---------------------------------------------------------------------------

#[allow(clippy::too_many_arguments)]
fn run_post_update_sync(
    new_bin: &Path,
    platform: &dyn Platform,
    paths: &KisekiPaths,
    options: &UpdateOptions,
    target_tag: &str,
    checksums_path: &Path,
    has_receipt: bool,
    warnings: &mut Vec<String>,
) -> PostUpdateSync {
    let mut sync = PostUpdateSync::default();
    let capture_output = options.json || options.quiet;

    // 1. Sync vendored tools (OMP / Fastfetch / bat / fzf / zoxide) when standalone
    //    install uses vendor/bin or caller explicitly asked for `--with-fonts`. Never
    //    surprise-downloads fonts.
    let vendor_bin = deps::installer_bin(platform);
    let has_vendored_tools = has_receipt
        || fs::read_dir(&vendor_bin)
            .ok()
            .and_then(|mut it| it.next())
            .is_some();
    if !options.skip_deps && (options.with_fonts || has_vendored_tools) {
        sync.deps_ran = true;
        let mut cmd = Command::new(new_bin);
        cmd.arg("--lang")
            .arg(options.lang.as_str())
            .arg("deps")
            .arg("install")
            .arg("--version")
            .arg(target_tag)
            .arg("--repo")
            .arg(&options.repo)
            .arg("--checksums")
            .arg(checksums_path)
            .env_remove("KISEKI_TEST_CURRENT_VERSION");
        if !options.with_fonts {
            cmd.arg("--only-tools");
        }
        if let Some(mirror) = options.mirror.as_deref() {
            cmd.arg("--mirror").arg(mirror);
        }
        if let Some(dl_base) = options.dl_base.as_deref() {
            cmd.arg("--dl-base").arg(dl_base);
        }
        if capture_output {
            cmd.arg("--quiet")
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());
        } else {
            cmd.stdin(Stdio::null());
        }

        let res = if capture_output {
            cmd.output().map(|out| {
                (
                    out.status.success(),
                    String::from_utf8_lossy(&out.stderr).trim().to_string(),
                )
            })
        } else {
            cmd.status().map(|st| (st.success(), String::new()))
        };
        match res {
            Ok((true, _)) => sync.deps_ok = true,
            Ok((false, stderr)) => {
                let msg = if stderr.is_empty() {
                    options
                        .lang
                        .pick(
                            "外部工具依赖同步未完成，可稍后运行 `kiseki deps install --only-tools` 重试。",
                            "Vendored tool sync did not complete; run `kiseki deps install --only-tools` to retry.",
                        )
                        .to_string()
                } else {
                    stderr
                };
                sync.deps_error = Some(msg.clone());
                warnings.push(msg);
            }
            Err(err) => {
                let msg = format!("could not invoke `kiseki deps install`: {err}");
                sync.deps_error = Some(msg.clone());
                warnings.push(msg);
            }
        }
    }

    // 2. Refresh embedded official themes & generated/ artifacts via the new binary
    //    if `state.json` exists (preserves all user overrides, never clears screen).
    if !options.no_refresh && paths.state_file().is_file() {
        sync.refresh_ran = true;
        let out = Command::new(new_bin)
            .arg("--quiet")
            .arg("_post-update")
            .env_remove("KISEKI_TEST_CURRENT_VERSION")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output();
        match out {
            Ok(o) if o.status.success() => sync.refresh_ok = true,
            Ok(o) => {
                let stderr = String::from_utf8_lossy(&o.stderr).trim().to_string();
                // Downgrading to an older binary that predates `_post-update` is benign.
                if stderr.contains("unrecognized subcommand") {
                    sync.refresh_ran = false;
                } else {
                    let msg = if stderr.is_empty() {
                        options
                            .lang
                            .pick(
                                "未能自动刷新当前主题产物，可运行 `kiseki status` 检查。",
                                "Could not refresh generated theme artifacts automatically.",
                            )
                            .to_string()
                    } else {
                        stderr
                    };
                    sync.refresh_error = Some(msg.clone());
                    warnings.push(msg);
                }
            }
            Err(err) => {
                let msg = format!("post-update refresh failed: {err}");
                sync.refresh_error = Some(msg.clone());
                warnings.push(msg);
            }
        }
    }

    sync
}

fn ahead_of_channel_hint(
    current: &Version,
    latest: &Version,
    channel: UpdateChannel,
    lang: Lang,
) -> String {
    match (channel, lang) {
        (UpdateChannel::Stable, Lang::Zh) => format!(
            "当前版本 v{current} 高于最新正式版 v{latest}（已处于 stable 通道，将在下个正式版发布时自动跟进；如需立即回退请加 `--force`）。"
        ),
        (UpdateChannel::Stable, Lang::En) => format!(
            "Current v{current} is ahead of latest stable v{latest} (on `stable` channel; will upgrade automatically on the next stable release, or pass `--force` to downgrade now)."
        ),
        (UpdateChannel::Beta, Lang::Zh) => format!(
            "当前版本 v{current} 高于最新已发布版本 v{latest}。"
        ),
        (UpdateChannel::Beta, Lang::En) => format!(
            "Current v{current} is ahead of latest published release v{latest}."
        ),
    }
}

// ---------------------------------------------------------------------------
// Single-line TTY progress bar for binary archive download
// ---------------------------------------------------------------------------

struct SingleProgressBar {
    label: String,
    mirror: String,
    enabled: bool,
    is_tty: bool,
    color: bool,
    lang: Lang,
    frame: usize,
    started: Instant,
    last_render: Instant,
    printed_tty_line: bool,
}

impl SingleProgressBar {
    fn new(
        label: &str,
        mirror: &str,
        enabled: bool,
        is_tty: bool,
        color: bool,
        lang: Lang,
    ) -> Self {
        if enabled && !is_tty {
            match lang {
                Lang::Zh => eprintln!("  ↓ 下载 {label} ({mirror})..."),
                Lang::En => eprintln!("  ↓ Downloading {label} ({mirror})..."),
            }
        }
        let now = Instant::now();
        Self {
            label: label.to_string(),
            mirror: mirror.to_string(),
            enabled,
            is_tty,
            color,
            lang,
            frame: 0,
            started: now,
            last_render: now.checked_sub(Duration::from_secs(1)).unwrap_or(now),
            printed_tty_line: false,
        }
    }

    fn on_event(&mut self, ev: DownloadEvent) {
        if !self.enabled || !self.is_tty {
            return;
        }
        let force = matches!(
            ev,
            DownloadEvent::Started { .. }
                | DownloadEvent::Retrying { .. }
                | DownloadEvent::Verifying { .. }
        );
        if !force && self.last_render.elapsed() < Duration::from_millis(80) {
            return;
        }
        self.last_render = Instant::now();
        let spinner = SPINNER[self.frame % SPINNER.len()];
        self.frame = self.frame.wrapping_add(1);

        let term_cols = crossterm::terminal::size()
            .map(|(w, _)| w as usize)
            .unwrap_or(80)
            .max(40);
        let max_cols = term_cols.saturating_sub(1);
        let label_limit = if term_cols >= 110 {
            40
        } else if term_cols >= 90 {
            28
        } else {
            20
        };
        let short_label = truncate_label(&self.label, label_limit);
        let bar_width = if term_cols >= 100 {
            18
        } else if term_cols >= 80 {
            12
        } else {
            8
        };

        let raw_line = match ev {
            DownloadEvent::Started { offset, total } => self.format_dl_line(
                spinner,
                &short_label,
                bar_width,
                term_cols,
                offset,
                total,
                0.0,
            ),
            DownloadEvent::Progress {
                downloaded,
                total,
                speed_bps,
            } => self.format_dl_line(
                spinner,
                &short_label,
                bar_width,
                term_cols,
                downloaded,
                total,
                speed_bps,
            ),
            DownloadEvent::Retrying { attempt, max } => {
                let msg = match self.lang {
                    Lang::Zh => format!("断点续传 ({attempt}/{max})…"),
                    Lang::En => format!("resuming ({attempt}/{max})…"),
                };
                format!(
                    "  {} {}  {}",
                    paint(self.color, "1;33", spinner),
                    short_label,
                    paint(self.color, "1;33", &msg)
                )
            }
            DownloadEvent::Verifying { total } => {
                let bar = render_bar(1.0, bar_width, self.color);
                format!(
                    "  {} {}  {bar}  {} ({})",
                    paint(self.color, "1;36", spinner),
                    short_label,
                    paint(
                        self.color,
                        "1;36",
                        self.lang.pick("校验 SHA-256…", "verifying SHA-256…")
                    ),
                    format_bytes(total)
                )
            }
        };
        let line = crate::release_net::truncate_ansi_to_width(&raw_line, max_cols);
        let mut stderr = io::stderr().lock();
        let _ = write!(stderr, "\r\x1b[2K{line}");
        let _ = stderr.flush();
        self.printed_tty_line = true;
    }

    #[allow(clippy::too_many_arguments)]
    fn format_dl_line(
        &self,
        spinner: &str,
        label: &str,
        bar_width: usize,
        term_cols: usize,
        downloaded: u64,
        total: Option<u64>,
        speed_bps: f64,
    ) -> String {
        let icon = paint(self.color, "1;36", spinner);
        let prog = match total {
            Some(total) if total > 0 => {
                let ratio = (downloaded as f64 / total as f64).clamp(0.0, 1.0);
                let pct = (ratio * 100.0).round() as u32;
                let bar = render_bar(ratio, bar_width, self.color);
                let eta = if term_cols >= 90 && total > downloaded && speed_bps > 1024.0 {
                    let secs = ((total - downloaded) as f64 / speed_bps).ceil() as u64;
                    format!(" · ETA {}", format_eta(secs))
                } else {
                    String::new()
                };
                format!(
                    "{bar} {:>3}% {}/{}{eta}",
                    pct,
                    format_bytes(downloaded),
                    format_bytes(total)
                )
            }
            _ => {
                let bar = render_indeterminate_bar(self.frame, bar_width, self.color);
                format!("{bar} {}", format_bytes(downloaded))
            }
        };
        let speed = if speed_bps >= 1.0 {
            format!(" · {}", format_speed(speed_bps))
        } else {
            String::new()
        };
        let mirror = if term_cols >= 104 && !self.mirror.is_empty() {
            format!("  {}", paint(self.color, "2", &self.mirror))
        } else {
            String::new()
        };
        format!("  {icon} {label} {prog}{speed}{mirror}")
    }

    fn finish_ok(&mut self, bytes: u64) {
        if !self.enabled {
            return;
        }
        let elapsed = self.started.elapsed().as_secs_f64();
        let summary = match self.lang {
            Lang::Zh => format!(
                "  {} {}  SHA-256 校验通过 ({} · {elapsed:.1}s · {})",
                paint(self.color, "1;32", "✓"),
                self.label,
                format_bytes(bytes),
                self.mirror
            ),
            Lang::En => format!(
                "  {} {}  SHA-256 verified ({} · {elapsed:.1}s · {})",
                paint(self.color, "1;32", "✓"),
                self.label,
                format_bytes(bytes),
                self.mirror
            ),
        };
        if self.is_tty {
            let mut stderr = io::stderr().lock();
            let _ = writeln!(stderr, "\r\x1b[2K{summary}");
            let _ = stderr.flush();
            self.printed_tty_line = false;
        } else {
            eprintln!("{summary}");
        }
    }

    fn finish_err(&mut self) {
        if self.is_tty && self.printed_tty_line {
            let mut stderr = io::stderr().lock();
            let _ = write!(stderr, "\r\x1b[2K");
            let _ = stderr.flush();
            self.printed_tty_line = false;
        }
    }
}

fn truncate_label(s: &str, max_chars: usize) -> String {
    let count = s.chars().count();
    if count <= max_chars {
        return s.to_string();
    }
    if max_chars <= 3 {
        return s.chars().take(max_chars).collect();
    }
    // Keep prefix + suffix (extension / arch) readable when truncating long archive names.
    let head = max_chars.saturating_sub(8).max(4);
    let tail = max_chars.saturating_sub(head + 1);
    let prefix: String = s.chars().take(head).collect();
    let suffix: String = s.chars().skip(count.saturating_sub(tail)).collect();
    format!("{prefix}…{suffix}")
}

// ---------------------------------------------------------------------------
// Unit tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use kiseki_platform::MockPlatform;

    #[test]
    fn classifies_homebrew_nix_cargo_source_and_standalone() {
        let dir = tempfile::tempdir().unwrap();
        let platform = MockPlatform::new(dir.path());
        platform.set_env("HOME", dir.path().to_str().unwrap());

        // Homebrew ARM64 symlink -> Cellar
        assert!(matches!(
            classify_install_source(
                Path::new("/opt/homebrew/bin/kiseki"),
                Path::new("/opt/homebrew/Cellar/kiseki/2.0.0/bin/kiseki"),
                &platform
            ),
            InstallSource::Homebrew { .. }
        ));

        // Linuxbrew
        assert!(matches!(
            classify_install_source(
                Path::new("/home/linuxbrew/.linuxbrew/bin/kiseki"),
                Path::new("/home/linuxbrew/.linuxbrew/Cellar/kiseki/2.0.0/bin/kiseki"),
                &platform
            ),
            InstallSource::Homebrew { .. }
        ));

        // Nix store
        assert_eq!(
            classify_install_source(
                Path::new("/run/current-system/sw/bin/kiseki"),
                Path::new("/nix/store/abc123-kiseki-2.0.0/bin/kiseki"),
                &platform
            ),
            InstallSource::NixStore
        );

        // Cargo / binstall
        let cargo_bin = dir.path().join(".cargo/bin/kiseki");
        fs::create_dir_all(cargo_bin.parent().unwrap()).unwrap();
        fs::write(&cargo_bin, b"bin").unwrap();
        assert_eq!(
            classify_install_source(&cargo_bin, &cargo_bin, &platform),
            InstallSource::Cargo
        );

        // Local Cargo source build (including symlink from ~/.local/bin/kiseki)
        let repo = dir.path().join("repo");
        let target_bin = repo.join("target/release/kiseki");
        fs::create_dir_all(target_bin.parent().unwrap()).unwrap();
        fs::write(repo.join("Cargo.toml"), b"[workspace]\n").unwrap();
        fs::write(&target_bin, b"bin").unwrap();
        assert_eq!(
            classify_install_source(
                &dir.path().join(".local/bin/kiseki"),
                &target_bin,
                &platform
            ),
            InstallSource::SourceBuild
        );

        // Standalone with `.kiseki-release` receipt
        let standalone_dir = dir.path().join("standalone");
        let standalone_bin = standalone_dir.join("kiseki");
        fs::create_dir_all(&standalone_dir).unwrap();
        fs::write(&standalone_bin, b"bin").unwrap();
        fs::write(
            standalone_dir.join(RELEASE_RECEIPT_NAME),
            "v2.0.0\tdeadbeef\n",
        )
        .unwrap();
        assert_eq!(
            classify_install_source(&standalone_bin, &standalone_bin, &platform),
            InstallSource::Standalone { has_receipt: true }
        );

        // Standalone without receipt in user-writable directory
        let plain_dir = dir.path().join("custom-bin");
        let plain_bin = plain_dir.join("kiseki");
        fs::create_dir_all(&plain_dir).unwrap();
        fs::write(&plain_bin, b"bin").unwrap();
        assert_eq!(
            classify_install_source(&plain_bin, &plain_bin, &platform),
            InstallSource::Standalone { has_receipt: false }
        );

        // Protected system prefix
        assert!(matches!(
            classify_install_source(
                Path::new("/usr/bin/kiseki"),
                Path::new("/usr/bin/kiseki"),
                &platform
            ),
            InstallSource::ReadOnly { .. }
        ));
    }

    #[test]
    fn rejects_symlink_and_traversal_in_tar_gz_archive() {
        let dir = tempfile::tempdir().unwrap();
        let archive_path = dir.path().join("evil.tar.gz");
        {
            let f = File::create(&archive_path).unwrap();
            let enc = flate2::write::GzEncoder::new(f, flate2::Compression::default());
            let mut builder = tar::Builder::new(enc);
            let mut header = tar::Header::new_gnu();
            header.set_entry_type(tar::EntryType::Symlink);
            header.set_size(0);
            header.set_cksum();
            builder
                .append_link(
                    &mut header,
                    "kiseki-v2.0.0-x86_64-unknown-linux-musl/kiseki",
                    "/etc/passwd",
                )
                .unwrap();
            builder.into_inner().unwrap().finish().unwrap();
        }
        let out = dir.path().join("kiseki");
        let err = extract_binary_from_tar_gz(
            &archive_path,
            "kiseki-v2.0.0-x86_64-unknown-linux-musl/kiseki",
            "kiseki",
            &out,
        )
        .unwrap_err();
        assert!(err.to_string().contains("symlink"), "{err}");
    }

    #[test]
    fn extracts_binary_from_tar_gz_and_zip_archives() {
        let dir = tempfile::tempdir().unwrap();

        // tar.gz
        let tgz = dir.path().join("ok.tar.gz");
        {
            let f = File::create(&tgz).unwrap();
            let enc = flate2::write::GzEncoder::new(f, flate2::Compression::default());
            let mut builder = tar::Builder::new(enc);
            let payload = b"#!/bin/sh\necho kiseki 2.0.1\n";
            let mut header = tar::Header::new_gnu();
            header.set_size(payload.len() as u64);
            header.set_mode(0o755);
            header.set_cksum();
            builder
                .append_data(
                    &mut header,
                    "kiseki-v2.0.1-aarch64-apple-darwin/kiseki",
                    &payload[..],
                )
                .unwrap();
            builder.into_inner().unwrap().finish().unwrap();
        }
        let out_unix = dir.path().join("kiseki-unix");
        extract_binary_from_archive(&tgz, "v2.0.1", "aarch64-apple-darwin", &out_unix).unwrap();
        assert_eq!(
            fs::read(&out_unix).unwrap(),
            b"#!/bin/sh\necho kiseki 2.0.1\n"
        );

        // zip
        let zip_path = dir.path().join("ok.zip");
        {
            let f = File::create(&zip_path).unwrap();
            let mut zw = zip::ZipWriter::new(f);
            let opts = zip::write::SimpleFileOptions::default();
            zw.start_file("kiseki-v2.0.1-x86_64-pc-windows-msvc/kiseki.exe", opts)
                .unwrap();
            zw.write_all(b"MZ-fake-exe").unwrap();
            zw.finish().unwrap();
        }
        let out_win = dir.path().join("kiseki.exe");
        extract_binary_from_archive(&zip_path, "v2.0.1", "x86_64-pc-windows-msvc", &out_win)
            .unwrap();
        assert_eq!(fs::read(&out_win).unwrap(), b"MZ-fake-exe");
    }

    #[test]
    fn cleanup_stale_old_binary_removes_sibling_windows_backup() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("kiseki.exe");
        let old = dir.path().join(WINDOWS_OLD_BINARY_NAME);
        fs::write(&exe, b"new").unwrap();
        fs::write(&old, b"old").unwrap();
        assert!(cleanup_stale_old_binary(&exe));
        assert!(!old.exists());
        assert!(!cleanup_stale_old_binary(&exe));
    }
}
