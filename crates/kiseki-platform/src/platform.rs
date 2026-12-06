//! The `Platform` trait plus its real and mock implementations.
//!
//! Every side effect in Kiseki goes through this trait: reading and writing
//! files, resolving symlinks, locking, running helper binaries, probing the
//! clock and checking whether a PID is alive. That is what lets the transaction
//! engine be exercised end-to-end in tests without touching the developer's
//! dotfiles.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use kiseki_types::{Appearance, KisekiError, OsKind, PowerSource, Result};

use crate::fs::{
    self as fsutil, list_dir, read_bytes, read_to_string, PathKind, SyncMode, WriteOutcome,
};
use crate::lock::{Lock, DEFAULT_TIMEOUT};
use crate::paths::KisekiPaths;

/// Captured result of running a helper binary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandOutput {
    pub status: i32,
    pub stdout: String,
    pub stderr: String,
}

impl CommandOutput {
    pub fn success(&self) -> bool {
        self.status == 0
    }

    pub fn new(status: i32, stdout: impl Into<String>, stderr: impl Into<String>) -> Self {
        Self {
            status,
            stdout: stdout.into(),
            stderr: stderr.into(),
        }
    }
}

/// Everything the engine needs from the host.
pub trait Platform: Send + Sync {
    fn os(&self) -> OsKind;
    fn paths(&self) -> &KisekiPaths;
    fn env_var(&self, key: &str) -> Option<String>;

    /// Resolves the user's home directory with OS-appropriate precedence
    /// (`USERPROFILE` > `HOME` on Windows; `HOME` > `USERPROFILE` on Unix).
    fn home_dir(&self) -> Option<PathBuf> {
        crate::paths::home_dir(self.os(), &|key| self.env_var(key))
    }

    /// Identifies the stable or preview Windows Terminal package hosting this console.
    fn windows_terminal_package_family(&self) -> Option<String> {
        None
    }

    /// Queries the native OS appearance (Dark / Light) without spawning subprocesses.
    /// Returns `None` in mocks or on platforms without a direct native probe.
    fn os_appearance(&self) -> Option<Appearance> {
        None
    }

    /// Queries the native OS power source (AC / Battery) without spawning subprocesses.
    /// Returns `None` in mocks or when unknown.
    fn os_power_source(&self) -> Option<PowerSource> {
        None
    }

    fn read_to_string(&self, path: &Path) -> Result<Option<String>>;
    fn read_bytes(&self, path: &Path) -> Result<Option<Vec<u8>>>;
    fn inspect(&self, path: &Path) -> PathKind;
    fn write_preserving_symlinks(&self, path: &Path, contents: &[u8]) -> Result<WriteOutcome>;
    fn write_preserving_symlinks_with_sync(
        &self,
        path: &Path,
        contents: &[u8],
        _sync: SyncMode,
    ) -> Result<WriteOutcome> {
        self.write_preserving_symlinks(path, contents)
    }
    fn sync_dir(&self, _dir: &Path) -> Result<()> {
        Ok(())
    }
    fn remove_file(&self, path: &Path) -> Result<()>;
    fn create_dir_all(&self, path: &Path) -> Result<()>;
    fn list_dir(&self, path: &Path) -> Result<Vec<PathBuf>>;
    fn exists(&self, path: &Path) -> bool;

    /// Returns `true` when `path` carries a Windows Mark of the Web
    /// (`Zone.Identifier` with `ZoneId >= 3`) that blocks unsigned scripts
    /// under PowerShell's `RemoteSigned` execution policy.
    fn has_motw(&self, path: &Path) -> bool {
        let _ = path;
        false
    }

    /// Removes any Windows `Zone.Identifier` alternate data stream from a
    /// writable file (equivalent to `Unblock-File`). Returns `Ok(true)` when
    /// a stream was present and removed.
    fn clear_motw(&self, path: &Path) -> Result<bool> {
        let _ = path;
        Ok(false)
    }

    /// Acquires the engine-wide lock. Defaults to the on-disk implementation.
    fn acquire_lock(&self, path: &Path, timeout: Duration) -> Result<Lock> {
        Lock::acquire(path, timeout)
    }

    /// Runs a helper binary (`ghostty +validate-config`, `pkill -USR2`, ...).
    fn run(&self, program: &str, args: &[&str]) -> Result<CommandOutput>;

    /// Finds an executable on `PATH` without running it.
    fn which(&self, program: &str) -> Option<PathBuf>;

    /// True when a PID is still alive; used to reap crashed preview sessions.
    fn process_alive(&self, pid: u32) -> bool;

    /// RFC-3339 UTC timestamp with second precision.
    fn now_rfc3339(&self) -> String;

    /// True in tests substituting [`MockPlatform`] (bypasses persistent host caches).
    fn is_mock(&self) -> bool {
        false
    }

    /// True when callers may persist non-authoritative caches under `cache_dir()`.
    ///
    /// Returns `false` in `--dry-run` mode so read-only previews never write to disk.
    fn allow_cache_writes(&self) -> bool {
        true
    }
}

