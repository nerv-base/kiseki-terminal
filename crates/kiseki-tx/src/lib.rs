//! Transaction engine: plan, journal, apply, roll back, recover and diagnose
//! (RFC-0003 §6).
//!
//! Every mutation goes through the same six phases:
//! 1. acquire `<kiseki_config>/.lock`;
//! 2. detect + plan every adapter (pure);
//! 3. validate the complete plan (fail fast, zero writes);
//! 4. create `journal/<tx-id>/manifest.json` and back up every target;
//! 5. apply generated artefacts first, then host anchors/patches per target,
//!    rolling back only the target that failed;
//! 6. commit `state.json` + `state.gen`, reload healthy adapters and report.

mod apple_terminal;
pub mod doctor;
mod host_text;
pub mod iterm2;
pub mod journal;
mod vim;

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use kiseki_adapters::{
    patch_gemini_cli_settings, patch_settings, restore_settings, unhook_gemini_cli_settings,
    WtBaseline,
};
use kiseki_adapters::{
    AdapterPlan, AdapterRegistry, DetectionReport, FileOperation, PlanContext, PlanOptions,
    ValidationReport,
};
use kiseki_compiler::marker;
use kiseki_compiler::ArtifactMap;
use kiseki_platform::{PathKind, Platform, ReloadOutcome, SyncMode, WriteOutcome, LOCK_TIMEOUT};
use kiseki_schema::ResolvedTheme;
use kiseki_state::{PreviewSession, State};
use kiseki_types::{
    Diagnostic, DiagnosticReport, Durability, EnvContext, KisekiError, PromptPolicy,
    RenderingProfile, Result,
};
use sha2::{Digest, Sha256};

pub use doctor::{doctor, doctor_for_lang, DoctorCheck, DoctorCheckStatus, DoctorReport};
pub use journal::{JournalEntry, JournalManifest, JournalSummary, JOURNAL_SCHEMA_VERSION};

/// Everything that influences a transaction but is not theme data.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransactionOptions {
    /// Human command that produced the transaction (`use nerv-eva`).
    pub command: String,
    pub render_only: bool,
    pub dry_run: bool,
    pub only: Vec<String>,
    /// True when `only` is authoritative (an explicit `--only` or a configured
    /// `enabledAdapters` list), so an empty list runs zero adapters.
    pub explicit_only: bool,
    /// Coding Agent adapters explicitly opted in by the user (`config.toml#agentTargets`).
    pub agent_targets: Vec<String>,
    /// Opt-in dedicated `Kiseki Agent` terminal profile (RFC-0007 §5.3).
    pub agent_terminal_profile: bool,
    /// Opt-in transparent Kiseki HUD extension for Pi Coding Agent.
    pub agent_hud: bool,
    pub aliases: bool,
    pub prompt_policy: PromptPolicy,
    pub allow_create_host_files: bool,
    /// When true (used by `recover --safe`), any failed/rolled-back target or
    /// unexpected host `RenderOnly` downgrade aborts before committing state
    /// and before reloading adapters so a live shader is never masked as static.
    pub require_all_targets: bool,
    pub lock_timeout: Duration,
    /// Persistence strategy (`full` | `batch` | `none`).
    pub durability: Durability,
}

impl Default for TransactionOptions {
    fn default() -> Self {
        Self {
            command: "use".to_string(),
            render_only: false,
            dry_run: false,
            only: Vec::new(),
            explicit_only: false,
            agent_targets: Vec::new(),
            agent_terminal_profile: false,
            agent_hud: false,
            aliases: false,
            prompt_policy: PromptPolicy::ManagedTemplate,
            allow_create_host_files: false,
            require_all_targets: false,
            lock_timeout: LOCK_TIMEOUT,
            durability: Durability::Batch,
        }
    }
}

impl TransactionOptions {
    fn plan_options(&self) -> PlanOptions {
        PlanOptions {
            render_only: self.render_only,
            aliases: self.aliases,
            prompt_policy: self.prompt_policy,
            allow_create_host_files: self.allow_create_host_files,
            only: self.only.clone(),
            explicit_only: self.explicit_only,
            agent_targets: self.agent_targets.clone(),
            agent_terminal_profile: self.agent_terminal_profile,
            agent_hud: self.agent_hud,
        }
    }
}

/// One transaction request.
pub struct ApplyRequest<'a> {
    pub theme: &'a ResolvedTheme,
    pub artifacts: &'a ArtifactMap,
    pub state_before: State,
    pub state_after: State,
    pub env: &'a EnvContext,
    pub options: TransactionOptions,
}

/// Final status of one target.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TargetStatus {
    Applied,
    RenderOnly,
    Skipped,
    DryRun,
    RolledBack,
    Failed,
}

impl TargetStatus {
    pub const fn is_failure(self) -> bool {
        matches!(self, Self::Failed | Self::RolledBack)
    }

    /// An intentional render-only transaction does not require writable hosts.
    pub const fn blocks_recovery(self, render_only: bool) -> bool {
        self.is_failure() || (matches!(self, Self::RenderOnly) && !render_only)
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Applied => "applied",
            Self::RenderOnly => "render-only",
            Self::Skipped => "skipped",
            Self::DryRun => "dry-run",
            Self::RolledBack => "rolled-back",
            Self::Failed => "failed",
        }
    }
}

/// Per-target outcome.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TargetResult {
    pub adapter: String,
    pub target: PathBuf,
    pub status: TargetStatus,
    pub notes: Vec<String>,
}

/// Summary returned to the CLI.
#[derive(Debug, Clone, PartialEq)]
pub struct TransactionReport {
    pub tx_id: String,
    pub dry_run: bool,
    pub render_only: bool,
    pub targets: Vec<TargetResult>,
    pub diagnostics: DiagnosticReport,
    pub state: State,
    pub journal_dir: PathBuf,
    pub reload: Vec<(String, String)>,
}

impl TransactionReport {
    pub fn applied(&self) -> usize {
        self.targets
            .iter()
            .filter(|target| target.status == TargetStatus::Applied)
            .count()
    }

    pub fn render_only(&self) -> usize {
        self.targets
            .iter()
            .filter(|target| target.status == TargetStatus::RenderOnly)
            .count()
    }

    pub fn failures(&self) -> usize {
        self.targets
            .iter()
            .filter(|target| target.status.is_failure())
            .count()
    }

    pub fn has_failures(&self) -> bool {
        self.targets.iter().any(|target| target.status.is_failure())
    }

    /// Includes unexpected per-host render-only downgrades as well as write errors.
    pub fn has_blocking_targets(&self) -> bool {
        self.targets
            .iter()
            .any(|target| target.status.blocks_recovery(self.render_only))
    }
}

/// Report returned by `rollback`.
#[derive(Debug, Clone, PartialEq)]
pub struct RollbackReport {
    pub tx_id: String,
    pub restored: Vec<PathBuf>,
    pub state: State,
}

/// The transaction engine.
pub struct TransactionManager<'a> {
    platform: &'a dyn Platform,
    registry: AdapterRegistry,
}

impl<'a> TransactionManager<'a> {
    pub fn new(platform: &'a dyn Platform, registry: AdapterRegistry) -> Self {
        Self { platform, registry }
    }

    /// Runs the full transaction.
    pub fn apply(&self, request: ApplyRequest<'_>) -> Result<TransactionReport> {
        self.apply_with_post_commit(request, || Ok(()))
    }

