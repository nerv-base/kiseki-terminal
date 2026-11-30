//! Shared release mirror routing, channel resolution, checksum verification,
//! streaming Range-resumable downloads, and terminal progress bar helpers.
//!
//! Used by both [`crate::deps_install`] (`kiseki deps install` / `kiseki fonts install`)
//! and [`crate::self_update`] (`kiseki update`).

use std::collections::VecDeque;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use kiseki_platform::Platform;
use kiseki_state::UpdateChannel;
use kiseki_types::{KisekiError, Result};
use semver::Version;
use sha2::{Digest, Sha256};

pub const DEFAULT_REPO: &str = "nerv-base/kiseki-terminal";
pub const CN_ORIGIN: &str = "https://kiseki-dl.nerv-base.com";
pub const GLOBAL_ORIGIN: &str = "https://dl.kisekiterm.dev";

pub const MAX_MANIFEST_BYTES: u64 = 2 * 1024 * 1024;
pub const MAX_RESUME_ATTEMPTS: usize = 3;
pub const CHUNK_SIZE: usize = 64 * 1024;
/// Default byte size per HTTP `Range` segment for multi-connection chunked
/// downloads (8 MiB stays comfortably inside EdgeOne's ~10 MB per-request burst
/// window so every parallel chunk transfers at full burst speed).
pub const DEFAULT_RANGE_CHUNK_SIZE: u64 = 8 * 1024 * 1024;
pub const USER_AGENT: &str = concat!("kiseki-cli/", env!("CARGO_PKG_VERSION"));
pub const SPINNER: &[&str] = &["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];

/// Runtime timeouts (can be shortened in unit/integration tests via
/// `KISEKI_TEST_IO_TIMEOUT_MS`).
#[derive(Debug, Clone, Copy)]
pub struct IoTimeouts {
    pub resolve: Duration,
    pub connect: Duration,
    pub send_request: Duration,
    pub recv_response: Duration,
    pub per_read: Duration,
    pub meta_global: Duration,
}

impl IoTimeouts {
    pub fn from_env(platform: &dyn Platform) -> Self {
        if let Some(ms) = platform
            .env_var("KISEKI_TEST_IO_TIMEOUT_MS")
            .and_then(|v| v.parse::<u64>().ok())
            .filter(|&v| v > 0)
        {
            let d = Duration::from_millis(ms);
            return Self {
                resolve: d,
                connect: d,
                send_request: d,
                recv_response: d,
                per_read: d,
                meta_global: d.max(Duration::from_millis(500)),
            };
        }
        Self {
            resolve: Duration::from_secs(8),
            connect: Duration::from_secs(10),
            send_request: Duration::from_secs(15),
            recv_response: Duration::from_secs(30),
            // Per-socket-read stall timeout restarts on every chunk so large
            // archives finish reliably while stalled mirrors fail fast.
            per_read: Duration::from_secs(30),
            meta_global: Duration::from_secs(15),
        }
    }

    pub fn meta_agent(self) -> ureq::Agent {
        ureq::Agent::config_builder()
            .timeout_resolve(Some(self.resolve))
            .timeout_connect(Some(self.connect))
            .timeout_global(Some(self.meta_global))
            .http_status_as_error(false)
            .build()
            .into()
    }

    pub fn stream_agent(self) -> ureq::Agent {
        ureq::Agent::config_builder()
            .timeout_resolve(Some(self.resolve))
            .timeout_connect(Some(self.connect))
            .timeout_send_request(Some(self.send_request))
            .timeout_recv_response(Some(self.recv_response))
            .timeout_per_read(Some(self.per_read))
            .timeout_recv_body(None)
            .timeout_global(None)
            .http_status_as_error(false)
            .build()
            .into()
    }
}

/// Resolved release pointer returned by mirror JSON or the GitHub Releases API.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleasePointer {
    pub tag: String,
    pub version: Version,
    pub prerelease: bool,
    /// True when the caller requested `stable` but no stable v2 release has
    /// been published yet (pre-GA window), so we fell back to the newest v2
    /// prerelease.
    pub fallback_prerelease: bool,
    pub published_at: Option<String>,
    pub release_url: String,
    pub source: String,
}

/// Progress notifications emitted by [`stream_download_with_resume`].
#[derive(Debug, Clone, Copy)]
pub enum DownloadEvent {
    Started {
        offset: u64,
        total: Option<u64>,
    },
    Progress {
        downloaded: u64,
        total: Option<u64>,
        speed_bps: f64,
    },
    Retrying {
        attempt: usize,
        max: usize,
    },
    Verifying {
        total: u64,
    },
}

// ---------------------------------------------------------------------------
// Mirror origin routing & HTTPS enforcement
// ---------------------------------------------------------------------------

pub fn normalize_origin(raw: &str) -> Option<String> {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return None;
    }
    let stripped = trimmed.strip_suffix("/releases").unwrap_or(trimmed);
    if stripped.is_empty() {
        None
    } else {
        Some(stripped.to_string())
    }
}

pub fn is_loopback_origin(origin: &str) -> bool {
    let rest = origin
        .strip_prefix("http://")
        .or_else(|| origin.strip_prefix("https://"))
        .unwrap_or(origin);
    rest.starts_with("127.0.0.1") || rest.starts_with("localhost") || rest.starts_with("[::1]")
}

pub fn is_loopback_only(dl_base: Option<&str>) -> bool {
    let Some(raw) = dl_base else {
        return false;
    };
    let parts: Vec<String> = raw.split(',').filter_map(normalize_origin).collect();
    !parts.is_empty() && parts.iter().all(|o| is_loopback_origin(o))
}

/// Enforces HTTPS for all non-loopback URLs (RFC-0004 supply-chain invariant).
pub fn validate_https_or_loopback(url: &str) -> Result<()> {
    if url.starts_with("https://") {
        return Ok(());
    }
    if url.starts_with("http://") && is_loopback_origin(url) {
        return Ok(());
    }
    Err(KisekiError::security(format!(
        "refusing insecure non-HTTPS URL `{url}`"
    )))
}

