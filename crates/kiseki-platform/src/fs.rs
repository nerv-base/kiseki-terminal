//! Symlink-preserving filesystem primitives (RFC-0003 §6.1, ADR-008).
//!
//! The single most important invariant in this module: **a writable symlink is
//! never replaced by a regular file**. Dotfile managers (Stow, chezmoi, yadm,
//! Home Manager) rely on the link staying a link, so we resolve the target and
//! perform the atomic write there.
//!
//! Read-only targets (Nix store, system directories, `chmod -w` files) are not
//! an error: they return [`WriteOutcome::SkippedReadOnly`] so the transaction
//! engine can degrade that adapter to `render-only` and keep the rest healthy.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use kiseki_types::{KisekiError, Result};

/// How a host path is currently backed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PathKind {
    /// Nothing exists at the path yet.
    Missing,
    /// A regular, writable file.
    Regular,
    /// A symlink pointing at a writable file. The payload is the resolved
    /// target that must receive the write.
    WritableSymlink(PathBuf),
    /// A symlink pointing at a read-only target.
    ReadOnlySymlink(PathBuf),
    /// A regular file without write permission.
    ReadOnlyFile,
}

impl PathKind {
    /// True when the path is a symlink in any form.
    pub fn is_symlink(&self) -> bool {
        matches!(self, Self::WritableSymlink(_) | Self::ReadOnlySymlink(_))
    }

    /// True when the engine may write through the path.
    pub fn is_writable(&self) -> bool {
        matches!(
            self,
            Self::Missing | Self::Regular | Self::WritableSymlink(_)
        )
    }

    /// The symlink target, when the path is a link.
    pub fn target(&self) -> Option<&Path> {
        match self {
            Self::WritableSymlink(target) | Self::ReadOnlySymlink(target) => Some(target),
            _ => None,
        }
    }

    /// Stable label used by `status`/`doctor` and JSON output.
    pub fn label(&self) -> &'static str {
        match self {
            Self::Missing => "missing",
            Self::Regular => "regular",
            Self::WritableSymlink(_) => "writable-symlink",
            Self::ReadOnlySymlink(_) => "readonly-symlink",
            Self::ReadOnlyFile => "readonly-file",
        }
    }
}

/// How strictly an atomic write flushes data and directory metadata to disk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyncMode {
    /// Fsync temporary file before rename and fsync parent directory after rename.
    Full,
    /// Fsync temporary file before rename, skipping parent directory sync so
    /// the caller can call [`sync_dir`] once for a batch.
    FileOnly,
    /// Atomic sibling temporary file + rename without any fsync.
    AtomicNoSync,
}

/// Result of a symlink-aware write.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WriteOutcome {
    /// The payload reached disk.
    Written {
        /// The file that actually received the bytes (the resolved target for
        /// symlinks, the original path otherwise).
        path: PathBuf,
        /// True when the file did not exist before.
        created: bool,
    },
    /// The target is read-only; the caller should fall back to render-only.
    SkippedReadOnly { path: PathBuf, reason: String },
}

impl WriteOutcome {
    pub fn is_written(&self) -> bool {
        matches!(self, Self::Written { .. })
    }

    pub fn path(&self) -> &Path {
        match self {
            Self::Written { path, .. } | Self::SkippedReadOnly { path, .. } => path,
        }
    }
}

/// Inspects a path without following symlinks for the *classification* while
/// still resolving the target for the write.
pub fn inspect_path(path: &Path) -> PathKind {
    let Ok(metadata) = fs::symlink_metadata(path) else {
        return PathKind::Missing;
    };

    if metadata.file_type().is_symlink() {
        let target = resolve_symlink(path);
        if target_is_writable(&target) && !is_protected_prefix(path) {
            PathKind::WritableSymlink(target)
        } else {
            PathKind::ReadOnlySymlink(target)
        }
    } else if metadata.permissions().readonly()
        || is_protected_prefix(path)
        || !regular_file_is_writable(path, &metadata)
    {
        PathKind::ReadOnlyFile
    } else {
        PathKind::Regular
    }
}