    /// Runs `post_commit` before releasing the lock on a successful write.
    pub fn apply_with_post_commit(
        &self,
        request: ApplyRequest<'_>,
        post_commit: impl FnOnce() -> Result<()>,
    ) -> Result<TransactionReport> {
        let paths = self.platform.paths();
        // `--dry-run` promises zero filesystem mutations. Acquiring the lock
        // creates `<config>/.lock` (and `<config>/` itself), so a preview must
        // never touch it.
        let lock = if request.options.dry_run {
            None
        } else {
            Some(
                self.platform
                    .acquire_lock(&paths.lock_file(), request.options.lock_timeout)?,
            )
        };

        // --- 0. Authoritative state under the lock ---------------------------
        // A concurrent process may have committed while we were planning, so
        // the generation we bump must start from what is actually on disk. A
        // corrupt document is tolerated here: `recover --safe` exists to
        // rewrite it from the planner's `state_after`.
        let locked_state = State::load(self.platform, paths).ok().flatten();
        let gen_file_floor = State::read_gen(self.platform, paths)
            .ok()
            .flatten()
            .unwrap_or(0);
        let state_before = locked_state
            .as_ref()
            .filter(|locked| locked.generation > request.state_before.generation)
            .cloned()
            .unwrap_or_else(|| request.state_before.clone());
        let generation_floor = locked_state
            .as_ref()
            .map(|locked| locked.generation)
            .unwrap_or(0)
            .max(gen_file_floor);

        // --- 1. Detect + plan ------------------------------------------------
        let plan_options = request.options.plan_options();
        let detections = self.detect(&request, &plan_options);
        let (mut plans, mut diagnostics) = self.plan(&request, &detections, &plan_options);
        // Every compiled artefact must reach `generated/`, even when the host
        // that consumes it is not detected (cross-platform packs, `--only`,
        // `--render-only`). Adapters may already declare some of these; the
        // baseline plan only fills the gaps.
        if let Some(baseline) = generated_baseline(&plans, request.artifacts) {
            plans.push(baseline);
        }
        if diagnostics.has_fatal() {
            return Err(KisekiError::transaction(
                "pending",
                format!(
                    "validation failed before any write: {}",
                    diagnostics
                        .iter()
                        .filter(|diagnostic| diagnostic.is_fatal())
                        .map(|diagnostic| diagnostic.message.clone())
                        .collect::<Vec<_>>()
                        .join("; ")
                ),
            ));
        }

        // --- 2. Validate fail-fast ------------------------------------------
        for plan in &plans {
            let Some(adapter) = self.registry.by_id(plan.adapter) else {
                continue;
            };
            let report = adapter.validate(plan, self.platform)?;
            if report.has_fatal() {
                return Err(KisekiError::transaction(
                    "pending",
                    format!(
                        "adapter {} failed validation: {}",
                        plan.adapter,
                        summarize(&report)
                    ),
                ));
            }
        }

        let tx_id = journal::next_tx_id(self.platform, paths)?;
        if request.options.dry_run {
            let targets = plans
                .iter()
                .flat_map(|plan| {
                    plan.operations.iter().map(move |operation| TargetResult {
                        adapter: plan.adapter.to_string(),
                        target: resolve_target(paths, operation),
                        status: TargetStatus::DryRun,
                        notes: vec![operation.label()],
                    })
                })
                .collect();
            drop(lock);
            return Ok(TransactionReport {
                tx_id: tx_id.clone(),
                dry_run: true,
                render_only: request.options.render_only,
                targets,
                diagnostics,
                state: request.state_after.clone(),
                journal_dir: paths.journal_dir().join(tx_id),
                reload: Vec::new(),
            });
        }

        // --- 3. Journal + backups -------------------------------------------
        let durability = request.options.durability;
        let mut manifest = journal::build_manifest(
            self.platform,
            paths,
            &tx_id,
            &journal::ManifestContext {
                command: &request.options.command,
                theme: request.theme.id.as_str(),
                profile: request.theme.profile,
                render_only: request.options.render_only,
                durability,
                state_before: &state_before,
                state_after: &request.state_after,
            },
            &plans,
        )?;
        journal::write_manifest_with_durability(self.platform, paths, &manifest, durability)?;

        let need_zsh_assets = request
            .artifacts
            .contains(kiseki_compiler::artifact_names::ENV_ZSH);

        // --- 4. Apply: generated first, then host targets --------------------
        let mut targets = Vec::new();
        let mut rollback_records = Vec::new();
        let mut known_sha256_after: HashMap<PathBuf, String> = HashMap::new();
        let generated_sync = match durability {
            Durability::Full => SyncMode::Full,
            Durability::Batch | Durability::None => SyncMode::AtomicNoSync,
        };
        let mut generated_dirs_to_sync = BTreeSet::new();

        // Collect all generated operations in deterministic order so we can
        // pre-create unique parent directories once and write independent
        // generated files in parallel across worker threads with dynamic
        // work-stealing (preventing AV-scanned script files from stalling a chunk).
        let mut gen_jobs: Vec<(&'static str, Option<&'static str>, PathBuf, &FileOperation)> =
            Vec::new();
        let mut gen_parents: BTreeSet<PathBuf> = BTreeSet::new();
        for plan in &plans {
            for operation in plan
                .operations
                .iter()
                .filter(|operation| !operation.is_host_write())
            {
                let target = resolve_target(paths, operation);
                if let Some(parent) = target.parent() {
                    gen_parents.insert(parent.to_path_buf());
                }
                gen_jobs.push((plan.adapter, plan.unresolved_host, target, operation));
            }
        }
        for dir in &gen_parents {
            let _ = self.platform.create_dir_all(dir);
        }
        let existed_generated: HashSet<&Path> = manifest
            .entries
            .iter()
            .filter(|entry| entry.regenerable && entry.existed)
            .map(|entry| entry.target.as_path())
            .collect();

        type GenOutcome = (
            &'static str,
            Option<&'static str>,
            PathBuf,
            TargetStatus,
            Vec<String>,
            Option<String>,
        );
        let (gen_outcomes, zsh_diags): (Vec<GenOutcome>, DiagnosticReport) = if gen_jobs.len() >= 4
        {
            let workers = std::thread::available_parallelism()
                .map(|n| n.get().min(16))
                .unwrap_or(1)
                .min(gen_jobs.len());
            if workers >= 2 {
                let next_idx = AtomicUsize::new(0);
                std::thread::scope(|scope| {
                    let zsh_handle = need_zsh_assets.then(|| {
                        scope.spawn(|| {
                            let mut diags = DiagnosticReport::new();
                            self.stage_zsh_assets(&mut diags, durability);
                            diags
                        })
                    });
                    let mut handles = Vec::with_capacity(workers);
                    for _ in 0..workers {
                        let jobs_ref = &gen_jobs;
                        let existed_ref = &existed_generated;
                        let next_ref = &next_idx;
                        handles.push(scope.spawn(move || {
                            let mut local = Vec::new();
                            loop {
                                let idx = next_ref.fetch_add(1, Ordering::Relaxed);
                                if idx >= jobs_ref.len() {
                                    break;
                                }
                                let (adapter, unresolved, target, operation) = &jobs_ref[idx];
                                let may_exist = existed_ref.contains(target.as_path());
                                let (status, notes, hash) = self.apply_generated_with_hash(
                                    operation,
                                    generated_sync,
                                    may_exist,
                                );
                                local.push((
                                    idx,
                                    *adapter,
                                    *unresolved,
                                    target.clone(),
                                    status,
                                    notes,
                                    hash,
                                ));
                            }
                            local
                        }));
                    }
                    let mut indexed = Vec::with_capacity(gen_jobs.len());
                    for handle in handles {
                        indexed.extend(handle.join().expect("generated writer worker panicked"));
                    }
                    indexed.sort_unstable_by_key(|entry| entry.0);
                    let outcomes = indexed
                        .into_iter()
                        .map(|(_, a, u, t, s, n, h)| (a, u, t, s, n, h))
                        .collect();
                    let zsh_diags = zsh_handle
                        .map(|h| h.join().expect("zsh asset staging thread panicked"))
                        .unwrap_or_default();
                    (outcomes, zsh_diags)
                })
            } else {
                let mut zsh_diags = DiagnosticReport::new();
                if need_zsh_assets {
                    self.stage_zsh_assets(&mut zsh_diags, durability);
                }
                let outcomes = gen_jobs
                    .into_iter()
                    .map(|(adapter, unresolved, target, operation)| {
                        let may_exist = existed_generated.contains(target.as_path());
                        let (status, notes, hash) =
                            self.apply_generated_with_hash(operation, generated_sync, may_exist);
                        (adapter, unresolved, target, status, notes, hash)
                    })
                    .collect();
                (outcomes, zsh_diags)
            }
        } else {
            let mut zsh_diags = DiagnosticReport::new();
            if need_zsh_assets {
                self.stage_zsh_assets(&mut zsh_diags, durability);
            }
            let outcomes = gen_jobs
                .into_iter()
                .map(|(adapter, unresolved, target, operation)| {
                    let may_exist = existed_generated.contains(target.as_path());
                    let (status, notes, hash) =
                        self.apply_generated_with_hash(operation, generated_sync, may_exist);
                    (adapter, unresolved, target, status, notes, hash)
                })
                .collect();
            (outcomes, zsh_diags)
        };
        diagnostics.extend(zsh_diags.items);

        for (adapter, unresolved_host, target, mut status, mut notes, hash) in gen_outcomes {
            if status == TargetStatus::Applied && durability == Durability::Batch {
                if let Some(parent) = target.parent() {
                    generated_dirs_to_sync.insert(parent.to_path_buf());
                }
            }
            if status == TargetStatus::Failed {
                // Generated files live under Kiseki's own directory, but a
                // failed atomic write can still have removed a Windows
                // destination; restore from the same journal backup if one exists.
                if let Some(entry) = manifest.entries.iter().find(|entry| entry.target == target) {
                    if matches!(
                        journal::restore_entry(
                            self.platform,
                            &paths.journal_dir().join(&tx_id),
                            entry,
                        ),
                        Ok(true)
                    ) {
                        status = TargetStatus::RolledBack;
                    }
                }
            } else if let Some(sha) = hash {
                known_sha256_after.insert(target.clone(), sha);
            }
            if let Some(reason) = unresolved_host {
                if !status.is_failure() {
                    status = TargetStatus::RenderOnly;
                    notes.push(reason.to_string());
                }
            }
            targets.push(TargetResult {
                adapter: adapter.to_string(),
                target,
                status,
                notes,
            });
        }
        if durability == Durability::Batch {
            for dir in &generated_dirs_to_sync {
                self.platform.sync_dir(dir)?;
            }
        }

        for plan in &plans {
            let Some(detection) = detections.get(plan.adapter) else {
                continue;
            };
            // A downgraded path has no write operation of its own. Other
            // profiles of the same adapter can still have writable targets.
            if plan.render_only {
                for (path, kind) in detection.all_config_paths() {
                    if is_read_only(kind) {
                        targets.push(TargetResult {
                            adapter: plan.adapter.to_string(),
                            target: path.to_path_buf(),
                            status: TargetStatus::RenderOnly,
                            notes: vec![format!(
                                "{} was not modified ({})",
                                path.display(),
                                kind.label()
                            )],
                        });
                    }
                }
            }
            for operation in plan
                .operations
                .iter()
                .filter(|operation| operation.is_host_write())
            {
                let target = resolve_target(paths, operation);
                let backup = manifest
                    .entries
                    .iter()
                    .find(|entry| entry.target == target)
                    .cloned();
                match self.apply_host(operation, durability, backup.as_ref()) {
                    Ok(HostApply::Applied(note)) => targets.push(TargetResult {
                        adapter: plan.adapter.to_string(),
                        target,
                        status: TargetStatus::Applied,
                        notes: vec![note],
                    }),
                    Ok(HostApply::RenderOnly(reason)) => {
                        targets.push(TargetResult {
                            adapter: plan.adapter.to_string(),
                            target,
                            status: TargetStatus::RenderOnly,
                            notes: vec![reason],
                        });
                    }
                    Ok(HostApply::Skipped(reason)) => targets.push(TargetResult {
                        adapter: plan.adapter.to_string(),
                        target,
                        status: TargetStatus::Skipped,
                        notes: vec![reason],
                    }),
                    Err(error) => {
                        let restored = backup
                            .as_ref()
                            .map(|entry| {
                                journal::restore_entry(
                                    self.platform,
                                    &paths.journal_dir().join(&tx_id),
                                    entry,
                                )
                            })
                            .transpose()?
                            .is_some();
                        rollback_records.push(target.clone());
                        targets.push(TargetResult {
                            adapter: plan.adapter.to_string(),
                            target,
                            status: if restored {
                                TargetStatus::RolledBack
                            } else {
                                TargetStatus::Failed
                            },
                            notes: vec![error.to_string()],
                        });
                        let _ = detection;
                    }
                }
            }
        }

        // --- 5. Strict target gate (`recover --safe`) + commit state ---------
        if request.options.require_all_targets {
            let has_blocking = targets
                .iter()
                .any(|target| target.status.blocks_recovery(request.options.render_only));
            if has_blocking {
                manifest.state_after = state_before.clone();
                journal::finalize_manifest_with_hashes(
                    self.platform,
                    paths,
                    &mut manifest,
                    &targets,
                    &known_sha256_after,
                    durability,
                )?;
                drop(lock);
                return Ok(TransactionReport {
                    tx_id: tx_id.clone(),
                    dry_run: false,
                    render_only: request.options.render_only,
                    targets,
                    diagnostics,
                    state: state_before,
                    journal_dir: paths.journal_dir().join(tx_id),
                    reload: Vec::new(),
                });
            }
        }

        let mut state = request.state_after.clone();
        if state.generation < generation_floor {
            state.generation = generation_floor;
        }
        state.commit_with_durability(self.platform, paths, durability)?;

        // --- 6. Reload healthy adapters --------------------------------------
        // `--render-only` never touched a host, so there is nothing to reload;
        // signalling a terminal here would be a visible side effect.
        let mut reload = Vec::new();
        for plan in &plans {
            if request.options.render_only {
                break;
            }
            let applied = targets.iter().any(|target| {
                target.adapter == plan.adapter && target.status == TargetStatus::Applied
            });
            if !applied {
                continue;
            }
            let Some(adapter) = self.registry.by_id(plan.adapter) else {
                continue;
            };
            let detection = detections
                .get(plan.adapter)
                .cloned()
                .unwrap_or_else(|| DetectionReport::not_installed(""));
            let opted_in_agent = adapter.kind() == kiseki_adapters::AdapterKind::AgentTui
                && plan_options.allows_agent_host_write(plan.adapter);
            if !(detection.installed || detection.active_in_session || opted_in_agent) {
                continue;
            }
            let caps = adapter.capabilities(&detection, request.env);
            let outcome = adapter.reload(&detection, caps, self.platform)?;
            reload.push((plan.adapter.to_string(), outcome.detail().to_string()));
            if let ReloadOutcome::Failed { detail } = outcome {
                manifest.entries.iter_mut().for_each(|entry| {
                    if entry.adapter == plan.adapter {
                        entry.notes.push(format!("reload failed: {detail}"));
                    }
                });
            }
        }

        // --- 7. Finalise the journal -----------------------------------------
        manifest.state_after = state.clone();
        journal::finalize_manifest_with_hashes(
            self.platform,
            paths,
            &mut manifest,
            &targets,
            &known_sha256_after,
            durability,
        )?;
        post_commit()?;
        drop(lock);

        Ok(TransactionReport {
            tx_id,
            dry_run: false,
            render_only: request.options.render_only,
            targets,
            diagnostics,
            state,
            journal_dir: paths.journal_dir(),
            reload,
        })
    }

    fn detect(
        &self,
        request: &ApplyRequest<'_>,
        plan_options: &PlanOptions,
    ) -> BTreeMap<String, DetectionReport> {
        let mut detections = BTreeMap::new();
        for (id, result) in self
            .registry
            .detect_all(request.env, self.platform, plan_options)
        {
            if let Ok(detection) = result {
                if detection.installed
                    || detection.config_path.is_some()
                    || plan_options.explicit_only
                {
                    detections.insert(id, detection);
                }
            }
        }
        detections
    }

    fn plan(
        &self,
        request: &ApplyRequest<'_>,
        detections: &BTreeMap<String, DetectionReport>,
        plan_options: &PlanOptions,
    ) -> (Vec<AdapterPlan>, DiagnosticReport) {
        let mut plans = Vec::new();
        let mut diagnostics = DiagnosticReport::new();
        for adapter in self.registry.iter() {
            if !plan_options.allows(adapter.id()) {
                continue;
            }
            let Some(detection) = detections.get(adapter.id()) else {
                continue;
            };
            let caps = adapter.capabilities(detection, request.env);
            let context = PlanContext {
                theme: request.theme,
                artifacts: request.artifacts,
                options: plan_options,
                env: request.env,
                paths: self.platform.paths(),
            };
            match adapter.plan(&context, detection, caps) {
                Ok(plan) => {
                    diagnostics.extend(plan.diagnostics.items.clone());
                    plans.push(plan);
                }
                Err(error) => {
                    diagnostics.push(Diagnostic::error(
                        format!("adapter.{}.plan", adapter.id()),
                        error.to_string(),
                    ));
                }
            }
        }
        (plans, diagnostics)
    }

    fn stage_zsh_assets(&self, diagnostics: &mut DiagnosticReport, durability: Durability) {
        let root = self.platform.paths().vendor_zsh();
        let sync = match durability {
            Durability::Full => SyncMode::Full,
            Durability::Batch | Durability::None => SyncMode::AtomicNoSync,
        };
        let mut synced_dirs = BTreeSet::new();
        for &(relative, contents) in kiseki_compiler::zsh_assets::ASSETS {
            let path = root.join(relative);
            let update = (|| -> Result<bool> {
                if self
                    .platform
                    .read_bytes(&path)?
                    .is_some_and(|current| current == contents.as_bytes())
                {
                    return Ok(false);
                }
                match self.platform.write_preserving_symlinks_with_sync(
                    &path,
                    contents.as_bytes(),
                    sync,
                )? {
                    WriteOutcome::Written { .. } => Ok(true),
                    WriteOutcome::SkippedReadOnly { reason, .. } => Err(KisekiError::other(reason)),
                }
            })();
            match update {
                Ok(true) if durability == Durability::Batch => {
                    if let Some(parent) = path.parent() {
                        synced_dirs.insert(parent.to_path_buf());
                    }
                }
                Ok(_) => {}
                Err(error) => {
                    diagnostics.push(Diagnostic::warning(
                        "deps.vendor-zsh",
                        format!(
                            "failed to write vendored Zsh plugin {} ({error})",
                            path.display()
                        ),
                    ));
                    break;
                }
            }
        }
        if durability == Durability::Batch {
            for dir in &synced_dirs {
                let _ = self.platform.sync_dir(dir);
            }
        }
    }

    #[cfg(test)]
    fn apply_generated(
        &self,
        operation: &FileOperation,
        sync: SyncMode,
    ) -> (TargetStatus, Vec<String>) {
        let (status, notes, _) = self.apply_generated_with_hash(operation, sync, true);
        (status, notes)
    }

    fn apply_generated_with_hash(
        &self,
        operation: &FileOperation,
        sync: SyncMode,
        may_exist: bool,
    ) -> (TargetStatus, Vec<String>, Option<String>) {
        let FileOperation::WriteGenerated { relative, content } = operation else {
            return (
                TargetStatus::Skipped,
                vec!["not a generated write".to_string()],
                None,
            );
        };
        let path = self.platform.paths().generated(relative.as_str());
        let bytes = content.as_bytes();
        if may_exist {
            if let Ok(Some(existing)) = self.platform.read_bytes(&path) {
                if existing == bytes {
                    let hash = Some(sha256_hex(bytes));
                    if is_ps1_path(&path)
                        && self.platform.has_motw(&path)
                        && matches!(self.platform.clear_motw(&path), Ok(true))
                    {
                        return (
                            TargetStatus::Applied,
                            vec!["unblocked Zone.Identifier".to_string()],
                            hash,
                        );
                    }
                    return (TargetStatus::Skipped, vec!["unchanged".to_string()], hash);
                }
            }
        }
        match self
            .platform
            .write_preserving_symlinks_with_sync(&path, bytes, sync)
        {
            Ok(WriteOutcome::Written { path: written, .. }) => {
                if is_ps1_path(&path) || is_ps1_path(&written) {
                    let _ = self.platform.clear_motw(&written);
                }
                (TargetStatus::Applied, Vec::new(), Some(sha256_hex(bytes)))
            }
            // `generated/` is owned by Kiseki, not a user host config, so a
            // read-only destination is a real failure: silently degrading to
            // render-only would leave a stale live shader on disk.
            Ok(WriteOutcome::SkippedReadOnly { reason, .. }) => {
                (TargetStatus::Failed, vec![reason], None)
            }
            Err(error) => (TargetStatus::Failed, vec![error.to_string()], None),
        }
    }