/// Orders mirror origins matching `scripts/install.sh` and `scripts/install.ps1`.
///
/// Explicit `--dl-base` / `KISEKI_DL_BASE` (which may be comma-separated) always
/// comes first. If every explicit origin is a loopback test address, public CDN
/// mirrors are omitted so tests stay 100% hermetic.
pub fn build_mirror_origins(
    dl_base: Option<&str>,
    mirror_pref: Option<&str>,
    platform: &dyn Platform,
) -> Vec<String> {
    let mut ordered = Vec::new();
    fn push_unique(ordered: &mut Vec<String>, raw: &str) {
        if let Some(clean) = normalize_origin(raw) {
            if !ordered.contains(&clean) {
                ordered.push(clean);
            }
        }
    }

    if let Some(raw) = dl_base {
        for part in raw.split(',') {
            push_unique(&mut ordered, part);
        }
        if !ordered.is_empty() && ordered.iter().all(|o| is_loopback_origin(o)) {
            return ordered;
        }
    }

    let pref = mirror_pref
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_ascii_lowercase);
    let prefer_cn = match pref.as_deref() {
        Some("cn") => true,
        Some("global") => false,
        _ => is_utc_plus_8(platform),
    };

    if prefer_cn {
        push_unique(&mut ordered, CN_ORIGIN);
        push_unique(&mut ordered, GLOBAL_ORIGIN);
    } else {
        push_unique(&mut ordered, GLOBAL_ORIGIN);
        push_unique(&mut ordered, CN_ORIGIN);
    }
    ordered
}

fn is_utc_plus_8(platform: &dyn Platform) -> bool {
    if let Some(tz) = platform.env_var("TZ") {
        let lower = tz.to_ascii_lowercase();
        if lower.contains("shanghai")
            || lower.contains("chongqing")
            || lower.contains("beijing")
            || lower.contains("hong_kong")
            || lower.contains("taipei")
            || lower.contains("singapore")
            || lower.contains("cst-8")
            || lower.contains("utc+8")
            || lower == "+0800"
        {
            return true;
        }
    }
    #[cfg(unix)]
    {
        if let Ok(target) = fs::read_link("/etc/localtime") {
            let s = target.to_string_lossy().to_ascii_lowercase();
            if s.contains("shanghai")
                || s.contains("chongqing")
                || s.contains("hong_kong")
                || s.contains("taipei")
                || s.contains("singapore")
                || s.contains("macau")
                || s.contains("harbin")
            {
                return true;
            }
        }
        if let Ok(out) = std::process::Command::new("date").arg("+%z").output() {
            if out.status.success() && String::from_utf8_lossy(&out.stdout).trim() == "+0800" {
                return true;
            }
        }
    }
    #[cfg(windows)]
    {
        if windows_is_utc_plus_8() {
            return true;
        }
    }
    false
}

#[cfg(windows)]
fn windows_is_utc_plus_8() -> bool {
    #[repr(C)]
    struct SystemTime {
        year: u16,
        month: u16,
        day_of_week: u16,
        day: u16,
        hour: u16,
        minute: u16,
        second: u16,
        milliseconds: u16,
    }
    #[repr(C)]
    struct TimeZoneInformation {
        bias: i32,
        standard_name: [u16; 32],
        standard_date: SystemTime,
        standard_bias: i32,
        daylight_name: [u16; 32],
        daylight_date: SystemTime,
        daylight_bias: i32,
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GetTimeZoneInformation(lp_tzi: *mut TimeZoneInformation) -> u32;
    }
    let mut tzi: TimeZoneInformation = unsafe { std::mem::zeroed() };
    let res = unsafe { GetTimeZoneInformation(&mut tzi) };
    res != 0xFFFF_FFFF && tzi.bias == -480
}

// ---------------------------------------------------------------------------
// Tag, SemVer & channel pointer resolution
// ---------------------------------------------------------------------------

pub fn normalize_release_tag(raw: &str) -> Result<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(KisekiError::other("release tag cannot be empty"));
    }
    let with_v = if trimmed.starts_with('v') {
        trimmed.to_string()
    } else {
        format!("v{trimmed}")
    };
    if !with_v
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'+' | b'-'))
    {
        return Err(KisekiError::other(format!(
            "invalid release tag `{trimmed}`"
        )));
    }
    Ok(with_v)
}

pub fn parse_release_version(tag_or_version: &str) -> Result<Version> {
    let clean = tag_or_version
        .trim()
        .strip_prefix('v')
        .unwrap_or_else(|| tag_or_version.trim());
    Version::parse(clean)
        .map_err(|e| KisekiError::other(format!("invalid SemVer `{tag_or_version}`: {e}")))
}

fn default_release_url(repo: &str, tag: &str) -> String {
    format!("https://github.com/{repo}/releases/tag/{tag}")
}

fn parse_pointer_json(
    bytes: &[u8],
    repo: &str,
    source: &str,
    channel: UpdateChannel,
) -> Option<ReleasePointer> {
    let val: serde_json::Value = serde_json::from_slice(bytes).ok()?;
    let raw_tag = val.get("tag").and_then(|v| v.as_str())?;
    if !raw_tag.starts_with("v2.") {
        return None;
    }
    let tag = normalize_release_tag(raw_tag).ok()?;
    let version = parse_release_version(&tag).ok()?;
    let prerelease = val
        .get("prerelease")
        .and_then(|v| v.as_bool())
        .unwrap_or(!version.pre.is_empty());
    let published_at = val
        .get("publishedAt")
        .and_then(|v| v.as_str())
        .map(str::to_string);
    let release_url = val
        .get("releaseUrl")
        .and_then(|v| v.as_str())
        .filter(|s| !s.trim().is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| default_release_url(repo, &tag));
    Some(ReleasePointer {
        tag,
        version,
        prerelease,
        fallback_prerelease: channel.is_stable() && prerelease,
        published_at,
        release_url,
        source: source.to_string(),
    })
}

