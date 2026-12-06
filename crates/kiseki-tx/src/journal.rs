//! Transaction journal: manifest, per-file backups and SHA-256 fingerprints.
//!
//! A journal directory is written *before* any mutation, so even a hard crash
//! leaves enough information for `kiseki rollback <tx-id>` to reconstruct the
//! previous state of every file the transaction intended to touch.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::ffi::OsString;
use std::path::{Path, PathBuf};

use kiseki_adapters::FileOperation;
use kiseki_compiler::ArtifactMap;
use kiseki_platform::{KisekiPaths, Platform, SyncMode};
use kiseki_state::State;
use kiseki_types::{Durability, KisekiError, RenderingProfile, Result};
use serde::{Deserialize, Serialize};

use crate::{sha256_hex, TargetResult, TargetStatus};

/// Version of `manifest.json`.
pub const JOURNAL_SCHEMA_VERSION: u32 = 1;

fn is_false(value: &bool) -> bool {
    !*value
}

/// One backed-up file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JournalEntry {
    pub target: PathBuf,
    pub adapter: String,
    /// False means the file did not exist before the transaction.
    pub existed: bool,
    /// True when the target is a generated artefact that can be recompiled from
    /// `state_before` instead of copying bytes into `backups/`.
    #[serde(default, skip_serializing_if = "is_false")]
    pub regenerable: bool,
    /// Path relative to the journal directory (`backups/0001-zshrc`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backup: Option<PathBuf>,
    /// Compare and restore just the visual keys owned by this transaction.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) apple_profile: Option<crate::apple_terminal::AppleProfileChange>,
    /// This iTerm2 transaction verified provenance before backing up the host.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) iterm2_profile: Option<kiseki_compiler::iterm2::DynamicProfile>,
    /// Only restore a removed Vim drop-in if the user has not reused its path.
    #[serde(default, skip_serializing_if = "is_false")]
    pub(crate) vim_unhook: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha256_before: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha256_after: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<String>,
}

impl JournalEntry {
    fn backup_path(&self, journal_dir: &Path) -> Option<PathBuf> {
        self.backup
            .as_ref()
            .map(|relative| journal_dir.join(relative))
    }
}

/// `journal/<tx-id>/manifest.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JournalManifest {
    pub schema_version: u32,
    pub tx_id: String,
    pub created_at: String,
    pub command: String,
    pub theme: String,
    pub profile: RenderingProfile,
    pub render_only: bool,
    pub state_before: State,
    pub state_after: State,
    pub entries: Vec<JournalEntry>,
}

impl JournalManifest {
    pub fn to_json(&self) -> Result<String> {
        serde_json::to_string_pretty(self).map_err(|error| KisekiError::Json(error.to_string()))
    }

    pub fn from_json(raw: &str) -> Result<Self> {
        serde_json::from_str(raw).map_err(|error| KisekiError::Json(error.to_string()))
    }
}

/// Lightweight view for `kiseki rollback --list`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JournalSummary {
    pub tx_id: String,
    pub created_at: String,
    pub command: String,
    pub theme: String,
    pub profile: RenderingProfile,
    pub entries: usize,
    pub path: PathBuf,
}

/// Allocates the next transaction id from the wall clock plus a sequence.
pub fn next_tx_id(platform: &dyn Platform, paths: &kiseki_platform::KisekiPaths) -> Result<String> {
    let now = platform.now_rfc3339();
    let stamp = compact_timestamp(&now);
    let prefix = format!("{stamp}-tx");
    let existing = platform.list_dir(&paths.journal_dir())?;
    let count = existing
        .iter()
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with(prefix.as_str()))
        })
        .count();
    Ok(format!("{stamp}-tx{:04}", count + 1))
}

fn compact_timestamp(now: &str) -> String {
    // `2026-11-26T09:15:00Z` -> `20261126-091500`
    let cleaned: String = now
        .chars()
        .filter(|ch| ch.is_ascii_digit() || *ch == '-' || *ch == 'T')
        .collect();
    if let Some((date, time)) = cleaned.split_once('T') {
        let time = time.trim_end_matches('Z');
        let date = date.replace('-', "");
        let time = time.replace(':', "");
        return format!("{date}-{time}");
    }
    cleaned.replace(['-', ':'], "")
}

