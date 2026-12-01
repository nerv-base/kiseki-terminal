//! Windows PowerShell Execution Policy inspection and opt-in `CurrentUser` updates.
//!
//! Windows PowerShell 5.1 defaults to `Restricted`, which blocks both
//! `Microsoft.PowerShell_profile.ps1` and `generated/env.ps1`. PowerShell 7
//! (`pwsh.exe`) stores its policy independently from Windows PowerShell 5.1
//! (`powershell.exe`), so both installed editions must be probed separately
//! via `Get-ExecutionPolicy -List`.
//!
//! Safety invariants:
//! - Never modifies `LocalMachine`, `MachinePolicy`, or `UserPolicy`.
//! - Never invokes `Set-ExecutionPolicy` without explicit interactive user consent.
//! - Never emits `-NoProfile` in process-level bypass hints.

use std::path::{Path, PathBuf};

use kiseki_types::{KisekiError, OsKind, Result};

use crate::platform::{CommandOutput, Platform};

/// Script passed to `powershell.exe` / `pwsh.exe` to read `Get-ExecutionPolicy -List`
/// plus the OS default effective policy with any transient `Process` override cleared.
pub const PROBE_EXECUTION_POLICY_SCRIPT: &str =
    "$env:PSExecutionPolicyPreference=$null; Get-ExecutionPolicy -List | ForEach-Object { '{0}={1}' -f $_.Scope, $_.ExecutionPolicy }; Write-Output ('Effective=' + (Get-ExecutionPolicy))";

/// Script used ONLY after explicit user consent to unblock unsigned local
/// scripts for the current user without touching `LocalMachine` or requiring admin.
pub const SET_CURRENT_USER_REMOTE_SIGNED_SCRIPT: &str =
    "$env:PSExecutionPolicyPreference=$null; Set-ExecutionPolicy -ExecutionPolicy RemoteSigned -Scope CurrentUser -Force";

/// Human-facing command shown in hints and prompts.
pub const CURRENT_USER_REMOTE_SIGNED_COMMAND: &str =
    "Set-ExecutionPolicy RemoteSigned -Scope CurrentUser";

/// Windows PowerShell edition being probed or configured.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PowerShellEdition {
    /// Windows PowerShell 5.1 (`powershell.exe`).
    WindowsPowerShell,
    /// PowerShell 7+ (`pwsh.exe`).
    PowerShellCore,
}

impl PowerShellEdition {
    /// All PowerShell editions checked on Windows.
    pub const ALL: [Self; 2] = [Self::WindowsPowerShell, Self::PowerShellCore];

    /// Short identifier used in doctor check names and JSON payloads.
    pub const fn id(self) -> &'static str {
        match self {
            Self::WindowsPowerShell => "powershell",
            Self::PowerShellCore => "pwsh",
        }
    }

    /// Bare program name passed to `Platform::which`.
    pub const fn binary_name(self) -> &'static str {
        self.id()
    }

    /// Windows executable name shown to users.
    pub const fn exe_name(self) -> &'static str {
        match self {
            Self::WindowsPowerShell => "powershell.exe",
            Self::PowerShellCore => "pwsh.exe",
        }
    }

    /// Human-readable edition label.
    pub const fn display_name(self) -> &'static str {
        match self {
            Self::WindowsPowerShell => "Windows PowerShell 5.1 (powershell.exe)",
            Self::PowerShellCore => "PowerShell 7 (pwsh.exe)",
        }
    }

    /// Process-level workaround command (intentionally WITHOUT `-NoProfile` so
    /// the user's personal PowerShell profile still loads).
    pub const fn bypass_command(self) -> &'static str {
        match self {
            Self::WindowsPowerShell => "powershell.exe -ExecutionPolicy Bypass",
            Self::PowerShellCore => "pwsh.exe -ExecutionPolicy Bypass",
        }
    }

    /// Command to update `CurrentUser` policy for this specific edition from any shell.
    pub const fn explicit_set_current_user_command(self) -> &'static str {
        match self {
            Self::WindowsPowerShell => {
                "powershell.exe -Command \"Set-ExecutionPolicy RemoteSigned -Scope CurrentUser\""
            }
            Self::PowerShellCore => {
                "pwsh.exe -Command \"Set-ExecutionPolicy RemoteSigned -Scope CurrentUser\""
            }
        }
    }
}