/// Resolves the latest release pointer for `channel` across mirrors in priority
/// order, falling back to the GitHub Releases API (unless `loopback_only`).
///
/// * `Stable` queries `/releases/latest.json` (which only holds stable v2 tags
///   once GA ships, or a pre-GA prerelease marked `"prerelease": true` before
///   the first stable v2 release exists).
/// * `Beta` queries `/releases/prerelease.json` first and falls back to
///   `/releases/latest.json`, selecting the higher SemVer if both are needed.
pub fn resolve_channel_release(
    agent: &ureq::Agent,
    channel: UpdateChannel,
    mirrors: &[String],
    repo: &str,
    loopback_only: bool,
) -> Result<ReleasePointer> {
    let pointer_paths: &[&str] = match channel {
        UpdateChannel::Stable => &["releases/latest.json"],
        UpdateChannel::Beta => &["releases/prerelease.json", "releases/latest.json"],
    };

    for path in pointer_paths {
        for origin in mirrors {
            let url = format!("{origin}/{path}");
            if validate_https_or_loopback(&url).is_err() {
                continue;
            }
            if let Ok(bytes) = fetch_small_bytes(agent, &url, 64 * 1024) {
                if let Some(pointer) =
                    parse_pointer_json(&bytes, repo, &short_host(origin), channel)
                {
                    return Ok(pointer);
                }
            }
        }
    }

    if loopback_only {
        return Err(KisekiError::other(
            "could not resolve release metadata from configured local mirror",
        ));
    }

    let api_url = format!("https://api.github.com/repos/{repo}/releases");
    let bytes = fetch_small_bytes(agent, &api_url, MAX_MANIFEST_BYTES)?;
    let releases: Vec<serde_json::Value> = serde_json::from_slice(&bytes)
        .map_err(|e| KisekiError::other(format!("invalid GitHub releases JSON: {e}")))?;

    let mut best_stable: Option<ReleasePointer> = None;
    let mut best_any: Option<ReleasePointer> = None;

    for rel in releases {
        if rel.get("draft").and_then(|v| v.as_bool()).unwrap_or(false) {
            continue;
        }
        let Some(raw_tag) = rel.get("tag_name").and_then(|v| v.as_str()) else {
            continue;
        };
        if !raw_tag.starts_with("v2.") {
            continue;
        }
        let Ok(tag) = normalize_release_tag(raw_tag) else {
            continue;
        };
        let Ok(version) = parse_release_version(&tag) else {
            continue;
        };
        let prerelease = rel
            .get("prerelease")
            .and_then(|v| v.as_bool())
            .unwrap_or(false)
            || !version.pre.is_empty();
        let published_at = rel
            .get("published_at")
            .and_then(|v| v.as_str())
            .map(str::to_string);
        let release_url = rel
            .get("html_url")
            .and_then(|v| v.as_str())
            .filter(|s| !s.trim().is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| default_release_url(repo, &tag));

        let candidate = ReleasePointer {
            tag,
            version,
            prerelease,
            fallback_prerelease: false,
            published_at,
            release_url,
            source: "api.github.com".to_string(),
        };

        if !prerelease
            && best_stable
                .as_ref()
                .is_none_or(|cur| candidate.version > cur.version)
        {
            best_stable = Some(candidate.clone());
        }
        if best_any
            .as_ref()
            .is_none_or(|cur| candidate.version > cur.version)
        {
            best_any = Some(candidate);
        }
    }

    match channel {
        UpdateChannel::Stable => {
            if let Some(stable) = best_stable {
                Ok(stable)
            } else if let Some(mut pre) = best_any {
                pre.fallback_prerelease = pre.prerelease;
                Ok(pre)
            } else {
                Err(KisekiError::other(format!(
                    "no published v2 release found for {repo}"
                )))
            }
        }
        UpdateChannel::Beta => best_any
            .ok_or_else(|| KisekiError::other(format!("no published v2 release found for {repo}"))),
    }
}

pub fn resolve_latest_tag(
    agent: &ureq::Agent,
    mirrors: &[String],
    repo: &str,
    loopback_only: bool,
) -> Result<String> {
    resolve_channel_release(agent, UpdateChannel::Stable, mirrors, repo, loopback_only)
        .map(|p| p.tag)
}

// ---------------------------------------------------------------------------
// HTTP fetching, checksums & Range-resumable streaming download
// ---------------------------------------------------------------------------

pub fn fetch_small_bytes(agent: &ureq::Agent, url: &str, max_bytes: u64) -> Result<Vec<u8>> {
    validate_https_or_loopback(url)?;
    let resp = agent
        .get(url)
        .header("User-Agent", USER_AGENT)
        .call()
        .map_err(|e| KisekiError::other(format!("HTTP error: {e}")))?;
    let status = resp.status().as_u16();
    if !(200..300).contains(&status) {
        return Err(KisekiError::other(format!("HTTP {status}")));
    }
    let mut out = Vec::new();
    resp.into_body()
        .into_reader()
        .take(max_bytes + 1)
        .read_to_end(&mut out)
        .map_err(|e| KisekiError::other(format!("read error: {e}")))?;
    if out.len() as u64 > max_bytes {
        return Err(KisekiError::other(format!(
            "response exceeded {max_bytes} bytes"
        )));
    }
    Ok(out)
}

pub fn fetch_release_asset(
    agent: &ureq::Agent,
    tag: &str,
    asset_name: &str,
    mirrors: &[String],
    repo: &str,
    loopback_only: bool,
) -> Result<Vec<u8>> {
    let mut urls: Vec<String> = mirrors
        .iter()
        .map(|origin| format!("{origin}/releases/{tag}/{asset_name}"))
        .collect();
    if !loopback_only {
        urls.push(format!(
            "https://github.com/{repo}/releases/download/{tag}/{asset_name}"
        ));
    }
    let mut errors = Vec::new();
    for url in urls {
        match fetch_small_bytes(agent, &url, MAX_MANIFEST_BYTES) {
            Ok(bytes) => return Ok(bytes),
            Err(err) => errors.push(format!("{url}: {err}")),
        }
    }
    Err(KisekiError::other(format!(
        "failed to fetch {asset_name} for {tag}: {}",
        errors.join("; ")
    )))
}