    fn apply_host(
        &self,
        operation: &FileOperation,
        durability: Durability,
        backup: Option<&journal::JournalEntry>,
    ) -> Result<HostApply> {
        match operation {
            FileOperation::WriteGenerated { .. } => Ok(HostApply::Skipped(
                "generated write handled separately".to_string(),
            )),
            FileOperation::UpsertMarkerBlock {
                target,
                begin,
                end,
                body,
            } => {
                let bytes = self.platform.read_bytes(target)?.unwrap_or_default();
                let (encoding, original) = host_text::HostEncoding::decode(&bytes)
                    .map_err(|error| KisekiError::io(target, error))?;
                let updated = marker::upsert_marker_block(&original, begin, end, body);
                if updated == original && self.platform.exists(target) {
                    return self.unchanged_host(target);
                }
                self.write_host(target, &encoding.encode(&updated), durability)
            }
            FileOperation::RemoveMarkerBlock { target, begin, end } => {
                let Some(bytes) = self.platform.read_bytes(target)? else {
                    return Ok(HostApply::Skipped(format!(
                        "{} does not exist",
                        target.display()
                    )));
                };
                let (encoding, original) = host_text::HostEncoding::decode(&bytes)
                    .map_err(|error| KisekiError::io(target, error))?;
                let updated = marker::remove_marker_block(&original, begin, end);
                if updated == original {
                    return self.unchanged_host(target);
                }
                self.write_host(target, &encoding.encode(&updated), durability)
            }
            FileOperation::AppleTerminalProfile { target, .. } => backup
                .and_then(|entry| entry.apple_profile.as_ref())
                .ok_or_else(|| {
                    KisekiError::state("Missing Terminal profile journal / 缺少终端配置事务记录")
                })?
                .apply(self.platform, target),
            FileOperation::PatchWindowsTerminal {
                target,
                payload,
                baseline,
            } => {
                let original = self.platform.read_to_string(target)?.unwrap_or_default();
                let patched = patch_settings(&original, payload)?;
                kiseki_adapters::WindowsTerminalAdapter::ensure_baseline(
                    self.platform,
                    baseline,
                    target,
                    &original,
                )?;
                if patched == original && self.platform.exists(target) {
                    return self.unchanged_host(target);
                }
                self.write_host(target, patched.as_bytes(), durability)
            }
            FileOperation::RestoreWindowsTerminal { target, baseline } => {
                let mut baselines = WtBaseline::load_all(baseline, self.platform)?;
                let Some(index) = baselines
                    .iter()
                    .position(|entry| same_file(&entry.source, target))
                else {
                    return Ok(HostApply::Skipped(
                        "no Windows Terminal baseline was recorded for this file".into(),
                    ));
                };
                let outcome = match self.platform.read_to_string(target)? {
                    Some(original) => {
                        let restored = restore_settings(&original, &baselines[index])?;
                        self.write_host(target, restored.as_bytes(), durability)?
                    }
                    None => HostApply::Skipped(format!("{} no longer exists", target.display())),
                };
                if !matches!(outcome, HostApply::RenderOnly(_)) {
                    baselines.remove(index);
                    WtBaseline::save_all(&baselines, baseline, self.platform)?;
                }
                Ok(outcome)
            }
            FileOperation::SyncITerm2Profile {
                target,
                profile,
                content,
            } => {
                // The journal only captures missing install targets and owned profiles.
                // Recheck the snapshot in case the user replaced the file since then.
                let kind = self.platform.inspect(target);
                let current = match self.platform.read_bytes(target) {
                    Ok(bytes) => bytes,
                    Err(error) => return Ok(HostApply::RenderOnly(error.to_string())),
                };
                if kind.is_symlink() && (current.is_none() || content.is_none()) {
                    return Ok(HostApply::RenderOnly(format!(
                        "Keeping symbolic link {}",
                        target.display()
                    )));
                }
                let Some(entry) = backup else {
                    if let Some(bytes) = current.as_deref().filter(|b| profile.owns(b)) {
                        if let Err(error) = iterm2::recorded(self.platform, target, bytes) {
                            return Ok(HostApply::RenderOnly(error.to_string()));
                        }
                    }
                    return Ok(HostApply::Skipped(format!(
                        "No managed profile {}",
                        target.display()
                    )));
                };
                if current.as_deref().map(sha256_hex) != entry.sha256_before
                    || (!entry.existed && kind != PathKind::Missing)
                {
                    return Ok(HostApply::Skipped(format!(
                        "Profile changed {}",
                        target.display()
                    )));
                }
                if !kind.is_writable() {
                    return Ok(HostApply::RenderOnly(format!(
                        "Read-only profile {}",
                        target.display()
                    )));
                }
                let desired = content.as_ref().map(|s| s.as_bytes());
                if desired.is_some_and(|bytes| !profile.owns(bytes)) {
                    return Err(KisekiError::State(
                        "Invalid generated iTerm2 profile".into(),
                    ));
                }
                if current.as_deref() == desired {
                    iterm2::record(self.platform, target, desired, None)?;
                    return self.unchanged_host(target);
                }
                iterm2::record(self.platform, target, desired, current.as_deref())?;
                let result = match desired {
                    Some(bytes) => self.write_host(target, bytes, durability)?,
                    None => self.remove_host(target)?,
                };
                if matches!(result, HostApply::Applied(_)) {
                    iterm2::record(self.platform, target, desired, None)?;
                }
                Ok(result)
            }
            FileOperation::WriteHostFile { target, content } => {
                if let Ok(Some(existing)) = self.platform.read_to_string(target) {
                    if existing == *content {
                        return self.unchanged_host(target);
                    }
                }
                self.write_host(target, content.as_bytes(), durability)
            }
            FileOperation::RemoveHostFile { target } => self.remove_host(target),
            FileOperation::RemoveInstalledVimColors { target, sha256 } => {
                if !backup.is_some_and(|e| e.vim_unhook && e.sha256_before.as_ref() == Some(sha256))
                    || vim::file_digest(self.platform, target).as_ref() != Some(sha256)
                {
                    return Ok(HostApply::Skipped(format!(
                        "{} no longer matches the installed Vim theme",
                        target.display()
                    )));
                }
                self.remove_host(target)
            }
            FileOperation::PatchWezTermLua {
                target,
                begin,
                end,
                generated_path,
            } => {
                let original = self.platform.read_to_string(target)?.unwrap_or_default();
                match kiseki_compiler::wezterm::patch_wezterm_lua(
                    &original,
                    begin,
                    end,
                    generated_path,
                ) {
                    Ok(updated) => {
                        if updated == original && self.platform.exists(target) {
                            return self.unchanged_host(target);
                        }
                        self.write_host(target, updated.as_bytes(), durability)
                    }
                    Err(hint) => Ok(HostApply::RenderOnly(format!(
                        "{} uses a custom Lua return layout; add manually: {hint}",
                        target.display()
                    ))),
                }
            }
            FileOperation::PatchAlacrittyToml {
                target,
                begin,
                end,
                generated_path,
            } => {
                let original = self.platform.read_to_string(target)?.unwrap_or_default();
                match kiseki_compiler::alacritty::patch_alacritty_toml(
                    &original,
                    begin,
                    end,
                    generated_path,
                ) {
                    Ok(updated) => {
                        if updated == original && self.platform.exists(target) {
                            return self.unchanged_host(target);
                        }
                        self.write_host(target, updated.as_bytes(), durability)
                    }
                    Err(hint) => Ok(HostApply::RenderOnly(format!(
                        "{} uses a custom TOML layout; add manually:\n{hint}",
                        target.display()
                    ))),
                }
            }
            FileOperation::UnhookAlacrittyToml {
                target,
                begin,
                end,
                generated_path,
            } => {
                let Some(original) = self.platform.read_to_string(target)? else {
                    return Ok(HostApply::Skipped(format!(
                        "{} does not exist",
                        target.display()
                    )));
                };
                let updated = kiseki_compiler::alacritty::unhook_alacritty_toml(
                    &original,
                    begin,
                    end,
                    generated_path,
                );
                if updated == original {
                    return self.unchanged_host(target);
                }
                self.write_host(target, updated.as_bytes(), durability)
            }
            FileOperation::PatchGeminiCliSettings { target, theme_json } => {
                let original = self.platform.read_to_string(target)?.unwrap_or_default();
                let updated = patch_gemini_cli_settings(&original, theme_json)?;
                if updated == original && self.platform.exists(target) {
                    return self.unchanged_host(target);
                }
                self.write_host(target, updated.as_bytes(), durability)
            }
            FileOperation::UnhookGeminiCliSettings { target } => {
                let Some(original) = self.platform.read_to_string(target)? else {
                    return Ok(HostApply::Skipped(format!(
                        "{} does not exist",
                        target.display()
                    )));
                };
                let updated = unhook_gemini_cli_settings(&original)?;
                if updated == original {
                    return self.unchanged_host(target);
                }
                self.write_host(target, updated.as_bytes(), durability)
            }
            FileOperation::PatchAgentSetting {
                target,
                format,
                path,
                value,
                expect,
            } => {
                let original = self.platform.read_to_string(target)?.unwrap_or_default();
                let updated = kiseki_adapters::patch_agent_setting(
                    &original,
                    *format,
                    path,
                    value.as_ref(),
                    expect.as_ref(),
                )?;
                if updated == original && self.platform.exists(target) {
                    return self.unchanged_host(target);
                }
                self.write_host(target, updated.as_bytes(), durability)
            }
        }
    }

    fn remove_host(&self, target: &Path) -> Result<HostApply> {
        if !self.platform.exists(target) {
            return Ok(HostApply::Skipped(format!(
                "{} does not exist",
                target.display()
            )));
        }
        if !self.platform.inspect(target).is_writable() {
            return Ok(HostApply::RenderOnly(format!(
                "{} is read-only; could not remove",
                target.display()
            )));
        }
        self.platform.remove_file(target)?;
        Ok(HostApply::Applied(format!("removed {}", target.display())))
    }

    fn unchanged_host(&self, target: &Path) -> Result<HostApply> {
        match self.platform.inspect(target) {
            PathKind::ReadOnlyFile => Ok(HostApply::RenderOnly(format!(
                "{} is read-only; adapter degraded to render-only",
                target.display()
            ))),
            PathKind::ReadOnlySymlink(resolved) => Ok(HostApply::RenderOnly(format!(
                "{} is a read-only symlink (target {}); adapter degraded to render-only",
                target.display(),
                resolved.display()
            ))),
            PathKind::Missing | PathKind::Regular => {
                if is_ps1_path(target) && self.platform.has_motw(target) {
                    let _ = self.platform.clear_motw(target);
                }
                Ok(HostApply::Applied(format!(
                    "unchanged {}",
                    target.display()
                )))
            }
            PathKind::WritableSymlink(resolved) => {
                if (is_ps1_path(target) || is_ps1_path(&resolved))
                    && self.platform.has_motw(&resolved)
                {
                    let _ = self.platform.clear_motw(&resolved);
                }
                Ok(HostApply::Applied(format!(
                    "unchanged {}",
                    resolved.display()
                )))
            }
        }
    }

    fn write_host(
        &self,
        target: &Path,
        contents: &[u8],
        durability: Durability,
    ) -> Result<HostApply> {
        let sync = match durability {
            Durability::Full | Durability::Batch => SyncMode::Full,
            Durability::None => SyncMode::AtomicNoSync,
        };
        match self
            .platform
            .write_preserving_symlinks_with_sync(target, contents, sync)?
        {
            WriteOutcome::Written { path, .. } => {
                if is_ps1_path(target) || is_ps1_path(&path) {
                    let _ = self.platform.clear_motw(&path);
                }
                Ok(HostApply::Applied(format!("wrote {}", path.display())))
            }
            WriteOutcome::SkippedReadOnly { reason, .. } => Ok(HostApply::RenderOnly(reason)),
        }
    }

    /// Applies only host-unhook operations (`uninstall`, v1 cleanup).
    pub fn apply_unhooks(
        &self,
        state: &State,
        mut plans: Vec<AdapterPlan>,
        command: &str,
        dry_run: bool,
    ) -> Result<TransactionReport> {
        let paths = self.platform.paths();
        // Same contract as `apply`: a dry run must not create the lock file.
        let lock = if dry_run {
            None
        } else {
            Some(
                self.platform
                    .acquire_lock(&paths.lock_file(), LOCK_TIMEOUT)?,
            )
        };
        if command == "uninstall" {
            // Read all channel snapshots under the same lock used for host writes.
            plans.retain(|plan| plan.adapter != "windows-terminal");
            plans.push(kiseki_adapters::WindowsTerminalAdapter::plan_restore_all(
                self.platform,
            )?);
            if self.platform.os() == kiseki_types::OsKind::Windows {
                if let Some(plan) = plans.iter_mut().find(|plan| plan.adapter == "vim") {
                    plan.operations = vim::uninstall_operations(self.platform)?;
                }
            }
        }
        let tx_id = journal::next_tx_id(self.platform, paths)?;
        if dry_run {
            let targets = plans
                .iter()
                .flat_map(|plan| {
                    plan.operations.iter().map(move |operation| TargetResult {
                        adapter: plan.adapter.to_string(),
                        target: resolve_target(paths, operation),
                        status: TargetStatus::DryRun,
                        notes: vec![operation.label()],
                    })
                })
                .collect();
            drop(lock);
            return Ok(TransactionReport {
                tx_id: tx_id.clone(),
                dry_run: true,
                render_only: true,
                targets,
                diagnostics: DiagnosticReport::new(),
                state: state.clone(),
                journal_dir: paths.journal_dir().join(tx_id),
                reload: Vec::new(),
            });
        }
        let mut manifest = journal::build_manifest(
            self.platform,
            paths,
            &tx_id,
            &journal::ManifestContext {
                command,
                theme: state.active_theme.as_str(),
                profile: state.rendering.profile,
                render_only: true,
                durability: Durability::Batch,
                state_before: state,
                state_after: state,
            },
            &plans,
        )?;
        journal::write_manifest_with_durability(
            self.platform,
            paths,
            &manifest,
            Durability::Batch,
        )?;

        let mut targets = Vec::new();
        for plan in &plans {
            for operation in &plan.operations {
                if !operation.is_host_write() {
                    continue;
                }
                let target = resolve_target(paths, operation);
                let backup = manifest
                    .entries
                    .iter()
                    .find(|entry| entry.target == target)
                    .cloned();
                match self.apply_host(operation, Durability::Batch, backup.as_ref()) {
                    Ok(HostApply::Applied(note)) => targets.push(TargetResult {
                        adapter: plan.adapter.to_string(),
                        target,
                        status: TargetStatus::Applied,
                        notes: vec![note],
                    }),
                    Ok(HostApply::RenderOnly(reason)) => targets.push(TargetResult {
                        adapter: plan.adapter.to_string(),
                        target,
                        status: TargetStatus::RenderOnly,
                        notes: vec![reason],
                    }),
                    Ok(HostApply::Skipped(reason)) => targets.push(TargetResult {
                        adapter: plan.adapter.to_string(),
                        target,
                        status: TargetStatus::Skipped,
                        notes: vec![reason],
                    }),
                    Err(error) => {
                        if let Some(entry) = backup.as_ref() {
                            let _ = journal::restore_entry(
                                self.platform,
                                &paths.journal_dir().join(&tx_id),
                                entry,
                            );
                        }
                        targets.push(TargetResult {
                            adapter: plan.adapter.to_string(),
                            target,
                            status: TargetStatus::RolledBack,
                            notes: vec![error.to_string()],
                        });
                    }
                }
            }
        }
        journal::finalize_manifest_with_durability(
            self.platform,
            paths,
            &mut manifest,
            &targets,
            Durability::Batch,
        )?;
        drop(lock);
        Ok(TransactionReport {
            tx_id,
            dry_run: false,
            render_only: true,
            targets,
            diagnostics: DiagnosticReport::new(),
            state: state.clone(),
            journal_dir: paths.journal_dir(),
            reload: Vec::new(),
        })
    }