/// The real host.
#[derive(Debug, Clone)]
pub struct SystemPlatform {
    paths: KisekiPaths,
    dry_run: bool,
    /// Lazily built index of every executable reachable through `PATH`.
    ///
    /// Building this once turns the dozens of `which` calls made by adapter
    /// detection into a single directory scan instead of one filesystem walk
    /// per program.
    which_index: Arc<OnceLock<HashMap<String, PathBuf>>>,
}

impl SystemPlatform {
    pub fn new(paths: KisekiPaths) -> Self {
        Self {
            paths,
            dry_run: false,
            which_index: Arc::new(OnceLock::new()),
        }
    }

    /// Detects the host layout from the real environment.
    pub fn detect() -> Self {
        let os = OsKind::current();
        let paths = KisekiPaths::from_env(os, &|key| std::env::var(key).ok());
        Self::new(paths)
    }

    /// Disables persistent cache writes when running under `--dry-run`.
    pub fn with_dry_run(mut self, dry_run: bool) -> Self {
        self.dry_run = dry_run;
        self
    }
}

impl Platform for SystemPlatform {
    fn os(&self) -> OsKind {
        OsKind::current()
    }

    fn paths(&self) -> &KisekiPaths {
        &self.paths
    }

    fn env_var(&self, key: &str) -> Option<String> {
        std::env::var(key).ok()
    }

    #[cfg(windows)]
    fn windows_terminal_package_family(&self) -> Option<String> {
        crate::windows_terminal::current_package_family()
    }

    fn read_to_string(&self, path: &Path) -> Result<Option<String>> {
        read_to_string(path)
    }

    fn read_bytes(&self, path: &Path) -> Result<Option<Vec<u8>>> {
        read_bytes(path)
    }

    fn inspect(&self, path: &Path) -> PathKind {
        fsutil::inspect_path(path)
    }

    fn write_preserving_symlinks(&self, path: &Path, contents: &[u8]) -> Result<WriteOutcome> {
        fsutil::write_preserving_symlinks(path, contents)
    }

    fn write_preserving_symlinks_with_sync(
        &self,
        path: &Path,
        contents: &[u8],
        sync: SyncMode,
    ) -> Result<WriteOutcome> {
        fsutil::write_preserving_symlinks_with_sync(path, contents, sync)
    }

    fn sync_dir(&self, dir: &Path) -> Result<()> {
        fsutil::sync_dir(dir)
    }

    fn remove_file(&self, path: &Path) -> Result<()> {
        fsutil::remove_file(path)
    }

    fn create_dir_all(&self, path: &Path) -> Result<()> {
        fs::create_dir_all(path).map_err(|error| KisekiError::io(path, error))
    }

    fn list_dir(&self, path: &Path) -> Result<Vec<PathBuf>> {
        list_dir(path)
    }

    fn exists(&self, path: &Path) -> bool {
        path.exists()
    }

    fn has_motw(&self, path: &Path) -> bool {
        fsutil::has_motw(path)
    }

    fn clear_motw(&self, path: &Path) -> Result<bool> {
        fsutil::clear_motw(path)
    }

    fn run(&self, program: &str, args: &[&str]) -> Result<CommandOutput> {
        let output = std::process::Command::new(program)
            .args(args)
            .output()
            .map_err(|error| KisekiError::io(program, error))?;
        Ok(CommandOutput {
            status: output.status.code().unwrap_or(-1),
            stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        })
    }

    fn which(&self, program: &str) -> Option<PathBuf> {
        // A path-qualified program is already unambiguous.
        if program.contains('\\') || program.contains('/') {
            let candidate = Path::new(program);
            return is_executable(candidate).then(|| candidate.to_path_buf());
        }
        if cfg!(windows) {
            let index = self.which_index.get_or_init(|| {
                let path = self.env_var("PATH");
                let pathext = self.env_var("PATHEXT");
                path.map(|path| build_which_index(&path, pathext.as_deref()))
                    .unwrap_or_default()
            });
            return index.get(&program.to_ascii_lowercase()).cloned();
        }
        let index = self.which_index.get_or_init(|| {
            self.env_var("PATH")
                .map(|path| build_unix_which_index(&path))
                .unwrap_or_default()
        });
        if let Some(found) = index.get(program) {
            return Some(found.clone());
        }
        // On macOS, Ghostty is typically installed as an `.app` bundle without
        // symlinking its CLI binary onto PATH.
        if cfg!(target_os = "macos") && program == "ghostty" {
            let mut bundles = vec![PathBuf::from(
                "/Applications/Ghostty.app/Contents/MacOS/ghostty",
            )];
            if let Some(home) = self.env_var("HOME") {
                bundles.push(
                    PathBuf::from(home)
                        .join("Applications")
                        .join("Ghostty.app")
                        .join("Contents")
                        .join("MacOS")
                        .join("ghostty"),
                );
            }
            for candidate in bundles {
                if is_executable(&candidate) {
                    return Some(candidate);
                }
            }
        }
        None
    }

