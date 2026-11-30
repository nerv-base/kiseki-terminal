//! End-to-end integration tests for `kiseki update`, channel switching,
//! atomic self-replacement, post-update sync, rollback safety, and installer
//! `--channel` persistence backed by a deterministic local HTTP mock server.

use std::collections::HashMap;
use std::fs;
use std::io::{BufRead, BufReader, Cursor, Write};
use std::net::TcpListener;
#[cfg(unix)]
use std::path::Path;
use std::path::PathBuf;
use std::process::{Command, Output};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use flate2::write::GzEncoder;
use flate2::Compression;
use serde_json::Value;
use sha2::{Digest, Sha256};
use tempfile::TempDir;
use zip::write::SimpleFileOptions;
use zip::ZipWriter;

const PKG_VERSION: &str = env!("CARGO_PKG_VERSION");

fn kiseki_bin() -> &'static str {
    env!("CARGO_BIN_EXE_kiseki")
}

fn sha256_hex(data: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut h = Sha256::new();
    h.update(data);
    let digest = h.finalize();
    let mut out = String::with_capacity(digest.len() * 2);
    for &b in digest.as_slice() {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

fn current_release_target() -> &'static str {
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    {
        "aarch64-apple-darwin"
    }
    #[cfg(all(target_os = "macos", target_arch = "x86_64"))]
    {
        "x86_64-apple-darwin"
    }
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    {
        "x86_64-unknown-linux-musl"
    }
    #[cfg(all(target_os = "linux", target_arch = "aarch64"))]
    {
        "aarch64-unknown-linux-musl"
    }
    #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
    {
        "x86_64-pc-windows-msvc"
    }
    #[cfg(all(target_os = "windows", target_arch = "aarch64"))]
    {
        "aarch64-pc-windows-msvc"
    }
}

fn current_dep_platform() -> &'static str {
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    {
        "darwin-arm64"
    }
    #[cfg(all(target_os = "macos", target_arch = "x86_64"))]
    {
        "darwin-amd64"
    }
    #[cfg(all(target_os = "linux", target_arch = "aarch64"))]
    {
        "linux-arm64"
    }
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    {
        "linux-amd64"
    }
    #[cfg(all(target_os = "windows", target_arch = "aarch64"))]
    {
        "windows-arm64"
    }
    #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
    {
        "windows-amd64"
    }
}

fn release_archive_name(tag: &str) -> String {
    let target = current_release_target();
    if cfg!(windows) {
        format!("kiseki-{tag}-{target}.zip")
    } else {
        format!("kiseki-{tag}-{target}.tar.gz")
    }
}

fn build_release_archive(tag: &str, bin_bytes: &[u8]) -> Vec<u8> {
    let target = current_release_target();
    let bin_name = if cfg!(windows) {
        "kiseki.exe"
    } else {
        "kiseki"
    };
    let entry_path = format!("kiseki-{tag}-{target}/{bin_name}");

    if cfg!(windows) {
        let mut cursor = Cursor::new(Vec::new());
        {
            let mut zw = ZipWriter::new(&mut cursor);
            let opts =
                SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
            zw.start_file(&entry_path, opts).unwrap();
            zw.write_all(bin_bytes).unwrap();
            zw.finish().unwrap();
        }
        cursor.into_inner()
    } else {
        let enc = GzEncoder::new(Vec::new(), Compression::fast());
        let mut builder = tar::Builder::new(enc);
        let mut header = tar::Header::new_gnu();
        header.set_size(bin_bytes.len() as u64);
        header.set_mode(0o755);
        header.set_cksum();
        builder
            .append_data(&mut header, &entry_path, bin_bytes)
            .unwrap();
        let enc = builder.into_inner().unwrap();
        enc.finish().unwrap()
    }
}

fn mock_tool_bytes() -> Vec<u8> {
    #[cfg(unix)]
    {
        b"#!/bin/sh\necho \"33.4.1\"\n".to_vec()
    }
    #[cfg(windows)]
    {
        fs::read(kiseki_bin()).unwrap()
    }
}