/// PowerShell execution policy values.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ExecutionPolicy {
    #[default]
    Undefined,
    Restricted,
    AllSigned,
    RemoteSigned,
    Unrestricted,
    Bypass,
    Default,
}

impl ExecutionPolicy {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Undefined => "Undefined",
            Self::Restricted => "Restricted",
            Self::AllSigned => "AllSigned",
            Self::RemoteSigned => "RemoteSigned",
            Self::Unrestricted => "Unrestricted",
            Self::Bypass => "Bypass",
            Self::Default => "Default",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "undefined" => Some(Self::Undefined),
            "restricted" => Some(Self::Restricted),
            "allsigned" => Some(Self::AllSigned),
            "remotesigned" => Some(Self::RemoteSigned),
            "unrestricted" => Some(Self::Unrestricted),
            "bypass" => Some(Self::Bypass),
            "default" => Some(Self::Default),
            _ => None,
        }
    }
}

/// Precedence scope that determined the effective persistent policy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExecutionPolicyScope {
    MachinePolicy,
    UserPolicy,
    Process,
    CurrentUser,
    LocalMachine,
    /// All persistent scopes are `Undefined`; Windows' built-in default applies.
    Default,
}

impl ExecutionPolicyScope {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::MachinePolicy => "MachinePolicy",
            Self::UserPolicy => "UserPolicy",
            Self::Process => "Process",
            Self::CurrentUser => "CurrentUser",
            Self::LocalMachine => "LocalMachine",
            Self::Default => "Default",
        }
    }

    pub const fn is_group_policy(self) -> bool {
        matches!(self, Self::MachinePolicy | Self::UserPolicy)
    }
}

/// Parsed scopes from `Get-ExecutionPolicy -List`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ExecutionPolicyList {
    pub machine_policy: ExecutionPolicy,
    pub user_policy: ExecutionPolicy,
    pub process: ExecutionPolicy,
    pub current_user: ExecutionPolicy,
    pub local_machine: ExecutionPolicy,
    /// Effective policy reported by `Get-ExecutionPolicy` with `Process` cleared
    /// (distinguishes Windows client `Restricted` from Windows Server `RemoteSigned`
    /// when every scope is `Undefined`).
    pub reported_effective: Option<ExecutionPolicy>,
}

impl ExecutionPolicyList {
    /// Resolves the effective policy for a **newly opened** PowerShell window,
    /// using PowerShell's precedence (`MachinePolicy > UserPolicy > CurrentUser
    /// > LocalMachine > OS default`), intentionally excluding the transient
    /// `Process` scope.
    pub fn effective_persistent(&self) -> (ExecutionPolicy, ExecutionPolicyScope) {
        for (policy, scope) in [
            (self.machine_policy, ExecutionPolicyScope::MachinePolicy),
            (self.user_policy, ExecutionPolicyScope::UserPolicy),
            (self.current_user, ExecutionPolicyScope::CurrentUser),
            (self.local_machine, ExecutionPolicyScope::LocalMachine),
        ] {
            if policy != ExecutionPolicy::Undefined {
                let resolved = if policy == ExecutionPolicy::Default {
                    self.reported_effective
                        .filter(|p| {
                            !matches!(p, ExecutionPolicy::Undefined | ExecutionPolicy::Default)
                        })
                        .unwrap_or(ExecutionPolicy::Restricted)
                } else {
                    policy
                };
                return (resolved, scope);
            }
        }
        let fallback = self
            .reported_effective
            .filter(|p| !matches!(p, ExecutionPolicy::Undefined | ExecutionPolicy::Default))
            .unwrap_or(ExecutionPolicy::Restricted);
        (fallback, ExecutionPolicyScope::Default)
    }