    fn process_alive(&self, pid: u32) -> bool {
        if pid == 0 {
            return false;
        }
        #[cfg(unix)]
        {
            let Ok(pid) = libc::pid_t::try_from(pid) else {
                return false;
            };
            // SAFETY: a positive PID and signal zero only query process existence.
            let result = unsafe { libc::kill(pid, 0) };
            result == 0 || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
        }
        #[cfg(target_os = "windows")]
        {
            const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
            const STILL_ACTIVE: u32 = 259;
            const ERROR_ACCESS_DENIED: u32 = 5;

            #[link(name = "kernel32")]
            extern "system" {
                fn OpenProcess(
                    dw_desired_access: u32,
                    b_inherit_handle: i32,
                    dw_process_id: u32,
                ) -> *mut std::ffi::c_void;
                fn GetExitCodeProcess(
                    h_process: *mut std::ffi::c_void,
                    lp_exit_code: *mut u32,
                ) -> i32;
                fn CloseHandle(h_object: *mut std::ffi::c_void) -> i32;
                fn GetLastError() -> u32;
            }

            // SAFETY: Win32 handle lifecycle is strictly paired with `CloseHandle`.
            unsafe {
                let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
                if handle.is_null() {
                    return GetLastError() == ERROR_ACCESS_DENIED;
                }
                let mut exit_code: u32 = 0;
                let ok = GetExitCodeProcess(handle, &mut exit_code);
                let _ = CloseHandle(handle);
                ok != 0 && exit_code == STILL_ACTIVE
            }
        }
        #[cfg(not(any(unix, windows)))]
        {
            // Unknown hosts cannot prove a lock is stale.
            true
        }
    }

    fn now_rfc3339(&self) -> String {
        format_rfc3339(SystemTime::now())
    }

    fn allow_cache_writes(&self) -> bool {
        !self.dry_run
    }

    fn os_appearance(&self) -> Option<Appearance> {
        detect_native_os_appearance()
    }

    fn os_power_source(&self) -> Option<PowerSource> {
        detect_native_os_power_source()
    }
}

#[cfg(target_os = "macos")]
fn detect_native_os_appearance() -> Option<Appearance> {
    // Zero-fork CoreFoundation read of global `AppleInterfaceStyle`.
    // Absent in Light mode, `"Dark"` in Dark mode.
    match crate::env::macos_cf_pref_string("AppleInterfaceStyle") {
        Some(style) if style.eq_ignore_ascii_case("dark") => Some(Appearance::Dark),
        _ => Some(Appearance::Light),
    }
}

#[cfg(windows)]
fn detect_native_os_appearance() -> Option<Appearance> {
    const HKEY_CURRENT_USER: isize = -2147483647; // 0x8000_0001
    const RRF_RT_REG_DWORD: u32 = 0x0000_0010;
    const SUBKEY: &[u16] = &[
        b'S' as u16,
        b'o' as u16,
        b'f' as u16,
        b't' as u16,
        b'w' as u16,
        b'a' as u16,
        b'r' as u16,
        b'e' as u16,
        b'\\' as u16,
        b'M' as u16,
        b'i' as u16,
        b'c' as u16,
        b'r' as u16,
        b'o' as u16,
        b's' as u16,
        b'o' as u16,
        b'f' as u16,
        b't' as u16,
        b'\\' as u16,
        b'W' as u16,
        b'i' as u16,
        b'n' as u16,
        b'd' as u16,
        b'o' as u16,
        b'w' as u16,
        b's' as u16,
        b'\\' as u16,
        b'C' as u16,
        b'u' as u16,
        b'r' as u16,
        b'r' as u16,
        b'e' as u16,
        b'n' as u16,
        b't' as u16,
        b'V' as u16,
        b'e' as u16,
        b'r' as u16,
        b's' as u16,
        b'i' as u16,
        b'o' as u16,
        b'n' as u16,
        b'\\' as u16,
        b'T' as u16,
        b'h' as u16,
        b'e' as u16,
        b'm' as u16,
        b'e' as u16,
        b's' as u16,
        b'\\' as u16,
        b'P' as u16,
        b'e' as u16,
        b'r' as u16,
        b's' as u16,
        b'o' as u16,
        b'n' as u16,
        b'a' as u16,
        b'l' as u16,
        b'i' as u16,
        b'z' as u16,
        b'e' as u16,
        0,
    ];
    const VALUE: &[u16] = &[
        b'A' as u16,
        b'p' as u16,
        b'p' as u16,
        b's' as u16,
        b'U' as u16,
        b's' as u16,
        b'e' as u16,
        b'L' as u16,
        b'i' as u16,
        b'g' as u16,
        b'h' as u16,
        b't' as u16,
        b'T' as u16,
        b'h' as u16,
        b'e' as u16,
        b'm' as u16,
        b'e' as u16,
        0,
    ];
    #[link(name = "advapi32")]
    extern "system" {
        fn RegGetValueW(
            hkey: isize,
            lp_sub_key: *const u16,
            lp_value: *const u16,
            dw_flags: u32,
            pdw_type: *mut u32,
            pv_data: *mut std::ffi::c_void,
            pcb_data: *mut u32,
        ) -> i32;
    }
    let mut data: u32 = 0;
    let mut size: u32 = std::mem::size_of::<u32>() as u32;
    // SAFETY: valid null-terminated UTF-16 strings and properly sized DWORD output buffer.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            SUBKEY.as_ptr(),
            VALUE.as_ptr(),
            RRF_RT_REG_DWORD,
            std::ptr::null_mut(),
            (&mut data as *mut u32).cast(),
            &mut size,
        )
    };
    if status == 0 {
        Some(if data == 0 {
            Appearance::Dark
        } else {
            Appearance::Light
        })
    } else {
        None
    }
}

