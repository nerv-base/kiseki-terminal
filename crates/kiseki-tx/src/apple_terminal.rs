//! Journal only the affected profile fields. Their values are lossless binary
//! plists encoded by Foundation; `None` represents a missing preference key.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use kiseki_compiler::apple_terminal::VisualSettings;
use kiseki_platform::{Platform, WriteOutcome};
use kiseki_types::{KisekiError, Result};
use serde::{de::DeserializeOwned, Deserialize, Serialize};

use crate::HostApply;

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub(crate) struct Field {
    before: Option<String>,
    after: Option<String>,
}

type Fields = BTreeMap<String, Field>;
type Profiles = BTreeMap<String, Fields>;

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub(crate) struct Receipt {
    source: PathBuf,
    // An empty profile map marks the transaction which last unhooked this source.
    // Reinstalling an identical palette must not revive an older journal's ownership.
    tx_id: String,
    profiles: Profiles,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    released: BTreeMap<String, BTreeSet<String>>,
}

impl Receipt {
    fn release(&mut self, name: &str, key: &str) {
        if let Some(profile) = self.profiles.get_mut(name) {
            profile.remove(key);
        }
        self.released
            .entry(name.into())
            .or_default()
            .insert(key.into());
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct AppleProfileChange {
    before: Option<Receipt>,
    after: Option<Receipt>,
    changes: Profiles,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    skip: Option<String>,
}

#[derive(Deserialize)]
struct Snapshot {
    name: String,
    fields: Fields,
}

fn receipt_path(platform: &dyn Platform) -> PathBuf {
    platform
        .paths()
        .data_dir()
        .join("apple-terminal-profile.json")
}

fn receipt(platform: &dyn Platform) -> Result<Option<Receipt>> {
    platform
        .read_to_string(&receipt_path(platform))?
        .map(|s| {
            serde_json::from_str(&s)
                .map_err(|e| KisekiError::state(format!("Apple Terminal baseline / 配置备份: {e}")))
        })
        .transpose()
}

fn save(platform: &dyn Platform, receipt: &Option<Receipt>) -> Result<()> {
    let path = receipt_path(platform);
    match receipt {
        None => platform.remove_file(&path),
        Some(receipt) => {
            let data = serde_json::to_vec(receipt).map_err(|e| KisekiError::Json(e.to_string()))?;
            match platform.write_preserving_symlinks(&path, &data)? {
                WriteOutcome::Written { .. } => Ok(()),
                WriteOutcome::SkippedReadOnly { reason, .. } => Err(KisekiError::state(reason)),
            }
        }
    }
}

fn bridge<T: DeserializeOwned>(
    platform: &dyn Platform,
    target: &Path,
    action: &str,
    data: &str,
) -> Result<T> {
    let output = platform.run(
        "/usr/bin/osascript",
        &[
            "-l",
            "JavaScript",
            "-e",
            include_str!("apple_terminal.js"),
            target
                .to_str()
                .ok_or_else(|| KisekiError::state("Invalid preference path / 无效偏好路径"))?,
            action,
            data,
        ],
    )?;
    if !output.success() {
        return Err(KisekiError::adapter("apple-terminal", output.stderr.trim()));
    }
    serde_json::from_str(output.stdout.trim())
        .map_err(|e| KisekiError::adapter("apple-terminal", e.to_string()))
}

fn patch_fields(
    platform: &dyn Platform,
    target: &Path,
    name: &str,
    fields: &Fields,
    action: &str,
) -> Result<Vec<String>> {
    let data =
        serde_json::to_string(&(name, fields)).map_err(|e| KisekiError::Json(e.to_string()))?;
    bridge(platform, target, action, &data)
}

impl AppleProfileChange {
    pub(crate) fn prepare(
        platform: &dyn Platform,
        target: &Path,
        visual: Option<&str>,
        tx_id: &str,
    ) -> Self {
        // A malformed preference/receipt or unavailable helper cannot block healthy adapters.
        Self::snapshot(platform, target, visual, tx_id).unwrap_or_else(|error| Self {
            before: None,
            after: None,
            changes: Profiles::new(),
            skip: Some(format!(
                "Cannot journal Terminal preferences / 无法记录终端偏好：{error}"
            )),
        })
    }

    fn snapshot(
        platform: &dyn Platform,
        target: &Path,
        visual: Option<&str>,
        tx_id: &str,
    ) -> Result<Self> {
        let before = receipt(platform)?;
        let mut plan = Self {
            after: before.clone(),
            before,
            changes: Profiles::new(),
            skip: None,
        };
        let kind = platform.inspect(target);
        let target = kind.target().unwrap_or(target);
        let active = plan.before.as_ref().filter(|r| !r.profiles.is_empty());
        if active.is_some_and(|r| r.source != target) {
            plan.skip = Some("Different preference source / 偏好路径与备份不符".into());
        } else if visual.is_none() && active.is_none() {
            return Ok(plan);
        } else if !kind.is_writable() {
            plan.skip = Some("Read-only preferences / 偏好设置只读".into());
        } else if let Some(visual) = visual {
            serde_json::from_str::<VisualSettings>(visual)
                .map_err(|e| KisekiError::adapter("apple-terminal", e.to_string()))?;
            let Some(snapshot) = bridge::<Option<Snapshot>>(platform, target, "inspect", visual)?
            else {
                plan.skip = Some("Default profile unavailable / 未找到现有默认配置".into());
                return Ok(plan);
            };
            let baseline = plan.after.get_or_insert_with(|| Receipt {
                source: target.into(),
                tx_id: tx_id.into(),
                profiles: Profiles::new(),
                released: BTreeMap::new(),
            });
            if baseline.profiles.is_empty() {
                baseline.released.clear();
            }
            baseline.source = target.into();
            baseline.tx_id = tx_id.into();
            let owned = baseline.profiles.entry(snapshot.name.clone()).or_default();
            let released = baseline.released.entry(snapshot.name.clone()).or_default();
            let changes = plan.changes.entry(snapshot.name).or_default();
            for (key, current) in snapshot.fields {
                if released.contains(&key) {
                    continue;
                }
                if let Some(entry) = owned.get_mut(&key) {
                    if entry.after != current.before {
                        // Even if the user later chooses an old theme color, it stays theirs.
                        owned.remove(&key);
                        released.insert(key);
                        continue;
                    }
                    entry.after.clone_from(&current.after);
                } else {
                    owned.insert(key.clone(), current.clone());
                }
                if current.before != current.after {
                    changes.insert(key, current);
                }
            }
        } else if let Some(saved) = &plan.before {
            let mut released = saved.released.clone();
            for (name, fields) in &saved.profiles {
                let mut changes: Fields = fields
                    .iter()
                    .map(|(key, f)| {
                        (
                            key.clone(),
                            Field {
                                before: f.after.clone(),
                                after: f.before.clone(),
                            },
                        )
                    })
                    .collect();
                // A reverse of this unhook may only reapply fields the unhook owned.
                let keys = patch_fields(platform, target, name, &changes, "check")?;
                changes.retain(|key, field| {
                    if keys.contains(key) {
                        return true;
                    }
                    if field.before != field.after {
                        released
                            .entry(name.clone())
                            .or_default()
                            .insert(key.clone());
                    }
                    false
                });
                plan.changes.insert(name.clone(), changes);
            }
            plan.after = Some(Receipt {
                source: target.into(),
                tx_id: tx_id.into(),
                profiles: Profiles::new(),
                released,
            });
        }
        Ok(plan)
    }

    fn patch(
        &self,
        platform: &dyn Platform,
        target: &Path,
        action: &str,
        owner: &mut Option<Receipt>,
    ) -> Result<bool> {
        let mut changed = false;
        // Keep native tool arguments bounded even after several default profiles have been themed.
        for (name, fields) in &self.changes {
            if fields.is_empty() {
                continue;
            }
            let touched = patch_fields(platform, target, name, fields, action)?;
            changed |= !touched.is_empty();
            if let Some(receipt) = owner.as_mut() {
                for key in fields.keys().filter(|key| !touched.contains(key)) {
                    receipt.release(name, key);
                }
            }
        }
        Ok(changed)
    }

    fn pending_unhook(&self) -> Option<Receipt> {
        let after = self.after.as_ref()?;
        let before = self.before.as_ref()?;
        if before.profiles.is_empty() || !after.profiles.is_empty() {
            return None;
        }
        Some(Receipt {
            tx_id: after.tx_id.clone(),
            ..before.clone()
        })
    }

    pub(crate) fn apply(&self, platform: &dyn Platform, target: &Path) -> Result<HostApply> {
        if let Some(reason) = &self.skip {
            return Ok(HostApply::RenderOnly(reason.clone()));
        }
        if self.before == self.after && self.changes.is_empty() {
            return Ok(HostApply::Skipped(
                "No managed profile / 没有受管的终端配置".into(),
            ));
        }
        let kind = platform.inspect(target);
        let target = kind.target().unwrap_or(target);
        if !kind.is_writable() {
            return Ok(HostApply::RenderOnly(
                "Read-only preferences / 偏好设置只读".into(),
            ));
        }
        if self.after.as_ref().is_some_and(|r| r.source != target) {
            return Ok(HostApply::RenderOnly(
                "Different preference source / 偏好路径与备份不符".into(),
            ));
        }
        // The journal already contains the preimage. Claim the transaction
        // before host mutation so automatic rollback can only undo this attempt.
        let pending = self.pending_unhook();
        if self.before != self.after {
            if pending.is_some() {
                save(platform, &pending)?;
            } else {
                save(platform, &self.after)?;
            }
        }
        let mut applied = self.after.clone();
        let changed = self.patch(platform, target, "apply", &mut applied)?;
        if pending.is_some() || applied != self.after {
            // Retire the active receipt after all restores succeed. A normal
            // apply also records fields the user changed since the snapshot.
            save(platform, &applied)?;
        }
        if changed {
            Ok(HostApply::Applied(
                "Terminal profile updated / 已更新终端配置".into(),
            ))
        } else {
            Ok(HostApply::Skipped(
                "No managed profile fields changed / 无需修改配置".into(),
            ))
        }
    }

    pub(crate) fn rollback(&self, platform: &dyn Platform, target: &Path) -> Result<bool> {
        if self.skip.is_some() || (self.before == self.after && self.changes.is_empty()) {
            return Ok(false);
        }
        let owner = receipt(platform)?;
        // An interrupted unhook and a completed unhook have the same unique
        // transaction id. Older journals cannot retake an identical theme.
        let Some(owner) = owner else { return Ok(false) };
        if self
            .after
            .as_ref()
            .is_none_or(|after| after.tx_id != owner.tx_id || after.source != owner.source)
        {
            return Ok(false);
        }
        let kind = platform.inspect(target);
        let target = kind.target().unwrap_or(target);
        if target != owner.source {
            return Ok(false);
        }
        if !kind.is_writable() {
            return Err(KisekiError::state("Read-only preferences / 偏好设置只读"));
        }
        let mut restored = self.before.clone();
        let mut reverse = self.clone();
        for (name, keys) in &owner.released {
            if let Some(changes) = reverse.changes.get_mut(name) {
                changes.retain(|key, _| !keys.contains(key));
            }
        }
        if let Some(previous) = &mut restored {
            // Rolling back a theme switch cannot grant ownership of user edits again.
            for (name, keys) in &owner.released {
                for key in keys {
                    previous.release(name, key);
                }
            }
        }
        let changed = reverse.patch(platform, target, "reverse", &mut restored)?;
        if restored.as_ref() != Some(&owner) {
            save(platform, &restored)?;
        }
        Ok(changed)
    }
}
