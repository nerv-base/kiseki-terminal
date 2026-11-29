use super::Sandbox;
use std::{fs, io::ErrorKind, os::unix::fs::PermissionsExt, path::Path, process::Command};

fn run_shell(
    sandbox: &Sandbox,
    shell: &str,
    args: &[&str],
    env: &[(&str, &Path)],
) -> Option<String> {
    let base = sandbox.command();
    let mut cmd = Command::new(shell);
    cmd.env_clear().envs(
        base.get_envs()
            .filter_map(|(key, value)| Some((key, value?))),
    );
    cmd.env("XDG_CONFIG_HOME", sandbox.path(".config"))
        .env("XDG_DATA_HOME", sandbox.path("data"))
        .env("XDG_CACHE_HOME", sandbox.path("cache"))
        .env("KISEKI_NO_FETCH", "1");
    for (key, value) in env {
        cmd.env(key, value);
    }
    let out = match cmd.args(args).output() {
        Err(err) if err.kind() == ErrorKind::NotFound => return None,
        result => result.unwrap(),
    };
    assert!(out.status.success(), "{shell}: {out:?}");
    Some(String::from_utf8(out.stdout).unwrap())
}

#[cfg(target_os = "macos")]
#[test]
fn macos_pwsh_prefers_path_then_runs_extensionless_vendor_tools() {
    let sandbox = Sandbox::new();
    if run_shell(&sandbox, "pwsh", &["--version"], &[]).is_none() {
        return;
    }
    sandbox.run_ok(&["init", "--non-interactive", "--render-only"]);
    let config = sandbox.kiseki_home();
    let vendor = config.join("vendor/bin");
    let system = sandbox.path("system bin");
    let calls = sandbox.path("tool calls");
    for dir in [&vendor, &system] {
        fs::create_dir_all(dir).unwrap();
        for name in ["oh-my-posh", "fastfetch"] {
            let tool = dir.join(name);
            fs::write(&tool, "#!/bin/sh\nprintf '%s\\n' \"$0 $*\" >> \"$CALLS\"\n").unwrap();
            fs::set_permissions(&tool, fs::Permissions::from_mode(0o755)).unwrap();
        }
    }
    // macOS script(1) allocates the TTY required by the generated greeting.
    let ps = "$env:PATH = $env:TOOL_PATH; $env:KISEKI_NO_FETCH = ''; . $env:ENV_SCRIPT";
    for (path, selected) in [
        (Path::new("/usr/bin:/bin"), &vendor),
        (system.as_path(), &system),
    ] {
        fs::write(&calls, "").unwrap();
        run_shell(
            &sandbox,
            "/usr/bin/script",
            &[
                "-q",
                "/dev/null",
                "pwsh",
                "-NoLogo",
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                ps,
            ],
            &[
                ("TOOL_PATH", path),
                ("CALLS", &calls),
                ("ENV_SCRIPT", &config.join("generated/env.ps1")),
            ],
        )
        .unwrap();
        assert_eq!(fs::read_to_string(&calls).unwrap(), format!(
            "{}/oh-my-posh init pwsh --config {}/generated/prompt.omp.json\n{}/fastfetch --config {}/generated/fastfetch.jsonc\n",
            selected.display(), config.display(), selected.display(), config.display(),
        ));
    }
}

#[test]
fn standalone_pwsh_env_installs_only_requested_and_unclaimed_shortcuts() {
    let sandbox = Sandbox::new();
    let on = sandbox.path("on.ps1");
    let off = sandbox.path("off.ps1");
    let env_ps1 = sandbox.kiseki_home().join("generated/env.ps1");
    sandbox.run_ok(&["init", "--non-interactive", "--render-only"]);
    fs::copy(&env_ps1, &off).unwrap();
    sandbox.run_ok(&["init", "--non-interactive", "--render-only", "--aliases"]);
    fs::copy(&env_ps1, &on).unwrap();
    let script = r#"
$ErrorActionPreference = 'Stop'
$env:PATH = ''
function kiseki { ConvertTo-Json -Compress -InputObject @($args) }
. $env:OFF
if (Get-Command theme,themes -ErrorAction SilentlyContinue) { throw 'installed by default' }
. $env:ON
. $env:ON
theme 'two words' -x
themes 'two words'
function global:themes { 'user function' }
. $env:OFF
if (Get-Command theme -ErrorAction SilentlyContinue) { throw 'owned shortcut survived opt-out' }
Set-Alias theme Get-Date
. $env:ON
. $env:OFF
(Get-Alias theme).Definition
themes
"#;
    if let Some(out) = run_shell(
        &sandbox,
        "pwsh",
        &[
            "-NoLogo",
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            script,
        ],
        &[("ON", &on), ("OFF", &off)],
    ) {
        assert_eq!(
            out.lines().collect::<Vec<_>>(),
            [
                r#"["use","two words","-x"]"#,
                r#"["pick","two words"]"#,
                "Get-Date",
                "user function"
            ]
        );
    }
}