/// Streams a single URL to `dest_path`, computing SHA-256 on the fly and
/// resuming via HTTP `Range` on transient mid-stream I/O errors or truncation.
pub fn stream_download_with_resume<F>(
    agent: &ureq::Agent,
    url: &str,
    dest_path: &Path,
    expected_sha256: &str,
    mut on_event: F,
) -> Result<u64>
where
    F: FnMut(DownloadEvent),
{
    validate_https_or_loopback(url)?;
    let mut offset: u64 = 0;
    let mut expected_total: Option<u64> = None;
    let mut hasher = Sha256::new();
    let mut resume_attempts: usize = 0;
    let mut speed_bps: f64 = 0.0;
    let mut buf = vec![0u8; CHUNK_SIZE];

    loop {
        let mut req = agent
            .get(url)
            .header("User-Agent", USER_AGENT)
            .header("Accept-Encoding", "identity");
        if offset > 0 {
            req = req.header("Range", &format!("bytes={offset}-"));
        }

        let resp = match req.call() {
            Ok(resp) => resp,
            Err(err) => {
                if offset > 0 && resume_attempts < MAX_RESUME_ATTEMPTS {
                    resume_attempts += 1;
                    on_event(DownloadEvent::Retrying {
                        attempt: resume_attempts,
                        max: MAX_RESUME_ATTEMPTS,
                    });
                    std::thread::sleep(Duration::from_millis(200 * resume_attempts as u64));
                    continue;
                }
                return Err(KisekiError::other(format!("request failed: {err}")));
            }
        };

        let status = resp.status().as_u16();
        let mut file = match status {
            200 => {
                offset = 0;
                hasher = Sha256::new();
                expected_total = resp
                    .headers()
                    .get("content-length")
                    .and_then(|v| v.to_str().ok())
                    .and_then(|s| s.trim().parse::<u64>().ok());
                File::create(dest_path)
                    .map_err(|e| KisekiError::other(format!("create staging file: {e}")))?
            }
            206 if offset > 0 => {
                let cr = resp
                    .headers()
                    .get("content-range")
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or("");
                let expected_prefix = format!("bytes {offset}-");
                if !cr.starts_with(&expected_prefix) {
                    return Err(KisekiError::other(format!(
                        "unexpected Content-Range `{cr}` for offset {offset}"
                    )));
                }
                if expected_total.is_none() {
                    if let Some((_, total_str)) = cr.rsplit_once('/') {
                        expected_total = total_str.trim().parse::<u64>().ok();
                    }
                }
                OpenOptions::new()
                    .append(true)
                    .open(dest_path)
                    .map_err(|e| KisekiError::other(format!("reopen staging file: {e}")))?
            }
            416 if offset > 0 => {
                offset = 0;
                hasher = Sha256::new();
                let _ = fs::remove_file(dest_path);
                if resume_attempts < MAX_RESUME_ATTEMPTS {
                    resume_attempts += 1;
                    continue;
                }
                return Err(KisekiError::other("HTTP 416 Range Not Satisfiable"));
            }
            other => {
                return Err(KisekiError::other(format!("HTTP {other}")));
            }
        };

        on_event(DownloadEvent::Started {
            offset,
            total: expected_total,
        });

        let mut reader = resp.into_body().into_reader();
        let mut last_tick = Instant::now();
        let mut bytes_since_tick: u64 = 0;
        let mut stream_err: Option<io::Error> = None;

        loop {
            match reader.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    file.write_all(&buf[..n])
                        .map_err(|e| KisekiError::other(format!("write staging file: {e}")))?;
                    hasher.update(&buf[..n]);
                    offset += n as u64;
                    bytes_since_tick += n as u64;

                    let elapsed = last_tick.elapsed();
                    if elapsed >= Duration::from_millis(120) {
                        let inst_bps = bytes_since_tick as f64 / elapsed.as_secs_f64();
                        speed_bps = if speed_bps <= 0.0 {
                            inst_bps
                        } else {
                            speed_bps * 0.65 + inst_bps * 0.35
                        };
                        on_event(DownloadEvent::Progress {
                            downloaded: offset,
                            total: expected_total,
                            speed_bps,
                        });
                        last_tick = Instant::now();
                        bytes_since_tick = 0;
                    }
                }
                Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
                Err(err) => {
                    stream_err = Some(err);
                    break;
                }
            }
        }
        let _ = file.flush();
        drop(file);

        on_event(DownloadEvent::Progress {
            downloaded: offset,
            total: expected_total,
            speed_bps,
        });

        if let Some(err) = stream_err {
            if offset > 0 && resume_attempts < MAX_RESUME_ATTEMPTS {
                resume_attempts += 1;
                on_event(DownloadEvent::Retrying {
                    attempt: resume_attempts,
                    max: MAX_RESUME_ATTEMPTS,
                });
                std::thread::sleep(Duration::from_millis(200 * resume_attempts as u64));
                continue;
            }
            return Err(KisekiError::other(format!("stream read error: {err}")));
        }

        if let Some(total) = expected_total {
            if offset < total {
                if offset > 0 && resume_attempts < MAX_RESUME_ATTEMPTS {
                    resume_attempts += 1;
                    on_event(DownloadEvent::Retrying {
                        attempt: resume_attempts,
                        max: MAX_RESUME_ATTEMPTS,
                    });
                    std::thread::sleep(Duration::from_millis(200 * resume_attempts as u64));
                    continue;
                }
                return Err(KisekiError::other(format!(
                    "truncated download: received {offset} of {total} bytes"
                )));
            }
        }

        on_event(DownloadEvent::Verifying { total: offset });
        let actual_sha = encode_hex(&hasher.finalize());
        if actual_sha != expected_sha256 {
            return Err(KisekiError::other(format!(
                "SHA-256 mismatch (expected {expected_sha256}, got {actual_sha})"
            )));
        }
        return Ok(offset);
    }
}