    /// Reads one recorded journal manifest.
    pub fn read_journal(&self, tx_id: &str) -> Result<JournalManifest> {
        journal::read_manifest(self.platform, self.platform.paths(), tx_id)
    }

    /// Rolls a journal entry set back, newest first.
    pub fn rollback(&self, tx_id: &str) -> Result<RollbackReport> {
        self.rollback_with_artifacts(tx_id, None)
    }

    /// Rolls a journal entry set back, using `artifacts` (recompiled from
    /// `state_before`) to restore any `generated/` targets whose backups were
    /// omitted under `Durability::Batch` or `Durability::None`.
    pub fn rollback_with_artifacts(
        &self,
        tx_id: &str,
        artifacts: Option<&ArtifactMap>,
    ) -> Result<RollbackReport> {
        let paths = self.platform.paths();
        let _lock = self
            .platform
            .acquire_lock(&paths.lock_file(), LOCK_TIMEOUT)?;
        let manifest = journal::read_manifest(self.platform, paths, tx_id)?;
        let journal_dir = paths.journal_dir().join(&manifest.tx_id);
        let mut restored = Vec::new();
        let mut synced_generated_dirs = BTreeSet::new();
        for entry in manifest.entries.iter().rev() {
            if journal::restore_entry_with_artifacts(
                self.platform,
                paths,
                &journal_dir,
                entry,
                artifacts,
            )? {
                if entry.regenerable && entry.existed && entry.backup.is_none() {
                    if let Some(parent) = entry.target.parent() {
                        synced_generated_dirs.insert(parent.to_path_buf());
                    }
                }
                restored.push(entry.target.clone());
            }
        }
        for dir in &synced_generated_dirs {
            self.platform.sync_dir(dir)?;
        }

        // The restored document is authoritative for colours/theme, but the
        // generation must stay strictly monotonic: shell hooks compare
        // `state.gen` against the value they cached, so reusing an old number
        // would silently skip reloading `env.*`.
        //
        // A corrupt `state.json` is exactly what `rollback` is expected to
        // repair, so every generation source is read fault-tolerantly instead
        // of failing the whole rollback.
        let mut state = manifest.state_before.clone();
        let disk_generation = [
            State::load(self.platform, paths)
                .ok()
                .flatten()
                .map(|current| current.generation),
            State::read_gen(self.platform, paths).ok().flatten(),
            Some(manifest.state_before.generation),
            Some(manifest.state_after.generation),
        ]
        .into_iter()
        .flatten()
        .max()
        .unwrap_or(0);
        state.generation = disk_generation.saturating_add(1);
        state.updated_at = self.platform.now_rfc3339();
        state.save(self.platform, paths)?;
        state.write_gen(self.platform, paths)?;
        Ok(RollbackReport {
            tx_id: tx_id.to_string(),
            restored,
            state,
        })
    }

    /// Reads the `state_before` snapshot of the newest journal without
    /// restoring anything.
    ///
    /// `recover --safe` uses this when `state.json` is corrupt: recovery must
    /// be able to read a known-good state without mutating host files (and
    /// especially not during `--dry-run`).
    pub fn latest_journal_state(&self) -> Result<Option<State>> {
        let paths = self.platform.paths();
        let Some(summary) = journal::list(self.platform, paths)?.into_iter().next() else {
            return Ok(None);
        };
        let manifest = journal::read_manifest(self.platform, paths, &summary.tx_id)?;
        Ok(Some(manifest.state_before))
    }

    pub fn list_journals(&self) -> Result<Vec<JournalSummary>> {
        journal::list(self.platform, self.platform.paths())
    }

    /// Emergency recovery: abort any preview and force the safe profile.
    ///
    /// Deliberately pure with respect to `state.json`: the caller renders and
    /// mounts the static artefacts *before* committing, so a damaged pack can
    /// never leave a half-recovered state on disk.
    pub fn prepare_safe_state(&self, state: &mut State) -> Result<()> {
        let paths = self.platform.paths();
        let _lock = self
            .platform
            .acquire_lock(&paths.lock_file(), LOCK_TIMEOUT)?;
        let _ = PreviewSession::abort(self.platform, paths)?;
        state.rendering.profile = RenderingProfile::Static;
        state.rendering.bg_opacity_override = None;
        Ok(())
    }

    /// Emergency recovery: abort any preview, force static, clear opacity
    /// overrides and commit the recovered state.
    pub fn recover_safe(&self, state: &mut State) -> Result<()> {
        self.prepare_safe_state(state)?;
        state.commit(self.platform, self.platform.paths())?;
        Ok(())
    }
}

enum HostApply {
    Applied(String),
    RenderOnly(String),
    Skipped(String),
}

/// True when two paths point at the same file (canonicalised when possible).
fn same_file(a: &Path, b: &Path) -> bool {
    if a == b {
        return true;
    }
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(left), Ok(right)) => left == right,
        _ => false,
    }
}

/// Plans any compiled artefact that no adapter declared itself.
fn generated_baseline(plans: &[AdapterPlan], artifacts: &ArtifactMap) -> Option<AdapterPlan> {
    let declared: std::collections::BTreeSet<&str> = plans
        .iter()
        .flat_map(|plan| plan.generated_writes().map(|(path, _)| path))
        .collect();
    let mut baseline = AdapterPlan::new("generated");
    for (path, content) in artifacts.iter() {
        let path = path.as_str();
        if declared.contains(path) {
            continue;
        }
        if let Ok(relative) = kiseki_compiler::ArtifactPath::new(path) {
            baseline.push(FileOperation::WriteGenerated {
                relative,
                content: content.clone(),
            });
        }
    }
    (!baseline.operations.is_empty()).then_some(baseline)
}

fn summarize(report: &ValidationReport) -> String {
    report
        .diagnostics
        .iter()
        .filter(|diagnostic| diagnostic.is_fatal())
        .map(|diagnostic| format!("{}: {}", diagnostic.code, diagnostic.message))
        .collect::<Vec<_>>()
        .join("; ")
}

/// Resolves an operation to the file it touches.
pub fn resolve_target(paths: &kiseki_platform::KisekiPaths, operation: &FileOperation) -> PathBuf {
    match operation {
        FileOperation::WriteGenerated { relative, .. } => paths.generated(relative.as_str()),
        FileOperation::UpsertMarkerBlock { target, .. }
        | FileOperation::RemoveMarkerBlock { target, .. }
        | FileOperation::AppleTerminalProfile { target, .. }
        | FileOperation::PatchWindowsTerminal { target, .. }
        | FileOperation::RestoreWindowsTerminal { target, .. }
        | FileOperation::SyncITerm2Profile { target, .. }
        | FileOperation::WriteHostFile { target, .. }
        | FileOperation::RemoveHostFile { target }
        | FileOperation::RemoveInstalledVimColors { target, .. }
        | FileOperation::PatchWezTermLua { target, .. }
        | FileOperation::PatchAlacrittyToml { target, .. }
        | FileOperation::UnhookAlacrittyToml { target, .. }
        | FileOperation::PatchGeminiCliSettings { target, .. }
        | FileOperation::UnhookGeminiCliSettings { target }
        | FileOperation::PatchAgentSetting { target, .. } => target.clone(),
    }
}

/// SHA-256 hex digest used by the journal.
pub fn sha256_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(digest.len() * 2);
    for byte in digest {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0f) as usize] as char);
    }
    out
}

/// True when a path is one of the read-only kinds that force render-only.
pub fn is_read_only(kind: &PathKind) -> bool {
    matches!(kind, PathKind::ReadOnlyFile | PathKind::ReadOnlySymlink(_))
}