#[cfg(not(any(target_os = "macos", windows)))]
fn detect_native_os_appearance() -> Option<Appearance> {
    None
}

#[cfg(target_os = "macos")]
fn detect_native_os_power_source() -> Option<PowerSource> {
    use std::ffi::c_void;
    #[link(name = "IOKit", kind = "framework")]
    extern "C" {
        fn IOPSCopyPowerSourcesInfo() -> *const c_void;
        fn IOPSGetProvidingPowerSourceType(snapshot: *const c_void) -> *const c_void;
    }
    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        fn CFRelease(cf: *const c_void);
    }
    // SAFETY: `IOPSCopyPowerSourcesInfo` returns a +1 CFTypeRef that we release;
    // `IOPSGetProvidingPowerSourceType` follows the Get rule (borrowed CFStringRef).
    unsafe {
        let info = IOPSCopyPowerSourcesInfo();
        if info.is_null() {
            return None;
        }
        let kind_ref = IOPSGetProvidingPowerSourceType(info);
        let text = crate::env::macos_cf_string_to_rust(kind_ref);
        CFRelease(info);
        match text.as_deref() {
            Some("AC Power") => Some(PowerSource::Ac),
            Some("Battery Power") | Some("UPS Power") => Some(PowerSource::Battery),
            _ => None,
        }
    }
}

#[cfg(windows)]
fn detect_native_os_power_source() -> Option<PowerSource> {
    #[repr(C)]
    struct SystemPowerStatus {
        ac_line_status: u8,
        battery_flag: u8,
        battery_life_percent: u8,
        system_status_flag: u8,
        battery_life_time: u32,
        battery_full_life_time: u32,
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GetSystemPowerStatus(lp_system_power_status: *mut SystemPowerStatus) -> i32;
    }
    let mut status = SystemPowerStatus {
        ac_line_status: 255,
        battery_flag: 0,
        battery_life_percent: 255,
        system_status_flag: 0,
        battery_life_time: u32::MAX,
        battery_full_life_time: u32::MAX,
    };
    // SAFETY: `status` is a valid, stack-allocated Win32 SYSTEM_POWER_STATUS struct.
    if unsafe { GetSystemPowerStatus(&mut status) } == 0 {
        return None;
    }
    match status.ac_line_status {
        0 => Some(PowerSource::Battery),
        1 => Some(PowerSource::Ac),
        _ => None,
    }
}

#[cfg(not(any(target_os = "macos", windows)))]
fn detect_native_os_power_source() -> Option<PowerSource> {
    None
}

fn is_executable(path: &Path) -> bool {
    match fs::metadata(path) {
        Ok(metadata) => {
            if !metadata.is_file() {
                return false;
            }
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                metadata.permissions().mode() & 0o111 != 0
            }
            #[cfg(not(unix))]
            {
                true
            }
        }
        Err(_) => {
            // Windows Store App Execution Aliases (`IO_REPARSE_TAG_APPEXECLINK`
            // under `%LOCALAPPDATA%\Microsoft\WindowsApps`) can fail `metadata`
            // with `ERROR_CANT_ACCESS_FILE` even though `CreateProcessW` runs them.
            #[cfg(windows)]
            {
                fs::symlink_metadata(path).is_ok_and(|meta| !meta.is_dir())
            }
            #[cfg(not(windows))]
            {
                false
            }
        }
    }
}

/// Pre-parsed Windows `PATHEXT` executable ranking.
struct WindowsPathExt {
    /// Ordered list of bare-stem executable extensions (subset of `exe`, `com`, `bat`, `cmd`).
    bare_ranks: Vec<String>,
    /// All extensions accepted for exact-filename queries (includes `PATHEXT` entries + `.ps1`).
    exact_exts: Vec<String>,
}

impl WindowsPathExt {
    fn parse(pathext: Option<&str>) -> Self {
        let configured = pathext
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .unwrap_or(".COM;.EXE;.BAT;.CMD");
        let mut bare_ranks = Vec::with_capacity(4);
        let mut exact_exts = Vec::with_capacity(12);
        for candidate in configured.split(';') {
            let ext = candidate
                .trim()
                .trim_start_matches('.')
                .to_ascii_lowercase();
            if ext.is_empty() {
                continue;
            }
            if matches!(ext.as_str(), "exe" | "com" | "bat" | "cmd") && !bare_ranks.contains(&ext) {
                bare_ranks.push(ext.clone());
            }
            if !exact_exts.contains(&ext) {
                exact_exts.push(ext);
            }
        }
        for extra in ["exe", "com", "bat", "cmd", "ps1"] {
            if !exact_exts.iter().any(|e| e == extra) {
                exact_exts.push(extra.to_string());
            }
        }
        Self {
            bare_ranks,
            exact_exts,
        }
    }

    fn bare_rank(&self, extension: &str) -> Option<u16> {
        self.bare_ranks
            .iter()
            .position(|e| e == extension)
            .map(|idx| idx as u16)
    }