/// Resolves a symlink, following chains, and falls back to the raw link text.
pub fn resolve_symlink(path: &Path) -> PathBuf {
    if let Ok(canonical) = fs::canonicalize(path) {
        return canonical;
    }
    if let Ok(raw) = fs::read_link(path) {
        if raw.is_absolute() {
            return raw;
        }
        return path.parent().map(|parent| parent.join(&raw)).unwrap_or(raw);
    }
    path.to_path_buf()
}

/// Directories whose contents must never be rewritten.
///
/// Nix store paths are read-only by construction; the system prefixes are
/// included so a hostile theme cannot trick the engine into writing into
/// `/System`, `/usr`, or Windows system directories.
pub fn is_protected_prefix(path: &Path) -> bool {
    const UNIX_PREFIXES: &[&[u8]] = &[
        b"/nix/store",
        b"/System",
        b"/usr",
        b"/bin",
        b"/sbin",
        b"/etc",
        b"/Library",
    ];
    const WIN_SUFFIXES: &[&[u8]] = &[
        b"windows",
        b"program files",
        b"program files (x86)",
        b"programdata/microsoft",
    ];
    let raw = path.to_string_lossy();
    let stripped = raw.strip_prefix(r"\\?\").unwrap_or(&raw);
    let bytes = stripped.as_bytes();
    if bytes.first() == Some(&b'/') {
        for &prefix in UNIX_PREFIXES {
            if bytes.len() >= prefix.len()
                && &bytes[..prefix.len()] == prefix
                && (bytes.len() == prefix.len() || bytes[prefix.len()] == b'/')
            {
                return true;
            }
        }
        return false;
    }
    if bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && (bytes[2] == b'\\' || bytes[2] == b'/')
    {
        let rest = &bytes[3..];
        for &suffix in WIN_SUFFIXES {
            if rest.len() >= suffix.len()
                && rest[..suffix.len()]
                    .iter()
                    .zip(suffix.iter())
                    .all(|(&a, &b)| {
                        let norm_a = if a == b'\\' {
                            b'/'
                        } else {
                            a.to_ascii_lowercase()
                        };
                        norm_a == b
                    })
                && (rest.len() == suffix.len()
                    || rest[suffix.len()] == b'\\'
                    || rest[suffix.len()] == b'/')
            {
                return true;
            }
        }
    }
    false
}

fn regular_file_is_writable(path: &Path, metadata: &fs::Metadata) -> bool {
    if metadata.is_dir() {
        return tempfile::NamedTempFile::new_in(path).is_ok();
    }
    // Opening for write without truncation proves the effective UID/ACL may
    // write the file; it has no visible side effect.
    fs::OpenOptions::new().write(true).open(path).is_ok()
}

fn target_is_writable(path: &Path) -> bool {
    if is_protected_prefix(path) {
        return false;
    }
    match fs::metadata(path) {
        Ok(metadata) => {
            if metadata.permissions().readonly() {
                return false;
            }
            regular_file_is_writable(path, &metadata)
        }
        Err(_) => {
            // Missing file: writability is a property of the parent directory.
            let parent = path.parent().unwrap_or_else(|| Path::new("."));
            let Ok(metadata) = fs::metadata(parent) else {
                return false;
            };
            if metadata.permissions().readonly() {
                return false;
            }
            if is_protected_prefix(parent) {
                return false;
            }
            // Creating and immediately removing a probe file is the only
            // portable way to test directory write permission.
            tempfile::NamedTempFile::new_in(parent).is_ok()
        }
    }
}

/// Reads a UTF-8 file, returning `None` when it does not exist.
pub fn read_to_string(path: &Path) -> Result<Option<String>> {
    match fs::read(path) {
        Ok(bytes) => String::from_utf8(bytes).map(Some).map_err(|error| {
            KisekiError::io(
                path,
                std::io::Error::new(std::io::ErrorKind::InvalidData, error),
            )
        }),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(KisekiError::io(path, error)),
    }
}

/// Reads raw bytes, returning `None` when the file does not exist.
pub fn read_bytes(path: &Path) -> Result<Option<Vec<u8>>> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(KisekiError::io(path, error)),
    }
}