/// Transaction metadata needed to render a manifest.
pub struct ManifestContext<'a> {
    pub command: &'a str,
    pub theme: &'a str,
    pub profile: RenderingProfile,
    pub render_only: bool,
    pub durability: Durability,
    pub state_before: &'a State,
    pub state_after: &'a State,
}

/// Captures every target and writes backups for non-regenerable host targets
/// (or every target under [`Durability::Full`]).
pub fn build_manifest(
    platform: &dyn Platform,
    paths: &kiseki_platform::KisekiPaths,
    tx_id: &str,
    context: &ManifestContext<'_>,
    plans: &[kiseki_adapters::AdapterPlan],
) -> Result<JournalManifest> {
    let journal_dir = paths.journal_dir().join(tx_id);
    let backups_dir = journal_dir.join("backups");

    // Deduplicate targets while remembering which adapter planned them and
    // whether any operation writes outside `generated/`.
    let mut targets: Vec<(PathBuf, String, bool, &FileOperation)> = Vec::new();
    let mut target_indices: HashMap<PathBuf, usize> = HashMap::new();
    for plan in plans {
        for operation in &plan.operations {
            let target = crate::resolve_target(paths, operation);
            let is_host = operation.is_host_write();
            if let Some(&idx) = target_indices.get(&target) {
                targets[idx].2 |= is_host;
            } else {
                let idx = targets.len();
                target_indices.insert(target.clone(), idx);
                targets.push((target, plan.adapter.to_string(), is_host, operation));
            }
        }
    }

    // Batch-check existence of regenerable generated targets by listing each
    // unique parent directory once instead of 45+ sequential `stat` syscalls.
    let mut dir_cache: HashMap<PathBuf, HashSet<OsString>> = HashMap::new();
    if context.durability != Durability::Full {
        let mut unique_parents: BTreeSet<PathBuf> = BTreeSet::new();
        for (target, _, is_host, _) in &targets {
            if !*is_host {
                if let Some(parent) = target.parent() {
                    unique_parents.insert(parent.to_path_buf());
                }
            }
        }
        for parent in unique_parents {
            if let Ok(children) = platform.list_dir(&parent) {
                let names: HashSet<OsString> = children
                    .into_iter()
                    .filter_map(|p| p.file_name().map(|n| n.to_os_string()))
                    .collect();
                dir_cache.insert(parent, names);
            }
        }
    }

    let backup_sync = match context.durability {
        Durability::Full => SyncMode::Full,
        Durability::Batch | Durability::None => SyncMode::AtomicNoSync,
    };
    let mut backups_dir_created = false;
    let mut wrote_backup = false;
    let mut entries = Vec::with_capacity(targets.len());
    for (index, (target, adapter, is_host, operation)) in targets.into_iter().enumerate() {
        let regenerable = !is_host;
        let apple_profile = match operation {
            FileOperation::AppleTerminalProfile { visual, .. } => {
                Some(crate::apple_terminal::AppleProfileChange::prepare(
                    platform,
                    &target,
                    visual.as_deref(),
                    tx_id,
                ))
            }
            _ => None,
        };
        if apple_profile.is_some() || (regenerable && context.durability != Durability::Full) {
            let existed = if regenerable && apple_profile.is_none() {
                target
                    .parent()
                    .and_then(|parent| dir_cache.get(parent))
                    .and_then(|names| target.file_name().map(|n| names.contains(n)))
                    .unwrap_or_else(|| platform.exists(&target))
            } else {
                platform.exists(&target)
            };
            entries.push(JournalEntry {
                target,
                adapter,
                existed,
                regenerable,
                backup: None,
                apple_profile,
                iterm2_profile: None,
                vim_unhook: false,
                sha256_before: None,
                sha256_after: None,
                notes: Vec::new(),
            });
            continue;
        }

        let mut notes = Vec::new();
        let (existed, bytes) = match platform.read_bytes(&target) {
            Ok(Some(bytes)) => (true, Some(bytes)),
            Ok(None) => (false, None),
            Err(error) => {
                notes.push(format!("unreadable before transaction: {error}"));
                (true, None)
            }
        };
        // A skipped personal file must never become a rollback target either.
        if let FileOperation::SyncITerm2Profile {
            profile, content, ..
        } = operation
        {
            let eligible = match &bytes {
                Some(bytes) => {
                    profile.owns(bytes)
                        && crate::iterm2::recorded(platform, &target, bytes).unwrap_or(false)
                }
                None => {
                    !existed
                        && content.is_some()
                        && platform.inspect(&target) == kiseki_platform::PathKind::Missing
                }
            };
            if !eligible {
                continue;
            }
        }
        let sha256_before = bytes.as_deref().map(sha256_hex);
        let vim_unhook = matches!(operation, FileOperation::RemoveInstalledVimColors { .. });
        if let FileOperation::RemoveInstalledVimColors { sha256, .. } = operation {
            if sha256_before.as_ref() != Some(sha256) || platform.inspect(&target).is_symlink() {
                continue;
            }
        }
        let backup = if let Some(bytes) = bytes.as_ref() {
            if !backups_dir_created {
                platform.create_dir_all(&backups_dir)?;
                backups_dir_created = true;
            }
            let name = target
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("target");
            let relative = PathBuf::from("backups").join(format!("{index:04}-{name}"));
            platform.write_preserving_symlinks_with_sync(
                &journal_dir.join(&relative),
                bytes,
                backup_sync,
            )?;
            wrote_backup = true;
            Some(relative)
        } else {
            None
        };
        entries.push(JournalEntry {
            target,
            adapter,
            existed,
            regenerable,
            backup,
            apple_profile: None,
            iterm2_profile: match operation {
                FileOperation::SyncITerm2Profile { profile, .. } => Some(*profile),
                _ => None,
            },
            vim_unhook,
            sha256_before,
            sha256_after: match operation {
                FileOperation::SyncITerm2Profile { content, .. } => {
                    content.as_ref().map(|s| sha256_hex(s.as_bytes()))
                }
                _ => None,
            },
            notes,
        });
    }
    if wrote_backup && context.durability == Durability::Batch {
        platform.sync_dir(&backups_dir)?;
    }

    Ok(JournalManifest {
        schema_version: JOURNAL_SCHEMA_VERSION,
        tx_id: tx_id.to_string(),
        created_at: platform.now_rfc3339(),
        command: context.command.to_string(),
        theme: context.theme.to_string(),
        profile: context.profile,
        render_only: context.render_only,
        state_before: context.state_before.clone(),
        state_after: context.state_after.clone(),
        entries,
    })
}