/// Downloads `url` to `dest_path` using multi-connection parallel HTTP `Range`
/// chunks when the server advertises `Accept-Ranges: bytes` and the payload is
/// larger than `chunk_size`, transparently falling back to single-stream
/// [`stream_download_with_resume`] otherwise.
///
/// Each worker opens its own independent HTTP connection (`timeouts.stream_agent()`)
/// and writes directly to its exact byte offset, then verifies the full file
/// SHA-256 strictly before returning.
#[allow(clippy::too_many_arguments)]
pub fn stream_download_chunked_or_resume<F>(
    timeouts: IoTimeouts,
    agent: &ureq::Agent,
    url: &str,
    dest_path: &Path,
    expected_sha256: &str,
    chunk_workers: usize,
    chunk_size: u64,
    on_event: F,
) -> Result<u64>
where
    F: Fn(DownloadEvent) + Send + Sync,
{
    validate_https_or_loopback(url)?;
    let chunk_size = chunk_size.max(64 * 1024);

    if chunk_workers < 2 {
        return stream_download_with_resume(agent, url, dest_path, expected_sha256, &on_event);
    }

    // Probe server capabilities via HEAD without pulling the body.
    let probe_total = probe_range_support(&timeouts.meta_agent(), url);
    let Some(total) = probe_total.filter(|&len| len > chunk_size) else {
        return stream_download_with_resume(agent, url, dest_path, expected_sha256, &on_event);
    };

    // Build inclusive byte ranges covering [0, total - 1].
    let mut chunks = VecDeque::new();
    let mut start = 0u64;
    while start < total {
        let end = (start + chunk_size - 1).min(total - 1);
        chunks.push_back((start, end));
        start = end + 1;
    }
    if chunks.len() < 2 {
        return stream_download_with_resume(agent, url, dest_path, expected_sha256, &on_event);
    }

    // Pre-allocate destination file so concurrent workers can seek & write safely.
    {
        let file = File::create(dest_path)
            .map_err(|e| KisekiError::other(format!("create staging file: {e}")))?;
        file.set_len(total)
            .map_err(|e| KisekiError::other(format!("preallocate staging file: {e}")))?;
    }

    on_event(DownloadEvent::Started {
        offset: 0,
        total: Some(total),
    });

    let worker_count = chunk_workers.clamp(2, 12).min(chunks.len());
    let queue = Arc::new(Mutex::new(chunks));
    let downloaded = Arc::new(AtomicU64::new(0));
    let aborted = Arc::new(AtomicBool::new(false));
    let fallback_single = Arc::new(AtomicBool::new(false));
    let first_error: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
    let speed_state = Arc::new(Mutex::new((Instant::now(), 0u64, 0.0f64)));

    std::thread::scope(|scope| {
        let mut handles = Vec::with_capacity(worker_count);
        for _ in 0..worker_count {
            let queue_ref = Arc::clone(&queue);
            let dl_ref = Arc::clone(&downloaded);
            let abort_ref = Arc::clone(&aborted);
            let fallback_ref = Arc::clone(&fallback_single);
            let err_ref = Arc::clone(&first_error);
            let speed_ref = Arc::clone(&speed_state);
            let on_ev = &on_event;

            handles.push(scope.spawn(move || {
                let worker_agent = timeouts.stream_agent();
                let mut buf = vec![0u8; CHUNK_SIZE];

                loop {
                    if abort_ref.load(Ordering::Relaxed) {
                        break;
                    }
                    let Some((range_start, range_end)) = queue_ref.lock().unwrap().pop_front()
                    else {
                        break;
                    };

                    let mut file = match OpenOptions::new().write(true).open(dest_path) {
                        Ok(f) => f,
                        Err(e) => {
                            record_chunk_error(
                                &abort_ref,
                                &err_ref,
                                format!("open staging file: {e}"),
                            );
                            break;
                        }
                    };

                    let expected_len = range_end - range_start + 1;
                    let mut written: u64 = 0;
                    let mut attempts: usize = 0;

                    while written < expected_len && !abort_ref.load(Ordering::Relaxed) {
                        let cur_start = range_start + written;
                        let resp = match worker_agent
                            .get(url)
                            .header("User-Agent", USER_AGENT)
                            .header("Accept-Encoding", "identity")
                            .header("Range", &format!("bytes={cur_start}-{range_end}"))
                            .call()
                        {
                            Ok(r) => r,
                            Err(err) => {
                                if attempts < MAX_RESUME_ATTEMPTS {
                                    attempts += 1;
                                    on_ev(DownloadEvent::Retrying {
                                        attempt: attempts,
                                        max: MAX_RESUME_ATTEMPTS,
                                    });
                                    std::thread::sleep(Duration::from_millis(
                                        200 * attempts as u64,
                                    ));
                                    continue;
                                }
                                record_chunk_error(
                                    &abort_ref,
                                    &err_ref,
                                    format!("chunk {cur_start}-{range_end} failed: {err}"),
                                );
                                break;
                            }
                        };

                        let status = resp.status().as_u16();
                        if status == 200 {
                            // Server ignored Range header despite HEAD Accept-Ranges; fall back cleanly.
                            fallback_ref.store(true, Ordering::SeqCst);
                            abort_ref.store(true, Ordering::SeqCst);
                            break;
                        }
                        if status != 206 {
                            if attempts < MAX_RESUME_ATTEMPTS && (500..600).contains(&status) {
                                attempts += 1;
                                std::thread::sleep(Duration::from_millis(200 * attempts as u64));
                                continue;
                            }
                            record_chunk_error(
                                &abort_ref,
                                &err_ref,
                                format!("HTTP {status} for range {cur_start}-{range_end}"),
                            );
                            break;
                        }

                        let cr = resp
                            .headers()
                            .get("content-range")
                            .and_then(|v| v.to_str().ok())
                            .unwrap_or("");
                        let expected_prefix = format!("bytes {cur_start}-");
                        if !cr.starts_with(&expected_prefix) {
                            record_chunk_error(
                                &abort_ref,
                                &err_ref,
                                format!(
                                    "unexpected Content-Range `{cr}` for {cur_start}-{range_end}"
                                ),
                            );
                            break;
                        }

                        if let Err(e) = file.seek(SeekFrom::Start(cur_start)) {
                            record_chunk_error(
                                &abort_ref,
                                &err_ref,
                                format!("seek staging file: {e}"),
                            );
                            break;
                        }

                        let mut reader = resp.into_body().into_reader();
                        let mut io_err: Option<io::Error> = None;

                        while written < expected_len && !abort_ref.load(Ordering::Relaxed) {
                            let remaining = (expected_len - written) as usize;
                            let to_read = buf.len().min(remaining);
                            match reader.read(&mut buf[..to_read]) {
                                Ok(0) => break,
                                Ok(n) => {
                                    if let Err(e) = file.write_all(&buf[..n]) {
                                        record_chunk_error(
                                            &abort_ref,
                                            &err_ref,
                                            format!("write staging file: {e}"),
                                        );
                                        break;
                                    }
                                    written += n as u64;
                                    let agg =
                                        dl_ref.fetch_add(n as u64, Ordering::Relaxed) + n as u64;
                                    maybe_emit_chunk_progress(&speed_ref, agg, total, on_ev);
                                }
                                Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
                                Err(err) => {
                                    io_err = Some(err);
                                    break;
                                }
                            }
                        }

                        if abort_ref.load(Ordering::Relaxed) {
                            break;
                        }

                        if written < expected_len {
                            if attempts < MAX_RESUME_ATTEMPTS {
                                attempts += 1;
                                on_ev(DownloadEvent::Retrying {
                                    attempt: attempts,
                                    max: MAX_RESUME_ATTEMPTS,
                                });
                                std::thread::sleep(Duration::from_millis(200 * attempts as u64));
                                continue;
                            }
                            let detail = io_err.map(|e| e.to_string()).unwrap_or_else(|| {
                                format!("short read ({written}/{expected_len} bytes)")
                            });
                            record_chunk_error(
                                &abort_ref,
                                &err_ref,
                                format!("chunk {range_start}-{range_end} incomplete: {detail}"),
                            );
                            break;
                        }
                    }

                    let _ = file.flush();
                }
            }));
        }

        for h in handles {
            let _ = h.join();
        }
    });

    if fallback_single.load(Ordering::SeqCst) {
        let _ = fs::remove_file(dest_path);
        return stream_download_with_resume(agent, url, dest_path, expected_sha256, &on_event);
    }

    if aborted.load(Ordering::SeqCst) {
        let _ = fs::remove_file(dest_path);
        let msg = first_error
            .lock()
            .unwrap()
            .take()
            .unwrap_or_else(|| "chunked download aborted".to_string());
        return Err(KisekiError::other(msg));
    }

    let final_bytes = downloaded.load(Ordering::SeqCst);
    if final_bytes != total {
        let _ = fs::remove_file(dest_path);
        return Err(KisekiError::other(format!(
            "chunked download byte count mismatch: got {final_bytes}, expected {total}"
        )));
    }

    on_event(DownloadEvent::Verifying { total });
    let actual_sha = sha256_file(dest_path)
        .map_err(|e| KisekiError::other(format!("hash staging file: {e}")))?;
    if actual_sha != expected_sha256 {
        let _ = fs::remove_file(dest_path);
        return Err(KisekiError::other(format!(
            "SHA-256 mismatch (expected {expected_sha256}, got {actual_sha})"
        )));
    }
    Ok(total)
}