/// Atomically replaces `path` with `contents` using [`SyncMode::Full`].
///
/// Writes a sibling temp file, fsyncs it, then renames over the destination so
/// a crash can never leave a half-written config behind.
pub fn atomic_write(path: &Path, contents: &[u8]) -> Result<()> {
    atomic_write_with_sync(path, contents, SyncMode::Full)
}

/// Atomically replaces `path` with `contents` under the requested [`SyncMode`].
pub fn atomic_write_with_sync(path: &Path, contents: &[u8], sync: SyncMode) -> Result<()> {
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    let mut temp = match tempfile::NamedTempFile::new_in(parent) {
        Ok(temp) => temp,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            fs::create_dir_all(parent).map_err(|err| KisekiError::io(parent, err))?;
            tempfile::NamedTempFile::new_in(parent).map_err(|err| KisekiError::io(parent, err))?
        }
        Err(error) => return Err(KisekiError::io(parent, error)),
    };
    temp.write_all(contents)
        .map_err(|error| KisekiError::io(temp.path(), error))?;
    if matches!(sync, SyncMode::Full | SyncMode::FileOnly) {
        temp.as_file()
            .sync_all()
            .map_err(|error| KisekiError::io(temp.path(), error))?;
    }

    // `tempfile::NamedTempFile::persist` uses `rename(2)` on Unix and
    // `MoveFileExW(..., MOVEFILE_REPLACE_EXISTING)` on Windows. On Windows,
    // concurrent readers (Windows Terminal watching `settings.json`, AV
    // scanners) can cause transient sharing/access errors; retry with short
    // exponential backoff before failing instead of unlinking the live target
    // first (which would open an ENOENT window where Windows Terminal resets
    // settings.json to defaults).
    let mut pending = temp;
    let mut attempt = 0u32;
    loop {
        match pending.persist(path) {
            Ok(_) => break,
            Err(error) => {
                let io_error = error.error;
                let retryable = cfg!(windows)
                    && matches!(
                        io_error.kind(),
                        std::io::ErrorKind::PermissionDenied | std::io::ErrorKind::AlreadyExists
                    );
                if retryable && attempt < 5 {
                    let backoff_ms = 10u64 << attempt;
                    attempt += 1;
                    std::thread::sleep(std::time::Duration::from_millis(backoff_ms));
                    pending = error.file;
                    continue;
                }
                return Err(KisekiError::io(path, io_error));
            }
        }
    }

    if sync == SyncMode::Full {
        sync_dir(parent)?;
    }

    Ok(())
}

