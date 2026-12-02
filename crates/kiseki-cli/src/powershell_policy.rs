//! Windows PowerShell Execution Policy assessment and opt-in `CurrentUser`
//! prompt used by `kiseki init` (issue #10).

use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};

use kiseki_platform::powershell::{
    detect_current_edition, probe_execution_policies, profile_matches_edition,
    set_current_user_remote_signed, ExecutionPolicy, ExecutionPolicyScope, PowerShellEdition,
    CURRENT_USER_REMOTE_SIGNED_COMMAND,
};
use kiseki_platform::Platform;
use kiseki_types::{Lang, OsKind};
use serde_json::{json, Value};

use crate::ui::Ui;

/// Policy and MOTW status for one installed Windows PowerShell edition.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PowerShellPolicyFinding {
    pub edition: PowerShellEdition,
    pub effective: ExecutionPolicy,
    pub scope: ExecutionPolicyScope,
    pub gpo_locked: bool,
    pub blocks_local_scripts: bool,
    pub can_fix_current_user: bool,
    pub motw_files: Vec<PathBuf>,
    pub is_current_shell: bool,
}

impl PowerShellPolicyFinding {
    pub fn is_blocked(&self) -> bool {
        self.blocks_local_scripts || !self.motw_files.is_empty()
    }

    pub fn to_json(&self) -> Value {
        json!({
            "edition": self.edition.id(),
            "executable": self.edition.exe_name(),
            "effectivePolicy": self.effective.as_str(),
            "scope": self.scope.as_str(),
            "gpoLocked": self.gpo_locked,
            "blocksLocalScripts": self.blocks_local_scripts,
            "canFixCurrentUser": self.can_fix_current_user,
            "isCurrentShell": self.is_current_shell,
            "motwFiles": self
                .motw_files
                .iter()
                .map(|path| path.display().to_string())
                .collect::<Vec<_>>(),
            "recommendedCommand": self
                .can_fix_current_user
                .then_some(CURRENT_USER_REMOTE_SIGNED_COMMAND),
            "processBypassCommand": self
                .blocks_local_scripts
                .then_some(self.edition.bypass_command()),
        })
    }
}

/// Complete Windows PowerShell loading assessment produced after `kiseki init`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PowerShellPolicyAssessment {
    pub current_edition: Option<PowerShellEdition>,
    pub findings: Vec<PowerShellPolicyFinding>,
}

impl PowerShellPolicyAssessment {
    /// Probes `powershell.exe` and `pwsh.exe` separately on Windows and checks
    /// MOTW (`Zone.Identifier`) on the relevant profile(s) and `generated/env.ps1`.
    pub fn assess(platform: &dyn Platform, pwsh_profiles: &[PathBuf], env_ps1: &Path) -> Self {
        if platform.os() != OsKind::Windows {
            return Self::default();
        }
        let current_edition = detect_current_edition(platform);
        let env_ps1_motw = platform.exists(env_ps1) && platform.has_motw(env_ps1);

        let findings = probe_execution_policies(platform)
            .into_iter()
            .map(|probe| {
                let (effective, scope) = probe.policies.effective_persistent();
                let mut motw_files = Vec::new();
                if probe.policies.blocks_motw_scripts() {
                    for profile in pwsh_profiles {
                        if profile_matches_edition(profile, probe.edition)
                            && platform.exists(profile)
                            && platform.has_motw(profile)
                        {
                            motw_files.push(profile.clone());
                        }
                    }
                    if env_ps1_motw {
                        motw_files.push(env_ps1.to_path_buf());
                    }
                }
                PowerShellPolicyFinding {
                    edition: probe.edition,
                    effective,
                    scope,
                    gpo_locked: probe.policies.is_gpo_locked(),
                    blocks_local_scripts: probe.policies.blocks_local_scripts(),
                    can_fix_current_user: probe.policies.can_fix_with_current_user(),
                    motw_files,
                    is_current_shell: current_edition == Some(probe.edition),
                }
            })
            .collect();

        Self {
            current_edition,
            findings,
        }
    }

    pub fn has_any_issue(&self) -> bool {
        self.findings
            .iter()
            .any(PowerShellPolicyFinding::is_blocked)
    }