pub fn write_manifest(
    platform: &dyn Platform,
    paths: &kiseki_platform::KisekiPaths,
    manifest: &JournalManifest,
) -> Result<()> {
    write_manifest_with_durability(platform, paths, manifest, Durability::Full)
}

pub fn write_manifest_with_durability(
    platform: &dyn Platform,
    paths: &kiseki_platform::KisekiPaths,
    manifest: &JournalManifest,
    durability: Durability,
) -> Result<()> {
    let dir = paths.journal_dir().join(&manifest.tx_id);
    platform.create_dir_all(&dir)?;
    let sync = match durability {
        Durability::Full => SyncMode::Full,
        Durability::Batch | Durability::None => SyncMode::AtomicNoSync,
    };
    platform.write_preserving_symlinks_with_sync(
        &dir.join("manifest.json"),
        manifest.to_json()?.as_bytes(),
        sync,
    )?;
    if durability == Durability::Batch {
        platform.sync_dir(&dir)?;
    }
    Ok(())
}

/// Fills in `sha256_after` and per-target notes, then rewrites the manifest.
pub fn finalize_manifest(
    platform: &dyn Platform,
    paths: &kiseki_platform::KisekiPaths,
    manifest: &mut JournalManifest,
    targets: &[TargetResult],
) -> Result<()> {
    finalize_manifest_with_durability(platform, paths, manifest, targets, Durability::Full)
}

/// Fills in `sha256_after` and per-target notes, then rewrites the manifest
/// according to `durability` (`Batch` skips extra fsync because Phase 3
/// already persisted the rollback-critical manifest).
pub fn finalize_manifest_with_durability(
    platform: &dyn Platform,
    paths: &kiseki_platform::KisekiPaths,
    manifest: &mut JournalManifest,
    targets: &[TargetResult],
    durability: Durability,
) -> Result<()> {
    finalize_manifest_with_hashes(
        platform,
        paths,
        manifest,
        targets,
        &HashMap::new(),
        durability,
    )
}