/// Fsyncs directory metadata on Unix after a batch of atomic renames.
pub fn sync_dir(dir: &Path) -> Result<()> {
    #[cfg(unix)]
    {
        // Persist the directory entry too, otherwise a power loss can forget the
        // rename even though the data blocks are on disk.
        match fs::File::open(dir) {
            Ok(handle) => {
                let _ = handle.sync_all();
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(KisekiError::io(dir, error)),
        }
    }
    #[cfg(not(unix))]
    {
        let _ = dir;
    }
    Ok(())
}

/// Writes through symlinks instead of replacing them, using [`SyncMode::Full`].
pub fn write_preserving_symlinks(path: &Path, contents: &[u8]) -> Result<WriteOutcome> {
    write_preserving_symlinks_with_sync(path, contents, SyncMode::Full)
}

/// Writes through symlinks instead of replacing them under the requested [`SyncMode`].
pub fn write_preserving_symlinks_with_sync(
    path: &Path,
    contents: &[u8],
    sync: SyncMode,
) -> Result<WriteOutcome> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => Some(metadata),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(_) => None,
    };

    match metadata {
        None => {
            if is_protected_prefix(path) {
                return Ok(WriteOutcome::SkippedReadOnly {
                    path: path.to_path_buf(),
                    reason: format!(
                        "{} is read-only; adapter degraded to render-only",
                        path.display()
                    ),
                });
            }
            atomic_write_with_sync(path, contents, sync)?;
            Ok(WriteOutcome::Written {
                path: path.to_path_buf(),
                created: true,
            })
        }
        Some(meta) if meta.file_type().is_symlink() => {
            let target = resolve_symlink(path);
            if !target_is_writable(&target) || is_protected_prefix(path) {
                return Ok(WriteOutcome::SkippedReadOnly {
                    path: target.clone(),
                    reason: format!(
                        "{} is a read-only symlink (target {}); adapter degraded to render-only",
                        path.display(),
                        target.display()
                    ),
                });
            }
            let created = !target.exists();
            atomic_write_with_sync(&target, contents, sync)?;
            // The link itself is untouched: that is the whole point.
            Ok(WriteOutcome::Written {
                path: target,
                created,
            })
        }
        Some(meta) => {
            if meta.permissions().readonly() || is_protected_prefix(path) {
                return Ok(WriteOutcome::SkippedReadOnly {
                    path: path.to_path_buf(),
                    reason: format!(
                        "{} is read-only; adapter degraded to render-only",
                        path.display()
                    ),
                });
            }
            // On Unix, `rename(2)` can replace a file owned by another user if the
            // parent directory is writable, so verify write permission on the file
            // directly. On Windows, `FILE_ATTRIBUTE_READONLY` is already checked above
            // and NTFS ACL write denials fail `MoveFileExW` with PermissionDenied,
            // avoiding an extra `CreateFileW(GENERIC_WRITE)` + Defender scan per write.
            #[cfg(not(windows))]
            if !regular_file_is_writable(path, &meta) {
                return Ok(WriteOutcome::SkippedReadOnly {
                    path: path.to_path_buf(),
                    reason: format!(
                        "{} is read-only; adapter degraded to render-only",
                        path.display()
                    ),
                });
            }
            match atomic_write_with_sync(path, contents, sync) {
                Ok(()) => Ok(WriteOutcome::Written {
                    path: path.to_path_buf(),
                    created: false,
                }),
                #[cfg(windows)]
                Err(KisekiError::Io { source, .. })
                    if source.kind() == std::io::ErrorKind::PermissionDenied
                        && !regular_file_is_writable(path, &meta) =>
                {
                    Ok(WriteOutcome::SkippedReadOnly {
                        path: path.to_path_buf(),
                        reason: format!(
                            "{} is read-only; adapter degraded to render-only",
                            path.display()
                        ),
                    })
                }
                Err(error) => Err(error),
            }
        }
    }
}

/// Deletes a file if it exists.
pub fn remove_file(path: &Path) -> Result<()> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(KisekiError::io(path, error)),
    }
}

/// Parses a Windows `Zone.Identifier` alternate data stream payload.
///
/// PowerShell under `RemoteSigned` blocks unsigned scripts whose `ZoneId` is
/// `3` (Internet) or `4` (Restricted Sites), while allowing `0`–`2` (Local /
/// Intranet / Trusted Sites).
pub fn parse_zone_identifier_blocked(contents: &str) -> bool {
    let trimmed = contents.strip_prefix('\u{feff}').unwrap_or(contents);
    for line in trimmed.lines() {
        let line = line.trim();
        if let Some((key, value)) = line.split_once('=') {
            if key.trim().eq_ignore_ascii_case("zoneid") {
                if let Ok(zone_id) = value.trim().parse::<u32>() {
                    return zone_id >= 3;
                }
            }
        }
    }
    false
}

#[cfg(windows)]
fn zone_identifier_stream_path(path: &Path) -> PathBuf {
    let mut os = path.as_os_str().to_os_string();
    os.push(":Zone.Identifier");
    PathBuf::from(os)
}