fn probe_range_support(agent: &ureq::Agent, url: &str) -> Option<u64> {
    let resp = agent
        .head(url)
        .header("User-Agent", USER_AGENT)
        .header("Accept-Encoding", "identity")
        .call()
        .ok()?;
    if resp.status().as_u16() != 200 {
        return None;
    }
    let accepts_bytes = resp
        .headers()
        .get("accept-ranges")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.to_ascii_lowercase().contains("bytes"));
    if !accepts_bytes {
        return None;
    }
    resp.headers()
        .get("content-length")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.trim().parse::<u64>().ok())
}

fn record_chunk_error(aborted: &AtomicBool, first_error: &Mutex<Option<String>>, msg: String) {
    let mut slot = first_error.lock().unwrap();
    if slot.is_none() {
        *slot = Some(msg);
    }
    aborted.store(true, Ordering::SeqCst);
}

fn maybe_emit_chunk_progress<F: Fn(DownloadEvent)>(
    speed_state: &Mutex<(Instant, u64, f64)>,
    agg_bytes: u64,
    total: u64,
    on_event: &F,
) {
    let Ok(mut guard) = speed_state.try_lock() else {
        return;
    };
    let elapsed = guard.0.elapsed();
    if elapsed < Duration::from_millis(100) && agg_bytes < total {
        return;
    }
    let delta = agg_bytes.saturating_sub(guard.1);
    let inst_bps = if elapsed.as_secs_f64() > 0.0 {
        delta as f64 / elapsed.as_secs_f64()
    } else {
        guard.2
    };
    let smoothed = if guard.2 <= 0.0 {
        inst_bps
    } else {
        guard.2 * 0.65 + inst_bps * 0.35
    };
    guard.0 = Instant::now();
    guard.1 = agg_bytes;
    guard.2 = smoothed;
    drop(guard);

    on_event(DownloadEvent::Progress {
        downloaded: agg_bytes,
        total: Some(total),
        speed_bps: smoothed,
    });
}

pub fn lookup_release_checksum(checksums_text: &str, asset_name: &str) -> Option<String> {
    for line in checksums_text.lines() {
        let mut parts = line.split_whitespace();
        let Some(hash) = parts.next() else {
            continue;
        };
        let Some(name) = parts.next() else {
            continue;
        };
        let clean = name.strip_prefix('*').unwrap_or(name);
        if clean == asset_name && is_sha256_hex(hash) {
            return Some(hash.to_ascii_lowercase());
        }
    }
    None
}

// ---------------------------------------------------------------------------
// File, archive safety & hashing utilities
// ---------------------------------------------------------------------------