    /// True when the active PowerShell session (or every detected PowerShell
    /// edition when launched outside PowerShell) is blocked from loading.
    pub fn current_shell_is_blocked(&self) -> bool {
        if let Some(cur) = self.current_edition {
            if let Some(finding) = self.findings.iter().find(|f| f.edition == cur) {
                return finding.is_blocked();
            }
        }
        !self.findings.is_empty()
            && self
                .findings
                .iter()
                .all(PowerShellPolicyFinding::is_blocked)
    }

    /// Returns the PowerShell editions that should trigger an interactive
    /// opt-in `Set-ExecutionPolicy RemoteSigned -Scope CurrentUser` prompt.
    ///
    /// - When running inside PowerShell 7 that is already `RemoteSigned` with
    ///   no MOTW, returns empty (no prompt).
    /// - When GPO-locked, returns empty (never attempts `Set-ExecutionPolicy`).
    /// - When running inside a fixable blocked edition (e.g. PS 5.1 `Restricted`),
    ///   returns that edition first followed by any other fixable blocked edition.
    pub fn prompt_targets(&self) -> Vec<PowerShellEdition> {
        if let Some(cur) = self.current_edition {
            if let Some(cur_finding) = self.findings.iter().find(|f| f.edition == cur) {
                if !cur_finding.can_fix_current_user {
                    return Vec::new();
                }
                let mut targets = vec![cur];
                for finding in &self.findings {
                    if finding.edition != cur && finding.can_fix_current_user {
                        targets.push(finding.edition);
                    }
                }
                return targets;
            }
        }
        if self.findings.iter().any(|f| !f.is_blocked()) {
            return Vec::new();
        }
        self.findings
            .iter()
            .filter(|f| f.can_fix_current_user)
            .map(|f| f.edition)
            .collect()
    }

    pub fn to_json(&self) -> Vec<Value> {
        self.findings
            .iter()
            .map(PowerShellPolicyFinding::to_json)
            .collect()
    }
}

/// Only explicit `y` / `yes` counts as user consent. Empty / `n` / EOF declines.
pub fn parse_yes_consent(input: &str) -> bool {
    matches!(input.trim().to_ascii_lowercase().as_str(), "y" | "yes")
}