/// Returns `true` when `path` (or its resolved symlink target) carries a
/// Windows Mark of the Web (`Zone.Identifier` with `ZoneId >= 3`).
pub fn has_motw(path: &Path) -> bool {
    #[cfg(windows)]
    {
        let effective = match inspect_path(path) {
            PathKind::Missing => return false,
            PathKind::WritableSymlink(target) | PathKind::ReadOnlySymlink(target) => target,
            PathKind::Regular | PathKind::ReadOnlyFile => path.to_path_buf(),
        };
        let stream = zone_identifier_stream_path(&effective);
        match fs::read_to_string(&stream) {
            Ok(contents) => parse_zone_identifier_blocked(&contents),
            Err(_) => false,
        }
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        false
    }
}

/// Removes any Windows `Zone.Identifier` alternate data stream (Mark of the
/// Web) from a writable file, equivalent to PowerShell's `Unblock-File`.
///
/// Never mutates missing or read-only files/symlinks. Returns `Ok(true)` when
/// a `Zone.Identifier` stream was present and removed.
pub fn clear_motw(path: &Path) -> Result<bool> {
    #[cfg(windows)]
    {
        let meta = match fs::symlink_metadata(path) {
            Ok(meta) => meta,
            Err(_) => return Ok(false),
        };
        let effective = if meta.file_type().is_symlink() {
            let target = resolve_symlink(path);
            if !target_is_writable(&target) || is_protected_prefix(path) {
                return Ok(false);
            }
            target
        } else {
            if meta.permissions().readonly() || is_protected_prefix(path) {
                return Ok(false);
            }
            path.to_path_buf()
        };
        let stream = zone_identifier_stream_path(&effective);
        match fs::remove_file(&stream) {
            Ok(()) => Ok(true),
            Err(error)
                if error.kind() == std::io::ErrorKind::NotFound
                    || matches!(error.raw_os_error(), Some(2 | 3 | 50 | 87 | 123)) =>
            {
                Ok(false)
            }
            Err(error) => Err(KisekiError::io(path, error)),
        }
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        Ok(false)
    }
}

