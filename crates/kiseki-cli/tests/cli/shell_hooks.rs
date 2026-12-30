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

#[test]
fn zsh_prompt_resize_hook_rejustifies_and_falls_back_on_overflow() {
    let sandbox = Sandbox::new();
    sandbox.run_ok(&["init", "--non-interactive", "--render-only"]);
    let config = sandbox.kiseki_home();
    let bin = sandbox.path("bin");
    fs::create_dir_all(&bin).unwrap();

    // Stub oh-my-posh with realistic width-dependent primary prompt & overflow:hide.
    let fake_omp = bin.join("oh-my-posh");
    fs::write(
        &fake_omp,
        r#"#!/bin/sh
cat <<'EOF'
export POSH_CONFIG="$POSH_THEME"
_fake_render_ps1() {
  local w=${COLUMNS:-80}
  if (( w >= 20 )); then
    local gap=$(( w - 19 ))
    local pad
    printf -v pad '%*s' "$gap" ''
    PS1=$'%{\x1b[31m%}「弐号機」%{\x1b[0m%}'"$pad"$'%{\x1b[33m%}「05:31」%{\x1b[0m%}\n✦ '
  else
    PS1=$'%{\x1b[31m%}「弐号機」%{\x1b[0m%}\n✦ '
  fi
}
_omp_precmd() { _fake_render_ps1; }
autoload -Uz add-zsh-hook
add-zsh-hook precmd _omp_precmd
omp_repaint_prompt() {
  (( _OMP_REPAINT_CALLS++ ))
  _fake_render_ps1
  zle .reset-prompt 2>/dev/null
}
EOF
"#,
    )
    .unwrap();
    fs::set_permissions(&fake_omp, fs::Permissions::from_mode(0o755)).unwrap();

    let script = r#"
export PATH="$TEST_DIR/bin:/usr/bin:/bin"
export LANG=en_US.UTF-8
export LC_ALL=en_US.UTF-8
if (( ${(m)#${:-中}} != 2 )); then
  export LANG=C.UTF-8 LC_ALL=C.UTF-8
fi
typeset -g _OMP_REPAINT_CALLS=0
typeset -g _ZLE_RESETS=0
typeset -g _ZLE_ACTIVE=1
zle() {
  if (( $# == 0 )); then
    return $(( 1 - _ZLE_ACTIVE ))
  fi
  if [[ $1 == .reset-prompt ]]; then
    (( _ZLE_RESETS++ ))
  fi
  return 0
}

source "$ENV_SCRIPT"
CONTEXT=start
COLUMNS=80
_omp_precmd
_kiseki_capture_prompt

# 1. Widen 80 -> 140: zero-subprocess fast rejustify
COLUMNS=140
TRAPWINCH
(( _OMP_REPAINT_CALLS == 0 )) || exit 11
(( _ZLE_RESETS == 1 )) || exit 12
[[ $PS1 == *"$(printf '%*s' 121 '')"*"「05:31」"* ]] || exit 13

# 2. Narrow 140 -> 40: zero-subprocess fast rejustify
COLUMNS=40
TRAPWINCH
(( _OMP_REPAINT_CALLS == 0 )) || exit 14
(( _ZLE_RESETS == 2 )) || exit 15
[[ $PS1 == *"$(printf '%*s' 21 '')"*"「05:31」"* ]] || exit 16

# 3. Overflow 40 -> 15: falls back to omp_repaint_prompt and hides right block
COLUMNS=15
TRAPWINCH
(( _OMP_REPAINT_CALLS == 1 )) || exit 17
(( _ZLE_RESETS == 3 )) || exit 18
[[ $PS1 != *"「05:31」"* ]] || exit 19
(( _KISEKI_MIN_RIGHT_WIDTH == 20 )) || exit 20

# 4. Stay narrow 15 -> 12: skips redundant omp_repaint_prompt
COLUMNS=12
TRAPWINCH
(( _OMP_REPAINT_CALLS == 1 )) || exit 21
(( _ZLE_RESETS == 3 )) || exit 22

# 5. Recover 12 -> 100: omp_repaint_prompt restores right block
COLUMNS=100
TRAPWINCH
(( _OMP_REPAINT_CALLS == 2 )) || exit 23
(( _ZLE_RESETS == 4 )) || exit 24
[[ $PS1 == *"$(printf '%*s' 81 '')"*"「05:31」"* ]] || exit 25

# 6. Widen after recovery 100 -> 120: fast rejustify works again
COLUMNS=120
TRAPWINCH
(( _OMP_REPAINT_CALLS == 2 )) || exit 26
(( _ZLE_RESETS == 5 )) || exit 27
[[ $PS1 == *"$(printf '%*s' 101 '')"*"「05:31」"* ]] || exit 28

# 7. Async streaming PS1 update at width 120, then widen 120 -> 150 preserves async segment
_gap95=$(printf '%*s' 95 '')
PS1=$'%{\x1b[31m%}「弐号機」 git%{\x1b[0m%}'"${_gap95}"$'%{\x1b[33m%}「05:31」%{\x1b[0m%}\n✦ '
COLUMNS=150
TRAPWINCH
(( _OMP_REPAINT_CALLS == 2 )) || exit 29
(( _ZLE_RESETS == 6 )) || exit 30
[[ $PS1 == *"「弐号機」 git"*"$(printf '%*s' 125 '')"*"「05:31」"* ]] || exit 31

# 8. Height-only resize (same COLUMNS=150), non-start CONTEXT, and non-Kiseki POSH_CONFIG are no-ops
TRAPWINCH
(( _ZLE_RESETS == 6 )) || exit 32
CONTEXT=cont COLUMNS=160 TRAPWINCH
(( _ZLE_RESETS == 6 )) || exit 33
POSH_CONFIG=/other/theme.json COLUMNS=160 TRAPWINCH
(( _ZLE_RESETS == 6 )) || exit 34

printf 'PASS\n'
"#;

    if let Some(out) = run_shell(
        &sandbox,
        "zsh",
        &["-fic", script],
        &[
            ("TEST_DIR", &sandbox.home()),
            ("ENV_SCRIPT", &config.join("generated/env.zsh")),
        ],
    ) {
        assert_eq!(out.trim(), "PASS");
    }
}