    /// True when unsigned local `.ps1` files (profile and `env.ps1`) will be
    /// blocked in new PowerShell windows even without Mark of the Web.
    pub fn blocks_local_scripts(&self) -> bool {
        matches!(
            self.effective_persistent().0,
            ExecutionPolicy::Restricted | ExecutionPolicy::AllSigned
        )
    }

    /// True when Group Policy (`MachinePolicy` or `UserPolicy`) locks the
    /// effective policy to a blocking level that `CurrentUser` cannot override.
    pub fn is_gpo_locked(&self) -> bool {
        let (policy, scope) = self.effective_persistent();
        scope.is_group_policy()
            && matches!(
                policy,
                ExecutionPolicy::Restricted | ExecutionPolicy::AllSigned
            )
    }

    /// True when the policy blocks local scripts AND `Set-ExecutionPolicy
    /// RemoteSigned -Scope CurrentUser` will override it.
    pub fn can_fix_with_current_user(&self) -> bool {
        self.blocks_local_scripts() && !self.is_gpo_locked()
    }

    /// True when `RemoteSigned` is effective, meaning files carrying Mark of
    /// the Web (`Zone.Identifier` with `ZoneId >= 3`) will be blocked.
    pub fn blocks_motw_scripts(&self) -> bool {
        matches!(self.effective_persistent().0, ExecutionPolicy::RemoteSigned)
    }
}

/// Probe result for one installed PowerShell edition.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PowerShellPolicyProbe {
    pub edition: PowerShellEdition,
    pub binary: PathBuf,
    pub policies: ExecutionPolicyList,
}

/// Parses either `Scope=Policy` lines emitted by [`PROBE_EXECUTION_POLICY_SCRIPT`]
/// or standard `Get-ExecutionPolicy -List` table output.
pub fn parse_execution_policy_list(output: &str) -> Option<ExecutionPolicyList> {
    let mut list = ExecutionPolicyList::default();
    let mut parsed_any = false;

    for raw_line in output.lines() {
        let line = raw_line.trim().trim_start_matches('\u{feff}');
        if line.is_empty() {
            continue;
        }
        let (scope_raw, policy_raw) = if let Some((left, right)) = line.split_once('=') {
            (left.trim(), right.trim())
        } else {
            let mut parts = line.split_whitespace();
            let (Some(left), Some(right)) = (parts.next(), parts.next()) else {
                continue;
            };
            if parts.next().is_some() {
                continue;
            }
            (left, right)
        };
        let Some(policy) = ExecutionPolicy::parse(policy_raw) else {
            continue;
        };
        match scope_raw.to_ascii_lowercase().as_str() {
            "machinepolicy" => {
                list.machine_policy = policy;
                parsed_any = true;
            }
            "userpolicy" => {
                list.user_policy = policy;
                parsed_any = true;
            }
            "process" => {
                list.process = policy;
                parsed_any = true;
            }
            "currentuser" => {
                list.current_user = policy;
                parsed_any = true;
            }
            "localmachine" => {
                list.local_machine = policy;
                parsed_any = true;
            }
            "effective" => {
                list.reported_effective = Some(policy);
                parsed_any = true;
            }
            _ => {}
        }
    }

    parsed_any.then_some(list)
}

/// Finds the executable for a PowerShell edition on `PATH`.
pub fn find_binary(platform: &dyn Platform, edition: PowerShellEdition) -> Option<PathBuf> {
    platform
        .which(edition.binary_name())
        .or_else(|| platform.which(edition.exe_name()))
}