fn check_agent_hook(shell: &str, flags: &[&str]) {
    let sandbox = Sandbox::new();
    let config = sandbox.kiseki_home();
    fs::create_dir_all(&config).unwrap();
    fs::write(
        config.join("config.toml"),
        "agentAutoSwitch = true\nagentTargets = [\"pi\"]\npromptPolicy = \"disabled\"\n",
    )
    .unwrap();
    sandbox.run_ok(&["use", "nerv-eva", "--render-only", "--quiet"]);
    let bin = sandbox.path("bin");
    fs::create_dir(&bin).unwrap();
    let shim = bin.join("kiseki");
    fs::write(
        &shim,
        "#!/bin/sh\nprintf '%s\\n' \"$*\" >> \"$CALLS\"\nexec \"$REAL_KISEKI\" \"$@\"\n",
    )
    .unwrap();
    fs::set_permissions(shim, fs::Permissions::from_mode(0o755)).unwrap();
    let ps_calls = sandbox.path("ps-calls");
    if cfg!(target_os = "macos") && shell == "fish" {
        let ps = bin.join("ps");
        fs::write(
            &ps,
            "#!/bin/sh\nprintf '%s\\n' \"$*\" >> \"$PS_CALLS\"\nexec /bin/ps \"$@\"\n",
        )
        .unwrap();
        fs::set_permissions(ps, fs::Permissions::from_mode(0o755)).unwrap();
    }

    // One shell owns a lease and a different process owns another. Its death must be
    // noticed even if the complete JSON document has not changed since the last prompt.
    let owner = std::process::id();
    let mut script = format!(
        r#"
{set_path}
echo absent >> "$CALLS"
source "$ENV_SCRIPT"
_kiseki_agent_prune_hook
echo live >> "$CALLS"
sleep 30 &
{save_pid}
printf '{{"sessions":[{{"pid":{owner},"agent":"pi","startedAt":"now"}},{{"pid":%s,"agent":"codex","startedAt":"now"}}]}}\n' "$child" > "$LEASE"
_kiseki_agent_prune_hook
_kiseki_agent_prune_hook
echo exited >> "$CALLS"
command kill "$child"
wait "$child" 2>/dev/null
_kiseki_agent_prune_hook
cp "$LEASE" "$TEST_DIR/survivor"
_kiseki_agent_prune_hook
_kiseki_agent_prune_hook
"#,
        set_path = if shell == "fish" {
            "set -gx PATH \"$TEST_DIR/bin\" /usr/bin /bin"
        } else {
            "export PATH=\"$TEST_DIR/bin:/usr/bin:/bin\""
        },
        save_pid = if shell == "fish" {
            "set child $last_pid"
        } else {
            "child=$!"
        },
    );
    let live = format!(r#"{{"pid":{owner},"agent":"pi","startedAt":"now"}}"#);
    let malformed = [
        ("empty", r#"{"sessions":[]}"#.to_owned()),
        ("empty-file", String::new()),
        ("decoy", format!(r#"{{"other":[{live}]}}"#)),
        (
            "partial",
            format!(r#"{{"sessions":[{live},{{"pid":{owner}}}]}}"#),
        ),
        ("trailing", format!(r#"{{"sessions":[{live}]}}garbage"#)),
        ("nul", format!("{{\"sessions\":[{live}]}}\0")),
        (
            "zero",
            r#"{"sessions":[{"pid":0,"agent":"pi","startedAt":"now"}]}"#.to_owned(),
        ),
        (
            "negative",
            r#"{"sessions":[{"pid":-1,"agent":"pi","startedAt":"now"}]}"#.to_owned(),
        ),
        (
            "oversize",
            r#"{"sessions":[{"pid":4294967295,"agent":"pi","startedAt":"now"}]}"#.to_owned(),
        ),
    ];
    let mut expected = vec![
        "absent",
        "live",
        "agent session-pids",
        "exited",
        "agent leave --prune",
        "agent session-pids",
    ];
    for (name, contents) in &malformed {
        fs::write(sandbox.path(name), contents).unwrap();
        script.push_str(&format!("echo {name} >> \"$CALLS\"\ncp \"$TEST_DIR/{name}\" \"$LEASE\"\n_kiseki_agent_prune_hook\n_kiseki_agent_prune_hook\n"));
        expected.extend([*name, "agent session-pids", "agent leave --prune"]);
    }
    // A root-owned process may be visible even though kill -0 returns EPERM.
    fs::write(
        sandbox.path("protected"),
        r#"{"sessions":[{"pid":1,"agent":"pi","startedAt":"now"}]}"#,
    )
    .unwrap();
    script.push_str("echo protected >> \"$CALLS\"\ncp \"$TEST_DIR/protected\" \"$LEASE\"\n_kiseki_agent_prune_hook\n_kiseki_agent_prune_hook\n");
    expected.extend(["protected", "agent session-pids"]);
    // Invoke the same entry point as the interactive prompt, including registration.
    script = script.replace(
        "_kiseki_agent_prune_hook\n",
        if shell == "fish" {
            "emit fish_prompt\n"
        } else {
            "for hook in $precmd_functions; do \"$hook\"; done\n"
        },
    );
    let mut args = flags.to_vec();
    args.push(&script);
    let calls = sandbox.path("calls");
    if run_shell(
        &sandbox,
        shell,
        &args,
        &[
            ("TEST_DIR", &sandbox.home()),
            ("CALLS", &calls),
            ("PS_CALLS", &ps_calls),
            ("ENV_SCRIPT", &config.join(format!("generated/env.{shell}"))),
            ("LEASE", &config.join("agent-sessions.json")),
            ("REAL_KISEKI", Path::new(env!("CARGO_BIN_EXE_kiseki"))),
        ],
    )
    .is_none()
    {
        return;
    }
    let logged = fs::read_to_string(calls).unwrap();
    assert_eq!(logged.lines().collect::<Vec<_>>(), expected, "{shell}");
    if cfg!(target_os = "macos") && shell == "fish" {
        let invocations = fs::read_to_string(ps_calls).unwrap();
        let probes: Vec<_> = invocations.lines().collect();
        // Three prompts with the same two PIDs (the third detects death), then
        // two with just the surviving PID and two with just the protected PID.
        assert_eq!(probes.len(), 7, "{probes:?}");
        assert!(probes[0].contains(&format!("{owner},")));
        assert_eq!(probes[0], probes[1]);
        assert_eq!(probes[0], probes[2]);
        let survivor = format!("-p {owner} -o pid=");
        assert_eq!(&probes[3..5], &[survivor.as_str(); 2]);
        assert_eq!(&probes[5..], &["-p 1 -o pid="; 2]);
    }
    let remaining: serde_json::Value =
        serde_json::from_slice(&fs::read(sandbox.path("survivor")).unwrap()).unwrap();
    assert_eq!(remaining["sessions"].as_array().unwrap().len(), 1);
    assert_eq!(remaining["sessions"][0]["pid"], owner);
    assert_eq!(
        fs::read(config.join("agent-sessions.json")).unwrap(),
        fs::read(sandbox.path("protected")).unwrap()
    );
}

#[test]
fn zsh_agent_hook_prunes_only_when_needed() {
    check_agent_hook("zsh", &["-fic"]);
}

#[test]
fn fish_agent_hook_prunes_only_when_needed() {
    check_agent_hook("fish", &["--no-config", "-c"]);
}