pub fn copy_bounded_entry<R: Read>(reader: &mut R, out_path: &Path, max_bytes: u64) -> Result<u64> {
    let mut out = File::create(out_path)
        .map_err(|e| KisekiError::other(format!("create extracted file: {e}")))?;
    let mut buf = [0u8; 32 * 1024];
    let mut total: u64 = 0;
    loop {
        let n = reader
            .read(&mut buf)
            .map_err(|e| KisekiError::other(format!("extract archive entry: {e}")))?;
        if n == 0 {
            break;
        }
        total = total.saturating_add(n as u64);
        if total > max_bytes {
            return Err(KisekiError::other(format!(
                "archive entry exceeded max allowed uncompressed size ({max_bytes} bytes)"
            )));
        }
        out.write_all(&buf[..n])
            .map_err(|e| KisekiError::other(format!("write extracted file: {e}")))?;
    }
    out.flush()
        .map_err(|e| KisekiError::other(format!("flush extracted file: {e}")))?;
    Ok(total)
}

pub fn has_unsafe_zip_path(path: &str) -> bool {
    if path.is_empty()
        || path.starts_with('/')
        || path.contains('*')
        || path.contains('?')
        || path.contains('[')
        || path.contains(':')
        || path.contains('\0')
    {
        return true;
    }
    path.split('/').any(|seg| seg == "..")
}

pub fn atomic_install_file(src: &Path, dest: &Path, executable: bool) -> Result<()> {
    atomic_install_file_io(src, dest, executable)
        .map_err(|(action, e)| KisekiError::other(format!("{action}: {e}")))
}

/// Same as [`atomic_install_file`], but preserves the underlying [`io::Error`]
/// (paired with a context label such as ``replace `...` ``) so callers can
/// reliably detect platform-specific lock errors like Windows `ERROR_ACCESS_DENIED`
/// (5) or `ERROR_SHARING_VIOLATION` (32) independent of OS locale.
pub fn atomic_install_file_io(
    src: &Path,
    dest: &Path,
    executable: bool,
) -> std::result::Result<(), (String, io::Error)> {
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| (format!("create directory `{}`", parent.display()), e))?;
    }
    let parent = dest.parent().unwrap_or_else(|| Path::new("."));
    let file_name = dest.file_name().and_then(|s| s.to_str()).unwrap_or("asset");
    let pid = std::process::id();
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.subsec_nanos())
        .unwrap_or(0);
    let staged = parent.join(format!(".{file_name}.tmp.{pid}.{nanos}"));
    if let Err(err) = fs::copy(src, &staged) {
        let _ = fs::remove_file(&staged);
        return Err((format!("stage `{}`", dest.display()), err));
    }
    if executable {
        if let Err(err) = set_executable_io(&staged) {
            let _ = fs::remove_file(&staged);
            return Err((format!("chmod +x `{}`", staged.display()), err));
        }
    }
    if let Err(err) = replace_file_io(&staged, dest) {
        let _ = fs::remove_file(&staged);
        return Err((format!("replace `{}`", dest.display()), err));
    }
    Ok(())
}

pub fn replace_file(staged: &Path, dest: &Path) -> Result<()> {
    replace_file_io(staged, dest)
        .map_err(|e| KisekiError::other(format!("replace `{}`: {e}", dest.display())))
}

pub fn replace_file_io(staged: &Path, dest: &Path) -> io::Result<()> {
    match fs::rename(staged, dest) {
        Ok(()) => Ok(()),
        #[cfg(windows)]
        Err(_) => {
            if dest.exists() {
                let _ = fs::remove_file(dest);
            }
            fs::rename(staged, dest)
        }
        #[cfg(not(windows))]
        Err(e) => Err(e),
    }
}

#[cfg(unix)]
fn set_executable_io(path: &Path) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(0o755))
}

#[cfg(not(unix))]
fn set_executable_io(_path: &Path) -> io::Result<()> {
    Ok(())
}

#[cfg(unix)]
pub fn set_executable(path: &Path) -> Result<()> {
    set_executable_io(path)
        .map_err(|e| KisekiError::other(format!("chmod +x `{}`: {e}", path.display())))
}

#[cfg(not(unix))]
pub fn set_executable(_path: &Path) -> Result<()> {
    Ok(())
}

#[cfg(unix)]
pub fn is_executable_file(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    fs::metadata(path)
        .map(|m| m.is_file() && (m.permissions().mode() & 0o111) != 0)
        .unwrap_or(false)
}

#[cfg(not(unix))]
pub fn is_executable_file(path: &Path) -> bool {
    path.is_file()
}

pub fn is_sha256_hex(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

pub fn encode_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

pub fn sha256_bytes(bytes: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(bytes);
    encode_hex(&h.finalize())
}

pub fn sha256_file(path: &Path) -> io::Result<String> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(encode_hex(&hasher.finalize()))
}

// ---------------------------------------------------------------------------
// Terminal progress bar & formatting helpers
// ---------------------------------------------------------------------------

/// True when Unicode block elements (`█`/`░`/`▓`) may render double-width (e.g.
/// legacy Chinese Windows conhost CP936) or when running in `NO_COLOR`/`TERM=dumb`.
pub fn prefer_ascii_bar() -> bool {
    if std::env::var_os("NO_COLOR").is_some() || std::env::var("TERM").is_ok_and(|t| t == "dumb") {
        return true;
    }
    #[cfg(windows)]
    {
        // Modern Windows Terminal renders UTF-8 block chars cleanly at 1 cell.
        if std::env::var_os("WT_SESSION").is_none() {
            #[link(name = "kernel32")]
            extern "system" {
                fn GetConsoleOutputCP() -> u32;
            }
            // SAFETY: Win32 `GetConsoleOutputCP` takes no arguments and returns the active code page.
            let cp = unsafe { GetConsoleOutputCP() };
            if cp != 65001 {
                return true;
            }
        }
    }
    false
}

fn bar_fg_escape(rgb: (u8, u8, u8)) -> String {
    match kiseki_tui::detect_color_mode() {
        kiseki_tui::TuiColorMode::TrueColor => {
            format!("\x1b[38;2;{};{};{}m", rgb.0, rgb.1, rgb.2)
        }
        kiseki_tui::TuiColorMode::Ansi256 => {
            format!(
                "\x1b[38;5;{}m",
                kiseki_tui::rgb_to_ansi256(rgb.0, rgb.1, rgb.2)
            )
        }
        kiseki_tui::TuiColorMode::Plain => String::new(),
    }
}