/// Probes one PowerShell edition on Windows via `Get-ExecutionPolicy -List`.
///
/// Returns `None` on non-Windows hosts, when the binary is not installed, or
/// when the command output cannot be parsed.
pub fn probe_edition(
    platform: &dyn Platform,
    edition: PowerShellEdition,
) -> Option<PowerShellPolicyProbe> {
    if platform.os() != OsKind::Windows {
        return None;
    }
    let binary = find_binary(platform, edition)?;
    let output = platform
        .run(
            &binary.to_string_lossy(),
            &[
                "-NoLogo",
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                PROBE_EXECUTION_POLICY_SCRIPT,
            ],
        )
        .ok()?;
    if !output.success() {
        return None;
    }
    let policies = parse_execution_policy_list(&output.stdout)?;
    Some(PowerShellPolicyProbe {
        edition,
        binary,
        policies,
    })
}

/// Probes both `powershell.exe` and `pwsh.exe` separately on Windows.
pub fn probe_execution_policies(platform: &dyn Platform) -> Vec<PowerShellPolicyProbe> {
    if platform.os() != OsKind::Windows {
        return Vec::new();
    }
    PowerShellEdition::ALL
        .into_iter()
        .filter_map(|edition| probe_edition(platform, edition))
        .collect()
}

/// Updates the `CurrentUser` execution policy to `RemoteSigned` for `edition`.
///
/// Callers MUST obtain explicit interactive user consent first and MUST NOT
/// call this when `policies.is_gpo_locked()` is true. This function hardcodes
/// `RemoteSigned` and `-Scope CurrentUser` and never touches machine-level or
/// Group Policy scopes.
pub fn set_current_user_remote_signed(
    platform: &dyn Platform,
    edition: PowerShellEdition,
) -> Result<CommandOutput> {
    if platform.os() != OsKind::Windows {
        return Err(KisekiError::other(
            "PowerShell execution policy updates are only supported on Windows",
        ));
    }
    let binary = find_binary(platform, edition).ok_or_else(|| {
        KisekiError::other(format!("{} was not found on PATH", edition.exe_name()))
    })?;
    platform.run(
        &binary.to_string_lossy(),
        &[
            "-NoLogo",
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            SET_CURRENT_USER_REMOTE_SIGNED_SCRIPT,
        ],
    )
}

/// Infers which PowerShell edition launched Kiseki (when detectable from `PSModulePath`).
pub fn detect_current_edition(platform: &dyn Platform) -> Option<PowerShellEdition> {
    if platform.os() != OsKind::Windows {
        return None;
    }
    let module_path = platform.env_var("PSModulePath")?;
    let mut saw_windows_ps = false;
    for raw_entry in module_path.split(';') {
        let normalized = raw_entry.trim().replace('\\', "/").to_ascii_lowercase();
        let trimmed = normalized.trim_end_matches('/');
        if trimmed.is_empty() {
            continue;
        }
        if trimmed.ends_with("/powershell/modules")
            || trimmed.contains("/powershell/7/")
            || trimmed.ends_with("/powershell/7/modules")
            || trimmed.contains("/powershell/6/")
        {
            return Some(PowerShellEdition::PowerShellCore);
        }
        if trimmed.contains("/windowspowershell/") {
            saw_windows_ps = true;
        }
    }
    saw_windows_ps.then_some(PowerShellEdition::WindowsPowerShell)
}

