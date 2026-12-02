use super::*;
use std::{
    fs,
    process::{Command, Stdio},
};

const CASES: &[(&str, bool)] = &[
    ("kimi", true),
    ("kimi -S", true),
    ("kimi --resume session-id", true),
    ("kimi -c --model 'model with spaces'", true),
    ("kimi --model=doctor --session acp", true),
    ("kimi --model", false),
    ("kimi --model '--help'", true),
    ("kimi --session --help", false),
    ("kimi -V", false),
    ("kimi --model m provider list", false),
    ("kimi --prompt='one shot'", false),
    ("kimi acp", false),
    ("mcode", true),
    ("mcode 'explain this diff' --model p/m", true),
    ("mcode --session", true),
    ("mcode --session exec --tui-mode fullscreen", true),
    ("mcode --resume id --advisor off", true),
    ("mcode --resume", false),
    ("mcode --system-prompt '--help' 'review changes'", true),
    ("mcode '--' '--example'", true),
    ("mcode '--' exec review", false),
    ("mcode --model p/m exec review", false),
    ("mcode --system-prompt exec app-server", false),
    ("mcode --continue --help", false),
    ("mcode acp", false),
    ("step", true),
    ("step -r", true),
    ("step --resume id --name 'session name'", true),
    ("step --mode text -C 'a b' 'first message' '@file'", true),
    ("step '--' --print", true),
    ("step --resume --sdk-stdio", false),
    ("step --name 'session name' -p query", false),
    ("step --mode rpc", false),
    ("step --mode=json", false),
    ("step --export file", false),
    ("step auth check", false),
    ("step --list-models", false),
    ("zcode", true),
    ("zcode tui --locale zh-CN", true),
    ("zcode --resume sess_123", true),
    ("zcode --resume --continue", false),
    ("zcode --resume", false),
    ("zcode --cwd 'a b' -c", true),
    ("zcode tui --disallowed-tools Bash Edit --continue", true),
    ("zcode --disallowedTools", false),
    ("zcode --cwd app-server --continue", true),
    ("zcode --cwd 'a b' app-server", false),
    ("zcode --continue --target objective", false),
    ("zcode -p x", false),
    ("zcode --json", false),
    ("zcode tui --help", false),
];

fn fake_commands(root: &Path) {
    for dir in ["stepcode", "smallstep", "relocated/theme"] {
        fs::create_dir_all(root.join(dir)).unwrap();
    }
    fs::write(root.join("relocated/theme/step-blue.json"), "{}").unwrap();
    for path in [
        "kimi",
        "mcode",
        "zcode",
        "stepcode/step",
        "smallstep/step",
        "relocated/step",
    ] {
        let executable = root.join(path);
        let code = if path == "smallstep/step" { 37 } else { 23 };
        fs::write(&executable, format!("#!/bin/sh\nif [ \"$2\" = 'probe value' ]; then printf '[%s][%s][%s]\\n' \"$1\" \"$2\" \"$3\"; fi\nexit {code}\n")).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&executable, fs::Permissions::from_mode(0o755)).unwrap();
        }
        #[cfg(windows)]
        fs::write(
            executable.with_extension("cmd"),
            format!("@if \"%~2\"==\"probe value\" echo [%~1][%~2][%~3]\r\n@exit /b {code}\r\n"),
        )
        .unwrap();
    }
}