    fn is_exact_indexable(&self, extension: &str) -> bool {
        self.exact_exts.iter().any(|e| e == extension)
    }
}

type WindowsDirScan = (Vec<(String, PathBuf)>, HashMap<String, (u16, PathBuf)>);

fn scan_windows_path_dir(dir: &str, exts: &WindowsPathExt) -> WindowsDirScan {
    let mut exact = Vec::new();
    let mut local: HashMap<String, (u16, PathBuf)> = HashMap::new();
    let Ok(entries) = fs::read_dir(dir) else {
        return (exact, local);
    };
    for entry in entries.flatten() {
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        // Preserve Windows Store App Execution Aliases (`IO_REPARSE_TAG_APPEXECLINK`,
        // which report `is_dir() == false`, `is_file() == false`, `is_symlink() == false`).
        if file_type.is_dir() {
            continue;
        }
        #[cfg(not(windows))]
        if !file_type.is_file() && !file_type.is_symlink() {
            continue;
        }
        let file_name_os = entry.file_name();
        let file_name_cow = file_name_os.to_string_lossy();
        let Some((stem_raw, ext_raw)) = file_name_cow.rsplit_once('.') else {
            continue;
        };
        let ext_lower = ext_raw.to_ascii_lowercase();
        let rank = exts.bare_rank(&ext_lower);
        if rank.is_none() && !exts.is_exact_indexable(&ext_lower) {
            // Skip `.dll`, `.mui`, `.sys`, `.nls`, etc. (95% of `System32`).
            continue;
        }
        let path = entry.path();
        let full_lower = file_name_cow.to_ascii_lowercase();
        if let Some(rank) = rank {
            let stem_lower = stem_raw.to_ascii_lowercase();
            match local.get(&stem_lower) {
                Some((current, _)) if *current <= rank => {}
                _ => {
                    local.insert(stem_lower, (rank, path.clone()));
                }
            }
        }
        exact.push((full_lower, path));
    }
    (exact, local)
}

/// Builds a lowercase filename -> path index of every executable on `PATH`.
///
/// The Windows adapter detector asks for roughly two dozen distinct programs
/// in one command. Probing each one with its own directory walk costs several
/// milliseconds per adapter; scanning each `PATH` directory once (in parallel,
/// merging in `PATH` order) removes that repeated work.
fn build_which_index(path_env: &str, pathext: Option<&str>) -> HashMap<String, PathBuf> {
    let exts = WindowsPathExt::parse(pathext);
    let mut dirs: Vec<&str> = Vec::new();
    let mut seen: BTreeSet<String> = BTreeSet::new();
    for raw_dir in path_env.split(if cfg!(windows) { ';' } else { ':' }) {
        let dir = raw_dir.trim().trim_matches('"');
        if dir.is_empty() {
            continue;
        }
        let key = dir.trim_end_matches(['\\', '/']).to_ascii_lowercase();
        if seen.insert(key) {
            dirs.push(dir);
        }
    }

    let scanned: Vec<WindowsDirScan> = if dirs.len() >= 4 {
        let workers = std::thread::available_parallelism()
            .map(|n| n.get().min(8))
            .unwrap_or(1)
            .min(dirs.len());
        if workers >= 2 {
            let chunk_size = dirs.len().div_ceil(workers);
            std::thread::scope(|scope| {
                let mut handles = Vec::with_capacity(workers);
                for chunk in dirs.chunks(chunk_size) {
                    let exts = &exts;
                    handles.push(scope.spawn(move || {
                        chunk
                            .iter()
                            .map(|dir| scan_windows_path_dir(dir, exts))
                            .collect::<Vec<_>>()
                    }));
                }
                let mut out = Vec::with_capacity(dirs.len());
                for handle in handles {
                    out.extend(handle.join().expect("PATH scanner thread panicked"));
                }
                out
            })
        } else {
            dirs.iter()
                .map(|dir| scan_windows_path_dir(dir, &exts))
                .collect()
        }
    } else {
        dirs.iter()
            .map(|dir| scan_windows_path_dir(dir, &exts))
            .collect()
    };

    let mut index = HashMap::with_capacity(512);
    for (exact, local) in scanned {
        for (full, path) in exact {
            index.entry(full).or_insert(path);
        }
        for (stem, (_, path)) in local {
            index.entry(stem).or_insert(path);
        }
    }
    index
}

#[allow(dead_code)]
fn build_unix_which_index(path_env: &str) -> HashMap<String, PathBuf> {
    let mut dirs: Vec<&str> = Vec::new();
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    for raw_dir in path_env.split(':') {
        let dir = raw_dir.trim().trim_matches('"');
        if !dir.is_empty() && seen.insert(dir) {
            dirs.push(dir);
        }
    }
    let mut index = HashMap::with_capacity(512);
    for dir in dirs {
        let Ok(entries) = fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            if file_type.is_dir() {
                continue;
            }
            let name = entry.file_name();
            let Some(name_str) = name.to_str() else {
                continue;
            };
            if index.contains_key(name_str) {
                continue;
            }
            let path = entry.path();
            if is_executable(&path) {
                index.insert(name_str.to_string(), path);
            }
        }
    }
    index
}