/// True when `path` is a PowerShell script (`.ps1`) that Windows PowerShell
/// may block under `RemoteSigned` if a `Zone.Identifier` ADS is present.
fn is_ps1_path(path: &Path) -> bool {
    path.extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("ps1"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use kiseki_adapters::AdapterRegistry;
    use kiseki_compiler::{compile, CompileInput, CompileOptions};
    use kiseki_platform::MockPlatform;
    use kiseki_schema::{ResolvedTheme, ThemePack};
    use kiseki_state::{Config, State};
    use kiseki_types::ThemeId;

    const GLSL: &str = include_str!("../../../themes/nerv-eva/shaders/live.glsl");
    const HLSL: &str = include_str!("../../../themes/nerv-eva/shaders/live.hlsl");

    fn pack() -> ThemePack {
        ThemePack {
            manifest: serde_json::from_str(include_str!("../../../themes/nerv-eva/manifest.json"))
                .unwrap(),
            tokens: serde_json::from_str(include_str!("../../../themes/nerv-eva/tokens.json"))
                .unwrap(),
        }
    }

    fn theme() -> ResolvedTheme {
        ResolvedTheme::from_pack(&pack(), RenderingProfile::Balanced)
    }

    fn compiled(config_dir: &std::path::Path) -> kiseki_compiler::CompileOutput {
        let theme = theme();
        compile(
            &CompileInput::new(
                &theme,
                CompileOptions::new(config_dir, "/data/themes/nerv-eva")
                    .with_font_families(vec!["JetBrainsMono Nerd Font".to_string()]),
            )
            .with_glsl(Some(GLSL))
            .with_hlsl(Some(HLSL)),
        )
        .unwrap()
    }

    struct Fixture {
        _dir: tempfile::TempDir,
        platform: MockPlatform,
        zshrc: PathBuf,
        ghostty_config: PathBuf,
    }

    fn fixture() -> Fixture {
        let dir = tempfile::tempdir().unwrap();
        let platform = MockPlatform::new(dir.path());
        let zshrc = dir.path().join("dotfiles").join(".zshrc");
        let ghostty_config = dir.path().join("ghostty").join("config");
        platform.create_dir_all(zshrc.parent().unwrap()).unwrap();
        platform
            .create_dir_all(ghostty_config.parent().unwrap())
            .unwrap();
        platform
            .write_preserving_symlinks(&zshrc, b"# user zshrc\nexport FOO=1\n")
            .unwrap();
        platform
            .write_preserving_symlinks(&ghostty_config, b"# user ghostty\nfont-size = 12\n")
            .unwrap();
        platform.set_env("KISEKI_ZSHRC", &zshrc.to_string_lossy());
        platform.set_env("KISEKI_GHOSTTY_CONFIG", &ghostty_config.to_string_lossy());
        platform.set_env(
            "KISEKI_PWSH_PROFILE",
            &dir.path().join("profile.ps1").to_string_lossy(),
        );
        Fixture {
            _dir: dir,
            platform,
            zshrc,
            ghostty_config,
        }
    }

    fn request<'a>(
        theme: &'a ResolvedTheme,
        artifacts: &'a ArtifactMap,
        state_before: State,
        state_after: State,
        env: &'a EnvContext,
        options: TransactionOptions,
    ) -> ApplyRequest<'a> {
        ApplyRequest {
            theme,
            artifacts,
            state_before,
            state_after,
            env,
            options,
        }
    }

    fn initial_state(platform: &MockPlatform) -> State {
        State::new(ThemeId::new("nerv-eva").unwrap(), &platform.now_rfc3339())
    }

    #[test]
    fn apply_writes_generated_then_anchors_and_commits_state() {
        let fixture = fixture();
        let _config = Config::default();
        let output = compiled(fixture.platform.paths().config_dir());
        let theme = theme();
        let env = EnvContext::local();
        let state_before = initial_state(&fixture.platform);
        let mut state_after = state_before.clone();
        state_after.rendering.profile = RenderingProfile::Ultra;

        let manager = TransactionManager::new(&fixture.platform, AdapterRegistry::milestone1());
        let report = manager
            .apply(request(
                &theme,
                &output.artifacts,
                state_before,
                state_after,
                &env,
                TransactionOptions {
                    command: "use nerv-eva".to_string(),
                    ..TransactionOptions::default()
                },
            ))
            .unwrap();

        assert!(!report.has_failures(), "{:?}", report.targets);
        assert!(report
            .targets
            .iter()
            .any(|target| target.target.ends_with("generated/env.zsh")
                && target.status == TargetStatus::Applied));
        assert!(
            report
                .targets
                .iter()
                .any(|target| target.target == fixture.zshrc
                    && target.status == TargetStatus::Applied)
        );
        assert!(report
            .targets
            .iter()
            .any(|target| target.target == fixture.ghostty_config
                && target.status == TargetStatus::Applied));
        assert!(report.state.generation >= 2);
        assert_eq!(
            State::read_gen(&fixture.platform, fixture.platform.paths()).unwrap(),
            Some(report.state.generation)
        );

        let zshrc = fixture
            .platform
            .read_to_string(&fixture.zshrc)
            .unwrap()
            .unwrap();
        assert!(zshrc.contains("# user zshrc"));
        assert!(zshrc.contains("# >>> kiseki >>>"));
        assert!(zshrc.contains("_kiseki_sync_hook"));
        let ghostty = fixture
            .platform
            .read_to_string(&fixture.ghostty_config)
            .unwrap()
            .unwrap();
        assert!(ghostty.contains("# user ghostty"));
        assert!(ghostty.contains("config-file = ?"));
        assert!(!ghostty.contains("shell-integration"));

        let generated = fixture
            .platform
            .paths()
            .generated(kiseki_compiler::artifact_names::ENV_ZSH);
        assert!(fixture.platform.exists(&generated));

        let manifest_path = report.journal_dir.join(&report.tx_id).join("manifest.json");
        assert!(fixture.platform.exists(&manifest_path));
        let raw = fixture
            .platform
            .read_to_string(&manifest_path)
            .unwrap()
            .unwrap();
        let manifest = JournalManifest::from_json(&raw).unwrap();
        assert_eq!(manifest.tx_id, report.tx_id);
        assert!(manifest
            .entries
            .iter()
            .any(|entry| entry.target == fixture.zshrc && entry.backup.is_some()));
        assert!(manifest
            .entries
            .iter()
            .all(|entry| entry.sha256_before.is_none()
                || entry.sha256_before.as_ref().unwrap().len() == 64));
    }

    #[test]
    fn iterm2_apply_and_unhook_preserve_same_named_user_files() {
        use kiseki_adapters::{iterm2::ITerm2Adapter, Adapter};
        use kiseki_types::OsKind;

        let fixture = fixture();
        let platform = &fixture.platform;
        platform.set_os(OsKind::MacOs);
        let active = fixture._dir.path().join("kiseki-terminal.json");
        let agent = active.with_file_name("kiseki-agent.json");
        platform.set_env("KISEKI_ITERM2_DYNAMIC_PROFILE", &active.to_string_lossy());
        let personal =
            br#"{"Profiles":[{"Name":"Kiseki Agent","Guid":"personal","Command":"work"}]}"#;
        let mixed = br#"{"Profiles":[{"Name":"Kiseki Active","Guid":"kiseki-v2-active","Tags":["Kiseki","nerv-eva"]},{"Name":"Work","Guid":"personal"}]}"#;
        let env = EnvContext {
            os: OsKind::MacOs,
            current_terminal: Some("iterm2".to_string()),
            ..EnvContext::local()
        };
        let theme = theme();
        let state = initial_state(platform);
        let output = compiled(platform.paths().config_dir());
        let manager = TransactionManager::new(platform, AdapterRegistry::standard());
        let apply = |agent_terminal_profile| {
            manager
                .apply(request(
                    &theme,
                    &output.artifacts,
                    state.clone(),
                    state.clone(),
                    &env,
                    TransactionOptions {
                        only: vec!["iterm2".into()],
                        explicit_only: true,
                        agent_terminal_profile,
                        ..TransactionOptions::default()
                    },
                ))
                .unwrap()
        };
        let unhook = || {
            let detection = ITerm2Adapter.detect(&env, platform).unwrap();
            let plan = ITerm2Adapter
                .plan_unhook(&detection, platform.paths())
                .unwrap();
            manager
                .apply_unhooks(&state, vec![plan], "uninstall", false)
                .unwrap()
        };
        platform.write_preserving_symlinks(&active, mixed).unwrap();
        platform
            .write_preserving_symlinks(&agent, personal)
            .unwrap();
        for report in [apply(false), apply(true), unhook()] {
            let journal = manager.read_journal(&report.tx_id).unwrap();
            assert!(journal
                .entries
                .iter()
                .all(|e| e.target != agent && e.target != active));
            for path in [&active, &agent] {
                assert!(report
                    .targets
                    .iter()
                    .any(|t| t.target == *path && t.status == TargetStatus::Skipped));
            }
        }
        assert_eq!(platform.read_bytes(&agent).unwrap().unwrap(), personal);
        assert_eq!(platform.read_bytes(&active).unwrap().unwrap(), mixed);

        // An actual pre-upgrade Active profile lacked these later optional visual keys.
        let generated = output
            .artifacts
            .get(kiseki_compiler::artifact_names::ITERM2_DYNAMIC_PROFILE)
            .unwrap();
        let mut legacy: serde_json::Value = serde_json::from_str(generated).unwrap();
        let p = legacy["Profiles"][0].as_object_mut().unwrap();
        p.remove("Vertical Spacing");
        p.remove("Blinking Cursor");
        p.insert(
            "Tags".into(),
            serde_json::json!(["Kiseki", "previous-theme"]),
        );
        let legacy = serde_json::to_vec(&legacy).unwrap();
        platform
            .write_preserving_symlinks(&active, &legacy)
            .unwrap();
        platform.remove_file(&agent).unwrap();
        let unknown = apply(true);
        assert_eq!(
            platform.read_bytes(&active).unwrap().as_deref(),
            Some(legacy.as_slice())
        );
        // Old installations have the SHA of the actual host write in their journal.
        let mut old = serde_json::to_value(manager.read_journal(&unknown.tx_id).unwrap()).unwrap();
        old["entries"].as_array_mut().unwrap().push(serde_json::json!({
            "adapter": "iterm2", "target": active, "existed": false,
            "sha256After": sha256_hex(&legacy), "notes": [format!("applied: wrote {}", active.display())],
        }));
        let old_manifest = platform
            .paths()
            .journal_dir()
            .join(&unknown.tx_id)
            .join("manifest.json");
        platform
            .write_preserving_symlinks(&old_manifest, &serde_json::to_vec(&old).unwrap())
            .unwrap();
        apply(true);
        assert_eq!(
            platform.read_to_string(&active).unwrap().as_deref(),
            Some(generated)
        );
        assert!(platform.exists(&agent));
        apply(false);
        assert!(!platform.exists(&agent));
        apply(true);
        let removed = unhook();
        assert!(!platform.exists(&agent));
        assert!(!platform.exists(&active));
        // Even an older uninstall journal cannot replace a later installation.
        let ctx = platform.paths().journal_dir().join(&removed.tx_id);
        let mut old_removal = manager
            .read_journal(&removed.tx_id)
            .unwrap()
            .entries
            .into_iter()
            .find(|entry| entry.target == active)
            .unwrap();
        old_removal.iterm2_profile = None;
        iterm2::replace(platform, &active, None, &legacy, true).unwrap();
        assert!(!journal::restore_entry(platform, &ctx, &old_removal).unwrap());
        assert_eq!(
            platform.read_bytes(&active).unwrap().as_deref(),
            Some(legacy.as_slice())
        );
        platform.remove_file(&active).unwrap();
        // Rollback of an uninstall must also respect a newly created personal file.
        platform
            .write_preserving_symlinks(&agent, personal)
            .unwrap();
        manager.rollback(&removed.tx_id).unwrap();
        assert_eq!(platform.read_bytes(&agent).unwrap().unwrap(), personal);
        assert!(platform.exists(&active));

        // A later manual removal also takes precedence over rolling back an apply.
        let applied = apply(false);
        let mut edited: serde_json::Value = serde_json::from_str(generated).unwrap();
        edited["Profiles"][0]["Normal Font"] = serde_json::json!("Personal-Regular 37");
        let edited = serde_json::to_vec(&edited).unwrap();
        platform
            .write_preserving_symlinks(&active, &edited)
            .unwrap();
        apply(false);
        unhook();
        manager.rollback(&removed.tx_id).unwrap();
        assert_eq!(
            platform.read_bytes(&active).unwrap().as_deref(),
            Some(edited.as_slice())
        );
        platform.remove_file(&active).unwrap();
        manager.rollback(&applied.tx_id).unwrap();
        assert!(!platform.exists(&active));
        let mut unfinished = manager
            .read_journal(&applied.tx_id)
            .unwrap()
            .entries
            .into_iter()
            .find(|entry| entry.target == active)
            .unwrap();
        unfinished.iterm2_profile = None;
        unfinished.sha256_after = None;
        unfinished.notes.clear();
        let ctx = platform.paths().journal_dir().join(&applied.tx_id);
        assert!(!journal::restore_entry(platform, &ctx, &unfinished).unwrap());
        assert!(!platform.exists(&active));

        #[cfg(unix)]
        {
            // Kiseki creates regular drop-ins. A link supplied by the user is
            // still theirs even when it points to a generated profile.
            let backing = fixture._dir.path().join("shared-profile.json");
            platform
                .write_preserving_symlinks(&backing, generated.as_bytes())
                .unwrap();
            std::os::unix::fs::symlink(&backing, &active).unwrap();
            let report = unhook();
            assert!(report
                .targets
                .iter()
                .any(|t| t.target == active && t.status == TargetStatus::RenderOnly));
            assert_eq!(std::fs::read_link(&active).unwrap(), backing);
            assert_eq!(
                platform.read_to_string(&backing).unwrap().as_deref(),
                Some(generated)
            );
        }
    }

    #[test]
    fn windows_vim_uninstall_removes_only_the_recorded_drop_in() {
        use kiseki_adapters::{Adapter, VimAdapter};
        use kiseki_types::OsKind;

        let dir = tempfile::tempdir().unwrap();
        let platform = MockPlatform::new(dir.path());
        platform
            .set_os(OsKind::Windows)
            .set_env("USERPROFILE", dir.path().to_str().unwrap());
        let old = dir.path().join(".vim/colors/kiseki.vim");
        let new = dir.path().join("vimfiles/colors/kiseki.vim");
        let env = EnvContext {
            os: OsKind::Windows,
            ..EnvContext::local()
        };
        let state = initial_state(&platform);
        let theme = theme();
        let output = compiled(platform.paths().config_dir());
        let generated = output
            .artifacts
            .get(kiseki_compiler::artifact_names::VIM_VIM)
            .unwrap()
            .as_bytes();
        let manager = TransactionManager::new(
            &platform,
            AdapterRegistry::from_adapters(vec![Box::new(VimAdapter)]),
        );
        let apply = |opt_in| {
            manager
                .apply(request(
                    &theme,
                    &output.artifacts,
                    state.clone(),
                    state.clone(),
                    &env,
                    TransactionOptions {
                        only: if opt_in { vec!["vim".into()] } else { vec![] },
                        explicit_only: opt_in,
                        ..TransactionOptions::default()
                    },
                ))
                .unwrap()
        };
        let unhook = || {
            let detection = VimAdapter.detect(&env, &platform).unwrap();
            let plan = VimAdapter
                .plan_unhook(&detection, platform.paths())
                .unwrap();
            manager
                .apply_unhooks(&state, vec![plan], "uninstall", false)
                .unwrap()
        };

        // An older installation used this exact target with the same journal format.
        platform.set_env("KISEKI_VIM_COLORS_FILE", old.to_str().unwrap());
        assert!(!apply(true).has_failures());
        platform.set_env("KISEKI_VIM_COLORS_FILE", "");
        // A user independently copied even the exact generated theme into the new runtime.
        platform.write_preserving_symlinks(&new, generated).unwrap();
        assert!(!apply(false).has_failures());
        assert!(!apply(true).has_failures()); // Even an explicit no-op did not install this copy.
        assert_eq!(
            platform.read_bytes(&old).unwrap().as_deref(),
            Some(generated)
        );
        let removed = unhook();
        assert_eq!(
            platform.read_bytes(&new).unwrap().as_deref(),
            Some(generated)
        );
        assert!(!platform.exists(&old));
        let journal = manager.read_journal(&removed.tx_id).unwrap();
        assert!(journal
            .entries
            .iter()
            .any(|e| e.target == old && e.backup.is_some()));
        assert!(journal.entries.iter().all(|e| e.target != new));

        // A user can take over the old name after removal, including before rollback.
        platform
            .write_preserving_symlinks(&old, b"let g:colors_name = 'personal'\n")
            .unwrap();
        manager.rollback(&removed.tx_id).unwrap();
        assert_eq!(
            platform.read_bytes(&old).unwrap().unwrap(),
            b"let g:colors_name = 'personal'\n"
        );

        // Opt into the new path, edit the generated file, then try uninstalling again.
        platform
            .write_preserving_symlinks(&new, b"previous\n")
            .unwrap();
        assert!(!apply(true).has_failures());
        let mut edited = generated.to_vec();
        edited.extend_from_slice(b"hi Comment guifg=#123456\n");
        platform.write_preserving_symlinks(&new, &edited).unwrap();
        unhook();
        assert_eq!(platform.read_bytes(&new).unwrap().unwrap(), edited);
        assert_eq!(
            platform.read_bytes(&old).unwrap().unwrap(),
            b"let g:colors_name = 'personal'\n"
        );
        assert!(!apply(true).has_failures());
        let writable = std::fs::metadata(&new).unwrap().permissions();
        let mut read_only = writable.clone();
        read_only.set_readonly(true);
        std::fs::set_permissions(&new, read_only).unwrap();
        let delayed = unhook();
        assert!(delayed
            .targets
            .iter()
            .any(|r| r.target == new && r.status == TargetStatus::RenderOnly));
        std::fs::set_permissions(&new, writable).unwrap();
        unhook();
        assert!(!platform.exists(&new));
    }

    #[test]
    fn windows_vim_rechecks_ownership_after_the_uninstall_snapshot() {
        let dir = tempfile::tempdir().unwrap();
        let platform = MockPlatform::new(dir.path());
        let manager = TransactionManager::new(&platform, AdapterRegistry::standard());
        let target = dir.path().join("kiseki.vim");
        let installed = b"previously installed bytes";
        platform
            .write_preserving_symlinks(&target, installed)
            .unwrap();
        let mut plan = AdapterPlan::new("vim");
        plan.push(FileOperation::RemoveInstalledVimColors {
            target: target.clone(),
            sha256: sha256_hex(installed),
        });
        let state = initial_state(&platform);
        let manifest = journal::build_manifest(
            &platform,
            platform.paths(),
            "race",
            &journal::ManifestContext {
                command: "uninstall",
                theme: state.active_theme.as_str(),
                profile: state.rendering.profile,
                render_only: true,
                durability: Durability::Batch,
                state_before: &state,
                state_after: &state,
            },
            std::slice::from_ref(&plan),
        )
        .unwrap();
        let snapshot = &manifest.entries[0];
        let remove = || {
            manager
                .apply_host(&plan.operations[0], Durability::Batch, Some(snapshot))
                .unwrap()
        };

        platform
            .write_preserving_symlinks(&target, b"new user bytes")
            .unwrap();
        assert!(matches!(remove(), HostApply::Skipped(_)));
        assert_eq!(
            platform.read_bytes(&target).unwrap().unwrap(),
            b"new user bytes"
        );

        #[cfg(unix)]
        {
            // The replacement can be a user's link even when its target has identical bytes.
            let backing = dir.path().join("shared.vim");
            platform
                .write_preserving_symlinks(&backing, installed)
                .unwrap();
            platform.remove_file(&target).unwrap();
            std::os::unix::fs::symlink(&backing, &target).unwrap();
            assert!(matches!(remove(), HostApply::Skipped(_)));
            assert_eq!(std::fs::read_link(&target).unwrap(), backing);
        }
    }

    #[test]
    fn fail_fast_validation_writes_nothing() {
        let fixture = fixture();
        let mut output = compiled(fixture.platform.paths().config_dir());
        output
            .artifacts
            .insert(
                kiseki_compiler::artifact_names::GHOSTTY_CONF,
                "shell-integration-features = no-cursor\n",
            )
            .unwrap();
        let theme = theme();
        let env = EnvContext::local();
        let state = initial_state(&fixture.platform);
        let manager = TransactionManager::new(&fixture.platform, AdapterRegistry::milestone1());
        let error = manager
            .apply(request(
                &theme,
                &output.artifacts,
                state.clone(),
                state,
                &env,
                TransactionOptions::default(),
            ))
            .unwrap_err();
        assert!(error.to_string().contains("failed validation"), "{error}");
        assert!(!fixture
            .platform
            .exists(&fixture.platform.paths().generated("ghostty.conf")));
        assert!(!fixture
            .platform
            .exists(&fixture.platform.paths().journal_dir()));
        assert_eq!(
            fixture
                .platform
                .read_to_string(&fixture.zshrc)
                .unwrap()
                .unwrap(),
            "# user zshrc\nexport FOO=1\n"
        );
    }

    #[test]
    fn dry_run_writes_nothing() {
        let fixture = fixture();
        let output = compiled(fixture.platform.paths().config_dir());
        let theme = theme();
        let env = EnvContext::local();
        let before = initial_state(&fixture.platform);
        let manager = TransactionManager::new(&fixture.platform, AdapterRegistry::milestone1());
        let report = manager
            .apply(request(
                &theme,
                &output.artifacts,
                before.clone(),
                before.clone(),
                &env,
                TransactionOptions {
                    dry_run: true,
                    ..TransactionOptions::default()
                },
            ))
            .unwrap();
        assert!(report.dry_run);
        assert!(report
            .targets
            .iter()
            .all(|target| target.status == TargetStatus::DryRun));
        assert!(!fixture
            .platform
            .exists(&fixture.platform.paths().generated("env.zsh")));
        assert!(!fixture.platform.exists(&before_gen_path(&fixture.platform)));
        assert!(!fixture
            .platform
            .exists(&fixture.platform.paths().journal_dir()));
        // Not even `<config>/` (created by the lock) may appear.
        assert!(
            !fixture
                .platform
                .exists(fixture.platform.paths().config_dir()),
            "a dry run must not create the config directory"
        );
        assert!(!fixture
            .platform
            .read_to_string(&fixture.zshrc)
            .unwrap()
            .unwrap()
            .contains("kiseki"));
    }

    #[test]
    fn dry_run_unhooks_do_not_create_the_config_directory() {
        let fixture = fixture();
        let state = initial_state(&fixture.platform);
        let manager = TransactionManager::new(&fixture.platform, AdapterRegistry::milestone1());
        let report = manager
            .apply_unhooks(&state, Vec::new(), "uninstall", true)
            .unwrap();
        assert!(report.dry_run);
        assert!(!fixture
            .platform
            .exists(fixture.platform.paths().config_dir()));
        assert!(!fixture
            .platform
            .exists(&fixture.platform.paths().lock_file()));
    }

    fn before_gen_path(platform: &MockPlatform) -> PathBuf {
        platform.paths().gen_file()
    }

    #[test]
    fn render_only_never_touches_host_files() {
        let fixture = fixture();
        let output = compiled(fixture.platform.paths().config_dir());
        let theme = theme();
        let env = EnvContext::local();
        let state = initial_state(&fixture.platform);
        let manager = TransactionManager::new(&fixture.platform, AdapterRegistry::milestone1());
        let report = manager
            .apply(request(
                &theme,
                &output.artifacts,
                state.clone(),
                state,
                &env,
                TransactionOptions {
                    render_only: true,
                    ..TransactionOptions::default()
                },
            ))
            .unwrap();
        assert!(report.render_only);
        // Render-only schedules no host operations at all.
        assert_eq!(
            report
                .targets
                .iter()
                .filter(|target| target.target == fixture.zshrc)
                .count(),
            0
        );
        assert_eq!(
            fixture
                .platform
                .read_to_string(&fixture.zshrc)
                .unwrap()
                .unwrap(),
            "# user zshrc\nexport FOO=1\n"
        );
        assert!(fixture.platform.exists(
            &fixture
                .platform
                .paths()
                .generated(kiseki_compiler::artifact_names::ENV_ZSH)
        ));
    }

    #[test]
    fn one_failing_target_does_not_block_the_others() {
        let fixture = fixture();
        // Invalid UTF-8 passes detection (a regular writable file) but fails
        // when the adapter tries to read it, which is exactly the per-target
        // failure isolation path.
        std::fs::write(&fixture.zshrc, b"\xFF\xFE not utf-8\n").unwrap();

        let output = compiled(fixture.platform.paths().config_dir());
        let theme = theme();
        let env = EnvContext::local();
        let state = initial_state(&fixture.platform);
        let manager = TransactionManager::new(&fixture.platform, AdapterRegistry::milestone1());
        let report = manager
            .apply(request(
                &theme,
                &output.artifacts,
                state.clone(),
                state,
                &env,
                TransactionOptions::default(),
            ))
            .unwrap();

        let zsh = report
            .targets
            .iter()
            .find(|target| target.target == fixture.zshrc)
            .unwrap();
        assert!(matches!(
            zsh.status,
            TargetStatus::RolledBack | TargetStatus::Failed
        ));
        let ghostty = report
            .targets
            .iter()
            .find(|target| target.target == fixture.ghostty_config)
            .unwrap();
        assert_eq!(ghostty.status, TargetStatus::Applied);
        assert!(fixture
            .platform
            .read_to_string(&fixture.ghostty_config)
            .unwrap()
            .unwrap()
            .contains("config-file = ?"));
        assert_eq!(
            State::read_gen(&fixture.platform, fixture.platform.paths()).unwrap(),
            Some(report.state.generation)
        );
    }

    #[test]
    fn rollback_restores_every_backup_and_the_state() {
        let fixture = fixture();
        let output = compiled(fixture.platform.paths().config_dir());
        let theme = theme();
        let env = EnvContext::local();
        let state_before = initial_state(&fixture.platform);
        let mut state_after = state_before.clone();
        state_after.rendering.profile = RenderingProfile::Eco;
        let manager = TransactionManager::new(&fixture.platform, AdapterRegistry::milestone1());
        let report = manager
            .apply(request(
                &theme,
                &output.artifacts,
                state_before.clone(),
                state_after,
                &env,
                TransactionOptions::default(),
            ))
            .unwrap();
        let applied_generation = report.state.generation;

        let rollback = manager.rollback(&report.tx_id).unwrap();
        // Content is restored, but the generation stays strictly monotonic so
        // shell hooks always reload `env.*`.
        assert_eq!(rollback.state.active_theme, state_before.active_theme);
        assert_eq!(
            rollback.state.rendering.profile,
            state_before.rendering.profile
        );
        assert!(
            rollback.state.generation > applied_generation,
            "{}",
            rollback.state.generation
        );
        assert_eq!(
            fixture
                .platform
                .read_to_string(&fixture.zshrc)
                .unwrap()
                .unwrap(),
            "# user zshrc\nexport FOO=1\n"
        );
        assert_eq!(
            fixture
                .platform
                .read_to_string(&fixture.ghostty_config)
                .unwrap()
                .unwrap(),
            "# user ghostty\nfont-size = 12\n"
        );
        assert_eq!(
            State::read_gen(&fixture.platform, fixture.platform.paths()).unwrap(),
            Some(rollback.state.generation)
        );
        assert!(rollback.restored.iter().any(|path| path == &fixture.zshrc));
    }

    #[test]
    fn rollback_generation_is_greater_than_a_newer_on_disk_generation() {
        let fixture = fixture();
        let output = compiled(fixture.platform.paths().config_dir());
        let theme = theme();
        let env = EnvContext::local();
        let state = initial_state(&fixture.platform);
        let manager = TransactionManager::new(&fixture.platform, AdapterRegistry::milestone1());
        let first = manager
            .apply(request(
                &theme,
                &output.artifacts,
                state.clone(),
                state.clone(),
                &env,
                TransactionOptions::default(),
            ))
            .unwrap();
        let second = manager
            .apply(request(
                &theme,
                &output.artifacts,
                first.state.clone(),
                first.state.clone(),
                &env,
                TransactionOptions::default(),
            ))
            .unwrap();
        // Rolling back the *first* journal must still jump ahead of the newer
        // disk generation instead of rewinding it.
        let rollback = manager.rollback(&first.tx_id).unwrap();
        assert!(rollback.state.generation > second.state.generation);
        assert_eq!(
            State::read_gen(&fixture.platform, fixture.platform.paths()).unwrap(),
            Some(rollback.state.generation)
        );
    }

    #[test]
    fn generation_never_goes_backwards_when_state_before_is_stale() {
        let fixture = fixture();
        let output = compiled(fixture.platform.paths().config_dir());
        let theme = theme();
        let env = EnvContext::local();
        let manager = TransactionManager::new(&fixture.platform, AdapterRegistry::milestone1());
        let mut stale = initial_state(&fixture.platform);
        stale.generation = 98;
        stale
            .save(&fixture.platform, fixture.platform.paths())
            .unwrap();
        stale
            .write_gen(&fixture.platform, fixture.platform.paths())
            .unwrap();
        // A caller that assembled `state_after` from an older snapshot.
        let mut state_after = initial_state(&fixture.platform);
        state_after.generation = 3;
        let report = manager
            .apply(request(
                &theme,
                &output.artifacts,
                initial_state(&fixture.platform),
                state_after,
                &env,
                TransactionOptions::default(),
            ))
            .unwrap();
        assert_eq!(report.state.generation, 99);
        assert_eq!(
            State::read_gen(&fixture.platform, fixture.platform.paths()).unwrap(),
            Some(99)
        );
    }

    #[test]
    fn render_only_never_reloads_an_adapter() {
        let fixture = fixture();
        let output = compiled(fixture.platform.paths().config_dir());
        let theme = theme();
        let env = EnvContext::local();
        let state = initial_state(&fixture.platform);
        let manager = TransactionManager::new(&fixture.platform, AdapterRegistry::milestone1());
        let report = manager
            .apply(request(
                &theme,
                &output.artifacts,
                state.clone(),
                state,
                &env,
                TransactionOptions {
                    render_only: true,
                    ..TransactionOptions::default()
                },
            ))
            .unwrap();
        assert!(report.reload.is_empty(), "{:?}", report.reload);
        assert!(fixture.platform.commands().is_empty());
    }

    #[test]
    fn an_empty_authoritative_allow_list_runs_zero_adapters() {
        let fixture = fixture();
        let output = compiled(fixture.platform.paths().config_dir());
        let theme = theme();
        let env = EnvContext::local();
        let state = initial_state(&fixture.platform);
        let manager = TransactionManager::new(&fixture.platform, AdapterRegistry::milestone1());
        let report = manager
            .apply(request(
                &theme,
                &output.artifacts,
                state.clone(),
                state,
                &env,
                TransactionOptions {
                    only: Vec::new(),
                    explicit_only: true,
                    ..TransactionOptions::default()
                },
            ))
            .unwrap();
        // Only the generated artefacts are written; no host file is touched.
        assert!(report
            .targets
            .iter()
            .all(|target| target.adapter == "generated"));
        assert_eq!(
            fixture
                .platform
                .read_to_string(&fixture.zshrc)
                .unwrap()
                .unwrap(),
            "# user zshrc\nexport FOO=1\n"
        );
        assert!(!fixture
            .platform
            .read_to_string(&fixture.ghostty_config)
            .unwrap()
            .unwrap()
            .contains("kiseki"));
    }

    #[test]
    fn windows_terminal_baseline_is_scoped_and_retired() {
        let fixture = fixture();
        let settings = fixture._dir.path().join("wt-settings.json");
        fixture
            .platform
            .write_preserving_symlinks(
                &settings,
                b"{\n  // user comment\n  \"profiles\": { \"defaults\": { \"font\": { \"face\": \"Cascadia Code\" } }, \"list\": [] }\n}\n",
            )
            .unwrap();
        fixture
            .platform
            .set_env("KISEKI_WT_SETTINGS", &settings.to_string_lossy());
        let output = compiled(fixture.platform.paths().config_dir());
        let theme = theme();
        let env = EnvContext::local();
        let state = initial_state(&fixture.platform);
        let manager = TransactionManager::new(&fixture.platform, AdapterRegistry::milestone1());
        let baseline = fixture
            .platform
            .paths()
            .journal_dir()
            .join("wt-baseline.json");

        manager
            .apply(request(
                &theme,
                &output.artifacts,
                state.clone(),
                state.clone(),
                &env,
                TransactionOptions {
                    only: vec!["windows-terminal".to_string()],
                    explicit_only: true,
                    ..TransactionOptions::default()
                },
            ))
            .unwrap();
        let captured = WtBaseline::load(&baseline, &fixture.platform)
            .unwrap()
            .unwrap();
        assert_eq!(captured.source, std::fs::canonicalize(&settings).unwrap());

        // A baseline recorded for a *different* settings file is recaptured.
        let mut stale = captured.clone();
        stale.source = PathBuf::from("/elsewhere/settings.json");
        stale
            .defaults
            .insert("font.face".to_string(), Some(serde_json::json!("Stale")));
        stale.save(&baseline, &fixture.platform).unwrap();
        manager
            .apply(request(
                &theme,
                &output.artifacts,
                state.clone(),
                state.clone(),
                &env,
                TransactionOptions {
                    only: vec!["windows-terminal".to_string()],
                    explicit_only: true,
                    ..TransactionOptions::default()
                },
            ))
            .unwrap();
        let recaptured = WtBaseline::load(&baseline, &fixture.platform)
            .unwrap()
            .unwrap();
        assert_eq!(recaptured.source, std::fs::canonicalize(&settings).unwrap());
        assert_eq!(
            recaptured.defaults.get("font.face"),
            Some(&Some(serde_json::json!("JetBrainsMono Nerd Font")))
        );
    }

    #[test]
    fn restoring_windows_terminal_retires_the_baseline() {
        let fixture = fixture();
        let settings = fixture._dir.path().join("wt-settings.json");
        fixture
            .platform
            .write_preserving_symlinks(
                &settings,
                b"{\n  // user comment\n  \"profiles\": { \"defaults\": { \"font\": { \"face\": \"Cascadia Code\" } }, \"list\": [] }\n}\n",
            )
            .unwrap();
        fixture
            .platform
            .set_env("KISEKI_WT_SETTINGS", &settings.to_string_lossy());
        let output = compiled(fixture.platform.paths().config_dir());
        let theme = theme();
        let env = EnvContext::local();
        let state = initial_state(&fixture.platform);
        let manager = TransactionManager::new(&fixture.platform, AdapterRegistry::milestone1());
        let baseline = fixture
            .platform
            .paths()
            .journal_dir()
            .join("wt-baseline.json");

        manager
            .apply(request(
                &theme,
                &output.artifacts,
                state.clone(),
                state.clone(),
                &env,
                TransactionOptions {
                    only: vec!["windows-terminal".to_string()],
                    explicit_only: true,
                    ..TransactionOptions::default()
                },
            ))
            .unwrap();
        assert!(fixture.platform.exists(&baseline));

        // Restoring retires the baseline so a reinstall captures fresh defaults.
        let mut plans = Vec::new();
        for adapter in AdapterRegistry::milestone1().iter() {
            let detection = adapter.detect(&env, &fixture.platform).unwrap();
            if detection.installed || detection.config_path.is_some() {
                plans.push(
                    adapter
                        .plan_unhook(&detection, fixture.platform.paths())
                        .unwrap(),
                );
            }
        }
        manager
            .apply_unhooks(&state, plans, "uninstall", false)
            .unwrap();
        assert!(!fixture.platform.exists(&baseline));
        let restored = fixture.platform.read_to_string(&settings).unwrap().unwrap();
        assert!(restored.contains("// user comment"), "{restored}");
        assert!(restored.contains("Cascadia Code"), "{restored}");
        assert!(!restored.contains("Kiseki: NERV UNIT-02"), "{restored}");
    }

    #[test]
    fn dry_run_unhooks_write_nothing() {
        let fixture = fixture();
        let output = compiled(fixture.platform.paths().config_dir());
        let theme = theme();
        let env = EnvContext::local();
        let state = initial_state(&fixture.platform);
        let manager = TransactionManager::new(&fixture.platform, AdapterRegistry::milestone1());
        manager
            .apply(request(
                &theme,
                &output.artifacts,
                state.clone(),
                state.clone(),
                &env,
                TransactionOptions::default(),
            ))
            .unwrap();
        let zshrc_before = fixture.platform.read_to_string(&fixture.zshrc).unwrap();
        let ghostty_before = fixture
            .platform
            .read_to_string(&fixture.ghostty_config)
            .unwrap();
        let mut plans = Vec::new();
        for adapter in AdapterRegistry::milestone1().iter() {
            let detection = adapter.detect(&env, &fixture.platform).unwrap();
            if detection.installed || detection.config_path.is_some() {
                plans.push(
                    adapter
                        .plan_unhook(&detection, fixture.platform.paths())
                        .unwrap(),
                );
            }
        }
        let report = manager
            .apply_unhooks(&state, plans, "uninstall", true)
            .unwrap();
        assert!(report.dry_run);
        assert!(report
            .targets
            .iter()
            .all(|target| target.status == TargetStatus::DryRun));
        assert_eq!(
            fixture.platform.read_to_string(&fixture.zshrc).unwrap(),
            zshrc_before
        );
        assert_eq!(
            fixture
                .platform
                .read_to_string(&fixture.ghostty_config)
                .unwrap(),
            ghostty_before
        );
    }

    #[test]
    fn prepare_safe_state_commits_nothing() {
        let fixture = fixture();
        let mut state = initial_state(&fixture.platform);
        state.rendering.profile = RenderingProfile::Ultra;
        state
            .save(&fixture.platform, fixture.platform.paths())
            .unwrap();
        state
            .write_gen(&fixture.platform, fixture.platform.paths())
            .unwrap();
        let manager = TransactionManager::new(&fixture.platform, AdapterRegistry::milestone1());
        manager.prepare_safe_state(&mut state).unwrap();
        assert_eq!(state.rendering.profile, RenderingProfile::Static);
        // Nothing was written: the previous document is still authoritative.
        let loaded = State::load(&fixture.platform, fixture.platform.paths())
            .unwrap()
            .unwrap();
        assert_eq!(loaded.rendering.profile, RenderingProfile::Ultra);
    }

    #[test]
    fn list_journals_is_newest_first() {
        let fixture = fixture();
        let output = compiled(fixture.platform.paths().config_dir());
        let theme = theme();
        let env = EnvContext::local();
        let state = initial_state(&fixture.platform);
        let manager = TransactionManager::new(&fixture.platform, AdapterRegistry::milestone1());
        let first = manager
            .apply(request(
                &theme,
                &output.artifacts,
                state.clone(),
                state.clone(),
                &env,
                TransactionOptions::default(),
            ))
            .unwrap();
        let second = manager
            .apply(request(
                &theme,
                &output.artifacts,
                state.clone(),
                state,
                &env,
                TransactionOptions::default(),
            ))
            .unwrap();
        let journals = manager.list_journals().unwrap();
        assert_eq!(journals.len(), 2);
        assert_eq!(journals[0].tx_id, second.tx_id);
        assert_eq!(journals[1].tx_id, first.tx_id);
    }

    #[test]
    fn recover_safe_forces_static_and_clears_opacity_override() {
        let fixture = fixture();
        let mut state = initial_state(&fixture.platform);
        state.rendering.profile = RenderingProfile::Ultra;
        state.rendering.bg_opacity_override = Some(0.4);
        state
            .save(&fixture.platform, fixture.platform.paths())
            .unwrap();
        state
            .write_gen(&fixture.platform, fixture.platform.paths())
            .unwrap();

        let manager = TransactionManager::new(&fixture.platform, AdapterRegistry::milestone1());
        manager.recover_safe(&mut state).unwrap();
        assert_eq!(state.rendering.profile, RenderingProfile::Static);
        assert_eq!(state.rendering.bg_opacity_override, None);
        let loaded = State::load(&fixture.platform, fixture.platform.paths())
            .unwrap()
            .unwrap();
        assert_eq!(loaded.rendering.profile, RenderingProfile::Static);
    }

    #[test]
    fn symlinked_dotfiles_are_written_through_not_replaced() {
        let dir = tempfile::tempdir().unwrap();
        let platform = MockPlatform::new(dir.path());
        let target = dir.path().join("dotfiles").join("zshrc");
        platform.create_dir_all(target.parent().unwrap()).unwrap();
        platform
            .write_preserving_symlinks(&target, b"# dotfiles zshrc\n")
            .unwrap();
        let link = dir.path().join(".zshrc");
        #[cfg(unix)]
        std::os::unix::fs::symlink(&target, &link).unwrap();
        #[cfg(windows)]
        match std::os::windows::fs::symlink_file(&target, &link) {
            Ok(()) => {}
            Err(error) if error.raw_os_error() == Some(1314) => return,
            Err(error) => panic!("symlink_file failed: {error}"),
        }
        platform.set_env("KISEKI_ZSHRC", &link.to_string_lossy());

        let output = compiled(platform.paths().config_dir());
        let theme = theme();
        let env = EnvContext::local();
        let state = initial_state(&platform);
        let manager = TransactionManager::new(&platform, AdapterRegistry::milestone1());
        manager
            .apply(request(
                &theme,
                &output.artifacts,
                state.clone(),
                state,
                &env,
                TransactionOptions {
                    only: vec!["zsh".to_string()],
                    ..TransactionOptions::default()
                },
            ))
            .unwrap();

        assert!(std::fs::symlink_metadata(&link)
            .unwrap()
            .file_type()
            .is_symlink());
        assert!(platform
            .read_to_string(&target)
            .unwrap()
            .unwrap()
            .contains("kiseki"));
    }

    #[test]
    fn rollback_repairs_a_corrupt_state_file() {
        let fixture = fixture();
        let output = compiled(fixture.platform.paths().config_dir());
        let theme = theme();
        let env = EnvContext::local();
        let state = initial_state(&fixture.platform);
        let manager = TransactionManager::new(&fixture.platform, AdapterRegistry::milestone1());
        let report = manager
            .apply(request(
                &theme,
                &output.artifacts,
                state.clone(),
                state,
                &env,
                TransactionOptions::default(),
            ))
            .unwrap();

        // A corrupt document is precisely what a rollback must survive.
        fixture
            .platform
            .write_preserving_symlinks(&fixture.platform.paths().state_file(), b"{ not json")
            .unwrap();
        let rollback = manager.rollback(&report.tx_id).unwrap();
        assert!(rollback.state.generation > report.state.generation);
        let loaded = State::load(&fixture.platform, fixture.platform.paths())
            .unwrap()
            .expect("rollback must rewrite state.json");
        assert_eq!(loaded.generation, rollback.state.generation);
        assert_eq!(
            State::read_gen(&fixture.platform, fixture.platform.paths()).unwrap(),
            Some(rollback.state.generation)
        );
    }

    #[test]
    fn latest_journal_state_is_read_only() {
        let fixture = fixture();
        let output = compiled(fixture.platform.paths().config_dir());
        let theme = theme();
        let env = EnvContext::local();
        let state_before = initial_state(&fixture.platform);
        let mut state_after = state_before.clone();
        state_after.rendering.bg_opacity_override = Some(0.42);
        let manager = TransactionManager::new(&fixture.platform, AdapterRegistry::milestone1());
        let report = manager
            .apply(request(
                &theme,
                &output.artifacts,
                state_before.clone(),
                state_after,
                &env,
                TransactionOptions::default(),
            ))
            .unwrap();
        let state_path = fixture.platform.paths().state_file();
        let before = fixture.platform.read_bytes(&state_path).unwrap();
        let recovered = manager
            .latest_journal_state()
            .unwrap()
            .expect("a journal exists");
        assert_eq!(recovered.active_theme, state_before.active_theme);
        assert_eq!(recovered.rendering.bg_opacity_override, None);
        assert_eq!(recovered.generation, state_before.generation);
        // Reading the journal never rewrites state.json.
        assert_eq!(fixture.platform.read_bytes(&state_path).unwrap(), before);
        assert_eq!(recovered.generation, report.state.generation - 1);
    }

    #[test]
    fn read_only_generated_artifacts_fail_instead_of_rendering_only() {
        let fixture = fixture();
        let output = compiled(fixture.platform.paths().config_dir());
        let generated = fixture
            .platform
            .paths()
            .generated(kiseki_compiler::artifact_names::GHOSTTY_CONF);
        fixture
            .platform
            .create_dir_all(generated.parent().unwrap())
            .unwrap();
        fixture
            .platform
            .write_preserving_symlinks(&generated, b"# old\n")
            .unwrap();
        let mut permissions = std::fs::metadata(&generated).unwrap().permissions();
        permissions.set_readonly(true);
        std::fs::set_permissions(&generated, permissions).unwrap();

        let theme = theme();
        let env = EnvContext::local();
        let state = initial_state(&fixture.platform);
        let manager = TransactionManager::new(&fixture.platform, AdapterRegistry::milestone1());
        let report = manager
            .apply(request(
                &theme,
                &output.artifacts,
                state.clone(),
                state,
                &env,
                TransactionOptions {
                    only: vec!["ghostty".to_string()],
                    explicit_only: true,
                    ..TransactionOptions::default()
                },
            ))
            .unwrap();
        let target = report
            .targets
            .iter()
            .find(|target| target.target == generated)
            .expect("the generated ghostty.conf is planned");
        assert!(
            matches!(
                target.status,
                TargetStatus::Failed | TargetStatus::RolledBack
            ),
            "{:?}",
            target.status
        );
    }

    #[test]
    fn windows_terminal_baseline_records_a_canonical_source() {
        let fixture = fixture();
        let real = fixture._dir.path().join("real-settings.json");
        fixture
            .platform
            .write_preserving_symlinks(
                &real,
                b"{\n  \"profiles\": { \"defaults\": { \"font\": { \"face\": \"Cascadia Code\" } }, \"list\": [] }\n}\n",
            )
            .unwrap();
        let link = fixture._dir.path().join("linked-settings.json");
        #[cfg(unix)]
        std::os::unix::fs::symlink(&real, &link).unwrap();
        #[cfg(windows)]
        match std::os::windows::fs::symlink_file(&real, &link) {
            Ok(()) => {}
            Err(error) if error.raw_os_error() == Some(1314) => return,
            Err(error) => panic!("symlink_file failed: {error}"),
        }
        fixture
            .platform
            .set_env("KISEKI_WT_SETTINGS", &link.to_string_lossy());
        let output = compiled(fixture.platform.paths().config_dir());
        let theme = theme();
        let env = EnvContext::local();
        let state = initial_state(&fixture.platform);
        let manager = TransactionManager::new(&fixture.platform, AdapterRegistry::milestone1());
        manager
            .apply(request(
                &theme,
                &output.artifacts,
                state.clone(),
                state,
                &env,
                TransactionOptions {
                    only: vec!["windows-terminal".to_string()],
                    explicit_only: true,
                    ..TransactionOptions::default()
                },
            ))
            .unwrap();
        let baseline = fixture
            .platform
            .paths()
            .journal_dir()
            .join("wt-baseline.json");
        let captured = WtBaseline::load(&baseline, &fixture.platform)
            .unwrap()
            .expect("a baseline was captured");
        assert_eq!(captured.source, std::fs::canonicalize(&real).unwrap());
        // The real target (not the symlink spelling) received the patch.
        let patched = fixture.platform.read_to_string(&real).unwrap().unwrap();
        assert!(patched.contains("Kiseki: NERV UNIT-02"), "{patched}");
    }

    #[test]
    fn sha256_helper_matches_known_value() {
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn apply_respects_state_gen_floor_when_state_json_is_corrupt() {
        let fixture = fixture();
        let paths = fixture.platform.paths().clone();
        fixture
            .platform
            .write_preserving_symlinks(&paths.state_file(), b"{ corrupt")
            .unwrap();
        fixture
            .platform
            .write_preserving_symlinks(&paths.gen_file(), b"12\n")
            .unwrap();

        let output = compiled(paths.config_dir());
        let theme = theme();
        let env = EnvContext::local();
        let mut stale = initial_state(&fixture.platform);
        stale.generation = 8;
        let manager = TransactionManager::new(&fixture.platform, AdapterRegistry::milestone1());
        let report = manager
            .apply(request(
                &theme,
                &output.artifacts,
                stale.clone(),
                stale,
                &env,
                TransactionOptions {
                    render_only: true,
                    ..TransactionOptions::default()
                },
            ))
            .unwrap();
        assert_eq!(report.state.generation, 13);
    }

    #[cfg(unix)]
    #[test]
    fn require_all_targets_skips_state_commit_when_generated_target_is_read_only() {
        use std::os::unix::fs::PermissionsExt;

        let fixture = fixture();
        let paths = fixture.platform.paths().clone();
        let output = compiled(paths.config_dir());
        let theme = theme();
        let env = EnvContext::local();
        let mut before = initial_state(&fixture.platform);
        before.rendering.profile = RenderingProfile::Ultra;
        let manager = TransactionManager::new(&fixture.platform, AdapterRegistry::milestone1());
        let first = manager
            .apply(request(
                &theme,
                &output.artifacts,
                before.clone(),
                before,
                &env,
                TransactionOptions {
                    render_only: true,
                    ..TransactionOptions::default()
                },
            ))
            .unwrap();
        assert_eq!(first.state.rendering.profile, RenderingProfile::Ultra);

        let ghostty_gen = paths.generated_dir().join("ghostty.conf");
        std::fs::set_permissions(&ghostty_gen, std::fs::Permissions::from_mode(0o444)).unwrap();

        let safe_theme = ResolvedTheme::from_pack(&pack(), RenderingProfile::Static);
        let safe = compile(&CompileInput::new(
            &safe_theme,
            CompileOptions::new(paths.config_dir(), "/data/themes/nerv-eva"),
        ))
        .unwrap();
        let mut after = first.state.clone();
        after.rendering.profile = RenderingProfile::Static;
        let report = manager
            .apply(request(
                &safe_theme,
                &safe.artifacts,
                first.state.clone(),
                after,
                &env,
                TransactionOptions {
                    render_only: true,
                    require_all_targets: true,
                    ..TransactionOptions::default()
                },
            ))
            .unwrap();
        std::fs::set_permissions(&ghostty_gen, std::fs::Permissions::from_mode(0o644)).unwrap();

        // The dynamic config is still live. Do not commit `static` to state.json.
        assert!(report
            .targets
            .iter()
            .any(|target| target.target == ghostty_gen && target.status.is_failure()));
        assert!(std::fs::read_to_string(&ghostty_gen)
            .unwrap()
            .contains("custom-shader"));
        let on_disk = State::load(&fixture.platform, &paths).unwrap().unwrap();
        assert_eq!(on_disk.rendering.profile, RenderingProfile::Ultra);
        assert_eq!(on_disk.generation, first.state.generation);
    }

    #[cfg(unix)]
    #[test]
    fn rollback_errors_when_host_target_became_read_only() {
        use std::os::unix::fs::PermissionsExt;

        let fixture = fixture();
        let paths = fixture.platform.paths().clone();
        let host = fixture._dir.path().join("ghostty-config");
        fixture
            .platform
            .write_preserving_symlinks(&host, b"# user config\n")
            .unwrap();
        fixture
            .platform
            .set_env("KISEKI_GHOSTTY_CONFIG", &host.to_string_lossy());

        let output = compiled(paths.config_dir());
        let theme = theme();
        let env = EnvContext::local();
        let state = initial_state(&fixture.platform);
        let manager = TransactionManager::new(&fixture.platform, AdapterRegistry::milestone1());
        let first = manager
            .apply(request(
                &theme,
                &output.artifacts,
                state.clone(),
                state,
                &env,
                TransactionOptions {
                    only: vec!["ghostty".to_string()],
                    explicit_only: true,
                    ..TransactionOptions::default()
                },
            ))
            .unwrap();

        std::fs::set_permissions(&host, std::fs::Permissions::from_mode(0o444)).unwrap();
        let result = manager.rollback(&first.tx_id);
        std::fs::set_permissions(&host, std::fs::Permissions::from_mode(0o644)).unwrap();
        assert!(
            result.is_err(),
            "read-only host cannot silently count as restored"
        );
    }

    fn kyoto_pack() -> ThemePack {
        ThemePack {
            manifest: serde_json::from_str(include_str!(
                "../../../themes/kyoto-sakura/manifest.json"
            ))
            .unwrap(),
            tokens: serde_json::from_str(include_str!("../../../themes/kyoto-sakura/tokens.json"))
                .unwrap(),
        }
    }

    fn kyoto_compiled(config_dir: &Path) -> (ResolvedTheme, kiseki_compiler::CompileOutput) {
        let resolved = ResolvedTheme::from_pack(&kyoto_pack(), RenderingProfile::Balanced);
        let glsl = include_str!("../../../themes/kyoto-sakura/shaders/live.glsl");
        let hlsl = include_str!("../../../themes/kyoto-sakura/shaders/live.hlsl");
        let output = compile(
            &CompileInput::new(
                &resolved,
                CompileOptions::new(config_dir, "/data/themes/kyoto-sakura")
                    .with_font_families(vec!["JetBrainsMono Nerd Font".to_string()]),
            )
            .with_glsl(Some(glsl))
            .with_hlsl(Some(hlsl)),
        )
        .unwrap();
        (resolved, output)
    }

    #[test]
    fn batch_durability_reduces_syncs_and_skips_unchanged_host_writes() {
        let fixture = fixture();
        let paths = fixture.platform.paths().clone();
        let nerv_output = compiled(paths.config_dir());
        let nerv = theme();
        let (kyoto, kyoto_output) = kyoto_compiled(paths.config_dir());
        let env = EnvContext::local();
        let state = initial_state(&fixture.platform);
        let manager = TransactionManager::new(&fixture.platform, AdapterRegistry::milestone1());

        // First apply mounts host files.
        let first = manager
            .apply(request(
                &nerv,
                &nerv_output.artifacts,
                state.clone(),
                state,
                &env,
                TransactionOptions {
                    durability: Durability::Batch,
                    ..TransactionOptions::default()
                },
            ))
            .unwrap();

        // Steady-state switch under Full durability.
        let mut kyoto_state = first.state.clone();
        kyoto_state.active_theme = kyoto.id.clone();
        fixture.platform.reset_sync_stats();
        let second = manager
            .apply(request(
                &kyoto,
                &kyoto_output.artifacts,
                first.state.clone(),
                kyoto_state,
                &env,
                TransactionOptions {
                    durability: Durability::Full,
                    ..TransactionOptions::default()
                },
            ))
            .unwrap();
        let full_stats = fixture.platform.sync_stats();

        // Steady-state switch under Batch durability.
        let mut nerv_state = second.state.clone();
        nerv_state.active_theme = nerv.id.clone();
        fixture.platform.reset_sync_stats();
        let third = manager
            .apply(request(
                &nerv,
                &nerv_output.artifacts,
                second.state.clone(),
                nerv_state,
                &env,
                TransactionOptions {
                    durability: Durability::Batch,
                    ..TransactionOptions::default()
                },
            ))
            .unwrap();
        let batch_stats = fixture.platform.sync_stats();

        assert!(
            full_stats.full_writes >= 20,
            "expected many full_writes in Full mode, got {full_stats:?}"
        );
        assert_eq!(batch_stats.full_writes, 0, "unchanged hosts must not fsync");
        assert_eq!(
            batch_stats.file_only_writes, 1,
            "only state.json uses FileOnly"
        );
        let distinct_artifact_dirs: std::collections::BTreeSet<&str> = nerv_output
            .artifacts
            .paths()
            .into_iter()
            .map(|path| path.rsplit_once('/').map_or("", |(dir, _)| dir))
            .collect();
        let max_dir_syncs = distinct_artifact_dirs.len() + 3;
        assert!(
            batch_stats.dir_syncs <= max_dir_syncs,
            "expected batched dir syncs <= {max_dir_syncs} (one per generated dir + state/journal), got {batch_stats:?}"
        );
        assert!(
            batch_stats.dir_syncs < full_stats.full_writes / 2,
            "batch durability must substantially reduce syncs: batch={batch_stats:?}, full={full_stats:?}"
        );

        // Steady-state switch under Durability::None issues zero fsyncs.
        let mut kyoto_state2 = third.state.clone();
        kyoto_state2.active_theme = kyoto.id.clone();
        fixture.platform.reset_sync_stats();
        manager
            .apply(request(
                &kyoto,
                &kyoto_output.artifacts,
                third.state,
                kyoto_state2,
                &env,
                TransactionOptions {
                    durability: Durability::None,
                    ..TransactionOptions::default()
                },
            ))
            .unwrap();
        let none_stats = fixture.platform.sync_stats();
        assert_eq!(none_stats.full_writes, 0);
        assert_eq!(none_stats.file_only_writes, 0);
        assert_eq!(none_stats.dir_syncs, 0);
    }

    #[test]
    fn generated_write_skips_unchanged_payload() {
        let fixture = fixture();
        let manager = TransactionManager::new(&fixture.platform, AdapterRegistry::milestone1());
        let operation = FileOperation::WriteGenerated {
            relative: kiseki_compiler::ArtifactPath::new("adapters/unchanged.txt").unwrap(),
            content: "same bytes".to_string(),
        };

        let (first, first_notes) = manager.apply_generated(&operation, SyncMode::AtomicNoSync);
        assert_eq!(first, TargetStatus::Applied);
        assert!(first_notes.is_empty());

        let (second, second_notes) = manager.apply_generated(&operation, SyncMode::AtomicNoSync);
        assert_eq!(second, TargetStatus::Skipped);
        assert_eq!(second_notes, vec!["unchanged".to_string()]);
    }

    #[test]
    fn batch_rollback_restores_generated_artifacts_from_recompiled_state() {
        let fixture = fixture();
        let paths = fixture.platform.paths().clone();
        let nerv_output = compiled(paths.config_dir());
        let nerv = theme();
        let (kyoto, kyoto_output) = kyoto_compiled(paths.config_dir());
        let env = EnvContext::local();
        let state = initial_state(&fixture.platform);
        let manager = TransactionManager::new(&fixture.platform, AdapterRegistry::milestone1());

        let first = manager
            .apply(request(
                &nerv,
                &nerv_output.artifacts,
                state.clone(),
                state,
                &env,
                TransactionOptions::default(),
            ))
            .unwrap();
        let expected_ghostty = fixture
            .platform
            .read_to_string(&paths.generated("ghostty.conf"))
            .unwrap()
            .unwrap();
        let expected_glsl = fixture
            .platform
            .read_to_string(&paths.generated("shaders/active.glsl"))
            .unwrap()
            .unwrap();

        let mut after = first.state.clone();
        after.active_theme = kyoto.id.clone();
        let second = manager
            .apply(request(
                &kyoto,
                &kyoto_output.artifacts,
                first.state.clone(),
                after,
                &env,
                TransactionOptions::default(),
            ))
            .unwrap();
        let manifest = manager.read_journal(&second.tx_id).unwrap();
        let gen_entry = manifest
            .entries
            .iter()
            .find(|entry| entry.target == paths.generated("ghostty.conf"))
            .unwrap();
        assert!(gen_entry.regenerable);
        assert!(gen_entry.existed);
        assert!(gen_entry.backup.is_none());
        assert_ne!(
            fixture
                .platform
                .read_to_string(&paths.generated("ghostty.conf"))
                .unwrap()
                .unwrap(),
            expected_ghostty
        );

        let rollback = manager
            .rollback_with_artifacts(&second.tx_id, Some(&nerv_output.artifacts))
            .unwrap();
        assert_eq!(rollback.state.active_theme, nerv.id);
        assert!(rollback
            .restored
            .iter()
            .any(|path| path == &paths.generated("ghostty.conf")));
        assert_eq!(
            fixture
                .platform
                .read_to_string(&paths.generated("ghostty.conf"))
                .unwrap()
                .unwrap(),
            expected_ghostty
        );
        assert_eq!(
            fixture
                .platform
                .read_to_string(&paths.generated("shaders/active.glsl"))
                .unwrap()
                .unwrap(),
            expected_glsl
        );
    }

    #[test]
    fn simulated_crash_mid_transaction_recovers_via_rollback_and_recover_safe() {
        let fixture = fixture();
        let paths = fixture.platform.paths().clone();
        let nerv_output = compiled(paths.config_dir());
        let nerv = theme();
        let (kyoto, kyoto_output) = kyoto_compiled(paths.config_dir());
        let env = EnvContext::local();
        let state = initial_state(&fixture.platform);
        let manager = TransactionManager::new(&fixture.platform, AdapterRegistry::milestone1());

        let committed = manager
            .apply(request(
                &nerv,
                &nerv_output.artifacts,
                state.clone(),
                state,
                &env,
                TransactionOptions::default(),
            ))
            .unwrap();
        let nerv_ghostty = fixture
            .platform
            .read_to_string(&paths.generated("ghostty.conf"))
            .unwrap()
            .unwrap();

        // Simulate SIGKILL after Phase 3 manifest write and partial Phase 4 generated overwrite,
        // before Phase 5 state commit.
        let mut crashed_after = committed.state.clone();
        crashed_after.active_theme = kyoto.id.clone();
        let tx_id = journal::next_tx_id(&fixture.platform, &paths).unwrap();
        let mut plan = AdapterPlan::new("generated");
        for (path, content) in kyoto_output.artifacts.iter() {
            plan.push(FileOperation::WriteGenerated {
                relative: path.clone(),
                content: content.clone(),
            });
        }
        let manifest = journal::build_manifest(
            &fixture.platform,
            &paths,
            &tx_id,
            &journal::ManifestContext {
                command: "use kyoto-sakura",
                theme: kyoto.id.as_str(),
                profile: kyoto.profile,
                render_only: false,
                durability: Durability::Batch,
                state_before: &committed.state,
                state_after: &crashed_after,
            },
            &[plan],
        )
        .unwrap();
        journal::write_manifest_with_durability(
            &fixture.platform,
            &paths,
            &manifest,
            Durability::Batch,
        )
        .unwrap();
        fixture
            .platform
            .write_preserving_symlinks_with_sync(
                &paths.generated("ghostty.conf"),
                b"# partial crashed write\n",
                SyncMode::AtomicNoSync,
            )
            .unwrap();

        let rollback = manager
            .rollback_with_artifacts(&tx_id, Some(&nerv_output.artifacts))
            .unwrap();
        assert_eq!(rollback.state.active_theme, nerv.id);
        assert_eq!(
            fixture
                .platform
                .read_to_string(&paths.generated("ghostty.conf"))
                .unwrap()
                .unwrap(),
            nerv_ghostty
        );

        let mut safe_state = rollback.state;
        manager.recover_safe(&mut safe_state).unwrap();
        assert_eq!(safe_state.rendering.profile, RenderingProfile::Static);
        assert_eq!(
            State::load(&fixture.platform, &paths)
                .unwrap()
                .unwrap()
                .rendering
                .profile,
            RenderingProfile::Static
        );
    }

    #[test]
    fn apply_clears_motw_on_written_and_unchanged_powershell_scripts() {
        let fixture = fixture();
        fixture.platform.set_os(kiseki_types::OsKind::Windows);
        fixture.platform.set_env("KISEKI_WHICH_pwsh", "pwsh.exe");
        let profile = fixture._dir.path().join("profile.ps1");
        let env_ps1 = fixture
            .platform
            .paths()
            .generated(kiseki_compiler::artifact_names::ENV_PS1);
        fixture
            .platform
            .write_preserving_symlinks(&profile, b"# existing user profile\n")
            .unwrap();
        fixture.platform.set_motw(&profile, true);
        fixture.platform.set_motw(&env_ps1, true);

        let manager = TransactionManager::new(&fixture.platform, AdapterRegistry::milestone1());
        let theme = theme();
        let compiled = compiled(fixture.platform.paths().config_dir());
        let before = State::new(theme.id.clone(), "now");
        let mut after = before.clone();
        after.bump("now");

        let report = manager
            .apply(ApplyRequest {
                theme: &theme,
                artifacts: &compiled.artifacts,
                state_before: before.clone(),
                state_after: after.clone(),
                env: &EnvContext::local(),
                options: TransactionOptions {
                    allow_create_host_files: true,
                    ..TransactionOptions::default()
                },
            })
            .unwrap();
        assert!(!report.has_failures(), "{:?}", report.targets);
        assert!(!fixture.platform.has_motw(&profile));
        assert!(!fixture.platform.has_motw(&env_ps1));

        // Even when content is unchanged on a subsequent apply, MOTW re-added
        // externally is still cleared from both profile.ps1 and env.ps1.
        fixture.platform.set_motw(&profile, true);
        fixture.platform.set_motw(&env_ps1, true);
        let mut after2 = report.state.clone();
        after2.bump("now");
        let report2 = manager
            .apply(ApplyRequest {
                theme: &theme,
                artifacts: &compiled.artifacts,
                state_before: report.state,
                state_after: after2,
                env: &EnvContext::local(),
                options: TransactionOptions {
                    allow_create_host_files: true,
                    ..TransactionOptions::default()
                },
            })
            .unwrap();
        assert!(!report2.has_failures(), "{:?}", report2.targets);
        assert!(!fixture.platform.has_motw(&profile));
        assert!(!fixture.platform.has_motw(&env_ps1));
    }
}