/// Like [`finalize_manifest_with_durability`], reusing already-computed
/// `sha256_after` digests for targets written in this transaction instead of
/// re-reading every generated file back from disk.
pub(crate) fn finalize_manifest_with_hashes(
    platform: &dyn Platform,
    paths: &kiseki_platform::KisekiPaths,
    manifest: &mut JournalManifest,
    targets: &[TargetResult],
    known_hashes: &HashMap<PathBuf, String>,
    durability: Durability,
) -> Result<()> {
    let mut targets_by_path: HashMap<&Path, Vec<&TargetResult>> =
        HashMap::with_capacity(targets.len());
    for target in targets {
        targets_by_path
            .entry(target.target.as_path())
            .or_default()
            .push(target);
    }

    for entry in &mut manifest.entries {
        if entry.iterm2_profile.is_none() && entry.apple_profile.is_none() {
            if let Some(hash) = known_hashes.get(&entry.target) {
                entry.sha256_after = Some(hash.clone());
            } else {
                entry.sha256_after = platform
                    .read_bytes(&entry.target)
                    .ok()
                    .flatten()
                    .as_deref()
                    .map(sha256_hex);
            }
        }
        if let Some(matched) = targets_by_path.get(entry.target.as_path()) {
            for target in matched {
                entry.notes.push(format!(
                    "{}: {}",
                    target.status.as_str(),
                    target.notes.join(", ")
                ));
                if target.status == TargetStatus::RenderOnly {
                    entry
                        .notes
                        .push("host write skipped (render-only)".to_string());
                }
            }
        }
    }
    let write_durability = match durability {
        Durability::Full => Durability::Full,
        Durability::Batch | Durability::None => Durability::None,
    };
    write_manifest_with_durability(platform, paths, manifest, write_durability)
}

pub fn read_manifest(
    platform: &dyn Platform,
    paths: &kiseki_platform::KisekiPaths,
    tx_id: &str,
) -> Result<JournalManifest> {
    let path = paths.journal_dir().join(tx_id).join("manifest.json");
    let raw = platform.read_to_string(&path)?.ok_or_else(|| {
        KisekiError::State(format!(
            "transaction {tx_id} not found at {}",
            path.display()
        ))
    })?;
    JournalManifest::from_json(&raw)
}

/// Restores one entry using only on-disk backups. Returns true when something was restored/removed.
pub fn restore_entry(
    platform: &dyn Platform,
    journal_dir: &Path,
    entry: &JournalEntry,
) -> Result<bool> {
    restore_entry_with_artifacts(platform, platform.paths(), journal_dir, entry, None)
}