#[cfg_attr(not(test), allow(dead_code))]
fn windows_extension_rank(extension: &str, pathext: Option<&str>) -> Option<u16> {
    WindowsPathExt::parse(pathext).bare_rank(extension)
}

/// A platform backed by a real temporary directory that records every command.
///
/// Using a real filesystem (rather than an in-memory fake) means symlink,
/// permission and atomic-rename behaviour under test is exactly the behaviour
/// users get.
/// Sync mode counts observed by [`MockPlatform`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SyncStats {
    pub full_writes: usize,
    pub file_only_writes: usize,
    pub no_sync_writes: usize,
    pub dir_syncs: usize,
}

#[derive(Debug)]
pub struct MockPlatform {
    paths: KisekiPaths,
    env: Mutex<BTreeMap<String, String>>,
    commands: Mutex<Vec<RecordedCommand>>,
    command_outputs: Mutex<HashMap<String, CommandOutput>>,
    now: Mutex<String>,
    alive_pids: Mutex<Vec<u32>>,
    os: Mutex<Option<OsKind>>,
    motw_paths: Mutex<BTreeSet<PathBuf>>,
    cleared_motw: Mutex<Vec<PathBuf>>,
    full_writes: AtomicUsize,
    file_only_writes: AtomicUsize,
    no_sync_writes: AtomicUsize,
    dir_syncs: AtomicUsize,
}

/// One command invocation observed by [`MockPlatform`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordedCommand {
    pub program: String,
    pub args: Vec<String>,
}

impl RecordedCommand {
    pub fn matches(&self, program: &str, args: &[&str]) -> bool {
        self.program == program
            && self
                .args
                .iter()
                .map(String::as_str)
                .eq(args.iter().copied())
    }
}

impl MockPlatform {
    /// Creates a mock rooted at `root` with `config/`, `cache/` and `data/`.
    pub fn new(root: impl Into<PathBuf>) -> Self {
        let root = root.into();
        let paths = KisekiPaths::new(root.join("config"), root.join("cache"), root.join("data"));
        Self {
            paths,
            env: Mutex::new(BTreeMap::new()),
            commands: Mutex::new(Vec::new()),
            command_outputs: Mutex::new(HashMap::new()),
            now: Mutex::new("2026-11-26T09:15:00Z".to_string()),
            alive_pids: Mutex::new(Vec::new()),
            os: Mutex::new(None),
            motw_paths: Mutex::new(BTreeSet::new()),
            cleared_motw: Mutex::new(Vec::new()),
            full_writes: AtomicUsize::new(0),
            file_only_writes: AtomicUsize::new(0),
            no_sync_writes: AtomicUsize::new(0),
            dir_syncs: AtomicUsize::new(0),
        }
    }

    pub fn with_paths(paths: KisekiPaths) -> Self {
        Self {
            paths,
            env: Mutex::new(BTreeMap::new()),
            commands: Mutex::new(Vec::new()),
            command_outputs: Mutex::new(HashMap::new()),
            now: Mutex::new("2026-11-26T09:15:00Z".to_string()),
            alive_pids: Mutex::new(Vec::new()),
            os: Mutex::new(None),
            motw_paths: Mutex::new(BTreeSet::new()),
            cleared_motw: Mutex::new(Vec::new()),
            full_writes: AtomicUsize::new(0),
            file_only_writes: AtomicUsize::new(0),
            no_sync_writes: AtomicUsize::new(0),
            dir_syncs: AtomicUsize::new(0),
        }
    }

    /// Overrides the reported OS so host-specific paths and gates are testable.
    pub fn set_os(&self, os: OsKind) -> &Self {
        *self.os.lock().unwrap() = Some(os);
        self
    }

    pub fn set_env(&self, key: &str, value: &str) -> &Self {
        self.env
            .lock()
            .unwrap()
            .insert(key.to_string(), value.to_string());
        self
    }

    pub fn set_now(&self, value: &str) -> &Self {
        *self.now.lock().unwrap() = value.to_string();
        self
    }

    /// Registers the result of a command. The key is `program` alone.
    pub fn set_command_output(&self, program: &str, output: CommandOutput) -> &Self {
        self.command_outputs
            .lock()
            .unwrap()
            .insert(program.to_string(), output);
        self
    }

    pub fn set_pid_alive(&self, pid: u32, alive: bool) -> &Self {
        let mut pids = self.alive_pids.lock().unwrap();
        pids.retain(|existing| *existing != pid);
        if alive {
            pids.push(pid);
        }
        self
    }

    /// Simulates Windows Mark of the Web (`Zone.Identifier`) on `path` so
    /// cross-platform tests can exercise MOTW detection and unblocking.
    pub fn set_motw(&self, path: impl AsRef<Path>, blocked: bool) -> &Self {
        let mut set = self.motw_paths.lock().unwrap();
        if blocked {
            set.insert(path.as_ref().to_path_buf());
        } else {
            set.remove(path.as_ref());
        }
        self
    }

    /// Paths whose Mark of the Web was cleared via [`Platform::clear_motw`].
    pub fn cleared_motw(&self) -> Vec<PathBuf> {
        self.cleared_motw.lock().unwrap().clone()
    }