pub fn render_bar(ratio: f64, width: usize, color: bool) -> String {
    let filled = ((ratio.clamp(0.0, 1.0) * width as f64).round() as usize).min(width);
    let empty = width.saturating_sub(filled);
    let (fill_ch, empty_ch) = if prefer_ascii_bar() {
        ("#", "-")
    } else {
        ("█", "░")
    };
    let filled_str = fill_ch.repeat(filled);
    let empty_str = empty_ch.repeat(empty);
    if color {
        let fg = bar_fg_escape((255, 130, 184));
        if fg.is_empty() {
            format!("{filled_str}{empty_str}")
        } else {
            format!("{fg}{filled_str}\x1b[0m\x1b[2m{empty_str}\x1b[0m")
        }
    } else {
        format!("{filled_str}{empty_str}")
    }
}

pub fn render_indeterminate_bar(frame: usize, width: usize, color: bool) -> String {
    let pos = frame % width.max(1);
    let (hi_ch, lo_ch) = if prefer_ascii_bar() {
        ('=', '-')
    } else {
        ('▓', '░')
    };
    let mut s = String::new();
    for i in 0..width {
        if i == pos || i == (pos + 1) % width {
            s.push(hi_ch);
        } else {
            s.push(lo_ch);
        }
    }
    if color {
        let fg = bar_fg_escape((102, 240, 255));
        if fg.is_empty() {
            s
        } else {
            format!("{fg}{s}\x1b[0m")
        }
    } else {
        s
    }
}

/// Truncates a line containing ANSI CSI sequences so its visible display width
/// never exceeds `max_cols` (preventing line-wrap corruption in single-row /
/// cursor-up progress bars).
pub fn truncate_ansi_to_width(text: &str, max_cols: usize) -> String {
    if max_cols == 0 {
        return String::new();
    }
    let mut out = String::with_capacity(text.len());
    let mut visible = 0usize;
    let mut saw_ansi = false;
    let mut truncated = false;
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\x1b' && chars.peek() == Some(&'[') {
            saw_ansi = true;
            out.push(ch);
            if let Some(bracket) = chars.next() {
                out.push(bracket);
            }
            for c in chars.by_ref() {
                out.push(c);
                if ('@'..='~').contains(&c) {
                    break;
                }
            }
            continue;
        }
        let w = crate::ui::char_display_width(ch);
        if visible + w > max_cols {
            truncated = true;
            break;
        }
        visible += w;
        out.push(ch);
    }
    if truncated && saw_ansi {
        out.push_str("\x1b[0m");
    }
    out
}

pub fn paint(color: bool, code: &str, text: &str) -> String {
    if color {
        format!("\x1b[{code}m{text}\x1b[0m")
    } else {
        text.to_string()
    }
}

pub fn format_bytes(bytes: u64) -> String {
    const KIB: f64 = 1024.0;
    const MIB: f64 = 1024.0 * 1024.0;
    const GIB: f64 = 1024.0 * 1024.0 * 1024.0;
    let b = bytes as f64;
    if b >= GIB {
        format!("{:.2} GB", b / GIB)
    } else if b >= MIB {
        format!("{:.1} MB", b / MIB)
    } else if b >= KIB {
        format!("{:.1} KB", b / KIB)
    } else {
        format!("{bytes} B")
    }
}

pub fn format_speed(bps: f64) -> String {
    const KIB: f64 = 1024.0;
    const MIB: f64 = 1024.0 * 1024.0;
    if bps >= MIB {
        format!("{:.1} MB/s", bps / MIB)
    } else if bps >= KIB {
        format!("{:.0} KB/s", bps / KIB)
    } else {
        format!("{:.0} B/s", bps)
    }
}

pub fn format_eta(secs: u64) -> String {
    if secs >= 3600 {
        format!("{}h{}m", secs / 3600, (secs % 3600) / 60)
    } else if secs >= 60 {
        format!("{}m{:02}s", secs / 60, secs % 60)
    } else {
        format!("{secs}s")
    }
}

pub fn strip_scheme(url: &str) -> &str {
    url.strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .unwrap_or(url)
}

pub fn short_host(url: &str) -> String {
    let without_scheme = strip_scheme(url);
    without_scheme
        .split('/')
        .next()
        .unwrap_or(without_scheme)
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enforces_https_on_non_loopback_urls() {
        assert!(
            validate_https_or_loopback("https://dl.kisekiterm.dev/releases/latest.json").is_ok()
        );
        assert!(validate_https_or_loopback("http://127.0.0.1:8080/releases/latest.json").is_ok());
        assert!(validate_https_or_loopback("http://localhost:9000/x").is_ok());
        assert!(validate_https_or_loopback("http://[::1]:9000/x").is_ok());
        assert!(validate_https_or_loopback("http://dl.kisekiterm.dev/x").is_err());
        assert!(validate_https_or_loopback("ftp://example.com/x").is_err());
    }

    #[test]
    fn parses_release_pointer_json_for_stable_and_prerelease() {
        let stable = br#"{"tag":"v2.0.0","version":"2.0.0","prerelease":false}"#;
        let ptr = parse_pointer_json(
            stable,
            DEFAULT_REPO,
            "dl.kisekiterm.dev",
            UpdateChannel::Stable,
        )
        .unwrap();
        assert_eq!(ptr.tag, "v2.0.0");
        assert_eq!(ptr.version, Version::new(2, 0, 0));
        assert!(!ptr.prerelease);
        assert!(!ptr.fallback_prerelease);

        let pre = br#"{"tag":"v2.0.0-beta.2","version":"2.0.0-beta.2"}"#;
        let ptr_pre = parse_pointer_json(
            pre,
            DEFAULT_REPO,
            "dl.kisekiterm.dev",
            UpdateChannel::Stable,
        )
        .unwrap();
        assert!(ptr_pre.prerelease);
        assert!(ptr_pre.fallback_prerelease);

        let ptr_beta =
            parse_pointer_json(pre, DEFAULT_REPO, "dl.kisekiterm.dev", UpdateChannel::Beta)
                .unwrap();
        assert!(ptr_beta.prerelease);
        assert!(!ptr_beta.fallback_prerelease);
    }
}