/// Returns `true` when `profile_path` belongs to `edition` (or is a custom
/// `KISEKI_PWSH_PROFILE` path that is not edition-specific).
pub fn profile_matches_edition(profile_path: &Path, edition: PowerShellEdition) -> bool {
    let normalized = profile_path
        .to_string_lossy()
        .replace('\\', "/")
        .to_ascii_lowercase();
    if normalized.contains("/windowspowershell/") {
        edition == PowerShellEdition::WindowsPowerShell
    } else if normalized.contains("/powershell/") {
        edition == PowerShellEdition::PowerShellCore
    } else {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::MockPlatform;

    #[test]
    fn parses_key_value_and_table_outputs() {
        let kv = "\
MachinePolicy=Undefined
UserPolicy=Undefined
Process=Bypass
CurrentUser=Undefined
LocalMachine=Restricted
Effective=Restricted
";
        let parsed = parse_execution_policy_list(kv).unwrap();
        assert_eq!(parsed.machine_policy, ExecutionPolicy::Undefined);
        assert_eq!(parsed.process, ExecutionPolicy::Bypass);
        assert_eq!(parsed.local_machine, ExecutionPolicy::Restricted);
        assert_eq!(
            parsed.effective_persistent(),
            (
                ExecutionPolicy::Restricted,
                ExecutionPolicyScope::LocalMachine
            )
        );
        assert!(parsed.blocks_local_scripts());
        assert!(!parsed.is_gpo_locked());
        assert!(parsed.can_fix_with_current_user());

        let table = "
        Scope ExecutionPolicy
        ----- ---------------
MachinePolicy       Undefined
   UserPolicy       Undefined
      Process       Undefined
  CurrentUser    RemoteSigned
 LocalMachine      Restricted
";
        let parsed_table = parse_execution_policy_list(table).unwrap();
        assert_eq!(
            parsed_table.effective_persistent(),
            (
                ExecutionPolicy::RemoteSigned,
                ExecutionPolicyScope::CurrentUser
            )
        );
        assert!(!parsed_table.blocks_local_scripts());
        assert!(parsed_table.blocks_motw_scripts());
    }

    #[test]
    fn gpo_precedence_locks_even_when_current_user_is_remote_signed() {
        let machine_gpo = ExecutionPolicyList {
            machine_policy: ExecutionPolicy::Restricted,
            user_policy: ExecutionPolicy::Undefined,
            process: ExecutionPolicy::Bypass,
            current_user: ExecutionPolicy::RemoteSigned,
            local_machine: ExecutionPolicy::RemoteSigned,
            reported_effective: Some(ExecutionPolicy::Restricted),
        };
        assert_eq!(
            machine_gpo.effective_persistent(),
            (
                ExecutionPolicy::Restricted,
                ExecutionPolicyScope::MachinePolicy
            )
        );
        assert!(machine_gpo.blocks_local_scripts());
        assert!(machine_gpo.is_gpo_locked());
        assert!(!machine_gpo.can_fix_with_current_user());

        let user_gpo = ExecutionPolicyList {
            user_policy: ExecutionPolicy::AllSigned,
            current_user: ExecutionPolicy::RemoteSigned,
            ..ExecutionPolicyList::default()
        };
        assert_eq!(
            user_gpo.effective_persistent(),
            (ExecutionPolicy::AllSigned, ExecutionPolicyScope::UserPolicy)
        );
        assert!(user_gpo.is_gpo_locked());
        assert!(!user_gpo.can_fix_with_current_user());
    }

    #[test]
    fn all_undefined_falls_back_to_reported_effective_or_restricted() {
        let win_client = ExecutionPolicyList {
            reported_effective: Some(ExecutionPolicy::Restricted),
            ..ExecutionPolicyList::default()
        };
        assert_eq!(
            win_client.effective_persistent(),
            (ExecutionPolicy::Restricted, ExecutionPolicyScope::Default)
        );
        assert!(win_client.can_fix_with_current_user());

        let win_server = ExecutionPolicyList {
            reported_effective: Some(ExecutionPolicy::RemoteSigned),
            ..ExecutionPolicyList::default()
        };
        assert_eq!(
            win_server.effective_persistent(),
            (ExecutionPolicy::RemoteSigned, ExecutionPolicyScope::Default)
        );
        assert!(!win_server.blocks_local_scripts());
        assert!(win_server.blocks_motw_scripts());

        let unknown_default = ExecutionPolicyList::default();
        assert_eq!(
            unknown_default.effective_persistent(),
            (ExecutionPolicy::Restricted, ExecutionPolicyScope::Default)
        );
    }

    #[test]
    fn bypass_commands_never_include_no_profile() {
        for edition in PowerShellEdition::ALL {
            let cmd = edition.bypass_command();
            assert!(cmd.contains("-ExecutionPolicy Bypass"), "{cmd}");
            assert!(!cmd.to_ascii_lowercase().contains("-noprofile"), "{cmd}");
        }
    }

    #[test]
    fn set_current_user_never_uses_local_machine_or_machine_policy() {
        assert!(SET_CURRENT_USER_REMOTE_SIGNED_SCRIPT.contains("-Scope CurrentUser"));
        assert!(SET_CURRENT_USER_REMOTE_SIGNED_SCRIPT.contains("RemoteSigned"));
        assert!(!SET_CURRENT_USER_REMOTE_SIGNED_SCRIPT.contains("LocalMachine"));
        assert!(!SET_CURRENT_USER_REMOTE_SIGNED_SCRIPT.contains("MachinePolicy"));
        assert!(!SET_CURRENT_USER_REMOTE_SIGNED_SCRIPT.contains("UserPolicy"));
    }

    #[test]
    fn probes_both_editions_independently_on_windows_and_skips_unix() {
        let dir = tempfile::tempdir().unwrap();
        let platform = MockPlatform::new(dir.path());
        platform.set_os(OsKind::Linux);
        platform.set_env("KISEKI_WHICH_pwsh", "/usr/bin/pwsh");
        assert!(probe_execution_policies(&platform).is_empty());

        platform.set_os(OsKind::Windows);
        platform.set_env("KISEKI_WHICH_powershell", "powershell.exe");
        platform.set_env("KISEKI_WHICH_pwsh", "pwsh.exe");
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

        let probes = probe_execution_policies(&platform);
        assert_eq!(probes.len(), 2);
        assert_eq!(probes[0].edition, PowerShellEdition::WindowsPowerShell);
        assert!(probes[0].policies.can_fix_with_current_user());
        assert_eq!(probes[1].edition, PowerShellEdition::PowerShellCore);
        assert!(!probes[1].policies.blocks_local_scripts());
        assert!(probes[1].policies.blocks_motw_scripts());
    }

    #[test]
    fn detects_current_edition_from_psmodulepath() {
        let dir = tempfile::tempdir().unwrap();
        let platform = MockPlatform::new(dir.path());
        platform.set_os(OsKind::Windows);
        assert_eq!(detect_current_edition(&platform), None);

        platform.set_env(
            "PSModulePath",
            r"C:\Users\alice\Documents\WindowsPowerShell\Modules;C:\WINDOWS\system32\WindowsPowerShell\v1.0\Modules",
        );
        assert_eq!(
            detect_current_edition(&platform),
            Some(PowerShellEdition::WindowsPowerShell)
        );

        platform.set_env(
            "PSModulePath",
            r"C:\Users\alice\Documents\PowerShell\Modules;C:\Program Files\PowerShell\7\Modules;C:\WINDOWS\system32\WindowsPowerShell\v1.0\Modules",
        );
        assert_eq!(
            detect_current_edition(&platform),
            Some(PowerShellEdition::PowerShellCore)
        );
    }

    #[test]
    fn matches_profile_paths_to_editions() {
        let ps51 = Path::new(
            r"C:\Users\alice\Documents\WindowsPowerShell\Microsoft.PowerShell_profile.ps1",
        );
        let ps7 =
            Path::new(r"C:\Users\alice\Documents\PowerShell\Microsoft.PowerShell_profile.ps1");
        let custom = Path::new(r"C:\temp\profile.ps1");

        assert!(profile_matches_edition(
            ps51,
            PowerShellEdition::WindowsPowerShell
        ));
        assert!(!profile_matches_edition(
            ps51,
            PowerShellEdition::PowerShellCore
        ));
        assert!(!profile_matches_edition(
            ps7,
            PowerShellEdition::WindowsPowerShell
        ));
        assert!(profile_matches_edition(
            ps7,
            PowerShellEdition::PowerShellCore
        ));
        assert!(profile_matches_edition(
            custom,
            PowerShellEdition::WindowsPowerShell
        ));
        assert!(profile_matches_edition(
            custom,
            PowerShellEdition::PowerShellCore
        ));
    }
}