#[derive(Clone)]
enum MockRoute {
    Bytes(Vec<u8>),
    Status(u16),
    DropThenResume {
        body: Vec<u8>,
        cut_at: usize,
        dropped_once: Arc<AtomicBool>,
    },
}

struct MockStats {
    requests: Mutex<Vec<String>>,
    range_requests: AtomicUsize,
}

struct MockHttpServer {
    base_url: String,
    stats: Arc<MockStats>,
    shutdown: Arc<AtomicBool>,
    handle: Option<thread::JoinHandle<()>>,
}

impl MockHttpServer {
    fn start(routes: HashMap<String, MockRoute>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        listener.set_nonblocking(true).unwrap();

        let routes = Arc::new(routes);
        let stats = Arc::new(MockStats {
            requests: Mutex::new(Vec::new()),
            range_requests: AtomicUsize::new(0),
        });
        let shutdown = Arc::new(AtomicBool::new(false));

        let r_bg = Arc::clone(&routes);
        let s_bg = Arc::clone(&stats);
        let sd_bg = Arc::clone(&shutdown);

        let handle = thread::spawn(move || {
            let mut conns = Vec::new();
            while !sd_bg.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        let _ = stream.set_nonblocking(false);
                        let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                        let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
                        let r = Arc::clone(&r_bg);
                        let s = Arc::clone(&s_bg);
                        conns.push(thread::spawn(move || handle_conn(stream, &r, &s)));
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(5));
                    }
                    Err(_) => break,
                }
            }
            for c in conns {
                let _ = c.join();
            }
        });

        Self {
            base_url: format!("http://127.0.0.1:{}", addr.port()),
            stats,
            shutdown,
            handle: Some(handle),
        }
    }

    fn requests(&self) -> Vec<String> {
        self.stats.requests.lock().unwrap().clone()
    }
}

impl Drop for MockHttpServer {
    fn drop(&mut self) {
        self.shutdown.store(true, Ordering::Relaxed);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

fn handle_conn(
    mut stream: std::net::TcpStream,
    routes: &HashMap<String, MockRoute>,
    stats: &MockStats,
) {
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    let mut req_line = String::new();
    if reader.read_line(&mut req_line).unwrap_or(0) == 0 {
        return;
    }
    let path = req_line
        .split_whitespace()
        .nth(1)
        .unwrap_or("/")
        .split('?')
        .next()
        .unwrap_or("/")
        .to_string();

    let mut range_start: Option<usize> = None;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).unwrap_or(0) == 0 {
            break;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            break;
        }
        if let Some((k, v)) = trimmed.split_once(':') {
            if k.eq_ignore_ascii_case("range") {
                if let Some(rest) = v.trim().strip_prefix("bytes=") {
                    if let Some(start_str) = rest.split('-').next() {
                        range_start = start_str.parse::<usize>().ok();
                    }
                }
            }
        }
    }

    stats.requests.lock().unwrap().push(path.clone());
    if range_start.is_some() {
        stats.range_requests.fetch_add(1, Ordering::Relaxed);
    }

    let Some(route) = routes.get(&path) else {
        let _ = write!(
            stream,
            "HTTP/1.1 404 Not Found\r\nContent-Length: 9\r\nConnection: close\r\n\r\nnot found"
        );
        return;
    };