    pub fn commands(&self) -> Vec<RecordedCommand> {
        self.commands.lock().unwrap().clone()
    }

    pub fn command_count(&self) -> usize {
        self.commands.lock().unwrap().len()
    }

    pub fn clear_commands(&self) {
        self.commands.lock().unwrap().clear();
    }

    pub fn sync_stats(&self) -> SyncStats {
        SyncStats {
            full_writes: self.full_writes.load(Ordering::Relaxed),
            file_only_writes: self.file_only_writes.load(Ordering::Relaxed),
            no_sync_writes: self.no_sync_writes.load(Ordering::Relaxed),
            dir_syncs: self.dir_syncs.load(Ordering::Relaxed),
        }
    }

    pub fn reset_sync_stats(&self) {
        self.full_writes.store(0, Ordering::Relaxed);
        self.file_only_writes.store(0, Ordering::Relaxed);
        self.no_sync_writes.store(0, Ordering::Relaxed);
        self.dir_syncs.store(0, Ordering::Relaxed);
    }
}

impl Platform for MockPlatform {
    fn os(&self) -> OsKind {
        self.os.lock().unwrap().unwrap_or_else(OsKind::current)
    }

    fn paths(&self) -> &KisekiPaths {
        &self.paths
    }

    fn env_var(&self, key: &str) -> Option<String> {
        self.env.lock().unwrap().get(key).cloned()
    }

    fn windows_terminal_package_family(&self) -> Option<String> {
        self.env_var("WT_TEST_PACKAGE_FAMILY")
    }

    fn read_to_string(&self, path: &Path) -> Result<Option<String>> {
        read_to_string(path)
    }

    fn read_bytes(&self, path: &Path) -> Result<Option<Vec<u8>>> {
        read_bytes(path)
    }

    fn inspect(&self, path: &Path) -> PathKind {
        fsutil::inspect_path(path)
    }

    fn write_preserving_symlinks(&self, path: &Path, contents: &[u8]) -> Result<WriteOutcome> {
        fsutil::write_preserving_symlinks(path, contents)
    }

    fn write_preserving_symlinks_with_sync(
        &self,
        path: &Path,
        contents: &[u8],
        sync: SyncMode,
    ) -> Result<WriteOutcome> {
        let outcome = fsutil::write_preserving_symlinks_with_sync(path, contents, sync)?;
        if outcome.is_written() {
            match sync {
                SyncMode::Full => {
                    self.full_writes.fetch_add(1, Ordering::Relaxed);
                }
                SyncMode::FileOnly => {
                    self.file_only_writes.fetch_add(1, Ordering::Relaxed);
                }
                SyncMode::AtomicNoSync => {
                    self.no_sync_writes.fetch_add(1, Ordering::Relaxed);
                }
            }
        }
        Ok(outcome)
    }

    fn sync_dir(&self, dir: &Path) -> Result<()> {
        self.dir_syncs.fetch_add(1, Ordering::Relaxed);
        fsutil::sync_dir(dir)
    }

    fn remove_file(&self, path: &Path) -> Result<()> {
        fsutil::remove_file(path)
    }

    fn create_dir_all(&self, path: &Path) -> Result<()> {
        fs::create_dir_all(path).map_err(|error| KisekiError::io(path, error))
    }

    fn list_dir(&self, path: &Path) -> Result<Vec<PathBuf>> {
        list_dir(path)
    }

    fn exists(&self, path: &Path) -> bool {
        path.exists()
    }

    fn has_motw(&self, path: &Path) -> bool {
        self.motw_paths.lock().unwrap().contains(path) || fsutil::has_motw(path)
    }

    fn clear_motw(&self, path: &Path) -> Result<bool> {
        if !matches!(
            self.inspect(path),
            PathKind::Regular | PathKind::WritableSymlink(_)
        ) {
            return Ok(false);
        }
        let removed_mock = self.motw_paths.lock().unwrap().remove(path);
        let removed_disk = fsutil::clear_motw(path)?;
        if removed_mock || removed_disk {
            self.cleared_motw.lock().unwrap().push(path.to_path_buf());
            Ok(true)
        } else {
            Ok(false)
        }
    }

    fn run(&self, program: &str, args: &[&str]) -> Result<CommandOutput> {
        self.commands.lock().unwrap().push(RecordedCommand {
            program: program.to_string(),
            args: args.iter().map(|arg| arg.to_string()).collect(),
        });
        Ok(self
            .command_outputs
            .lock()
            .unwrap()
            .get(program)
            .cloned()
            .unwrap_or_else(|| CommandOutput::new(0, "", "")))
    }

    fn which(&self, program: &str) -> Option<PathBuf> {
        self.env_var(&format!("KISEKI_WHICH_{program}"))
            .map(PathBuf::from)
    }

    fn process_alive(&self, pid: u32) -> bool {
        self.alive_pids.lock().unwrap().contains(&pid)
    }

    fn now_rfc3339(&self) -> String {
        self.now.lock().unwrap().clone()
    }

    fn is_mock(&self) -> bool {
        true
    }
}

impl Default for MockPlatform {
    fn default() -> Self {
        let dir = std::env::temp_dir().join(format!("kiseki-mock-{}", std::process::id()));
        Self::new(dir)
    }
}