/// Restores one entry, regenerating `generated/` entries from `artifacts` when
/// no backup file was stored (`Durability::Batch` / `Durability::None`).
pub fn restore_entry_with_artifacts(
    platform: &dyn Platform,
    paths: &KisekiPaths,
    journal_dir: &Path,
    entry: &JournalEntry,
    artifacts: Option<&ArtifactMap>,
) -> Result<bool> {
    if let Some(change) = &entry.apple_profile {
        return change.rollback(platform, &entry.target);
    }
    if entry.vim_unhook && platform.inspect(&entry.target) != kiseki_platform::PathKind::Missing {
        return Ok(false);
    }
    // Applies to older manifests too. A user may have taken over the host
    // path since this transaction, including after uninstall removed it.
    if entry.adapter == "iterm2" && !entry.regenerable {
        // Pre-upgrade manifests only recorded the result at finalization.
        if entry.iterm2_profile.is_none() {
            let completed = if entry.sha256_after.is_none() {
                entry
                    .notes
                    .contains(&format!("applied: removed {}", entry.target.display()))
            } else {
                entry.notes.iter().any(|note| note.starts_with("applied: "))
            };
            if !completed {
                return Ok(false);
            }
        }
        let kind = platform.inspect(&entry.target);
        let current = platform.read_bytes(&entry.target)?;
        if current.as_deref().map(sha256_hex) != entry.sha256_after
            || (current.is_none() && kind != kiseki_platform::PathKind::Missing)
            || (!entry.existed && kind.is_symlink())
        {
            return Ok(false);
        }
        if let Some(backup) = entry.backup_path(journal_dir) {
            let bytes = platform.read_bytes(&backup)?.ok_or_else(|| {
                KisekiError::State(format!("journal backup missing: {}", backup.display()))
            })?;
            if entry.sha256_before.as_ref() != Some(&sha256_hex(&bytes)) {
                return Err(KisekiError::State(format!(
                    "iTerm2 backup changed / iTerm2 备份已更改 {}",
                    backup.display()
                )));
            }
            let owned = entry.iterm2_profile.is_some_and(|p| p.owns(&bytes));
            crate::iterm2::replace(platform, &entry.target, current.as_deref(), &bytes, owned)?;
            return Ok(true);
        }
        if !entry.existed && current.is_some() {
            platform.remove_file(&entry.target)?;
            crate::iterm2::record(platform, &entry.target, None, None)?;
            return Ok(true);
        }
        return Ok(false);
    }
    if let Some(backup) = entry.backup_path(journal_dir) {
        let Some(bytes) = platform.read_bytes(&backup)? else {
            return Err(KisekiError::State(format!(
                "journal backup missing: {}",
                backup.display()
            )));
        };
        match platform.write_preserving_symlinks(&entry.target, &bytes)? {
            kiseki_platform::WriteOutcome::Written { .. } => return Ok(true),
            kiseki_platform::WriteOutcome::SkippedReadOnly { path, reason } => {
                return Err(KisekiError::State(format!(
                    "cannot restore read-only {}: {reason}",
                    path.display()
                )));
            }
        }
    }
    if !entry.existed {
        platform.remove_file(&entry.target)?;
        return Ok(true);
    }
    if entry.regenerable {
        let Some(artifacts) = artifacts else {
            return Ok(false);
        };
        let relative = entry
            .target
            .strip_prefix(paths.generated_dir())
            .map(|rel| rel.to_string_lossy().replace('\\', "/"))
            .map_err(|_| {
                KisekiError::State(format!(
                    "regenerable journal target {} is outside {}",
                    entry.target.display(),
                    paths.generated_dir().display()
                ))
            })?;
        if let Some(content) = artifacts.get(&relative) {
            match platform.write_preserving_symlinks_with_sync(
                &entry.target,
                content.as_bytes(),
                SyncMode::AtomicNoSync,
            )? {
                kiseki_platform::WriteOutcome::Written { .. } => return Ok(true),
                kiseki_platform::WriteOutcome::SkippedReadOnly { path, reason } => {
                    return Err(KisekiError::State(format!(
                        "cannot restore read-only {}: {reason}",
                        path.display()
                    )));
                }
            }
        } else {
            platform.remove_file(&entry.target)?;
            return Ok(true);
        }
    }
    Ok(false)
}

/// Lists journal summaries, newest first.
pub fn list(
    platform: &dyn Platform,
    paths: &kiseki_platform::KisekiPaths,
) -> Result<Vec<JournalSummary>> {
    let mut summaries = Vec::new();
    let mut dirs = platform.list_dir(&paths.journal_dir())?;
    dirs.sort();
    for dir in dirs.into_iter().rev() {
        if !dir.is_dir() {
            continue;
        }
        let Some(tx_id) = dir.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        let Ok(manifest) = read_manifest(platform, paths, tx_id) else {
            continue;
        };
        summaries.push(JournalSummary {
            tx_id: manifest.tx_id,
            created_at: manifest.created_at,
            command: manifest.command,
            theme: manifest.theme,
            profile: manifest.profile,
            entries: manifest.entries.len(),
            path: dir,
        });
    }
    Ok(summaries)
}

/// Collects every distinct target path in a plan set (used by tests/tools).
pub fn targets(
    paths: &kiseki_platform::KisekiPaths,
    operations: &[FileOperation],
) -> BTreeSet<PathBuf> {
    operations
        .iter()
        .map(|operation| crate::resolve_target(paths, operation))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compact_timestamp_is_lexicographically_sortable() {
        assert_eq!(compact_timestamp("2026-11-26T09:15:00Z"), "20261126-091500");
        assert_eq!(compact_timestamp("2026-01-01T00:00:00Z"), "20260101-000000");
    }
}