    match route {
        MockRoute::Status(code) => {
            let _ = write!(
                stream,
                "HTTP/1.1 {code} Error\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            );
        }
        MockRoute::Bytes(body) => {
            if let Some(start) = range_start {
                if start >= body.len() {
                    let _ = write!(
                        stream,
                        "HTTP/1.1 416 Range Not Satisfiable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                    );
                    return;
                }
                let slice = &body[start..];
                let end = body.len() - 1;
                let _ = write!(
                    stream,
                    "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {start}-{end}/{}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len(),
                    slice.len()
                );
                let _ = stream.write_all(slice);
            } else {
                let _ = write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nAccept-Ranges: bytes\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(body);
            }
        }
        MockRoute::DropThenResume {
            body,
            cut_at,
            dropped_once,
        } => {
            if let Some(start) = range_start {
                let slice = &body[start.min(body.len())..];
                let end = body.len() - 1;
                let _ = write!(
                    stream,
                    "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {start}-{end}/{}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len(),
                    slice.len()
                );
                let _ = stream.write_all(slice);
            } else if !dropped_once.swap(true, Ordering::SeqCst) {
                let cut = (*cut_at).min(body.len());
                let _ = write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nAccept-Ranges: bytes\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(&body[..cut]);
                let _ = stream.flush();
            } else {
                let _ = write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nAccept-Ranges: bytes\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(body);
            }
        }
    }
}

struct UpdateSandbox {
    _dir: TempDir,
    home: PathBuf,
    kiseki_home: PathBuf,
    install_dir: PathBuf,
    bin_path: PathBuf,
}

impl UpdateSandbox {
    fn new(with_receipt: bool) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("home");
        let kiseki_home = dir.path().join("kiseki-home");
        let install_dir = dir.path().join("install-bin");
        fs::create_dir_all(&home).unwrap();
        fs::create_dir_all(&kiseki_home).unwrap();
        fs::create_dir_all(&install_dir).unwrap();

        let bin_name = if cfg!(windows) {
            "kiseki.exe"
        } else {
            "kiseki"
        };
        let bin_path = install_dir.join(bin_name);
        fs::copy(kiseki_bin(), &bin_path).unwrap();

        if with_receipt {
            let bytes = fs::read(&bin_path).unwrap();
            let receipt = format!("v2.0.0-alpha.1\t{}\n", sha256_hex(&bytes));
            fs::write(install_dir.join(".kiseki-release"), receipt).unwrap();
        }

        Self {
            _dir: dir,
            home,
            kiseki_home,
            install_dir,
            bin_path,
        }
    }

    fn cmd(&self) -> Command {
        let mut c = Command::new(&self.bin_path);
        c.env_clear()
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .env("HOME", &self.home)
            .env("USERPROFILE", &self.home)
            .env("LOCALAPPDATA", self.home.join("AppData/Local"))
            .env("KISEKI_HOME", &self.kiseki_home)
            .env("KISEKI_INSTALL_DIR", &self.install_dir)
            .env("NO_COLOR", "1")
            .env("KISEKI_TEST_IO_TIMEOUT_MS", "5000");
        // Preserve essential Windows system environment variables so Winsock
        // (`WSAStartup` / loopback TCP sockets) and temp dirs work under `env_clear()`.
        for key in ["SYSTEMROOT", "WINDIR", "COMSPEC", "PATHEXT", "TEMP", "TMP"] {
            if let Some(val) = std::env::var_os(key) {
                c.env(key, val);
            }
        }
        c
    }

    fn run_json(&self, args: &[&str], extra_env: &[(&str, &str)]) -> (Output, Value) {
        let mut c = self.cmd();
        for (k, v) in extra_env {
            c.env(k, v);
        }
        let output = c.args(args).output().expect("run copied kiseki");
        let val: Value = serde_json::from_slice(&output.stdout).unwrap_or_else(|e| {
            panic!(
                "expected JSON from {args:?} (status {}): {e}\nstdout={}\nstderr={}",
                output.status,
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            )
        });
        (output, val)
    }
}

#[test]
fn check_and_dry_run_report_update_without_downloading_archive() {
    let sb = UpdateSandbox::new(true);
    let tag = format!("v{PKG_VERSION}");
    let archive = release_archive_name(&tag);
    let dummy_sha = "a".repeat(64);
    let checksums = format!("{dummy_sha}  {archive}\n");

    let mut routes = HashMap::new();
    routes.insert(
        "/releases/latest.json".into(),
        MockRoute::Bytes(
            format!(r#"{{"tag":"{tag}","version":"{PKG_VERSION}","prerelease":false}}"#)
                .into_bytes(),
        ),
    );
    routes.insert(
        format!("/releases/{tag}/checksums.txt"),
        MockRoute::Bytes(checksums.into_bytes()),
    );
    let server = MockHttpServer::start(routes);

    // 1. `--check`
    let (out, j) = sb.run_json(
        &["update", "--check", "--json", "--dl-base", &server.base_url],
        &[("KISEKI_TEST_CURRENT_VERSION", "2.0.0-alpha.1")],
    );
    assert!(out.status.success(), "{j}");
    assert_eq!(j["ok"], true);
    assert_eq!(j["status"], "update-available");
    assert_eq!(j["updateAvailable"], true);
    assert_eq!(j["currentVersion"], "2.0.0-alpha.1");
    assert_eq!(j["targetTag"], tag);
    assert!(sb.kiseki_home.join("cache/update-check.json").is_file());

    // 2. `update check` subcommand form
    let (out2, j2) = sb.run_json(
        &["update", "check", "--json", "--dl-base", &server.base_url],
        &[("KISEKI_TEST_CURRENT_VERSION", "2.0.0-alpha.1")],
    );
    assert!(out2.status.success(), "{j2}");
    assert_eq!(j2["status"], "update-available");

    // 3. `--dry-run` fetches checksums.txt but never downloads the archive
    let (out3, j3) = sb.run_json(
        &[
            "update",
            "--dry-run",
            "--json",
            "--dl-base",
            &server.base_url,
        ],
        &[("KISEKI_TEST_CURRENT_VERSION", "2.0.0-alpha.1")],
    );
    assert!(out3.status.success(), "{j3}");
    assert_eq!(j3["dryRun"], true);
    assert_eq!(j3["sha256"], dummy_sha);
    assert!(!server.requests().iter().any(|r| r.ends_with(&archive)));
}

#[test]
fn channel_switching_routes_stable_vs_beta_and_blocks_accidental_downgrade() {
    let sb = UpdateSandbox::new(true);

    let mut routes = HashMap::new();
    routes.insert(
        "/releases/latest.json".into(),
        MockRoute::Bytes(br#"{"tag":"v2.0.0","version":"2.0.0","prerelease":false}"#.to_vec()),
    );
    routes.insert(
        "/releases/prerelease.json".into(),
        MockRoute::Bytes(
            br#"{"tag":"v2.1.0-beta.1","version":"2.1.0-beta.1","prerelease":true}"#.to_vec(),
        ),
    );
    let server = MockHttpServer::start(routes);

    // Default channel is stable.
    let (out, j) = sb.run_json(&["update", "channel", "--json"], &[]);
    assert!(out.status.success());
    assert_eq!(j["channel"], "stable");

    // Switch persistently to beta.
    let (out, j) = sb.run_json(&["update", "channel", "beta", "--json"], &[]);
    assert!(out.status.success());
    assert_eq!(j["previousChannel"], "stable");
    assert_eq!(j["channel"], "beta");
    let cfg_text = fs::read_to_string(sb.kiseki_home.join("config.toml")).unwrap();
    assert!(cfg_text.contains("updateChannel = \"beta\""), "{cfg_text}");

    // On beta channel while at 2.0.0, `kiseki update check` sees 2.1.0-beta.1.
    let (out, j) = sb.run_json(
        &["update", "check", "--json", "--dl-base", &server.base_url],
        &[("KISEKI_TEST_CURRENT_VERSION", "2.0.0")],
    );
    assert!(out.status.success());
    assert_eq!(j["channel"], "beta");
    assert_eq!(j["targetVersion"], "2.1.0-beta.1");
    assert_eq!(j["updateAvailable"], true);

    // Switch back to stable: config.toml omits `updateChannel` for backward compat.
    let (out, j) = sb.run_json(&["update", "channel", "stable", "--json"], &[]);
    assert!(out.status.success());
    assert_eq!(j["channel"], "stable");
    let cfg_text = fs::read_to_string(sb.kiseki_home.join("config.toml")).unwrap();
    assert!(!cfg_text.contains("updateChannel"), "{cfg_text}");

    // On stable channel while ahead at 2.1.0-beta.1: no silent downgrade (`ok: true`, `up-to-date`).
    let (out, j) = sb.run_json(
        &["update", "--json", "--dl-base", &server.base_url],
        &[("KISEKI_TEST_CURRENT_VERSION", "2.1.0-beta.1")],
    );
    assert!(out.status.success(), "{j}");
    assert_eq!(j["ok"], true);
    assert_eq!(j["status"], "up-to-date");
    assert_eq!(j["downgrade"], true);

    // Explicit older `--version` without `--force` is blocked (`ok: false`, exit 1).
    let (out, j) = sb.run_json(
        &[
            "update",
            "--version",
            "v2.0.0",
            "--json",
            "--dl-base",
            &server.base_url,
        ],
        &[("KISEKI_TEST_CURRENT_VERSION", "2.1.0-beta.1")],
    );
    assert!(!out.status.success());
    assert_eq!(j["ok"], false);
    assert_eq!(j["status"], "downgrade-blocked");
}

#[test]
fn full_self_update_swaps_binary_updates_receipt_syncs_tools_and_refreshes_state() {
    let sb = UpdateSandbox::new(true);

    // Initialize state so post-update refresh exercises `_post-update`.
    let init_out = sb
        .cmd()
        .args(["use", "nerv-eva", "--render-only", "--quiet"])
        .output()
        .unwrap();
    assert!(
        init_out.status.success(),
        "use failed: {}",
        String::from_utf8_lossy(&init_out.stderr)
    );
    assert!(sb.kiseki_home.join("state.json").is_file());

    // Place a stale Windows backup marker to prove self-update cleans it up.
    let stale_old = sb.install_dir.join(".kiseki.exe.old");
    fs::write(&stale_old, b"stale-old").unwrap();

    let tag = format!("v{PKG_VERSION}");
    let archive = release_archive_name(&tag);
    let real_bin_bytes = fs::read(kiseki_bin()).unwrap();
    let archive_bytes = build_release_archive(&tag, &real_bin_bytes);
    let archive_sha = sha256_hex(&archive_bytes);

    let tool_bytes = mock_tool_bytes();
    let tool_sha = sha256_hex(&tool_bytes);
    let dep_plat = current_dep_platform();
    let tool_dest = if cfg!(windows) {
        "vendor/bin/oh-my-posh.exe"
    } else {
        "vendor/bin/oh-my-posh"
    };
    let deps_tsv = format!(
        "# kind\tplatform\turl\tsha256\tdest\tmode\n\
         tool\t{dep_plat}\thttp://127.0.0.1:1/unused\t{tool_sha}\t{tool_dest}\t0755\n"
    );
    let deps_sha = sha256_hex(deps_tsv.as_bytes());
    let checksums = format!("{archive_sha}  {archive}\n{deps_sha}  deps.tsv\n");

    let mut routes = HashMap::new();
    routes.insert(
        "/releases/latest.json".into(),
        MockRoute::Bytes(
            format!(r#"{{"tag":"{tag}","version":"{PKG_VERSION}","prerelease":false}}"#)
                .into_bytes(),
        ),
    );
    routes.insert(
        format!("/releases/{tag}/checksums.txt"),
        MockRoute::Bytes(checksums.into_bytes()),
    );
    routes.insert(
        format!("/releases/{tag}/{archive}"),
        MockRoute::Bytes(archive_bytes),
    );
    routes.insert(
        format!("/releases/{tag}/deps.tsv"),
        MockRoute::Bytes(deps_tsv.into_bytes()),
    );
    routes.insert(format!("/deps/{tool_sha}"), MockRoute::Bytes(tool_bytes));
    let server = MockHttpServer::start(routes);

    // Run real self-update from spoofed `2.0.0-alpha.1` -> `PKG_VERSION`.
    let (out, j) = sb.run_json(
        &["update", "--json", "--dl-base", &server.base_url],
        &[("KISEKI_TEST_CURRENT_VERSION", "2.0.0-alpha.1")],
    );
    assert!(out.status.success(), "{j}");
    assert_eq!(j["ok"], true);
    assert_eq!(j["status"], "updated");
    assert_eq!(j["targetTag"], tag);
    assert_eq!(j["postSync"]["depsRan"], true);
    assert_eq!(j["postSync"]["depsOk"], true);
    assert_eq!(j["postSync"]["refreshRan"], true);
    assert_eq!(j["postSync"]["refreshOk"], true);

    // Receipt matches newly installed binary SHA-256.
    let receipt = fs::read_to_string(sb.install_dir.join(".kiseki-release")).unwrap();
    let expected_bin_sha = sha256_hex(&fs::read(&sb.bin_path).unwrap());
    assert_eq!(receipt.trim(), format!("{tag}\t{expected_bin_sha}"));

    // Vendored oh-my-posh was synced automatically!
    let vendor_omp = if cfg!(windows) {
        sb.install_dir.join("vendor/bin/oh-my-posh.exe")
    } else {
        sb.kiseki_home.join("vendor/bin/oh-my-posh")
    };
    assert!(vendor_omp.is_file(), "missing {}", vendor_omp.display());

    #[cfg(unix)]
    assert!(
        !stale_old.exists(),
        "stale .kiseki.exe.old should be cleaned up"
    );

    // Re-running without version spoof reports `up-to-date` and does not re-download.
    let before_count = server.requests().len();
    let (out2, j2) = sb.run_json(&["update", "--json", "--dl-base", &server.base_url], &[]);
    assert!(out2.status.success(), "{j2}");
    assert_eq!(j2["status"], "up-to-date");
    let new_reqs = &server.requests()[before_count..];
    assert!(!new_reqs.iter().any(|r| r.ends_with(&archive)));
}

#[test]
fn sha256_mismatch_and_broken_binary_abort_without_damaging_install() {
    let sb = UpdateSandbox::new(true);
    let orig_bytes = fs::read(&sb.bin_path).unwrap();
    let tag = format!("v{PKG_VERSION}");
    let archive = release_archive_name(&tag);

    // Case 1: SHA-256 mismatch
    let mut routes = HashMap::new();
    routes.insert(
        "/releases/latest.json".into(),
        MockRoute::Bytes(
            format!(r#"{{"tag":"{tag}","version":"{PKG_VERSION}","prerelease":false}}"#)
                .into_bytes(),
        ),
    );
    routes.insert(
        format!("/releases/{tag}/checksums.txt"),
        MockRoute::Bytes(format!("{}  {archive}\n", "f".repeat(64)).into_bytes()),
    );
    routes.insert(
        format!("/releases/{tag}/{archive}"),
        MockRoute::Bytes(b"corrupted-archive-bytes".to_vec()),
    );
    let server = MockHttpServer::start(routes);

    let (out, j) = sb.run_json(
        &[
            "update",
            "--json",
            "--skip-deps",
            "--dl-base",
            &server.base_url,
        ],
        &[("KISEKI_TEST_CURRENT_VERSION", "2.0.0-alpha.1")],
    );
    assert!(!out.status.success());
    assert_eq!(j["ok"], false);
    assert!(j["error"].as_str().unwrap_or("").contains("SHA-256"), "{j}");
    assert_eq!(fs::read(&sb.bin_path).unwrap(), orig_bytes);

    // Case 2: Valid SHA-256, but extracted binary fails `--version` health check
    let bad_bin = if cfg!(windows) {
        b"not-a-valid-pe-executable".to_vec()
    } else {
        b"#!/bin/sh\necho 'kiseki 0.0.1-wrong'\n".to_vec()
    };
    let bad_archive = build_release_archive(&tag, &bad_bin);
    let bad_sha = sha256_hex(&bad_archive);
    let mut routes2 = HashMap::new();
    routes2.insert(
        "/releases/latest.json".into(),
        MockRoute::Bytes(
            format!(r#"{{"tag":"{tag}","version":"{PKG_VERSION}","prerelease":false}}"#)
                .into_bytes(),
        ),
    );
    routes2.insert(
        format!("/releases/{tag}/checksums.txt"),
        MockRoute::Bytes(format!("{bad_sha}  {archive}\n").into_bytes()),
    );
    routes2.insert(
        format!("/releases/{tag}/{archive}"),
        MockRoute::Bytes(bad_archive),
    );
    let server2 = MockHttpServer::start(routes2);

    let (out2, j2) = sb.run_json(
        &[
            "update",
            "--json",
            "--skip-deps",
            "--dl-base",
            &server2.base_url,
        ],
        &[("KISEKI_TEST_CURRENT_VERSION", "2.0.0-alpha.1")],
    );
    assert!(!out2.status.success());
    assert_eq!(j2["ok"], false);
    assert!(
        j2["error"].as_str().unwrap_or("").contains("health check"),
        "{j2}"
    );
    assert_eq!(fs::read(&sb.bin_path).unwrap(), orig_bytes);
}

#[test]
fn mirror_failover_and_range_resume_succeed() {
    let sb = UpdateSandbox::new(true);
    let tag = format!("v{PKG_VERSION}");
    let archive = release_archive_name(&tag);
    let real_bin_bytes = fs::read(kiseki_bin()).unwrap();
    let archive_bytes = build_release_archive(&tag, &real_bin_bytes);
    let archive_sha = sha256_hex(&archive_bytes);
    let checksums = format!("{archive_sha}  {archive}\n");

    // Primary mirror fails every request with HTTP 500.
    let mut bad_routes = HashMap::new();
    bad_routes.insert("/releases/latest.json".into(), MockRoute::Status(500));
    bad_routes.insert(
        format!("/releases/{tag}/checksums.txt"),
        MockRoute::Status(500),
    );
    bad_routes.insert(format!("/releases/{tag}/{archive}"), MockRoute::Status(500));
    let bad_server = MockHttpServer::start(bad_routes);

    // Secondary mirror drops connection mid-stream then resumes with 206 Partial Content.
    let cut_at = (archive_bytes.len() / 3).max(128);
    let mut good_routes = HashMap::new();
    good_routes.insert(
        "/releases/latest.json".into(),
        MockRoute::Bytes(
            format!(r#"{{"tag":"{tag}","version":"{PKG_VERSION}","prerelease":false}}"#)
                .into_bytes(),
        ),
    );
    good_routes.insert(
        format!("/releases/{tag}/checksums.txt"),
        MockRoute::Bytes(checksums.into_bytes()),
    );
    good_routes.insert(
        format!("/releases/{tag}/{archive}"),
        MockRoute::DropThenResume {
            body: archive_bytes,
            cut_at,
            dropped_once: Arc::new(AtomicBool::new(false)),
        },
    );
    let good_server = MockHttpServer::start(good_routes);

    let dl_base = format!("{},{}", bad_server.base_url, good_server.base_url);
    let (out, j) = sb.run_json(
        &[
            "update",
            "--json",
            "--skip-deps",
            "--no-refresh",
            "--dl-base",
            &dl_base,
        ],
        &[("KISEKI_TEST_CURRENT_VERSION", "2.0.0-alpha.1")],
    );
    assert!(out.status.success(), "{j}");
    assert_eq!(j["status"], "updated");
    assert!(
        good_server.stats.range_requests.load(Ordering::Relaxed) >= 1,
        "expected Range 206 resume on secondary mirror"
    );
}

#[test]
fn mute_unmute_cached_notice_and_rescue_mode_work() {
    let sb = UpdateSandbox::new(true);

    // Enable auto update notices.
    let (out, j) = sb.run_json(&["update", "unmute", "--json"], &[]);
    assert!(out.status.success());
    assert_eq!(j["autoUpdateCheck"], true);

    // Seed local cache with a newer version (no network calls).
    fs::create_dir_all(sb.kiseki_home.join("cache")).unwrap();
    fs::write(
        sb.kiseki_home.join("cache/update-check.json"),
        r#"{"checkedAt":"2026-11-28T00:00:00Z","channel":"stable","latestTag":"v99.0.0","latestVersion":"99.0.0","prerelease":false,"releaseUrl":"https://github.com/nerv-base/kiseki-terminal/releases/tag/v99.0.0"}"#,
    )
    .unwrap();

    // `status --json` and `doctor --json` surface the cached update notice.
    let (out, status_j) = sb.run_json(&["status", "--json"], &[]);
    assert!(out.status.success());
    assert_eq!(status_j["updateAvailable"]["latestVersion"], "99.0.0");

    let (out, doctor_j) = sb.run_json(&["doctor", "--json"], &[]);
    assert!(out.status.success());
    assert!(doctor_j["checks"]
        .as_array()
        .unwrap()
        .iter()
        .any(|c| c["name"] == "version.update"));

    // `mute` silences notices.
    let (out, j) = sb.run_json(&["update", "mute", "--json"], &[]);
    assert!(out.status.success());
    assert_eq!(j["autoUpdateCheck"], false);
    let (_, status_j2) = sb.run_json(&["status", "--json"], &[]);
    assert!(status_j2.get("updateAvailable").is_none());

    // Corrupted `state.json` still allows `kiseki update check` (rescue mode).
    fs::write(sb.kiseki_home.join("state.json"), b"{corrupt json").unwrap();
    let mut routes = HashMap::new();
    routes.insert(
        "/releases/latest.json".into(),
        MockRoute::Bytes(br#"{"tag":"v2.0.0","version":"2.0.0","prerelease":false}"#.to_vec()),
    );
    let server = MockHttpServer::start(routes);
    let (out, j) = sb.run_json(
        &["update", "check", "--json", "--dl-base", &server.base_url],
        &[],
    );
    assert!(out.status.success(), "{j}");
    assert_eq!(j["ok"], true);
}

#[cfg(unix)]
#[test]
fn install_sh_channel_beta_uses_prerelease_pointer_and_persists_config() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let kiseki_home = dir.path().join("kiseki-home");
    let install_dir = dir.path().join("bin");
    fs::create_dir_all(&home).unwrap();

    let tag = format!("v{PKG_VERSION}");
    let archive = release_archive_name(&tag);
    let real_bin_bytes = fs::read(kiseki_bin()).unwrap();
    let archive_bytes = build_release_archive(&tag, &real_bin_bytes);
    let archive_sha = sha256_hex(&archive_bytes);

    let deps_tsv = "# kind\tplatform\turl\tsha256\tdest\tmode\n";
    let deps_sha = sha256_hex(deps_tsv.as_bytes());
    let checksums = format!("{archive_sha}  {archive}\n{deps_sha}  deps.tsv\n");

    let mut routes = HashMap::new();
    // Point `latest.json` at a different tag so only `prerelease.json` resolves to `tag`!
    routes.insert(
        "/releases/latest.json".into(),
        MockRoute::Bytes(br#"{"tag":"v2.0.0","version":"2.0.0","prerelease":false}"#.to_vec()),
    );
    routes.insert(
        "/releases/prerelease.json".into(),
        MockRoute::Bytes(
            format!(r#"{{"tag":"{tag}","version":"{PKG_VERSION}","prerelease":true}}"#)
                .into_bytes(),
        ),
    );
    routes.insert(
        format!("/releases/{tag}/checksums.txt"),
        MockRoute::Bytes(checksums.into_bytes()),
    );
    routes.insert(
        format!("/releases/{tag}/{archive}"),
        MockRoute::Bytes(archive_bytes),
    );
    routes.insert(
        format!("/releases/{tag}/deps.tsv"),
        MockRoute::Bytes(deps_tsv.as_bytes().to_vec()),
    );
    let server = MockHttpServer::start(routes);

    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/install.sh");
    let out = Command::new("sh")
        .arg(&script)
        .args(["--lang", "en", "--channel", "beta", "--skip-fonts"])
        .env("HOME", &home)
        .env("KISEKI_HOME", &kiseki_home)
        .env("KISEKI_INSTALL_DIR", &install_dir)
        .env("KISEKI_DL_BASE", &server.base_url)
        .output()
        .expect("run install.sh");

    assert!(
        out.status.success(),
        "install.sh failed:\nstdout={}\nstderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(server
        .requests()
        .iter()
        .any(|r| r == "/releases/prerelease.json"));
    let cfg = fs::read_to_string(kiseki_home.join("config.toml")).unwrap();
    assert!(cfg.contains("updateChannel = \"beta\""), "{cfg}");
}