/// Formats a `SystemTime` as `YYYY-MM-DDTHH:MM:SSZ` without external crates.
pub fn format_rfc3339(time: SystemTime) -> String {
    let seconds = time
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs() as i64)
        .unwrap_or(0);
    let days = seconds.div_euclid(86_400);
    let seconds_of_day = seconds.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    let hour = seconds_of_day / 3600;
    let minute = (seconds_of_day % 3600) / 60;
    let second = seconds_of_day % 60;
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
}

/// Howard Hinnant's civil-from-days algorithm.
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let year = if month <= 2 { year + 1 } else { year };
    (year, month, day)
}

/// Default lock timeout, re-exported for callers that do not care to choose.
pub const LOCK_TIMEOUT: Duration = DEFAULT_TIMEOUT;

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, UNIX_EPOCH};

    #[test]
    fn mock_platform_uses_real_filesystem_but_records_commands() {
        let dir = tempfile::tempdir().unwrap();
        let platform = MockPlatform::new(dir.path());
        platform.set_env("TERM_PROGRAM", "ghostty");
        platform.set_command_output("ghostty", CommandOutput::new(0, "ok", ""));
        platform.set_now("2026-11-26T09:15:00Z");

        assert_eq!(platform.env_var("TERM_PROGRAM").as_deref(), Some("ghostty"));
        let file = platform.paths().generated("x.txt");
        platform.write_preserving_symlinks(&file, b"hi").unwrap();
        assert_eq!(
            platform.read_to_string(&file).unwrap().as_deref(),
            Some("hi")
        );

        let output = platform.run("ghostty", &["+version"]).unwrap();
        assert!(output.success());
        assert_eq!(platform.command_count(), 1);
        assert!(platform.commands()[0].matches("ghostty", &["+version"]));
        assert_eq!(platform.now_rfc3339(), "2026-11-26T09:15:00Z");
    }

    #[test]
    fn mock_pid_liveness_is_controllable() {
        let platform = MockPlatform::new(tempfile::tempdir().unwrap().path());
        assert!(!platform.process_alive(42));
        platform.set_pid_alive(42, true);
        assert!(platform.process_alive(42));
        platform.set_pid_alive(42, false);
        assert!(!platform.process_alive(42));
    }

    #[test]
    fn mock_which_is_opt_in() {
        let platform = MockPlatform::new(tempfile::tempdir().unwrap().path());
        assert_eq!(platform.which("ghostty"), None);
        platform.set_env("KISEKI_WHICH_ghostty", "/opt/homebrew/bin/ghostty");
        assert_eq!(
            platform.which("ghostty"),
            Some(PathBuf::from("/opt/homebrew/bin/ghostty"))
        );
    }

    #[cfg(windows)]
    #[test]
    fn which_index_matches_windows_extension_precedence() {
        let dir = tempfile::tempdir().unwrap();
        let first = dir.path().join("first");
        let second = dir.path().join("second");
        fs::create_dir(&first).unwrap();
        fs::create_dir(&second).unwrap();
        fs::write(first.join("foo.com"), b"").unwrap();
        fs::write(first.join("foo.exe"), b"").unwrap();
        fs::write(first.join("foo.cmd"), b"").unwrap();
        fs::write(first.join("bar.ps1"), b"").unwrap();
        fs::write(first.join("barefile"), b"").unwrap();
        fs::write(second.join("foo.bat"), b"").unwrap();
        fs::write(second.join("only-second.exe"), b"").unwrap();

        let path_env = format!("{};{}", first.display(), second.display());
        let index = build_which_index(&path_env, None);
        assert_eq!(index.get("foo"), Some(&first.join("foo.com")));
        assert_eq!(index.get("foo.cmd"), Some(&first.join("foo.cmd")));
        assert_eq!(index.get("bar.ps1"), Some(&first.join("bar.ps1")));
        assert_eq!(index.get("barefile"), None);
        assert_eq!(
            index.get("only-second"),
            Some(&second.join("only-second.exe"))
        );
    }

    #[test]
    fn windows_extension_order_respects_pathext() {
        assert_eq!(windows_extension_rank("com", None), Some(0));
        assert_eq!(windows_extension_rank("exe", None), Some(1));
        assert_eq!(windows_extension_rank("bat", None), Some(2));
        assert_eq!(windows_extension_rank("cmd", None), Some(3));
        assert_eq!(
            windows_extension_rank("exe", Some(".EXE;.COM;.CMD;.BAT")),
            Some(0)
        );
        assert_eq!(
            windows_extension_rank("com", Some(".EXE;.COM;.CMD;.BAT")),
            Some(1)
        );
    }

    #[test]
    fn rfc3339_formatting_is_correct_for_known_instants() {
        assert_eq!(format_rfc3339(UNIX_EPOCH), "1970-01-01T00:00:00Z");
        assert_eq!(
            format_rfc3339(UNIX_EPOCH + Duration::from_secs(1_764_148_500)),
            "2025-11-26T09:15:00Z"
        );
        // Leap day.
        assert_eq!(
            format_rfc3339(UNIX_EPOCH + Duration::from_secs(1_709_164_800)),
            "2024-02-29T00:00:00Z"
        );
    }
}