fn check_wrappers(shell: ShellKind) {
    let name = shell.as_str();
    let available = Command::new(name).arg("--version").output();
    if !available.is_ok_and(|output| output.status.success()) {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    fake_commands(dir.path());
    let targets = ["kimi", "minimax-code", "stepcode", "zcode"].map(str::to_owned);
    let mut wrappers = String::new();
    match shell {
        ShellKind::Pwsh => append_pwsh_agent_wrappers(&mut wrappers, &targets),
        ShellKind::Fish => append_fish_agent_wrappers(&mut wrappers, &targets),
        ShellKind::Bash | ShellKind::Zsh => {
            append_posix_agent_wrappers(&mut wrappers, &targets, matches!(shell, ShellKind::Zsh));
        }
    }
    let original = wrappers.clone();
    let (setup, prefer_smallstep, assert_no_wrapper, reset, result, flags) = match shell {
        ShellKind::Pwsh => {
            wrappers = wrappers.replace(
                "[Console]::IsInputRedirected -or [Console]::IsOutputRedirected",
                "$false",
            );
            (
                "$env:STEP_INSTALL_DIR = Join-Path $PWD stepcode\n$env:PATH = \"$env:STEP_INSTALL_DIR$([IO.Path]::PathSeparator)$PWD$([IO.Path]::PathSeparator)$env:PATH\"\nfunction kiseki { if ($args[1] -eq 'enter') { $global:trace += $args[3] } else { $global:trace += '/leave' } }\n",
                "$env:PATH = \"$(Join-Path $PWD smallstep)$([IO.Path]::PathSeparator)$env:PATH\"\n",
                "if ((Get-Command step).CommandType -eq 'Function') { throw 'Smallstep wrapped' }\n",
                "$global:trace = ''\n", "\"${trace}:$LASTEXITCODE\"\n",
                &["-NoLogo", "-NoProfile", "-File"][..],
            )
        }
        ShellKind::Fish => {
            wrappers = wrappers.replace("not isatty stdin; or not isatty stdout", "false");
            (
                "set -gx STEP_INSTALL_DIR \"$PWD/stepcode\"\nset -gx PATH $STEP_INSTALL_DIR $PWD $PATH\nfunction kiseki\n  if test \"$argv[2]\" = enter\n    set -g trace \"$trace$argv[4]\"\n  else\n    set -g trace \"$trace/leave\"\n  end\nend\n",
                "set -gx PATH \"$PWD/smallstep\" $PATH\n", "if functions -q step; exit 91; end\n",
                "set -g trace ''\n", "echo \"$trace:$status\"\n",
                &["--no-config"][..],
            )
        }
        ShellKind::Bash | ShellKind::Zsh => {
            wrappers = wrappers.replace("! -t 0 || ! -t 1", "0 == 1");
            (
                "export STEP_INSTALL_DIR=\"$PWD/stepcode\" PATH=\"$PWD/stepcode:$PWD:$PATH\"\nkiseki() { if [[ $2 == enter ]]; then trace=\"$trace$4\"; else trace=\"$trace/leave\"; fi; }\n",
                "export PATH=\"$PWD/smallstep:$PATH\"\n", "if typeset -f step >/dev/null; then exit 91; fi\n",
                "trace=''\n", "echo \"$trace:$?\"\n",
                if matches!(shell, ShellKind::Bash) { &["--noprofile", "--norc"][..] } else { &["-f"][..] },
            )
        }
    };
    let native_pty =
        cfg!(unix) && !matches!(shell, ShellKind::Pwsh) && Path::new("/usr/bin/script").is_file();
    let wrappers = if native_pty { &original } else { &wrappers };
    let mut script = format!("{setup}{wrappers}");
    let mut expected = Vec::new();
    for &(call, interactive) in CASES {
        script.push_str(&format!("{reset}{call}\n{result}"));
        let id = match call.split_once(' ').map_or(call, |(cmd, _)| cmd) {
            "mcode" => "minimax-code",
            "step" => "stepcode",
            cmd => cmd,
        };
        expected.push(if interactive {
            format!("{id}/leave:23")
        } else {
            ":23".into()
        });
    }
    script.push_str(&format!("{reset}kimi --resume 'probe value' --plan\n{result}{reset}mcode exec 'probe value' --continue\n{result}"));
    expected.extend([
        "[--resume][probe value][--plan]".into(),
        "kimi/leave:23".into(),
        "[exec][probe value][--continue]".into(),
        ":23".into(),
    ]);
    script.push_str(&prefer_smallstep.replace("smallstep", "relocated"));
    script.push_str(&format!("{reset}step --continue\n{result}"));
    expected.push("stepcode/leave:23".into());
    script.push_str(&format!("{prefer_smallstep}{reset}step\n{result}{wrappers}{assert_no_wrapper}{reset}step ca health\n{result}"));
    expected.extend([":37".into(), ":37".into()]);
    if matches!(shell, ShellKind::Pwsh) {
        script.push_str(&format!("{reset}kimi -c | Out-Null\n{result}"));
        expected.push(":23".into());
    }
    let redirect = if native_pty { " </dev/null" } else { "" };
    script.push_str(&format!("{original}{reset}kimi -c{redirect}\n{result}"));
    expected.push(":23".into());
    let filename = if matches!(shell, ShellKind::Pwsh) {
        "probe.ps1"
    } else {
        "probe"
    };
    fs::write(dir.path().join(filename), script).unwrap();
    let mut command = if native_pty {
        let mut pty = Command::new("/usr/bin/script");
        if cfg!(target_os = "macos") {
            pty.args(["-q", "/dev/null", name])
                .args(flags)
                .arg(filename);
        } else {
            let invocation = format!("{name} {} {filename}", flags.join(" "));
            pty.args(["-q", "-c", &invocation, "/dev/null"]);
        }
        pty
    } else {
        let mut shell_command = Command::new(name);
        shell_command.args(flags).arg(filename);
        shell_command
    };
    command
        .current_dir(dir.path())
        .env("KISEKI_CONFIG_DIR", dir.path());
    let output = if native_pty && cfg!(target_os = "macos") {
        // macOS `script(1)` forwards EOF (`^D\b\b`) into the PTY when stdin is
        // `/dev/null` (as `Command::output()` configures). Keep an open pipe on
        // stdin until `script` exits so the PTY output stays clean.
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let _stdin = child.stdin.take();
        child.wait_with_output().unwrap()
    } else {
        command.output().unwrap()
    };
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{name}: {stderr}");
    let stdout = String::from_utf8(output.stdout).unwrap();
    let lines: Vec<_> = stdout.lines().collect();
    assert_eq!(lines.len(), expected.len(), "{name}: {stdout}\n{stderr}");
    for (index, (actual, wanted)) in lines.iter().zip(expected).enumerate() {
        let call = CASES
            .get(index)
            .map_or("passthrough or PATH change", |case| case.0);
        assert_eq!(*actual, wanted, "{name}: {call}\n{stderr}");
    }
}

#[test]
fn powershell_agent_launch_modes() {
    check_wrappers(ShellKind::Pwsh);
}

#[test]
fn bash_agent_launch_modes() {
    check_wrappers(ShellKind::Bash);
}

#[test]
fn zsh_agent_launch_modes() {
    check_wrappers(ShellKind::Zsh);
}

#[test]
fn fish_agent_launch_modes() {
    check_wrappers(ShellKind::Fish);
}