/// Reports Windows PowerShell execution policy / MOTW findings after `kiseki init`
/// and optionally prompts (only when `allow_prompt` is true) before calling
/// `Set-ExecutionPolicy RemoteSigned -Scope CurrentUser`.
pub fn report_and_maybe_fix_after_init<R: BufRead, W: Write>(
    platform: &dyn Platform,
    assessment: &PowerShellPolicyAssessment,
    ui: &Ui,
    render_only: bool,
    allow_prompt: bool,
    input: &mut R,
    prompt_out: &mut W,
) {
    if ui.quiet() || !assessment.has_any_issue() {
        return;
    }
    let lang = ui.lang();
    let current_blocked = assessment.current_shell_is_blocked();

    for finding in &assessment.findings {
        if !finding.is_blocked() {
            continue;
        }
        let edition = finding.edition;
        let wrote_label = if render_only {
            lang.pick(
                "已生成 generated\\env.ps1",
                "generated\\env.ps1 was generated",
            )
        } else {
            lang.pick(
                "Kiseki 标记块已写入 PowerShell Profile",
                "the Kiseki marker block was written to your PowerShell profile",
            )
        };

        if finding.gpo_locked {
            ui.warn(&match lang {
                Lang::Zh => format!(
                    "{} 执行策略被组策略（{}）锁定为 {}：{}，但新开窗口不会加载配置（CurrentUser 策略无法覆盖组策略）。",
                    edition.display_name(),
                    finding.scope.as_str(),
                    finding.effective.as_str(),
                    wrote_label,
                ),
                Lang::En => format!(
                    "{} execution policy is locked to {} by Group Policy ({}): {}, but new windows will not load it (CurrentUser cannot override Group Policy).",
                    edition.display_name(),
                    finding.effective.as_str(),
                    finding.scope.as_str(),
                    wrote_label,
                ),
            });
            ui.info(&match lang {
                Lang::Zh => format!(
                    "进程级解法（不要加 -NoProfile，否则个人 Profile 不会加载）：{}",
                    edition.bypass_command()
                ),
                Lang::En => format!(
                    "Process-level workaround (do NOT add -NoProfile, or your profile will not load): {}",
                    edition.bypass_command()
                ),
            });
        } else if finding.can_fix_current_user {
            if !current_blocked && !finding.is_current_shell {
                ui.info(&match lang {
                    Lang::Zh => format!(
                        "{} 当前执行策略为 {}（来源：{}）；如也会使用 {}，可运行：{}",
                        edition.display_name(),
                        finding.effective.as_str(),
                        finding.scope.as_str(),
                        edition.exe_name(),
                        edition.explicit_set_current_user_command(),
                    ),
                    Lang::En => format!(
                        "{} execution policy is {} (scope: {}); if you also use {}, run: {}",
                        edition.display_name(),
                        finding.effective.as_str(),
                        finding.scope.as_str(),
                        edition.exe_name(),
                        edition.explicit_set_current_user_command(),
                    ),
                });
            } else {
                ui.warn(&match lang {
                    Lang::Zh => format!(
                        "{} 当前执行策略为 {}（来源：{}）：{}，但新开窗口不会加载 Profile 与 env.ps1。",
                        edition.display_name(),
                        finding.effective.as_str(),
                        finding.scope.as_str(),
                        wrote_label,
                    ),
                    Lang::En => format!(
                        "{} execution policy is {} (scope: {}): {}, but new windows will not load your profile or env.ps1.",
                        edition.display_name(),
                        finding.effective.as_str(),
                        finding.scope.as_str(),
                        wrote_label,
                    ),
                });
                ui.code_line(&match lang {
                    Lang::Zh => format!(
                        "仅当前用户生效（无需管理员）：{}",
                        CURRENT_USER_REMOTE_SIGNED_COMMAND
                    ),
                    Lang::En => format!(
                        "CurrentUser only (no admin required): {}",
                        CURRENT_USER_REMOTE_SIGNED_COMMAND
                    ),
                });
            }
        } else if !finding.motw_files.is_empty() {
            let files = finding
                .motw_files
                .iter()
                .map(|p| p.display().to_string())
                .collect::<Vec<_>>()
                .join(", ");
            ui.warn(&match lang {
                Lang::Zh => format!(
                    "{} 执行策略为 RemoteSigned，但以下文件仍带有网络标记（Zone.Identifier），新开窗口不会加载：{}",
                    edition.display_name(),
                    files,
                ),
                Lang::En => format!(
                    "{} execution policy is RemoteSigned, but these files still carry Mark of the Web (Zone.Identifier) and will not load: {}",
                    edition.display_name(),
                    files,
                ),
            });
            ui.code_line(&format!(
                "Unblock-File \"{}\"",
                finding.motw_files[0].display()
            ));
        }
    }

    let targets = assessment.prompt_targets();
    if targets.is_empty() {
        return;
    }

    if !allow_prompt {
        let bypasses = targets
            .iter()
            .map(|edition| edition.bypass_command())
            .collect::<Vec<_>>()
            .join(" / ");
        ui.code_line(&match lang {
            Lang::Zh => format!("或使用进程级命令启动（不要加 -NoProfile）：{bypasses}"),
            Lang::En => format!("Or launch per-process without -NoProfile: {bypasses}"),
        });
        return;
    }

    let target_names = targets
        .iter()
        .map(|edition| edition.exe_name())
        .collect::<Vec<_>>()
        .join(", ");
    let prompt = match lang {
        Lang::Zh => format!(
            "  现在是否为当前用户执行 `{CURRENT_USER_REMOTE_SIGNED_COMMAND}`（{target_names}，仅当前用户，不改系统策略，无需管理员）？[y/N]: "
        ),
        Lang::En => format!(
            "  Run `{CURRENT_USER_REMOTE_SIGNED_COMMAND}` for {target_names} now? (CurrentUser only, no admin required) [y/N]: "
        ),
    };
    let _ = write!(prompt_out, "{prompt}");
    let _ = prompt_out.flush();

    let mut line = String::new();
    let consented = input.read_line(&mut line).is_ok() && parse_yes_consent(&line);
    if !consented {
        let bypass = targets[0].bypass_command();
        ui.info(&match lang {
            Lang::Zh => format!(
                "已跳过修改执行策略。稍后可手动运行 `{CURRENT_USER_REMOTE_SIGNED_COMMAND}`，或使用进程级启动（不要加 -NoProfile）：`{bypass}`"
            ),
            Lang::En => format!(
                "Skipped changing execution policy. Run `{CURRENT_USER_REMOTE_SIGNED_COMMAND}` later, or launch per-process without -NoProfile: `{bypass}`"
            ),
        });
        return;
    }

    for edition in targets {
        match set_current_user_remote_signed(platform, edition) {
            Ok(out) if out.success() => {
                ui.success(&match lang {
                    Lang::Zh => format!(
                        "已为当前用户将 {} 执行策略设为 RemoteSigned；重新打开 PowerShell 窗口后即可自动加载 Kiseki 配置。",
                        edition.display_name(),
                    ),
                    Lang::En => format!(
                        "Set CurrentUser execution policy to RemoteSigned for {}. Reopen PowerShell to load your Kiseki config.",
                        edition.display_name(),
                    ),
                });
            }
            Ok(out) => {
                let detail = out.stderr.trim();
                ui.warn(&match lang {
                    Lang::Zh => format!(
                        "无法更新 {} 执行策略（退出码 {}{}）；请手动运行 `{CURRENT_USER_REMOTE_SIGNED_COMMAND}` 或使用 `{}`（不要加 -NoProfile）。",
                        edition.display_name(),
                        out.status,
                        if detail.is_empty() { String::new() } else { format!(": {detail}") },
                        edition.bypass_command(),
                    ),
                    Lang::En => format!(
                        "Could not update {} execution policy (exit {}{}); run `{CURRENT_USER_REMOTE_SIGNED_COMMAND}` manually or use `{}` (without -NoProfile).",
                        edition.display_name(),
                        out.status,
                        if detail.is_empty() { String::new() } else { format!(": {detail}") },
                        edition.bypass_command(),
                    ),
                });
            }
            Err(error) => {
                ui.warn(&match lang {
                    Lang::Zh => format!(
                        "无法更新 {} 执行策略（{error}）；请手动运行 `{CURRENT_USER_REMOTE_SIGNED_COMMAND}`。",
                        edition.display_name(),
                    ),
                    Lang::En => format!(
                        "Could not update {} execution policy ({error}); run `{CURRENT_USER_REMOTE_SIGNED_COMMAND}` manually.",
                        edition.display_name(),
                    ),
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use kiseki_platform::{CommandOutput, MockPlatform};

    use super::*;

    fn windows_mock() -> (tempfile::TempDir, MockPlatform) {
        let dir = tempfile::tempdir().unwrap();
        let platform = MockPlatform::new(dir.path());
        platform.set_os(OsKind::Windows);
        (dir, platform)
    }

    #[test]
    fn restricted_ps51_prompts_and_runs_current_user_only_after_explicit_yes() {
        let (dir, platform) = windows_mock();
        platform.set_env("KISEKI_WHICH_powershell", "powershell.exe");
        platform.set_env(
            "PSModulePath",
            r"C:\Users\alice\Documents\WindowsPowerShell\Modules",
        );
        platform.set_command_output(
            "powershell.exe",
            CommandOutput::new(
                0,
                "MachinePolicy=Undefined\nUserPolicy=Undefined\nProcess=Undefined\nCurrentUser=Undefined\nLocalMachine=Restricted\nEffective=Restricted\n",
                "",
            ),
        );
        let env_ps1 = dir.path().join("env.ps1");
        let assessment = PowerShellPolicyAssessment::assess(&platform, &[], &env_ps1);
        assert!(assessment.current_shell_is_blocked());
        assert_eq!(
            assessment.prompt_targets(),
            vec![PowerShellEdition::WindowsPowerShell]
        );

        // Declining (empty / n) must NOT call Set-ExecutionPolicy.
        platform.clear_commands();
        let ui = Ui::with_lang(false, Lang::En);
        let mut out = Vec::new();
        report_and_maybe_fix_after_init(
            &platform,
            &assessment,
            &ui,
            false,
            true,
            &mut Cursor::new(b"\n"),
            &mut out,
        );
        assert!(platform.commands().is_empty());
        assert!(String::from_utf8(out)
            .unwrap()
            .contains("Set-ExecutionPolicy RemoteSigned -Scope CurrentUser"));

        // Explicit "y" calls Set-ExecutionPolicy with -Scope CurrentUser ONLY.
        let mut out = Vec::new();
        report_and_maybe_fix_after_init(
            &platform,
            &assessment,
            &ui,
            false,
            true,
            &mut Cursor::new(b"y\n"),
            &mut out,
        );
        let cmds = platform.commands();
        assert_eq!(cmds.len(), 1);
        assert_eq!(cmds[0].program, "powershell.exe");
        let joined = cmds[0].args.join(" ");
        assert!(joined.contains("RemoteSigned"), "{joined}");
        assert!(joined.contains("-Scope CurrentUser"), "{joined}");
        assert!(!joined.contains("LocalMachine"), "{joined}");
        assert!(!joined.contains("MachinePolicy"), "{joined}");
    }

    #[test]
    fn gpo_locked_never_prompts_or_calls_set_execution_policy() {
        let (dir, platform) = windows_mock();
        platform.set_env("KISEKI_WHICH_powershell", "powershell.exe");
        platform.set_command_output(
            "powershell.exe",
            CommandOutput::new(
                0,
                "MachinePolicy=Restricted\nUserPolicy=Undefined\nProcess=Undefined\nCurrentUser=RemoteSigned\nLocalMachine=RemoteSigned\nEffective=Restricted\n",
                "",
            ),
        );
        let assessment =
            PowerShellPolicyAssessment::assess(&platform, &[], &dir.path().join("env.ps1"));
        assert!(assessment.current_shell_is_blocked());
        assert!(assessment.prompt_targets().is_empty());

        platform.clear_commands();
        let ui = Ui::with_lang(false, Lang::En);
        let mut out = Vec::new();
        report_and_maybe_fix_after_init(
            &platform,
            &assessment,
            &ui,
            false,
            true,
            &mut Cursor::new(b"y\n"),
            &mut out,
        );
        assert!(platform.commands().is_empty());
        assert!(out.is_empty());
    }

    #[test]
    fn ps7_remote_signed_without_motw_does_not_prompt_even_if_ps51_restricted() {
        let (dir, platform) = windows_mock();
        platform.set_env("KISEKI_WHICH_powershell", "powershell.exe");
        platform.set_env("KISEKI_WHICH_pwsh", "pwsh.exe");
        platform.set_env(
            "PSModulePath",
            r"C:\Users\alice\Documents\PowerShell\Modules;C:\Program Files\PowerShell\7\Modules",
        );
        platform.set_command_output(
            "powershell.exe",
            CommandOutput::new(
                0,
                "MachinePolicy=Undefined\nUserPolicy=Undefined\nProcess=Undefined\nCurrentUser=Undefined\nLocalMachine=Restricted\nEffective=Restricted\n",
                "",
            ),
        );
        platform.set_command_output(
            "pwsh.exe",
            CommandOutput::new(
                0,
                "MachinePolicy=Undefined\nUserPolicy=Undefined\nProcess=Undefined\nCurrentUser=RemoteSigned\nLocalMachine=Undefined\nEffective=RemoteSigned\n",
                "",
            ),
        );
        let assessment =
            PowerShellPolicyAssessment::assess(&platform, &[], &dir.path().join("env.ps1"));
        assert!(!assessment.current_shell_is_blocked());
        assert!(assessment.prompt_targets().is_empty());

        platform.clear_commands();
        let ui = Ui::with_lang(false, Lang::En);
        let mut out = Vec::new();
        report_and_maybe_fix_after_init(
            &platform,
            &assessment,
            &ui,
            false,
            true,
            &mut Cursor::new(b"y\n"),
            &mut out,
        );
        assert!(platform.commands().is_empty());
        assert!(out.is_empty());
    }

    #[test]
    fn non_interactive_never_prompts_or_mutates_policy() {
        let (dir, platform) = windows_mock();
        platform.set_env("KISEKI_WHICH_powershell", "powershell.exe");
        platform.set_command_output(
            "powershell.exe",
            CommandOutput::new(
                0,
                "MachinePolicy=Undefined\nUserPolicy=Undefined\nProcess=Undefined\nCurrentUser=Undefined\nLocalMachine=Restricted\nEffective=Restricted\n",
                "",
            ),
        );
        let assessment =
            PowerShellPolicyAssessment::assess(&platform, &[], &dir.path().join("env.ps1"));
        platform.clear_commands();
        let ui = Ui::with_lang(false, Lang::En);
        let mut out = Vec::new();
        report_and_maybe_fix_after_init(
            &platform,
            &assessment,
            &ui,
            false,
            false,
            &mut Cursor::new(b"y\n"),
            &mut out,
        );
        assert!(platform.commands().is_empty());
        assert!(out.is_empty());
    }
}
