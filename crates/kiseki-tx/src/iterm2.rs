//! Per-path evidence for iTerm2 drop-ins. File names and valid visual keys alone
//! cannot identify a user's copy or a later edit of an installed profile.

use std::path::{Path, PathBuf};

use kiseki_platform::{Platform, SyncMode};
use kiseki_types::{KisekiError, Result};
use serde::{Deserialize, Serialize};

use crate::{journal, sha256_hex};

#[derive(Default, Serialize, Deserialize)]
struct Receipt {
    // Both byte sequences are ours during an interrupted atomic replacement.
    // A completed removal retains an empty receipt to retire older journals.
    current: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    previous: Option<String>,
}

fn receipt_path(platform: &dyn Platform, target: &Path) -> PathBuf {
    let key = sha256_hex(target.as_os_str().as_encoded_bytes());
    platform
        .paths()
        .data_dir()
        .join("iterm2-profiles")
        .join(key)
}

/// Called under the transaction lock. For an upgrade, the last actual write
/// in an older journal proves its destination and bytes. Unchanged applies
/// cannot claim a pre-existing personal copy.
pub fn recorded(platform: &dyn Platform, target: &Path, bytes: &[u8]) -> Result<bool> {
    let digest = sha256_hex(bytes);
    let path = receipt_path(platform, target);
    if let Some(raw) = platform.read_bytes(&path)? {
        let receipt: Receipt = serde_json::from_slice(&raw).map_err(|e| {
            KisekiError::State(format!(
                "Invalid iTerm2 receipt / iTerm2 凭据无效 {}: {e}",
                path.display()
            ))
        })?;
        return Ok(
            receipt.current.as_ref() == Some(&digest) || receipt.previous.as_ref() == Some(&digest)
        );
    }
    let mut dirs = platform.list_dir(&platform.paths().journal_dir())?;
    dirs.sort_unstable();
    for dir in dirs.into_iter().rev() {
        let Some(id) = dir.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if !platform.exists(&dir.join("manifest.json")) {
            continue;
        }
        let manifest = journal::read_manifest(platform, platform.paths(), id)?;
        let Some(entry) = manifest
            .entries
            .iter()
            .find(|e| e.target == target && e.adapter == "iterm2" && !e.regenerable)
        else {
            continue;
        };
        if entry.sha256_after.as_ref() != Some(&digest) {
            return Ok(false);
        }
        if entry
            .notes
            .iter()
            .any(|note| note.starts_with("applied: wrote "))
        {
            return Ok(true);
        }
        if !entry
            .notes
            .iter()
            .any(|note| note.starts_with("applied: unchanged "))
        {
            return Ok(false);
        }
    }
    Ok(false)
}

/// Update the receipt before an atomic host change. Pass the previous *owned*
/// bytes for crash recovery, then retire them after the host write succeeds.
pub fn record(
    platform: &dyn Platform,
    target: &Path,
    current: Option<&[u8]>,
    previous: Option<&[u8]>,
) -> Result<()> {
    let path = receipt_path(platform, target);
    let bytes = serde_json::to_vec(&Receipt {
        current: current.map(sha256_hex),
        previous: previous.map(sha256_hex),
    })
    .map_err(|e| KisekiError::Json(e.to_string()))?;
    if platform.read_bytes(&path)?.as_deref() != Some(bytes.as_slice()) {
        write(platform, &path, &bytes)?;
    }
    Ok(())
}

/// Replace a path while keeping either side of an interrupted write recoverable.
/// A personal pre-upgrade backup can be restored without claiming its contents.
pub fn replace(
    platform: &dyn Platform,
    path: &Path,
    previous: Option<&[u8]>,
    contents: &[u8],
    owned: bool,
) -> Result<()> {
    let next = owned.then_some(contents);
    record(platform, path, next, previous)?;
    write(platform, path, contents)?;
    record(platform, path, next, None)
}

/// A read-only fallback must keep the caller's restore material available for retry.
pub(crate) fn write(platform: &dyn Platform, path: &Path, contents: &[u8]) -> Result<()> {
    if !platform
        .write_preserving_symlinks_with_sync(path, contents, SyncMode::Full)?
        .is_written()
    {
        return Err(KisekiError::State(format!(
            "Cannot write iTerm2 profile or recovery data / 无法写入 iTerm2 配置或恢复数据: {}",
            path.display()
        )));
    }
    Ok(())
}