/// Lists regular files directly under `dir`, sorted for deterministic output.
pub fn list_dir(dir: &Path) -> Result<Vec<PathBuf>> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(KisekiError::io(dir, error)),
    };
    let mut paths = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|error| KisekiError::io(dir, error))?;
        paths.push(entry.path());
    }
    paths.sort();
    Ok(paths)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn symlink(target: &Path, link: &Path) -> bool {
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(target, link).unwrap();
            true
        }
        #[cfg(windows)]
        {
            match std::os::windows::fs::symlink_file(target, link) {
                Ok(()) => true,
                // Non-elevated Windows without Developer Mode returns ERROR_PRIVILEGE_NOT_HELD.
                Err(error) if error.raw_os_error() == Some(1314) => false,
                Err(error) => panic!("symlink_file failed: {error}"),
            }
        }
    }

    fn tempdir() -> tempfile::TempDir {
        tempfile::tempdir().expect("tempdir")
    }

    #[test]
    fn missing_path_is_writable() {
        let dir = tempdir();
        let path = dir.path().join("new.conf");
        assert_eq!(inspect_path(&path), PathKind::Missing);
        let outcome = write_preserving_symlinks(&path, b"hello\n").unwrap();
        assert!(outcome.is_written());
        assert_eq!(fs::read_to_string(&path).unwrap(), "hello\n");
    }

    #[test]
    fn regular_file_is_replaced_atomically() {
        let dir = tempdir();
        let path = dir.path().join("config");
        fs::write(&path, "old").unwrap();
        assert_eq!(inspect_path(&path), PathKind::Regular);
        write_preserving_symlinks(&path, b"new").unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "new");
    }

    #[test]
    fn writable_symlink_is_preserved_and_target_written() {
        let dir = tempdir();
        let target = dir.path().join("dotfiles").join("zshrc");
        fs::create_dir_all(target.parent().unwrap()).unwrap();
        fs::write(&target, "original").unwrap();
        let link = dir.path().join("zshrc");
        if !symlink(&target, &link) {
            return;
        }

        let kind = inspect_path(&link);
        assert!(matches!(kind, PathKind::WritableSymlink(_)));
        assert!(kind.is_symlink());

        let outcome = write_preserving_symlinks(&link, b"themed").unwrap();
        assert!(outcome.is_written());
        assert_eq!(outcome.path(), fs::canonicalize(&target).unwrap().as_path());

        assert!(fs::symlink_metadata(&link)
            .unwrap()
            .file_type()
            .is_symlink());
        assert_eq!(fs::read_to_string(&target).unwrap(), "themed");
        assert_eq!(fs::read_to_string(&link).unwrap(), "themed");
    }

    #[test]
    fn read_only_file_is_skipped_not_an_error() {
        let dir = tempdir();
        let path = dir.path().join("locked");
        fs::write(&path, "locked").unwrap();
        let mut permissions = fs::metadata(&path).unwrap().permissions();
        permissions.set_readonly(true);
        fs::set_permissions(&path, permissions).unwrap();

        assert_eq!(inspect_path(&path), PathKind::ReadOnlyFile);
        let outcome = write_preserving_symlinks(&path, b"nope").unwrap();
        assert!(!outcome.is_written());
        assert!(matches!(outcome, WriteOutcome::SkippedReadOnly { .. }));
        assert_eq!(fs::read_to_string(&path).unwrap(), "locked");
    }

    #[test]
    fn symlink_to_read_only_file_is_skipped() {
        let dir = tempdir();
        let target = dir.path().join("nix-store-config");
        fs::write(&target, "readonly").unwrap();
        let mut permissions = fs::metadata(&target).unwrap().permissions();
        permissions.set_readonly(true);
        fs::set_permissions(&target, permissions).unwrap();
        let link = dir.path().join("link");
        if !symlink(&target, &link) {
            return;
        }

        let kind = inspect_path(&link);
        assert!(matches!(kind, PathKind::ReadOnlySymlink(_)), "{kind:?}");
        let outcome = write_preserving_symlinks(&link, b"nope").unwrap();
        assert!(matches!(outcome, WriteOutcome::SkippedReadOnly { .. }));
        assert_eq!(fs::read_to_string(&target).unwrap(), "readonly");
    }

    #[test]
    fn protected_prefixes_are_never_writable() {
        assert!(is_protected_prefix(Path::new("/nix/store/abc-config")));
        assert!(is_protected_prefix(Path::new("/System/Library/x")));
        assert!(is_protected_prefix(Path::new("/usr/local/etc/x")));
        assert!(!is_protected_prefix(Path::new("/home/zz/.config/kiseki")));
        assert!(!is_protected_prefix(Path::new("/Users/zz/usr-thing")));
    }

    #[test]
    fn missing_symlink_target_stays_a_symlink_and_gets_created() {
        let dir = tempdir();
        let target = dir.path().join("missing-target");
        let link = dir.path().join("link");
        if !symlink(&target, &link) {
            return;
        }
        let outcome = write_preserving_symlinks(&link, b"created").unwrap();
        assert!(outcome.is_written());
        assert!(fs::symlink_metadata(&link)
            .unwrap()
            .file_type()
            .is_symlink());
        assert_eq!(fs::read_to_string(&target).unwrap(), "created");
    }

    #[test]
    fn read_and_list_helpers_are_quiet_on_missing_paths() {
        let dir = tempdir();
        assert_eq!(read_to_string(&dir.path().join("nope")).unwrap(), None);
        assert_eq!(read_bytes(&dir.path().join("nope")).unwrap(), None);
        assert!(list_dir(&dir.path().join("nope")).unwrap().is_empty());
        remove_file(&dir.path().join("nope")).unwrap();
    }

    #[test]
    fn sync_modes_preserve_symlinks_and_skip_readonly() {
        let dir = tempdir();
        for mode in [SyncMode::Full, SyncMode::FileOnly, SyncMode::AtomicNoSync] {
            let file = dir.path().join(format!("file-{mode:?}"));
            let outcome = write_preserving_symlinks_with_sync(&file, b"one", mode).unwrap();
            assert!(outcome.is_written());
            assert_eq!(fs::read_to_string(&file).unwrap(), "one");

            let target = dir.path().join(format!("target-{mode:?}"));
            fs::write(&target, "before").unwrap();
            let link = dir.path().join(format!("link-{mode:?}"));
            if symlink(&target, &link) {
                let outcome = write_preserving_symlinks_with_sync(&link, b"after", mode).unwrap();
                assert!(outcome.is_written());
                assert!(fs::symlink_metadata(&link)
                    .unwrap()
                    .file_type()
                    .is_symlink());
                assert_eq!(fs::read_to_string(&target).unwrap(), "after");
            }

            let locked = dir.path().join(format!("locked-{mode:?}"));
            fs::write(&locked, "stay").unwrap();
            let mut perms = fs::metadata(&locked).unwrap().permissions();
            perms.set_readonly(true);
            fs::set_permissions(&locked, perms).unwrap();
            let outcome = write_preserving_symlinks_with_sync(&locked, b"nope", mode).unwrap();
            assert!(matches!(outcome, WriteOutcome::SkippedReadOnly { .. }));
            assert_eq!(fs::read_to_string(&locked).unwrap(), "stay");
        }
        sync_dir(dir.path()).unwrap();
        sync_dir(&dir.path().join("missing-dir")).unwrap();
    }

    #[test]
    fn windows_system_paths_are_protected_prefixes() {
        assert!(is_protected_prefix(Path::new(
            r"C:\Windows\System32\cmd.exe"
        )));
        assert!(is_protected_prefix(Path::new(
            r"\\?\C:\Program Files\App\cfg"
        )));
        assert!(is_protected_prefix(Path::new(
            r"D:\Program Files (x86)\Tool"
        )));
        assert!(!is_protected_prefix(Path::new(
            r"C:\Users\alice\.config\kiseki"
        )));
    }

    #[test]
    fn zone_identifier_parser_flags_internet_and_restricted_zones() {
        assert!(!parse_zone_identifier_blocked(""));
        assert!(!parse_zone_identifier_blocked(
            "[ZoneTransfer]\r\nZoneId=0\r\n"
        ));
        assert!(!parse_zone_identifier_blocked(
            "[ZoneTransfer]\r\nZoneId=1\r\n"
        ));
        assert!(!parse_zone_identifier_blocked(
            "[ZoneTransfer]\r\nZoneId=2\r\n"
        ));
        assert!(parse_zone_identifier_blocked(
            "[ZoneTransfer]\r\nZoneId=3\r\n"
        ));
        assert!(parse_zone_identifier_blocked(
            "\u{feff}[ZoneTransfer]\nzoneid = 4\n"
        ));
    }

    #[cfg(windows)]
    #[test]
    fn windows_motw_detection_and_unblock_work_on_ntfs() {
        let dir = tempdir();
        let script = dir.path().join("profile.ps1");
        fs::write(&script, "# hello\n").unwrap();
        assert!(!has_motw(&script));
        assert!(!clear_motw(&script).unwrap());

        let stream = zone_identifier_stream_path(&script);
        fs::write(&stream, "[ZoneTransfer]\r\nZoneId=3\r\n").unwrap();
        assert!(has_motw(&script));
        assert!(clear_motw(&script).unwrap());
        assert!(!has_motw(&script));
        assert_eq!(fs::read_to_string(&script).unwrap(), "# hello\n");

        // Trusted zone (ZoneId=2) is not treated as blocked.
        fs::write(&stream, "[ZoneTransfer]\r\nZoneId=2\r\n").unwrap();
        assert!(!has_motw(&script));

        // Read-only files must never be mutated by clear_motw.
        fs::write(&stream, "[ZoneTransfer]\r\nZoneId=3\r\n").unwrap();
        let mut perms = fs::metadata(&script).unwrap().permissions();
        perms.set_readonly(true);
        fs::set_permissions(&script, perms.clone()).unwrap();
        assert!(has_motw(&script));
        assert!(!clear_motw(&script).unwrap());
        assert!(has_motw(&script));
        #[allow(clippy::permissions_set_readonly_false)]
        perms.set_readonly(false);
        fs::set_permissions(&script, perms).unwrap();
    }
}
