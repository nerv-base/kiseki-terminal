//! Windows Vim used `~/.vim` before switching to the native `~/vimfiles` runtime.

use std::collections::BTreeMap;
use std::path::Path;

use kiseki_adapters::{FileOperation, VimAdapter};
use kiseki_compiler::artifact_names;
use kiseki_platform::{PathKind, Platform};
use kiseki_types::Result;

use crate::{journal, sha256_hex};

pub(super) fn file_digest(platform: &dyn Platform, target: &Path) -> Option<String> {
    if !matches!(
        platform.inspect(target),
        PathKind::Regular | PathKind::ReadOnlyFile
    ) {
        return None;
    }
    platform
        .read_bytes(target)
        .ok()
        .flatten()
        .map(|bytes| sha256_hex(&bytes))
}

/// Match the bytes against the host write *and* its compiled Vim artifact in the same
/// transaction. A copied theme, an edited theme or a render-only run proves no installation.
pub(super) fn uninstall_operations(platform: &dyn Platform) -> Result<Vec<FileOperation>> {
    let mut candidates: BTreeMap<_, _> = VimAdapter::windows_uninstall_paths(platform)
        .into_iter()
        .filter_map(|path| file_digest(platform, &path).map(|digest| (path, digest)))
        .collect();
    let mut operations = Vec::new();
    if candidates.is_empty() {
        return Ok(operations);
    }

    let paths = platform.paths();
    let generated = paths.generated(artifact_names::VIM_VIM);
    let mut dirs = platform.list_dir(&paths.journal_dir())?;
    dirs.sort();
    for dir in dirs.into_iter().rev().filter(|dir| dir.is_dir()) {
        let Some(id) = dir.file_name().and_then(|name| name.to_str()) else {
            break;
        };
        let Ok(manifest) = journal::read_manifest(platform, paths, id) else {
            break;
        };
        let artifact = manifest
            .entries
            .iter()
            .find(|e| e.target == generated && e.regenerable);
        for entry in manifest
            .entries
            .iter()
            .filter(|e| e.adapter == "vim" && !e.regenerable)
        {
            let Some(digest) = candidates.get(&entry.target) else {
                continue;
            };
            let same_after = entry.sha256_after.as_ref() == Some(digest);
            let unchanged = entry.sha256_before.as_ref() == Some(digest) && same_after;
            if entry.vim_unhook
                && unchanged
                && entry.notes.iter().any(|n| n.starts_with("render-only: "))
            {
                // A read-only uninstall failed to remove this installation. Preserve its evidence for retry.
                continue;
            }
            let from_artifact =
                same_after && artifact.and_then(|e| e.sha256_after.as_ref()) == Some(digest);
            let written = format!("applied: wrote {}", entry.target.display());
            let no_op = format!("applied: unchanged {}", entry.target.display());
            if from_artifact && unchanged && entry.notes.contains(&no_op) {
                // An unchanged apply cannot establish ownership of a user's identical copy.
                continue;
            }
            if from_artifact && !unchanged && entry.notes.contains(&written) {
                operations.push(FileOperation::RemoveInstalledVimColors {
                    target: entry.target.clone(),
                    sha256: digest.clone(),
                });
            }
            // Stop at the last write or removal of this path, even for a different payload.
            candidates.remove(&entry.target);
        }
        if candidates.is_empty() {
            break;
        }
    }
    Ok(operations)
}
