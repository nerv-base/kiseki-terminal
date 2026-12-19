//! CLI integration tests.
//!
//! Every test runs the real `kiseki` binary against a throwaway `KISEKI_HOME`
//! and throwaway host config files, so the developer's dotfiles are never
//! touched.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::Value;
use tempfile::TempDir;

#[path = "cli/agent_channels.rs"]
mod agent_channels;

#[cfg(unix)]
#[path = "cli/shell_hooks.rs"]
mod shell_hooks;

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[path = "cli/terminal.rs"]
mod terminal;

struct Sandbox {
    dir: TempDir,
}

impl Sandbox {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("home");
        fs::create_dir_all(&home).unwrap();
        fs::create_dir_all(home.join(".config")).unwrap();
        #[cfg(unix)]
        {
            // A fixture reload must never signal the desktop or another test's Ghostty validator.
            std::fs::create_dir_all(dir.path().join("bin")).unwrap();
            std::os::unix::fs::symlink("/usr/bin/false", dir.path().join("bin/pkill")).unwrap();
        }
        fs::write(home.join(".zshrc"), "# user zshrc\nalias ll='ls -l'\n").unwrap();
        fs::write(
            home.join("ghostty-config"),
            "# user ghostty\nfont-size = 12\n",
        )
        .unwrap();
        fs::write(
            home.join("wt-settings.json"),
            "{\n  // keep this comment\n  \"profiles\": {\n    \"defaults\": {},\n    \"list\": [\n      { \"name\": \"PowerShell\", \"colorScheme\": \"One Half Dark\" }\n    ]\n  },\n  \"schemes\": [],\n  \"keybindings\": [{ \"keys\": \"ctrl+c\", \"command\": \"copy\" }]\n}\n",
        )
        .unwrap();
        Self { dir }
    }

    fn home(&self) -> PathBuf {
        self.dir.path().join("home")
    }

    fn kiseki_home(&self) -> PathBuf {
        self.dir.path().join("kiseki")
    }

    fn path(&self, name: &str) -> PathBuf {
        self.home().join(name)
    }

    fn command(&self) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_kiseki"));
        let path = std::env::var_os("PATH").unwrap_or_default();
        #[cfg(unix)]
        let path = std::env::join_paths(
            std::iter::once(self.dir.path().join("bin")).chain(std::env::split_paths(&path)),
        )
        .unwrap();
        command
            .env_clear()
            .env("PATH", path)
            .env("HOME", self.home())
            .env("TEMP", self.dir.path())
            .env("TMP", self.dir.path())
            .env("KISEKI_HOME", self.kiseki_home())
            .env("KISEKI_ZSHRC", self.path(".zshrc"))
            .env("KISEKI_GHOSTTY_CONFIG", self.path("ghostty-config"))
            .env("KISEKI_PWSH_PROFILE", self.path("profile.ps1"))
            .env("KISEKI_WT_SETTINGS", self.path("wt-settings.json"))
            .env("NO_COLOR", "1")
            .env("KISEKI_AUTO_FONTS", "0")
            .env("KISEKI_LANG", "en")
            .env("KISEKI_APPEARANCE", "dark")
            .env("KISEKI_POWER_SOURCE", "ac");
        command
    }

    fn run(&self, args: &[&str]) -> Output {
        self.command()
            .args(args)
            .output()
            .expect("kiseki binary runs")
    }

    fn run_ok(&self, args: &[&str]) -> Output {
        let output = self.run(args);
        assert!(
            output.status.success(),
            "kiseki {args:?} failed ({}):\nstdout={}\nstderr={}",
            output.status,
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        output
    }

    fn json(&self, args: &[&str]) -> Value {
        let output = self.run_ok(args);
        serde_json::from_slice(&output.stdout).unwrap_or_else(|error| {
            panic!(
                "kiseki {args:?} did not emit JSON: {error}\n{}",
                String::from_utf8_lossy(&output.stdout)
            )
        })
    }
}

#[cfg(target_os = "macos")]
fn apple_fixture(path: &Path, action: &str) -> Value {
    let out = Command::new("/usr/bin/osascript")
        .args([
            "-l",
            "JavaScript",
            "-e",
            include_str!("fixtures/apple-terminal.js"),
        ])
        .arg(path)
        .arg(action)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).unwrap()
}

#[cfg(target_os = "macos")]
#[test]
fn apple_terminal_profiles_survive_apply_user_edits_rollback_and_uninstall() {
    let sandbox = Sandbox::new();
    let prefs = sandbox.path("Library/Preferences/com.apple.Terminal.plist");
    fs::create_dir_all(prefs.parent().unwrap()).unwrap();
    let source = sandbox.path("terminal-profile-source.plist");
    std::os::unix::fs::symlink(&source, &prefs).unwrap();
    let fixture = |action| apple_fixture(&source, action);
    fixture("seed");
    let original = fixture("read");
    for flag in ["--dry-run", "--render-only"] {
        sandbox.run_ok(&["use", "nerv-eva", "--only", "apple-terminal", flag]);
        assert_eq!(fixture("read"), original);
    }
    let active = sandbox
        .command()
        .env("TERM_PROGRAM", "Apple_Terminal")
        .args(["use", "nerv-eva"])
        .output()
        .unwrap();
    assert!(
        active.status.success(),
        "{}",
        String::from_utf8_lossy(&active.stderr)
    );
    let applied = fixture("read");
    let palette: Value = serde_json::from_slice(
        &fs::read(sandbox.kiseki_home().join("generated/apple-terminal.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(applied["ansi"].as_array().unwrap().len(), 16);
    assert_eq!(
        applied["ansi"].to_string().to_lowercase(),
        palette["ansi"].to_string().to_lowercase()
    );
    assert_eq!(applied["size"].as_f64(), palette["fontSize"].as_f64());
    for key in [
        "tabs",
        "selected",
        "startup",
        "command",
        "buildKeys",
        "buildCommand",
    ] {
        assert_eq!(applied[key], original[key], "changed {key}");
    }
    fixture("edit");
    sandbox.run_ok(&["rollback", "--quiet"]);
    let edited = fixture("read");
    assert_eq!(edited["background"], "original");
    assert_eq!(edited["ansi"], original["ansi"]);
    assert_eq!(edited["text"], "#0000ff");
    assert_eq!(edited["command"], "echo changed later");
    sandbox.run_ok(&["use", "nerv-eva", "--only", "apple-terminal"]);
    fixture("edit");
    sandbox.run_ok(&["use", "nerv-eva", "--only", "apple-terminal"]);
    assert_eq!(fixture("read")["text"], "#0000ff");
    fixture("switch");
    sandbox.run_ok(&["use", "nerv-eva", "--only", "apple-terminal"]);
    let uninstall = sandbox.json(&["uninstall", "--json"]);
    assert_eq!(uninstall["incomplete"], false);
    let mut expected = edited;
    expected["selected"] = "Build SSH".into();
    assert_eq!(fixture("read"), expected);
    let receipt: Value = serde_json::from_slice(
        &fs::read(
            sandbox
                .kiseki_home()
                .join("data/apple-terminal-profile.json"),
        )
        .unwrap(),
    )
    .unwrap();
    assert!(receipt["profiles"].as_object().unwrap().is_empty());
    sandbox.run_ok(&["rollback", "--quiet"]);
    // This manual color equaled the original. Uninstall did not write it, so
    // reversing the uninstall must also leave it alone.
    assert_eq!(fixture("read")["text"], "#0000ff");
    sandbox.run_ok(&["uninstall"]);
    assert_eq!(fixture("read"), expected);
}

#[cfg(target_os = "macos")]
#[test]
fn apple_terminal_releases_observed_user_changes_until_uninstall() {
    let sandbox = Sandbox::new();
    let prefs = sandbox.path("Library/Preferences/com.apple.Terminal.plist");
    fs::create_dir_all(prefs.parent().unwrap()).unwrap();
    apple_fixture(&prefs, "seed");
    let apply = |theme| sandbox.run_ok(&["use", theme, "--only", "apple-terminal"]);
    apply("nerv-eva");
    let color = apple_fixture(&prefs, "read")["text"]
        .as_str()
        .unwrap()
        .to_owned();
    apple_fixture(&prefs, "edit");
    apply("kyoto-sakura");
    assert_eq!(apple_fixture(&prefs, "read")["text"], "#0000ff");
    sandbox.run_ok(&["rollback", "--quiet"]);
    apple_fixture(&prefs, &color);
    apply("kyoto-sakura");
    assert_eq!(apple_fixture(&prefs, "read")["text"], color);
    sandbox.run_ok(&["uninstall"]);
    assert_eq!(apple_fixture(&prefs, "read")["text"], color);
}

#[cfg(target_os = "macos")]
#[test]
fn apple_terminal_stale_install_and_uninstall_journals_leave_reinstall_alone() {
    let sandbox = Sandbox::new();
    let prefs = sandbox.path("Library/Preferences/com.apple.Terminal.plist");
    fs::create_dir_all(prefs.parent().unwrap()).unwrap();
    apple_fixture(&prefs, "seed");
    let original = apple_fixture(&prefs, "read");
    let apply = || sandbox.json(&["use", "nerv-eva", "--only", "apple-terminal", "--json"]);
    let uninstall = || sandbox.json(&["uninstall", "--json"]);
    let install_tx = apply()["txId"].as_str().unwrap().to_owned();
    let unhook_tx = uninstall()["transaction"]["txId"]
        .as_str()
        .unwrap()
        .to_owned();
    apply();
    let applied = apple_fixture(&prefs, "read");
    let receipt_path = sandbox
        .kiseki_home()
        .join("data/apple-terminal-profile.json");
    let receipt = fs::read(&receipt_path).unwrap();
    sandbox.run_ok(&["rollback", &install_tx]);
    assert_eq!(apple_fixture(&prefs, "read"), applied);
    assert_eq!(fs::read(&receipt_path).unwrap(), receipt);
    uninstall();
    let inactive_receipt = fs::read(&receipt_path).ok();
    sandbox.run_ok(&["rollback", &unhook_tx]);
    assert_eq!(apple_fixture(&prefs, "read"), original);
    assert_eq!(fs::read(&receipt_path).ok(), inactive_receipt);
}

#[cfg(target_os = "macos")]
#[test]
fn apple_terminal_unhook_identifies_the_original_preference_source() {
    let sandbox = Sandbox::new();
    let prefs = sandbox.path("Library/Preferences/com.apple.Terminal.plist");
    fs::create_dir_all(prefs.parent().unwrap()).unwrap();
    let first = sandbox.path("first.plist");
    let second = sandbox.path("second.plist");
    apple_fixture(&first, "seed");
    let original = apple_fixture(&first, "read");
    std::os::unix::fs::symlink(&first, &prefs).unwrap();
    sandbox.run_ok(&["use", "nerv-eva", "--only", "apple-terminal"]);
    fs::copy(&first, &second).unwrap();
    let applied = apple_fixture(&second, "read");
    fs::remove_file(&prefs).unwrap();
    std::os::unix::fs::symlink(&second, &prefs).unwrap();
    assert_eq!(sandbox.json(&["uninstall", "--json"])["incomplete"], true);
    assert_eq!(apple_fixture(&second, "read"), applied);
    fs::remove_file(&prefs).unwrap();
    std::os::unix::fs::symlink(&first, &prefs).unwrap();
    assert_eq!(sandbox.json(&["uninstall", "--json"])["incomplete"], false);
    assert_eq!(apple_fixture(&first, "read"), original);
}

#[cfg(target_os = "macos")]
#[test]
fn apple_terminal_invalid_preferences_preserve_recovery_and_other_targets() {
    let sandbox = Sandbox::new();
    let prefs = sandbox.path("Library/Preferences/com.apple.Terminal.plist");
    fs::create_dir_all(prefs.parent().unwrap()).unwrap();
    fs::write(&prefs, "not a plist").unwrap();
    let report = sandbox.json(&[
        "use",
        "nerv-eva",
        "--only",
        "apple-terminal,ghostty",
        "--json",
    ]);
    let targets = report["targets"].as_array().unwrap();
    assert!(targets
        .iter()
        .any(|t| t["adapter"] == "apple-terminal" && t["status"] == "render-only"));
    assert!(targets
        .iter()
        .any(|t| t["adapter"] == "ghostty" && t["status"] == "applied"));
    assert_eq!(fs::read(&prefs).unwrap(), b"not a plist");
}

#[cfg(unix)]
#[test]
fn doctor_fix_keeps_live_lock_with_empty_path() {
    let sandbox = Sandbox::new();
    fs::create_dir_all(sandbox.kiseki_home()).unwrap();
    let lock = sandbox.kiseki_home().join(".lock");
    fs::write(&lock, format!("pid={}\n", std::process::id())).unwrap();
    let output = sandbox
        .command()
        .env("PATH", "")
        .args(["doctor", "--fix"])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        lock.exists(),
        "doctor removed a lock held by this test process"
    );
}

#[test]
fn uninstall_restores_each_managed_windows_terminal_channel() {
    let sandbox = Sandbox::new();
    let stable = sandbox.path("stable.json");
    let preview = sandbox.path("preview.json");
    for (path, size) in [(&stable, 19), (&preview, 23)] {
        fs::write(
            path,
            format!(r#"{{"profiles":{{"defaults":{{"font":{{"size":{size}}}}}}}}}"#),
        )
        .unwrap();
    }
    for path in [&stable, &preview, &stable] {
        let output = sandbox
            .command()
            .env("KISEKI_WT_SETTINGS", path)
            .args(["use", "nerv-eva", "--only", "windows-terminal"])
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    sandbox.run_ok(&["uninstall"]);
    for (path, size) in [(&stable, 19), (&preview, 23)] {
        let settings: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
        assert_eq!(
            settings["profiles"]["defaults"]["font"]["size"],
            size,
            "{}",
            path.display()
        );
    }
}

#[test]
fn version_and_help_are_available() {
    let sandbox = Sandbox::new();
    let output = sandbox.run_ok(&["--version"]);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains(concat!("kiseki ", env!("CARGO_PKG_VERSION"))),
        "{stdout}"
    );

    let output = sandbox.run_ok(&["--lang", "zh", "--help"]);
    let stdout = String::from_utf8_lossy(&output.stdout);
    for command in [
        "use",
        "pick",
        "status",
        "compose",
        "profile",
        "doctor",
        "theme",
        "update",
        "shell-init",
    ] {
        assert!(
            stdout.contains(command),
            "help is missing {command}:\n{stdout}"
        );
    }
    assert!(
        stdout.contains("显示帮助信息"),
        "root help missing Chinese help flag:\n{stdout}"
    );
    assert!(
        stdout.contains("显示版本信息"),
        "root help missing Chinese version flag:\n{stdout}"
    );
    assert!(
        !stdout.contains("Print help"),
        "root help leaked English Print help:\n{stdout}"
    );
    assert!(
        !stdout.contains("Print version"),
        "root help leaked English Print version:\n{stdout}"
    );

    for sub in [
        &["--lang", "zh", "use", "--help"][..],
        &["--lang", "zh", "compose", "--help"][..],
        &["--lang", "zh", "theme", "--help"][..],
        &["--lang", "zh", "theme", "install", "--help"][..],
        &["--lang", "zh", "gallery", "search", "--help"][..],
        &["--lang", "zh", "update", "--help"][..],
        &["--lang", "zh", "update", "channel", "--help"][..],
        &["--lang", "zh", "migrate", "--help"][..],
    ] {
        let sub_output = sandbox.run_ok(sub);
        let sub_stdout = String::from_utf8_lossy(&sub_output.stdout);
        assert!(
            sub_stdout.contains("显示帮助信息"),
            "{sub:?}:\n{sub_stdout}"
        );
        assert!(!sub_stdout.contains("Print help"), "{sub:?}:\n{sub_stdout}");
    }

    let en_output = sandbox.run_ok(&["--lang", "en", "--help"]);
    let en_stdout = String::from_utf8_lossy(&en_output.stdout);
    assert!(en_stdout.contains("Print help"), "{en_stdout}");
    assert!(en_stdout.contains("Print version"), "{en_stdout}");
}

#[test]
fn dependencies_have_one_doctor_check_and_a_status_summary() {
    let sandbox = Sandbox::new();
    let deps = sandbox.json(&["deps", "--json"]);
    let tools = deps["tools"].as_array().unwrap();
    let expected_tools = if cfg!(windows) { 6 } else { 8 };
    assert_eq!(tools.len(), expected_tools);
    let missing = tools
        .iter()
        .filter(|tool| tool["status"] == "missing")
        .count();
    let incompatible = tools
        .iter()
        .filter(|tool| tool["compatible"] == false)
        .count();
    let status = sandbox.json(&["status", "--json"]);
    assert_eq!(status["deps"]["missing"], missing);
    assert_eq!(status["deps"]["incompatible"], incompatible);
    assert_eq!(
        status["deps"]["ready"],
        tools.len() - missing - incompatible
    );
    let doctor = sandbox.json(&["doctor", "--json"]);
    let checks = doctor["checks"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|check| check["name"].as_str().unwrap().starts_with("deps."))
        .collect::<Vec<_>>();
    assert_eq!(checks.len(), 1);
    assert_eq!(checks[0]["name"], "deps.summary");
    assert!(checks[0]["hint"].as_str().unwrap().contains("kiseki deps"));
    let help = sandbox.run_ok(&["fonts", "install", "--help"]);
    assert!(String::from_utf8_lossy(&help.stdout).contains("--concurrency"));
}

#[test]
fn theme_list_works_before_initialisation() {
    let sandbox = Sandbox::new();
    let json = sandbox.json(&["theme", "list", "--json"]);
    let themes = json["themes"].as_array().unwrap();
    assert_eq!(themes.len(), 4);
    let ids: Vec<&str> = themes.iter().filter_map(|t| t["id"].as_str()).collect();
    for expected in ["nerv-eva", "kyoto-sakura", "shinkai-rain", "starlight-8bit"] {
        assert!(ids.contains(&expected), "missing {expected} in {ids:?}");
    }
    assert!(themes.iter().all(|t| t["source"] == "bundled"));
}

#[test]
fn render_only_use_compiles_every_artifact_without_touching_hosts() {
    let sandbox = Sandbox::new();
    let zshrc_before = fs::read_to_string(sandbox.path(".zshrc")).unwrap();
    let ghostty_before = fs::read_to_string(sandbox.path("ghostty-config")).unwrap();
    let wt_before = fs::read_to_string(sandbox.path("wt-settings.json")).unwrap();

    let json = sandbox.json(&["use", "nerv-eva", "--render-only", "--json"]);
    assert_eq!(json["dryRun"], false);
    assert_eq!(json["renderOnly"], true);
    assert!(json["generation"].as_u64().unwrap() >= 2);

    for artifact in [
        "generated/ghostty.conf",
        "generated/env.zsh",
        "generated/env.ps1",
        "generated/prompt.omp.json",
        "generated/starship-palette.toml",
        "generated/fastfetch.jsonc",
        "generated/wt-visual.json",
        "generated/shaders/active.glsl",
        "generated/shaders/active.hlsl",
        "state.json",
        "state.gen",
    ] {
        assert!(
            sandbox.kiseki_home().join(artifact).exists(),
            "missing {artifact}"
        );
    }
    assert_eq!(
        fs::read_to_string(sandbox.path(".zshrc")).unwrap(),
        zshrc_before
    );
    assert_eq!(
        fs::read_to_string(sandbox.path("ghostty-config")).unwrap(),
        ghostty_before
    );
    assert_eq!(
        fs::read_to_string(sandbox.path("wt-settings.json")).unwrap(),
        wt_before
    );

    let status = sandbox.json(&["status", "--json"]);
    assert_eq!(status["state"]["activeTheme"], "nerv-eva");
    assert_eq!(status["theme"]["id"], "nerv-eva");
    assert!(status["artifacts"]
        .as_array()
        .unwrap()
        .iter()
        .any(|value| value == "shaders/active.glsl"));
}

#[test]
fn configured_dpi_scale_reaches_terminal_and_agent_font_artifacts() {
    let sandbox = Sandbox::new();
    fs::create_dir_all(sandbox.kiseki_home()).unwrap();
    fs::write(
        sandbox.kiseki_home().join("config.toml"),
        "dpiScale = 1.5\n",
    )
    .unwrap();
    sandbox.run_ok(&["use", "kyoto-sakura", "--render-only", "--quiet"]);
    let generated = sandbox.kiseki_home().join("generated");
    let expected = if cfg!(target_os = "macos") { 18 } else { 12 };
    for (artifact, field) in [
        ("ghostty.conf", "font-size = "),
        ("agents/ghostty.conf", "font-size = "),
        ("kitty.conf", "font_size "),
        ("wezterm.lua", "config.font_size = "),
        ("alacritty.toml", "size = "),
    ] {
        let content = fs::read_to_string(generated.join(artifact)).unwrap();
        let size = content
            .lines()
            .find_map(|line| line.trim().strip_prefix(field))
            .unwrap();
        assert_eq!(
            size.parse::<f64>().unwrap(),
            f64::from(expected),
            "{artifact}"
        );
    }
    let json = |name: &str| -> Value {
        serde_json::from_slice(&fs::read(generated.join(name)).unwrap()).unwrap()
    };
    let iterm = json("iterm2-dynamic-profile.json");
    assert!(iterm["Profiles"][0]["Normal Font"]
        .as_str()
        .unwrap()
        .ends_with(&format!(" {expected}")));
    assert_eq!(json("apple-terminal.json")["fontSize"], f64::from(expected));
    let wt = json("wt-visual.json");
    assert_eq!(wt["defaults"]["font"]["size"], 12.0);

    sandbox.run_ok(&[
        "font",
        "JetBrainsMono Nerd Font",
        "13",
        "--render-only",
        "--quiet",
    ]);
    let explicit = fs::read_to_string(generated.join("ghostty.conf")).unwrap();
    assert!(explicit.contains("font-size = 13.00"));
}

#[test]
fn generation_repairs_bundled_zsh_plugins_without_rewriting_matching_files() {
    let sandbox = Sandbox::new();
    let root = sandbox.kiseki_home().join("vendor/share/zsh");
    sandbox.run_ok(&["use", "nerv-eva", "--render-only", "--dry-run"]);
    assert!(!root.exists());

    let generate = || sandbox.run_ok(&["use", "nerv-eva", "--render-only"]);
    generate();
    let highlighted = root.join("zsh-syntax-highlighting/zsh-syntax-highlighting.zsh");
    let suggestions = root.join("zsh-autosuggestions/zsh-autosuggestions.zsh");
    assert!(root.join("LICENSE.zsh-syntax-highlighting").is_file());
    assert!(root.join("LICENSE.zsh-autosuggestions").is_file());
    assert!(root.join("NOTICE").is_file());
    assert!(highlighted.is_file());
    let old = std::time::UNIX_EPOCH + std::time::Duration::from_secs(946_684_800);
    fs::File::options()
        .write(true)
        .open(&highlighted)
        .unwrap()
        .set_times(fs::FileTimes::new().set_modified(old))
        .unwrap();
    fs::remove_file(&suggestions).unwrap();
    generate();
    assert!(suggestions.is_file());
    assert_eq!(highlighted.metadata().unwrap().modified().unwrap(), old);
}

#[test]
fn full_use_mounts_hosts_and_rollback_restores_them() {
    let sandbox = Sandbox::new();
    let json = sandbox.json(&["use", "nerv-eva", "--json"]);
    assert!(json["targets"]
        .as_array()
        .unwrap()
        .iter()
        .any(|target| target["status"] == "applied"));

    let zshrc = fs::read_to_string(sandbox.path(".zshrc")).unwrap();
    assert!(zshrc.contains("# user zshrc"));
    assert!(zshrc.contains("# >>> kiseki >>>"));
    assert!(zshrc.contains("add-zsh-hook precmd _kiseki_sync_hook"));
    assert!(!zshrc.contains("alias cat="));

    let ghostty = fs::read_to_string(sandbox.path("ghostty-config")).unwrap();
    assert!(ghostty.contains("# user ghostty"));
    assert!(ghostty.contains("config-file = ?"));

    let wt = fs::read_to_string(sandbox.path("wt-settings.json")).unwrap();
    assert!(wt.contains("// keep this comment"));
    assert!(wt.contains("\"colorScheme\": \"Kiseki: NERV UNIT-02\""));
    assert!(wt.contains("\"keys\": \"ctrl+c\""));

    let journals = sandbox.json(&["rollback", "--list", "--json"]);
    assert_eq!(journals["journals"].as_array().unwrap().len(), 1);
    let output = sandbox.run_ok(&["rollback", "--quiet"]);
    assert!(output.status.success());
    assert_eq!(
        fs::read_to_string(sandbox.path(".zshrc")).unwrap(),
        "# user zshrc\nalias ll='ls -l'\n"
    );
    assert_eq!(
        fs::read_to_string(sandbox.path("ghostty-config")).unwrap(),
        "# user ghostty\nfont-size = 12\n"
    );
    let wt = fs::read_to_string(sandbox.path("wt-settings.json")).unwrap();
    assert!(wt.contains("// keep this comment"));
    assert!(wt.contains("One Half Dark"));
    assert!(!wt.contains("Kiseki: NERV UNIT-02"));
}

#[test]
fn theme_validate_passes_for_the_official_pack() {
    let sandbox = Sandbox::new();
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../themes/nerv-eva");
    let json = sandbox.json(&["theme", "validate", path.to_str().unwrap(), "--json"]);
    assert_eq!(json["valid"], true);
    assert_eq!(json["files"], 9);
    let shaders = json["shaders"].as_array().unwrap();
    assert_eq!(shaders.len(), 4);
    assert!(shaders
        .iter()
        .all(|summary| summary.as_str().unwrap().contains("ok")));
}

#[test]
fn invalid_theme_is_rejected_with_a_nonzero_exit() {
    let sandbox = Sandbox::new();
    let output = sandbox.run(&["use", "not-a-theme"]);
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("not-a-theme"), "{stderr}");
}

#[test]
fn doctor_reports_after_use_and_fix_is_safe() {
    let sandbox = Sandbox::new();
    sandbox.run_ok(&["use", "nerv-eva", "--render-only", "--quiet"]);
    let json = sandbox.json(&["doctor", "--json"]);
    let checks = json["checks"].as_array().unwrap();
    assert!(!checks.is_empty());
    assert!(checks.iter().any(|check| check["name"] == "state.active"));
    assert!(checks
        .iter()
        .any(|check| check["name"] == "adapter.zsh.detect"));
    let output = sandbox.run_ok(&["doctor", "--fix", "--quiet"]);
    assert!(output.status.success());
}

#[test]
fn shell_init_is_zero_fork_and_completions_are_generated() {
    let sandbox = Sandbox::new();
    let output = sandbox.run_ok(&["shell-init", "zsh"]);
    let script = String::from_utf8_lossy(&output.stdout);
    assert!(script.contains("_kiseki_sync_hook"));
    assert!(script.contains("state.gen"));
    assert!(!script.contains("$("));

    let output = sandbox.run_ok(&["shell-init", "pwsh"]);
    let script = String::from_utf8_lossy(&output.stdout);
    assert!(script.contains("[System.IO.File]::ReadAllText"));

    let output = sandbox.run_ok(&["completions", "zsh"]);
    let script = String::from_utf8_lossy(&output.stdout);
    assert!(script.starts_with("#compdef kiseki"), "{script}");

    let output = sandbox.run_ok(&["completions", "bash"]);
    assert!(!output.stdout.is_empty());
}

#[test]
fn recover_safe_forces_static_profile() {
    let sandbox = Sandbox::new();
    sandbox.run_ok(&[
        "use",
        "nerv-eva",
        "--profile",
        "eco",
        "--render-only",
        "--quiet",
    ]);
    let json = sandbox.json(&["recover", "--safe", "--json"]);
    assert_eq!(json["state"]["rendering"]["profile"], "static");
    let status = sandbox.json(&["status", "--json"]);
    assert_eq!(status["state"]["rendering"]["profile"], "static");
    let state: Value = serde_json::from_str(
        &fs::read_to_string(sandbox.kiseki_home().join("state.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(state["rendering"]["profile"], "static");
}

#[test]
fn profile_live_bg_and_font_round_trip_through_state() {
    let sandbox = Sandbox::new();
    sandbox.run_ok(&["use", "nerv-eva", "--render-only", "--quiet"]);
    sandbox.run_ok(&["profile", "eco", "--render-only", "--quiet"]);
    let profile_json = sandbox.json(&["profile", "--json"]);
    assert_eq!(profile_json["profile"], "eco");
    assert_eq!(
        profile_json["declaredShaderProfiles"],
        serde_json::json!(["eco", "balanced"])
    );
    assert_eq!(
        profile_json["availableProfiles"],
        serde_json::json!(["static", "eco", "balanced", "accessibility"])
    );
    sandbox.run_ok(&["bg", "0.55", "--render-only", "--quiet"]);
    sandbox.run_ok(&[
        "font",
        "JetBrainsMono Nerd Font",
        "14",
        "--render-only",
        "--quiet",
    ]);
    let state = sandbox.json(&["status", "--json"]);
    assert_eq!(state["state"]["rendering"]["profile"], "eco");
    assert!(state["state"]["rendering"].get("crt").is_none());
    assert_eq!(state["state"]["rendering"]["bgOpacityOverride"], 0.55);
    assert_eq!(state["state"]["typography"]["sizeOverridePt"], 14.0);
}

#[test]
fn compose_and_reset_mix_layers() {
    let sandbox = Sandbox::new();
    sandbox.run_ok(&["use", "nerv-eva", "--render-only", "--quiet"]);
    sandbox.run_ok(&[
        "compose",
        "--atmosphere",
        "nerv-eva",
        "--palette",
        "nerv-eva",
        "--render-only",
        "--quiet",
    ]);
    let state = sandbox.json(&["status", "--json"]);
    assert_eq!(state["state"]["composition"]["atmosphere"], "nerv-eva");
    assert_eq!(state["state"]["composition"]["palette"], "nerv-eva");
    sandbox.run_ok(&["compose", "--reset", "--render-only", "--quiet"]);
    let state = sandbox.json(&["status", "--json"]);
    assert!(state["state"]["composition"]["palette"].is_null());
}

#[test]
fn init_non_interactive_is_safe_and_idempotent() {
    let sandbox = Sandbox::new();
    let output = sandbox.run_ok(&["init", "--non-interactive", "--quiet"]);
    assert!(output.status.success());
    let config = fs::read_to_string(sandbox.kiseki_home().join("config.toml")).unwrap();
    assert!(config.contains("managed-template"));
    let state = sandbox.json(&["status", "--json"]);
    assert_eq!(state["state"]["activeTheme"], "nerv-eva");
    // Re-running init must not fail or duplicate anchors.
    sandbox.run_ok(&["init", "--non-interactive", "--quiet"]);
    let zshrc = fs::read_to_string(sandbox.path(".zshrc")).unwrap();
    assert_eq!(zshrc.matches("# >>> kiseki >>>").count(), 1);
}

#[test]
fn dry_run_reports_but_writes_nothing() {
    let sandbox = Sandbox::new();
    let output = sandbox.json(&["use", "nerv-eva", "--dry-run", "--json"]);
    assert_eq!(output["dryRun"], true);
    assert!(!sandbox.kiseki_home().join("state.json").exists());
    assert!(!sandbox.kiseki_home().join("generated").exists());
    assert!(!sandbox.kiseki_home().join("data").join("journal").exists());
    // No theme materialisation either: the store is not even created.
    assert!(!sandbox.kiseki_home().join("data").join("themes").exists());
    assert!(!sandbox
        .kiseki_home()
        .join("data/themes/official/.versions.json")
        .exists());
    // Not even the KISEKI_HOME root (created by the transaction lock) appears.
    assert!(!sandbox.kiseki_home().exists());
}

#[test]
fn pick_is_safe_without_a_tty() {
    let sandbox = Sandbox::new();
    let json = sandbox.json(&["pick", "--json"]);
    assert_eq!(json["cancelled"], true);
    assert!(!sandbox.kiseki_home().join("state.json").exists());
}

#[test]
fn only_filter_limits_host_writes() {
    let sandbox = Sandbox::new();
    let zshrc_before = fs::read_to_string(sandbox.path(".zshrc")).unwrap();
    sandbox.run_ok(&["use", "nerv-eva", "--only", "ghostty", "--quiet"]);
    assert_eq!(
        fs::read_to_string(sandbox.path(".zshrc")).unwrap(),
        zshrc_before
    );
    let ghostty = fs::read_to_string(sandbox.path("ghostty-config")).unwrap();
    assert!(ghostty.contains("# >>> kiseki >>>"));
}

#[test]
fn migrate_detects_plans_and_applies_a_v1_installation() {
    let sandbox = Sandbox::new();
    let legacy = sandbox.home().join(".config").join("kiseki-terminal");
    fs::create_dir_all(&legacy).unwrap();
    fs::write(legacy.join("current-theme.txt"), "nerv-eva\n").unwrap();
    fs::write(legacy.join("live-mode.txt"), "on\n").unwrap();
    fs::write(legacy.join("crt-mode.txt"), "on\n").unwrap();
    fs::write(legacy.join("bg-opacity.txt"), "0.42\n").unwrap();
    let shim = sandbox.home().join("bin").join("theme");
    fs::create_dir_all(shim.parent().unwrap()).unwrap();
    fs::write(
        &shim,
        "#!/bin/sh\n# kiseki-terminal-shim\nexec kiseki use \"$@\"\n",
    )
    .unwrap();
    fs::write(
        legacy.join("installed-shims.txt"),
        format!("{}\n", shim.display()),
    )
    .unwrap();
    fs::write(
        sandbox.path(".zshrc"),
        "# user\n# >>> kiseki-terminal >>>\nsource ~/.kiseki-terminal/env.zsh\n# <<< kiseki-terminal <<<\n",
    )
    .unwrap();
    fs::write(legacy.join("env.zsh"), "export OLD=1\n").unwrap();

    let plan = sandbox.json(&["migrate", "--json"]);
    assert_eq!(plan["applied"], false);
    assert!(plan["plan"]
        .as_array()
        .unwrap()
        .iter()
        .any(|line| line.as_str().unwrap().contains("remove v1 hooks")));

    let applied = sandbox.json(&["migrate", "--apply", "--json"]);
    assert_eq!(applied["applied"], true);
    assert_eq!(applied["state"]["activeTheme"], "nerv-eva");
    assert_eq!(applied["state"]["rendering"]["bgOpacityOverride"], 0.42);
    let zshrc = fs::read_to_string(sandbox.path(".zshrc")).unwrap();
    assert!(zshrc.contains("# user"));
    assert!(!zshrc.contains("kiseki-terminal"));
    assert!(!shim.exists());
    let backup = applied["backup"].as_str().unwrap();
    assert!(Path::new(backup)
        .join("legacy")
        .join("current-theme.txt")
        .exists());
}

#[test]
fn uninstall_removes_hooks_and_optionally_purges() {
    let sandbox = Sandbox::new();
    sandbox.run_ok(&["init", "--non-interactive", "--quiet"]);
    assert!(fs::read_to_string(sandbox.path(".zshrc"))
        .unwrap()
        .contains("# >>> kiseki >>>"));
    sandbox.run_ok(&["uninstall", "--json"]);
    let zshrc = fs::read_to_string(sandbox.path(".zshrc")).unwrap();
    assert!(!zshrc.contains("# >>> kiseki >>>"));
    assert!(!sandbox.kiseki_home().join("state.json").exists());
    assert!(!sandbox.kiseki_home().join("generated").exists());
    // Themes and journal survive a normal uninstall.
    assert!(sandbox
        .kiseki_home()
        .join("data")
        .join("themes")
        .join("official")
        .join("nerv-eva")
        .exists());

    sandbox.run_ok(&["uninstall", "--purge", "--quiet"]);
    assert!(!sandbox.kiseki_home().join("data").exists());
    assert!(!sandbox.kiseki_home().join("cache").exists());
}

#[test]
fn community_theme_install_info_and_remove() {
    let sandbox = Sandbox::new();
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../themes/nerv-eva");
    let installed = sandbox.json(&[
        "theme",
        "install",
        source.to_str().unwrap(),
        "--force",
        "--json",
    ]);
    assert_eq!(installed["id"], "nerv-eva");
    assert!(installed["files"].as_u64().unwrap() >= 9);

    let list = sandbox.json(&["theme", "list", "--json"]);
    let entry = list["themes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["id"] == "nerv-eva")
        .unwrap();
    assert_eq!(entry["source"], "community");

    let info = sandbox.json(&["theme", "info", "nerv-eva", "--json"]);
    assert_eq!(info["manifest"]["id"], "nerv-eva");
    assert!(info["contrast"]
        .as_array()
        .unwrap()
        .iter()
        .any(|check| check["passes"] == true));

    sandbox.run_ok(&["theme", "remove", "nerv-eva", "--json"]);
    let list = sandbox.json(&["theme", "list", "--json"]);
    let entry = list["themes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["id"] == "nerv-eva")
        .unwrap();
    assert_eq!(entry["source"], "bundled");
}

#[test]
fn fonts_status_reports_catalog_resolution() {
    let sandbox = Sandbox::new();
    sandbox.run_ok(&["use", "nerv-eva", "--render-only", "--quiet"]);
    let json = sandbox.json(&["fonts", "status", "--json"]);
    let families = json["families"].as_array().unwrap();
    assert_eq!(families.len(), 2);
    assert_eq!(families[0]["requested"], "jetbrains-mono-nf");
    assert_eq!(families[0]["catalogId"], "jetbrains-mono-nf");
    assert!(families[0]["resolvedFamily"]
        .as_str()
        .unwrap()
        .contains("JetBrainsMono"));
}

#[test]
fn shell_init_json_and_unsupported_shell_fail() {
    let sandbox = Sandbox::new();
    let json = sandbox.json(&["shell-init", "pwsh", "--json"]);
    assert!(json["script"].as_str().unwrap().contains("KisekiSyncHook"));
    let bash = sandbox.json(&["shell-init", "bash", "--json"]);
    assert!(bash["script"].as_str().unwrap().contains("PROMPT_COMMAND"));
    let fish = sandbox.json(&["shell-init", "fish", "--json"]);
    assert!(fish["script"].as_str().unwrap().contains("fish_prompt"));
    let output = sandbox.run(&["shell-init", "csh"]);
    assert!(!output.status.success());
}

#[test]
fn appearance_auto_is_accepted_and_persisted() {
    let sandbox = Sandbox::new();
    sandbox.run_ok(&[
        "use",
        "nerv-eva",
        "--appearance",
        "auto",
        "--render-only",
        "--quiet",
    ]);
    let status = sandbox.json(&["status", "--json"]);
    assert_eq!(status["state"]["appearanceMode"], "auto");
    assert_eq!(status["state"]["activeTheme"], "nerv-eva");
}

// ---------------------------------------------------------------------------
// Round 1 review regressions
// ---------------------------------------------------------------------------

#[test]
fn dry_run_uninstall_purge_leaves_every_file_intact() {
    let sandbox = Sandbox::new();
    sandbox.run_ok(&["init", "--non-interactive", "--quiet"]);
    let zshrc_before = fs::read_to_string(sandbox.path(".zshrc")).unwrap();
    let ghostty_before = fs::read_to_string(sandbox.path("ghostty-config")).unwrap();
    let wt_before = fs::read_to_string(sandbox.path("wt-settings.json")).unwrap();
    let state_before = fs::read_to_string(sandbox.kiseki_home().join("state.json")).unwrap();

    let json = sandbox.json(&["uninstall", "--purge", "--dry-run", "--json"]);
    assert_eq!(json["purged"], true);
    assert_eq!(
        fs::read_to_string(sandbox.path(".zshrc")).unwrap(),
        zshrc_before
    );
    assert_eq!(
        fs::read_to_string(sandbox.path("ghostty-config")).unwrap(),
        ghostty_before
    );
    assert_eq!(
        fs::read_to_string(sandbox.path("wt-settings.json")).unwrap(),
        wt_before
    );
    assert_eq!(
        fs::read_to_string(sandbox.kiseki_home().join("state.json")).unwrap(),
        state_before
    );
    assert!(sandbox.kiseki_home().join("generated").exists());
    assert!(sandbox
        .kiseki_home()
        .join("data")
        .join("themes")
        .join("official")
        .join("nerv-eva")
        .exists());
}

#[test]
fn dry_run_theme_install_remove_and_font_lock_write_nothing() {
    let sandbox = Sandbox::new();
    sandbox.run_ok(&["use", "nerv-eva", "--render-only", "--quiet"]);
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../themes/nerv-eva");
    let config_before =
        fs::read_to_string(sandbox.kiseki_home().join("config.toml")).unwrap_or_default();

    sandbox.json(&[
        "theme",
        "install",
        source.to_str().unwrap(),
        "--force",
        "--dry-run",
        "--json",
    ]);
    assert!(!sandbox
        .kiseki_home()
        .join("data")
        .join("themes")
        .join("community")
        .join("nerv-eva")
        .exists());

    sandbox.json(&[
        "font",
        "JetBrainsMono Nerd Font",
        "--lock",
        "--dry-run",
        "--json",
    ]);
    assert_eq!(
        fs::read_to_string(sandbox.kiseki_home().join("config.toml")).unwrap_or_default(),
        config_before
    );

    // Migration is planned but never executed.
    let legacy = sandbox.home().join(".config").join("kiseki-terminal");
    fs::create_dir_all(&legacy).unwrap();
    fs::write(legacy.join("current-theme.txt"), "nerv-eva\n").unwrap();
    fs::write(
        sandbox.path(".zshrc"),
        "# user\n# >>> kiseki-terminal >>>\nsource old\n# <<< kiseki-terminal <<<\n",
    )
    .unwrap();
    let planned = sandbox.json(&["migrate", "--apply", "--dry-run", "--json"]);
    assert_eq!(planned["applied"], false);
    assert_eq!(planned["dryRun"], true);
    assert!(fs::read_to_string(sandbox.path(".zshrc"))
        .unwrap()
        .contains("# >>> kiseki-terminal >>>"));
}

#[test]
fn font_unlock_clears_both_the_config_and_state_flags() {
    let sandbox = Sandbox::new();
    sandbox.run_ok(&["use", "nerv-eva", "--render-only", "--quiet"]);
    sandbox.run_ok(&[
        "font",
        "JetBrainsMono Nerd Font",
        "14",
        "--lock",
        "--render-only",
        "--quiet",
    ]);
    let state = sandbox.json(&["status", "--json"]);
    assert_eq!(state["state"]["typography"]["locked"], true);
    assert_eq!(state["config"]["fontLocked"], true);

    sandbox.run_ok(&[
        "font",
        "JetBrainsMono Nerd Font",
        "--unlock",
        "--render-only",
        "--quiet",
    ]);
    let state = sandbox.json(&["status", "--json"]);
    assert_eq!(state["state"]["typography"]["locked"], false);
    assert_eq!(state["config"]["fontLocked"], false);
    // The override itself survives the unlock until the next theme switch.
    assert_eq!(state["state"]["typography"]["sizeOverridePt"], 14.0);

    // Switching themes once unlocked lets the new theme supply its own font stack.
    sandbox.run_ok(&["use", "kyoto-sakura", "--render-only", "--quiet"]);
    let after_switch = sandbox.json(&["status", "--json"]);
    assert!(after_switch["state"]["typography"]["styleOverride"].is_null());
    assert!(after_switch["state"]["typography"]["sizeOverridePt"].is_null());
}

#[test]
fn enabled_adapters_intersect_with_only() {
    let sandbox = Sandbox::new();
    fs::create_dir_all(sandbox.kiseki_home()).unwrap();
    fs::write(
        sandbox.kiseki_home().join("config.toml"),
        "enabledAdapters = [\"ghostty\"]\n",
    )
    .unwrap();
    let zshrc_before = fs::read_to_string(sandbox.path(".zshrc")).unwrap();
    sandbox.run_ok(&["use", "nerv-eva", "--quiet"]);
    assert_eq!(
        fs::read_to_string(sandbox.path(".zshrc")).unwrap(),
        zshrc_before
    );
    assert!(fs::read_to_string(sandbox.path("ghostty-config"))
        .unwrap()
        .contains("# >>> kiseki >>>"));

    // An intersection that is empty runs zero adapters, not every adapter.
    sandbox.run_ok(&["use", "nerv-eva", "--only", "zsh", "--quiet"]);
    assert_eq!(
        fs::read_to_string(sandbox.path(".zshrc")).unwrap(),
        zshrc_before
    );
    let ghostty = fs::read_to_string(sandbox.path("ghostty-config")).unwrap();
    assert!(!ghostty.contains("_kiseki"), "{ghostty}");
}

#[test]
fn pick_writes_nothing_before_a_selection_is_confirmed() {
    let sandbox = Sandbox::new();
    let json = sandbox.json(&["pick", "--json"]);
    assert_eq!(json["cancelled"], true);
    let official = sandbox
        .kiseki_home()
        .join("data")
        .join("themes")
        .join("official");
    assert!(!official.join("nerv-eva").exists());
    assert!(!official.join(".versions.json").exists());
}

#[test]
fn theme_validate_json_emits_exactly_one_document_and_fails() {
    let sandbox = Sandbox::new();
    let dir = sandbox.dir.path().join("bad-pack");
    fs::create_dir_all(dir.join("assets")).unwrap();
    fs::write(dir.join("manifest.json"), "{\"id\": \"Bad\"}").unwrap();
    fs::write(dir.join("evil.lua"), "os.execute('rm -rf /')").unwrap();
    let output = sandbox.run(&["theme", "validate", dir.to_str().unwrap(), "--json"]);
    assert!(!output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    let parsed: Value = serde_json::from_str(&stdout)
        .unwrap_or_else(|error| panic!("expected exactly one JSON document ({error}):\n{stdout}"));
    assert_eq!(parsed["valid"], false);
    assert!(parsed.get("error").is_none(), "{parsed}");
    assert!(parsed["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .any(|diagnostic| diagnostic["code"] == "security.file-not-allowed"));
}

#[test]
fn doctor_json_exits_nonzero_with_one_document_when_blocking() {
    let sandbox = Sandbox::new();
    fs::create_dir_all(sandbox.kiseki_home()).unwrap();
    fs::write(
        sandbox.kiseki_home().join("config.toml"),
        "not = [valid = toml",
    )
    .unwrap();
    let output = sandbox.run(&["doctor", "--json"]);
    assert!(!output.status.success(), "doctor must exit non-zero");
    let stdout = String::from_utf8_lossy(&output.stdout);
    let parsed: Value = serde_json::from_str(&stdout)
        .unwrap_or_else(|error| panic!("expected exactly one JSON document ({error}):\n{stdout}"));
    assert_eq!(parsed["hasErrors"], true);
    assert!(parsed["checks"]
        .as_array()
        .unwrap()
        .iter()
        .any(|check| check["name"] == "config.parse" && check["status"] == "error"));
}

#[test]
fn recover_safe_starts_with_a_corrupt_state_file() {
    let sandbox = Sandbox::new();
    sandbox.run_ok(&[
        "use",
        "nerv-eva",
        "--profile",
        "eco",
        "--render-only",
        "--quiet",
    ]);
    fs::write(sandbox.kiseki_home().join("state.json"), "{ not json").unwrap();
    let json = sandbox.json(&["recover", "--safe", "--json"]);
    assert_eq!(json["state"]["rendering"]["profile"], "static");
    assert_eq!(json["state"]["activeTheme"], "nerv-eva");
    let state: Value = serde_json::from_str(
        &fs::read_to_string(sandbox.kiseki_home().join("state.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(state["rendering"]["profile"], "static");
}

#[test]
fn recover_safe_falls_back_to_the_bundled_theme_when_the_pack_is_damaged() {
    let sandbox = Sandbox::new();
    sandbox.run_ok(&["use", "nerv-eva", "--render-only", "--quiet"]);
    // Break the installed pack's tokens so loading it fails validation.
    let tokens = sandbox
        .kiseki_home()
        .join("data/themes/official/nerv-eva/tokens.json");
    fs::write(&tokens, "{ definitely not tokens }").unwrap();
    let json = sandbox.json(&["recover", "--safe", "--json"]);
    assert_eq!(json["state"]["rendering"]["profile"], "static");
    assert_eq!(json["state"]["activeTheme"], "nerv-eva");
    // The static artefacts were mounted before the state commit.
    assert!(sandbox
        .kiseki_home()
        .join("generated")
        .join("ghostty.conf")
        .exists());
    let ghostty = fs::read_to_string(sandbox.kiseki_home().join("generated/ghostty.conf")).unwrap();
    assert!(ghostty.contains("custom-shader =\n"), "{ghostty}");
    assert!(
        ghostty.contains("custom-shader-animation = false\n"),
        "{ghostty}"
    );
    assert!(!ghostty.contains("active.glsl"), "{ghostty}");
}

#[test]
fn init_preserves_a_v1_static_profile() {
    let sandbox = Sandbox::new();
    let legacy = sandbox.home().join(".config").join("kiseki-terminal");
    fs::create_dir_all(&legacy).unwrap();
    fs::write(legacy.join("current-theme.txt"), "nerv-eva\n").unwrap();
    fs::write(legacy.join("live-mode.txt"), "off\n").unwrap();
    let output = sandbox.run_ok(&["init", "--non-interactive", "--quiet"]);
    assert!(output.status.success());
    let state = sandbox.json(&["status", "--json"]);
    assert_eq!(state["state"]["rendering"]["profile"], "static");
}

#[test]
fn compose_donor_assets_come_from_the_donor_pack() {
    let sandbox = Sandbox::new();
    // Install a second pack with a distinct wallpaper so the donor root is
    // observable in the generated Windows Terminal payload.
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../themes/nerv-eva");
    sandbox.json(&[
        "theme",
        "install",
        source.to_str().unwrap(),
        "--force",
        "--json",
    ]);
    let community = sandbox.kiseki_home().join("data/themes/community/nerv-eva");
    let manifest = community.join("manifest.json");
    let mut value: Value = serde_json::from_str(&fs::read_to_string(&manifest).unwrap()).unwrap();
    value["id"] = serde_json::json!("donor-atmos");
    value["name"] = serde_json::json!("Donor Atmosphere");
    fs::write(&manifest, serde_json::to_string_pretty(&value).unwrap()).unwrap();
    // Move the directory to the donor id.
    let donor = sandbox
        .kiseki_home()
        .join("data/themes/community/donor-atmos");
    fs::rename(&community, &donor).unwrap();

    sandbox.run_ok(&["use", "nerv-eva", "--render-only", "--quiet"]);
    sandbox.run_ok(&[
        "compose",
        "--atmosphere",
        "donor-atmos",
        "--render-only",
        "--quiet",
    ]);
    let payload: Value = serde_json::from_str(
        &fs::read_to_string(sandbox.kiseki_home().join("generated/wt-visual.json")).unwrap(),
    )
    .unwrap();
    let wallpaper = payload["defaults"]["experimental.pixelShaderImagePath"]
        .as_str()
        .unwrap();
    assert!(wallpaper.contains("donor-atmos"), "{wallpaper}");
    assert_eq!(
        payload["defaults"]["backgroundImage"].as_str(),
        Some(wallpaper)
    );
    let shader = payload["defaults"]["experimental.pixelShaderPath"]
        .as_str()
        .unwrap();
    assert!(shader.ends_with("active.hlsl"), "{shader}");
}

// ---------------------------------------------------------------------------
// Round 2 review regressions
// ---------------------------------------------------------------------------

fn snapshot(root: &Path) -> Vec<(String, Vec<u8>)> {
    fn visit(root: &Path, dir: &Path, out: &mut Vec<(String, Vec<u8>)>) {
        let mut entries: Vec<_> = fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .collect();
        entries.sort();
        for path in entries {
            let metadata = fs::symlink_metadata(&path).unwrap();
            if metadata.is_dir() {
                visit(root, &path, out);
            } else {
                let relative = path
                    .strip_prefix(root)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/");
                out.push((relative, fs::read(&path).unwrap()));
            }
        }
    }
    let mut out = Vec::new();
    if root.exists() {
        visit(root, root, &mut out);
    }
    out
}

#[test]
fn recover_safe_dry_run_with_a_corrupt_state_and_a_journal_writes_nothing() {
    let sandbox = Sandbox::new();
    sandbox.run_ok(&["use", "nerv-eva", "--render-only", "--quiet"]);
    assert!(sandbox
        .kiseki_home()
        .join("data")
        .join("journal")
        .read_dir()
        .unwrap()
        .any(|entry| entry.unwrap().path().is_dir()));
    fs::write(sandbox.kiseki_home().join("state.json"), "{ not json").unwrap();
    let before = snapshot(&sandbox.kiseki_home());

    let json = sandbox.json(&["recover", "--safe", "--dry-run", "--json"]);
    assert_eq!(json["dryRun"], true);
    assert_eq!(
        snapshot(&sandbox.kiseki_home()),
        before,
        "recover --safe --dry-run must not mutate a single file"
    );
}

#[test]
fn recover_safe_fails_when_the_generated_config_is_read_only() {
    let sandbox = Sandbox::new();
    sandbox.run_ok(&[
        "use",
        "nerv-eva",
        "--profile",
        "balanced",
        "--render-only",
        "--quiet",
    ]);
    let generated = sandbox.kiseki_home().join("generated/ghostty.conf");
    let before = fs::read_to_string(&generated).unwrap();
    assert!(before.contains("custom-shader"), "{before}");
    let mut permissions = fs::metadata(&generated).unwrap().permissions();
    permissions.set_readonly(true);
    fs::set_permissions(&generated, permissions).unwrap();

    let output = sandbox.run(&["recover", "--safe", "--json"]);
    assert!(
        !output.status.success(),
        "a live shader must not be reported as recovered"
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    let parsed: Value = serde_json::from_str(&stdout)
        .unwrap_or_else(|error| panic!("expected one JSON document ({error}):\n{stdout}"));
    let targets = parsed["transaction"]["targets"].as_array().unwrap();
    assert!(
        targets.iter().any(|target| {
            target["target"].as_str().unwrap().ends_with("ghostty.conf")
                && matches!(target["status"].as_str().unwrap(), "failed" | "rolled-back")
        }),
        "{targets:?}"
    );
    // The dynamic shader is indeed still live on disk.
    assert!(fs::read_to_string(&generated)
        .unwrap()
        .contains("custom-shader"));
}

#[test]
fn recover_safe_drops_a_missing_composition_donor() {
    let sandbox = Sandbox::new();
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../themes/nerv-eva");
    sandbox.json(&[
        "theme",
        "install",
        source.to_str().unwrap(),
        "--force",
        "--json",
    ]);
    let community = sandbox.kiseki_home().join("data/themes/community/nerv-eva");
    let manifest = community.join("manifest.json");
    let mut value: Value = serde_json::from_str(&fs::read_to_string(&manifest).unwrap()).unwrap();
    value["id"] = serde_json::json!("donor-atmos");
    value["name"] = serde_json::json!("Donor Atmosphere");
    fs::write(&manifest, serde_json::to_string_pretty(&value).unwrap()).unwrap();
    let donor = sandbox
        .kiseki_home()
        .join("data/themes/community/donor-atmos");
    fs::rename(&community, &donor).unwrap();

    sandbox.run_ok(&["use", "nerv-eva", "--render-only", "--quiet"]);
    sandbox.run_ok(&[
        "compose",
        "--atmosphere",
        "donor-atmos",
        "--render-only",
        "--quiet",
    ]);
    fs::remove_dir_all(&donor).unwrap();

    let json = sandbox.json(&["recover", "--safe", "--json"]);
    assert_eq!(json["state"]["rendering"]["profile"], "static");
    assert!(json["state"]["composition"]["atmosphere"].is_null());
    let ghostty = fs::read_to_string(sandbox.kiseki_home().join("generated/ghostty.conf")).unwrap();
    assert!(ghostty.contains("custom-shader =\n"), "{ghostty}");
    assert!(
        ghostty.contains("custom-shader-animation = false\n"),
        "{ghostty}"
    );
    assert!(!ghostty.contains("active.glsl"), "{ghostty}");
}

#[test]
fn uninstall_with_a_read_only_host_preserves_recovery_artifacts() {
    let sandbox = Sandbox::new();
    sandbox.run_ok(&["init", "--non-interactive", "--quiet"]);
    assert!(fs::read_to_string(sandbox.path(".zshrc"))
        .unwrap()
        .contains("# >>> kiseki >>>"));

    for path in [sandbox.path(".zshrc"), sandbox.path("wt-settings.json")] {
        let mut permissions = fs::metadata(&path).unwrap().permissions();
        permissions.set_readonly(true);
        fs::set_permissions(&path, permissions).unwrap();
    }

    let output = sandbox.run(&["uninstall", "--purge", "--json"]);
    assert!(output.status.success(), "{output:?}");
    let json: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert!(json["transaction"]["targets"]
        .as_array()
        .unwrap()
        .iter()
        .any(|target| target["status"] == "render-only"));

    // The host still references Kiseki, so the artifacts needed to retry stay.
    assert!(sandbox.kiseki_home().join("generated").exists());
    assert!(sandbox.kiseki_home().join("data").exists());
    assert!(sandbox
        .kiseki_home()
        .join("data/journal/wt-baseline.json")
        .exists());
    assert!(fs::read_to_string(sandbox.path(".zshrc"))
        .unwrap()
        .contains("# >>> kiseki >>>"));
}

#[test]
fn init_render_only_never_edits_v1_host_hooks() {
    let sandbox = Sandbox::new();
    let legacy = sandbox.home().join(".config").join("kiseki-terminal");
    fs::create_dir_all(&legacy).unwrap();
    fs::write(legacy.join("current-theme.txt"), "nerv-eva\n").unwrap();
    fs::write(
        sandbox.path(".zshrc"),
        "# user\n# >>> kiseki-terminal >>>\nsource ~/.kiseki-terminal/env.zsh\n# <<< kiseki-terminal <<<\n",
    )
    .unwrap();

    sandbox.run_ok(&["init", "--non-interactive", "--render-only", "--quiet"]);

    let zshrc = fs::read_to_string(sandbox.path(".zshrc")).unwrap();
    assert!(zshrc.contains("# >>> kiseki-terminal >>>"), "{zshrc}");
    assert!(!zshrc.contains("# >>> kiseki >>>"), "{zshrc}");
    // The legacy directory was still backed up and artifacts were generated.
    let journal = sandbox.kiseki_home().join("data/journal");
    let migration = fs::read_dir(&journal)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .find(|path| {
            path.file_name()
                .is_some_and(|name| name.to_string_lossy().starts_with("v1-migration-"))
        })
        .expect("a migration backup dir exists");
    assert!(migration.join("legacy/current-theme.txt").exists());
    assert!(sandbox.kiseki_home().join("generated/env.zsh").exists());
}

#[test]
fn init_falls_back_when_the_v1_theme_is_not_available() {
    let sandbox = Sandbox::new();
    let legacy = sandbox.home().join(".config").join("kiseki-terminal");
    fs::create_dir_all(&legacy).unwrap();
    fs::write(legacy.join("current-theme.txt"), "retired-v1-theme\n").unwrap();
    sandbox.run_ok(&["init", "--non-interactive", "--quiet"]);
    let status = sandbox.json(&["status", "--json"]);
    assert_eq!(status["state"]["activeTheme"], "nerv-eva");
    assert!(sandbox
        .kiseki_home()
        .join("generated/ghostty.conf")
        .exists());
}

#[test]
fn init_preserves_official_v1_theme() {
    let sandbox = Sandbox::new();
    let legacy = sandbox.home().join(".config").join("kiseki-terminal");
    fs::create_dir_all(&legacy).unwrap();
    fs::write(legacy.join("current-theme.txt"), "kyoto-sakura\n").unwrap();
    sandbox.run_ok(&["init", "--non-interactive", "--quiet"]);
    let status = sandbox.json(&["status", "--json"]);
    assert_eq!(status["state"]["activeTheme"], "kyoto-sakura");
    assert!(sandbox
        .kiseki_home()
        .join("generated/ghostty.conf")
        .exists());
}

#[test]
fn json_startup_errors_emit_an_error_document() {
    let sandbox = Sandbox::new();
    // Corrupt `state.json` fails `App::new` startup consistently on every OS.
    fs::create_dir_all(sandbox.kiseki_home()).unwrap();
    fs::write(sandbox.kiseki_home().join("state.json"), "{ not json").unwrap();
    let output = sandbox
        .command()
        .args(["--json", "doctor"])
        .output()
        .expect("kiseki binary runs");
    assert!(!output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    let parsed: Value = serde_json::from_str(&stdout)
        .unwrap_or_else(|error| panic!("expected an error JSON document ({error}):\n{stdout}"));
    assert_eq!(parsed["ok"], false);
    assert!(
        parsed["error"].as_str().unwrap().contains("state.json"),
        "{parsed}"
    );
}

fn powershell_sandbox() -> Sandbox {
    let sandbox = Sandbox::new();
    fs::create_dir_all(sandbox.kiseki_home()).unwrap();
    fs::write(
        sandbox.kiseki_home().join("config.toml"),
        "enabledAdapters = [\"pwsh\"]\n",
    )
    .unwrap();
    sandbox
}

#[test]
fn powershell_profile_round_trips_original_bytes() {
    for (bom, original) in [
        (&b"\xff\xfe"[..], "# 用户 🐈\r\n$hostName = '私用'\r\n\r\n"),
        (&b"\xff\xfe"[..], "# 用户 🐈\r\n$hostName = '私用'"),
        (&b"\xff\xfe"[..], ""),
        (&b"\xfe\xff"[..], "# 私用\r# EOF\r"),
        (&b"\xef\xbb\xbf"[..], ""),
        (&b"\xef\xbb\xbf"[..], "# 私用\n\n\n"),
        (&b""[..], "# 私用\n# EOF"),
    ] {
        let sandbox = powershell_sandbox();
        let path = sandbox.path("profile.ps1");
        let encode = |text: &str| {
            let mut bytes = bom.to_vec();
            match bom {
                b"\xff\xfe" => bytes.extend(text.encode_utf16().flat_map(u16::to_le_bytes)),
                b"\xfe\xff" => bytes.extend(text.encode_utf16().flat_map(u16::to_be_bytes)),
                _ => bytes.extend_from_slice(text.as_bytes()),
            }
            bytes
        };
        let original_bytes = encode(original);
        fs::write(&path, &original_bytes).unwrap();
        let apply = || {
            let report = sandbox.json(&["use", "nerv-eva", "--only", "pwsh", "--json"]);
            let target = report["targets"]
                .as_array()
                .unwrap()
                .iter()
                .find(|target| target["target"] == path.to_str().unwrap())
                .unwrap();
            assert_eq!(target["status"], "applied", "{target}");
            fs::read(&path).unwrap()
        };
        sandbox.run_ok(&["init", "--non-interactive", "--quiet"]);
        let installed = fs::read(&path).unwrap();
        assert!(installed.starts_with(&original_bytes));
        let bytes = &installed[bom.len()..];
        let text = if matches!(bom, b"\xff\xfe" | b"\xfe\xff") {
            let decode = if bom == b"\xff\xfe" {
                u16::from_le_bytes
            } else {
                u16::from_be_bytes
            };
            let units: Vec<_> = bytes
                .chunks_exact(2)
                .map(|pair| decode([pair[0], pair[1]]))
                .collect();
            String::from_utf16(&units).unwrap()
        } else {
            String::from_utf8(bytes.to_vec()).unwrap()
        };
        assert_eq!(text.matches("# >>> kiseki >>>").count(), 1);
        if original.contains("\r\n") {
            assert!(!text.replace("\r\n", "").contains('\n'));
        } else if original.contains('\r') {
            assert!(!text.contains('\n'));
        }
        sandbox.run_ok(&["rollback", "--quiet"]);
        assert_eq!(fs::read(&path).unwrap(), original_bytes);
        assert_eq!(
            apply(),
            installed,
            "reinstall must retain the original encoding"
        );
        assert_eq!(apply(), installed, "reapplying must be byte-idempotent");
        sandbox.run_ok(&["uninstall", "--quiet"]);
        assert_eq!(fs::read(path).unwrap(), original_bytes, "{original:?}");
    }
}

#[test]
fn powershell_profile_decode_failure_is_reported_by_apply_commands() {
    let sandbox = powershell_sandbox();
    let path = sandbox.path("profile.ps1");
    let malformed = [0xff, 0xfe, 0x00, 0xd8]; // unpaired UTF-16 high surrogate
    fs::write(&path, malformed).unwrap();
    for args in [
        vec!["init", "--non-interactive", "--json"],
        vec!["use", "nerv-eva", "--only", "pwsh", "--json"],
        vec!["profile", "static", "--json"],
        vec!["live", "off", "--json"],
        vec!["bg", "reset", "--json"],
        vec!["font", "reset", "--json"],
        vec!["compose", "--reset", "--json"],
    ] {
        let output = sandbox.run(&args);
        assert_eq!(output.status.code(), Some(1), "{args:?}");
        let json: Value = serde_json::from_slice(&output.stdout).unwrap();
        let report = json.get("transaction").unwrap_or(&json);
        let target = report["targets"]
            .as_array()
            .unwrap()
            .iter()
            .find(|target| target["target"] == path.to_str().unwrap())
            .unwrap();
        assert!(
            matches!(target["status"].as_str(), Some("failed" | "rolled-back")),
            "{target}"
        );
        assert!(target["notes"].to_string().contains("UTF-16"), "{target}");
        assert_eq!(fs::read(&path).unwrap(), malformed);
    }

    let ambiguous = b"#\0p\0s\0"; // UTF-16-looking data without a BOM is also valid UTF-8.
    fs::write(&path, ambiguous).unwrap();
    let output = sandbox.run(&["use", "nerv-eva", "--only", "pwsh", "--json"]);
    assert_eq!(output.status.code(), Some(1));
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert!(report["targets"].as_array().unwrap().iter().any(|target| {
        target["target"] == path.to_str().unwrap() && target["notes"].to_string().contains("BOM")
    }));
    assert_eq!(fs::read(&path).unwrap(), ambiguous);
}

#[test]
fn powershell_profile_read_only_downgrade_and_safe_recovery_exit_codes() {
    let sandbox = powershell_sandbox();
    let path = sandbox.path("profile.ps1");
    let original = b"# personal\r\n";
    fs::write(&path, original).unwrap();
    let writable = fs::metadata(&path).unwrap().permissions();
    let mut read_only = writable.clone();
    read_only.set_readonly(true);
    fs::set_permissions(&path, read_only).unwrap();

    let init = sandbox.run_ok(&["init", "--non-interactive"]);
    let summary = String::from_utf8(init.stdout).unwrap();
    assert!(summary.contains("Setup Partially Complete"), "{summary}");
    assert!(summary.contains("profile.ps1"), "{summary}");
    let partial = sandbox.run_ok(&["profile", "static"]);
    assert!(String::from_utf8_lossy(&partial.stderr).contains("Partially applied"));
    assert!(String::from_utf8_lossy(&partial.stdout).contains("profile.ps1"));
    let applied = sandbox.json(&["use", "nerv-eva", "--profile", "balanced", "--json"]);
    let path_str = path.to_str().unwrap();
    let hosts = applied["targets"].as_array().unwrap();
    assert!(hosts
        .iter()
        .any(|t| t["target"] == path_str && t["status"] == "render-only"));
    let state = sandbox.kiseki_home().join("state.json");
    let gen = sandbox.kiseki_home().join("state.gen");
    let state_before = fs::read(&state).unwrap();
    let gen_before = fs::read(&gen).unwrap();

    let blocked = sandbox.run(&["recover", "--safe", "--json"]);
    assert_eq!(blocked.status.code(), Some(1));
    let json: Value = serde_json::from_slice(&blocked.stdout).unwrap();
    assert_eq!(json["ok"], false);
    assert_eq!(
        json["blockingTargets"],
        serde_json::json!([format!("{path_str} (render-only)")])
    );
    assert!(json["transaction"]["reload"].as_array().unwrap().is_empty());
    assert_eq!(fs::read(&path).unwrap(), original);
    assert_eq!(fs::read(state).unwrap(), state_before);
    assert_eq!(fs::read(gen).unwrap(), gen_before);

    let render_only = sandbox.json(&["recover", "--safe", "--render-only", "--json"]);
    assert_eq!(render_only["ok"], true);
    assert!(render_only["blockingTargets"]
        .as_array()
        .unwrap()
        .is_empty());
    assert_eq!(fs::read(&path).unwrap(), original);
    fs::set_permissions(&path, writable).unwrap();
    let retried = sandbox.json(&["recover", "--safe", "--json"]);
    assert_eq!(retried["ok"], true);
    assert!(fs::read_to_string(path)
        .unwrap()
        .contains("# >>> kiseki >>>"));
}

#[test]
fn powershell_completions_are_pure_ascii_for_ps51() {
    let sandbox = Sandbox::new();
    let output = sandbox.run_ok(&["completions", "powershell"]);
    let script = String::from_utf8(output.stdout).expect("valid UTF-8");
    assert!(
        script.is_ascii(),
        "PowerShell completions must be pure ASCII for PS 5.1"
    );
    assert!(script.contains("Register-ArgumentCompleter"));
}

#[cfg(windows)]
#[test]
fn windows_init_and_uninstall_manage_both_ps51_and_ps7_profiles() {
    let sandbox = Sandbox::new();
    let ps7 = sandbox
        .home()
        .join("Documents")
        .join("PowerShell")
        .join("Microsoft.PowerShell_profile.ps1");
    let ps51 = sandbox
        .home()
        .join("Documents")
        .join("WindowsPowerShell")
        .join("Microsoft.PowerShell_profile.ps1");
    fs::create_dir_all(ps7.parent().unwrap()).unwrap();
    fs::create_dir_all(ps51.parent().unwrap()).unwrap();
    fs::write(&ps7, "# existing ps7\n").unwrap();
    fs::write(&ps51, "# existing ps51\n").unwrap();

    let mut cmd = Command::new(env!("CARGO_BIN_EXE_kiseki"));
    cmd.env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap_or_default())
        .env("USERPROFILE", sandbox.home())
        .env("LOCALAPPDATA", sandbox.home().join("AppData").join("Local"))
        .env("KISEKI_HOME", sandbox.kiseki_home())
        .env("KISEKI_WT_SETTINGS", sandbox.path("wt-settings.json"))
        .env("NO_COLOR", "1")
        .env("KISEKI_APPEARANCE", "dark")
        .env("KISEKI_POWER_SOURCE", "ac")
        .args(["init", "--non-interactive", "--aliases", "--quiet"]);
    let out = cmd.output().expect("kiseki init runs");
    assert!(out.status.success(), "{out:?}");

    let ps7_after = fs::read_to_string(&ps7).unwrap();
    let ps51_after = fs::read_to_string(&ps51).unwrap();
    assert!(ps7_after.contains("# existing ps7"), "{ps7_after}");
    assert!(ps7_after.contains("# >>> kiseki >>>"), "{ps7_after}");
    assert!(ps51_after.contains("# existing ps51"), "{ps51_after}");
    assert!(ps51_after.contains("# >>> kiseki >>>"), "{ps51_after}");

    let env_ps1 = fs::read(sandbox.kiseki_home().join("generated/env.ps1")).unwrap();
    assert_eq!(
        &env_ps1[..3],
        &[0xEF, 0xBB, 0xBF],
        "env.ps1 must have UTF-8 BOM"
    );

    let mut uninstall = Command::new(env!("CARGO_BIN_EXE_kiseki"));
    uninstall
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap_or_default())
        .env("USERPROFILE", sandbox.home())
        .env("LOCALAPPDATA", sandbox.home().join("AppData").join("Local"))
        .env("KISEKI_HOME", sandbox.kiseki_home())
        .env("KISEKI_WT_SETTINGS", sandbox.path("wt-settings.json"))
        .env("NO_COLOR", "1")
        .args(["uninstall", "--purge", "--quiet"]);
    let out = uninstall.output().expect("kiseki uninstall runs");
    assert!(out.status.success(), "{out:?}");

    let ps7_restored = fs::read_to_string(&ps7).unwrap();
    let ps51_restored = fs::read_to_string(&ps51).unwrap();
    assert!(!ps7_restored.contains("# >>> kiseki >>>"), "{ps7_restored}");
    assert!(ps7_restored.contains("# existing ps7"), "{ps7_restored}");
    assert!(
        !ps51_restored.contains("# >>> kiseki >>>"),
        "{ps51_restored}"
    );
    assert!(ps51_restored.contains("# existing ps51"), "{ps51_restored}");
}

#[test]
fn doctor_reports_a_broken_active_pack() {
    let sandbox = Sandbox::new();
    sandbox.run_ok(&["use", "nerv-eva", "--render-only", "--quiet"]);
    let tokens = sandbox
        .kiseki_home()
        .join("data/themes/official/nerv-eva/tokens.json");
    fs::write(&tokens, "{ definitely not tokens }").unwrap();

    let output = sandbox.run(&["doctor", "--json"]);
    assert!(!output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    let parsed: Value = serde_json::from_str(&stdout)
        .unwrap_or_else(|error| panic!("expected one JSON document ({error}):\n{stdout}"));
    assert_eq!(parsed["hasErrors"], true);
    let check = parsed["checks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|check| check["name"] == "theme.validate")
        .expect("theme.validate is reported");
    assert_eq!(check["status"], "error");
    assert!(check["message"]
        .as_str()
        .unwrap()
        .contains("cannot be loaded"));
}

#[test]
fn theme_install_dry_run_rejects_an_invalid_pack_with_one_json_document() {
    let sandbox = Sandbox::new();
    let dir = sandbox.dir.path().join("invalid-pack");
    fs::create_dir_all(dir.join("assets")).unwrap();
    fs::write(dir.join("manifest.json"), "{\"id\": \"Bad\"}").unwrap();
    fs::write(dir.join("tokens.json"), "{}").unwrap();
    fs::write(dir.join("LICENSE"), "MIT").unwrap();
    fs::write(dir.join("CREDITS.md"), "credits").unwrap();
    fs::write(dir.join("evil.lua"), "os.execute('rm -rf /')").unwrap();

    let output = sandbox.run(&[
        "theme",
        "install",
        dir.to_str().unwrap(),
        "--dry-run",
        "--json",
    ]);
    assert!(
        !output.status.success(),
        "an invalid pack must exit non-zero"
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    let parsed: Value = serde_json::from_str(&stdout)
        .unwrap_or_else(|error| panic!("expected one JSON document ({error}):\n{stdout}"));
    assert_eq!(parsed["valid"], false);
    assert!(parsed.get("error").is_none(), "{parsed}");
    // Nothing was installed.
    assert!(!sandbox
        .kiseki_home()
        .join("data/themes/community/Bad")
        .exists());
}

#[test]
fn rollback_after_recover_safe_restores_previous_profile() {
    let sandbox = Sandbox::new();
    sandbox.run_ok(&[
        "use",
        "nerv-eva",
        "--profile",
        "eco",
        "--render-only",
        "--quiet",
    ]);
    let before = sandbox.json(&["status", "--json"]);
    assert_eq!(before["state"]["rendering"]["profile"], "eco");

    sandbox.run_ok(&["recover", "--safe", "--render-only", "--quiet"]);
    let recovered = sandbox.json(&["status", "--json"]);
    assert_eq!(recovered["state"]["rendering"]["profile"], "static");

    sandbox.run_ok(&["rollback", "--quiet"]);
    let restored = sandbox.json(&["status", "--json"]);
    assert_eq!(restored["state"]["rendering"]["profile"], "eco");
}

#[cfg(unix)]
#[test]
fn uninstall_purge_reports_false_when_host_is_read_only() {
    use std::os::unix::fs::PermissionsExt;

    let sandbox = Sandbox::new();
    let ghostty = sandbox.home().join(".config/ghostty/config.ghostty");
    fs::create_dir_all(ghostty.parent().unwrap()).unwrap();
    fs::write(&ghostty, "# user ghostty\n").unwrap();

    let status = sandbox
        .command()
        .env("KISEKI_GHOSTTY_CONFIG", &ghostty)
        .args(["use", "nerv-eva", "--only", "ghostty", "--quiet"])
        .status()
        .expect("kiseki runs");
    assert!(status.success());

    fs::set_permissions(&ghostty, fs::Permissions::from_mode(0o444)).unwrap();
    let output = sandbox
        .command()
        .env("KISEKI_GHOSTTY_CONFIG", &ghostty)
        .args(["uninstall", "--purge", "--json"])
        .output()
        .expect("kiseki runs");
    fs::set_permissions(&ghostty, fs::Permissions::from_mode(0o644)).unwrap();

    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    let parsed: Value = serde_json::from_str(&stdout)
        .unwrap_or_else(|err| panic!("expected valid json ({err}):\n{stdout}"));
    assert_eq!(parsed["purged"], false);
    assert_eq!(parsed["incomplete"], true);
    assert!(sandbox.kiseki_home().join("data").exists());
}

fn minimal_ttf_bytes(family: &str) -> Vec<u8> {
    fn be16(value: u16) -> [u8; 2] {
        value.to_be_bytes()
    }
    fn be32(value: u32) -> [u8; 4] {
        value.to_be_bytes()
    }

    let mut head = vec![0u8; 54];
    head[0..4].copy_from_slice(&be32(0x0001_0000));
    head[12..16].copy_from_slice(&be32(0x5F0F_3CF5));
    head[18..20].copy_from_slice(&be16(1000));

    let mut hhea = vec![0u8; 36];
    hhea[0..4].copy_from_slice(&be32(0x0001_0000));
    hhea[34..36].copy_from_slice(&be16(1));

    let mut maxp = vec![0u8; 6];
    maxp[0..4].copy_from_slice(&be32(0x0000_5000));
    maxp[4..6].copy_from_slice(&be16(1));

    let hmtx = vec![0u8; 4];

    let mut cmap_sub = vec![0u8; 32];
    cmap_sub[0..2].copy_from_slice(&be16(4));
    cmap_sub[2..4].copy_from_slice(&be16(32));
    cmap_sub[6..8].copy_from_slice(&be16(4));
    cmap_sub[14..16].copy_from_slice(&be16(0x20));
    cmap_sub[16..18].copy_from_slice(&be16(0xFFFF));
    cmap_sub[20..22].copy_from_slice(&be16(0x20));
    cmap_sub[22..24].copy_from_slice(&be16(0xFFFF));
    cmap_sub[26..28].copy_from_slice(&be16(1));
    let mut cmap = vec![0u8; 12];
    cmap[2..4].copy_from_slice(&be16(1));
    cmap[4..8].copy_from_slice(&be32(3));
    cmap[8..12].copy_from_slice(&be32(12));
    cmap.extend_from_slice(&cmap_sub);

    let mut utf16 = Vec::new();
    for unit in family.encode_utf16() {
        utf16.extend_from_slice(&be16(unit));
    }
    let mut records = Vec::new();
    records.extend_from_slice(&be16(3));
    records.extend_from_slice(&be16(1));
    records.extend_from_slice(&be16(0x0409));
    records.extend_from_slice(&be16(1));
    records.extend_from_slice(&be16(utf16.len() as u16));
    records.extend_from_slice(&be16(0));

    let mut name = vec![0u8; 6];
    name[2..4].copy_from_slice(&be16(1));
    name[4..6].copy_from_slice(&be16((6 + records.len()) as u16));
    name.extend_from_slice(&records);
    name.extend_from_slice(&utf16);

    let tables: Vec<(&str, Vec<u8>)> = vec![
        ("cmap", cmap),
        ("head", head),
        ("hhea", hhea),
        ("hmtx", hmtx),
        ("maxp", maxp),
        ("name", name),
    ];
    let count = tables.len() as u16;
    let mut out = Vec::new();
    out.extend_from_slice(&be32(0x0001_0000));
    out.extend_from_slice(&be16(count));
    out.extend_from_slice(&be16(64));
    out.extend_from_slice(&be16(3));
    out.extend_from_slice(&be16(0));
    let mut offset = 12 + 16 * u32::from(count);
    let mut records_out = Vec::new();
    for (tag, data) in &tables {
        records_out.extend_from_slice(tag.as_bytes());
        records_out.extend_from_slice(&be32(0));
        records_out.extend_from_slice(&be32(offset));
        records_out.extend_from_slice(&be32(data.len() as u32));
        offset += data.len() as u32;
        offset += (4 - (data.len() % 4)) as u32 % 4;
    }
    out.extend_from_slice(&records_out);
    for (_, data) in &tables {
        out.extend_from_slice(data);
        let padding = (4 - (data.len() % 4)) % 4;
        out.resize(out.len() + padding, 0);
    }
    out
}

#[test]
fn status_json_and_human_output_match_baseline_for_plain_and_composed() {
    let sandbox = Sandbox::new();
    sandbox.run_ok(&["use", "nerv-eva", "--only", "ghostty", "--quiet"]);

    let plain_json = sandbox.json(&["status", "--json"]);
    let mut top_keys: Vec<&str> = plain_json
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    top_keys.sort();
    assert_eq!(
        top_keys,
        [
            "adapters",
            "agentTheme",
            "artifacts",
            "config",
            "deps",
            "environment",
            "paths",
            "state",
            "theme",
        ]
    );
    let mut cfg_keys: Vec<&str> = plain_json["config"]
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    cfg_keys.sort();
    assert_eq!(
        cfg_keys,
        [
            "agentTargets",
            "agentTerminalProfile",
            "aliases",
            "autoUpdateCheck",
            "fontLocked",
            "promptPolicy",
            "promptToolchains",
            "renderOnly",
            "updateChannel",
        ]
    );
    assert_eq!(plain_json["theme"]["id"], "nerv-eva");
    assert_eq!(plain_json["theme"]["name"], "NERV UNIT-02");
    assert_eq!(plain_json["theme"]["profile"], "balanced");
    assert_eq!(plain_json["theme"]["shaderEnabled"], true);
    assert_eq!(plain_json["theme"]["base"], "#0B090A");
    assert_eq!(plain_json["theme"]["foreground"], "#ECE4DA");
    assert_eq!(plain_json["theme"]["accent"], "#F06A22");
    assert_eq!(
        plain_json["artifacts"],
        serde_json::json!([
            "agents/agy.json",
            "agents/alacritty.toml",
            "agents/claude-code.json",
            "agents/codex.tmTheme",
            "agents/crush.json",
            "agents/gemini-cli.json",
            "agents/ghostty.conf",
            "agents/iterm2-profile.json",
            "agents/iterm2-visual.json",
            "agents/kimi.json",
            "agents/kitty.conf",
            "agents/minimax-code.json",
            "agents/opencode.json",
            "agents/pi-hud.json",
            "agents/pi-kiseki-hud.ts",
            "agents/pi.json",
            "agents/qoder.json",
            "agents/qwen-code.json",
            "agents/stepcode.json",
            "agents/wezterm.lua",
            "agents/wt-profile.json",
            "agents/wt-visual.json",
            "alacritty.toml",
            "apple-terminal.json",
            "bat/Kiseki.tmTheme",
            "btop/kiseki.theme",
            "delta.gitconfig",
            "env.bash",
            "env.fish",
            "env.ps1",
            "env.zsh",
            "fastfetch.jsonc",
            "ghostty.conf",
            "helix/kiseki.toml",
            "iterm2-dynamic-profile.json",
            "kitty.conf",
            "lazygit.yml",
            "nvim/kiseki.lua",
            "opencode.json",
            "prompt.omp.json",
            "shaders/active.glsl",
            "shaders/active.hlsl",
            "starship-palette.toml",
            "tmux.conf",
            "vim/kiseki.vim",
            "wezterm.lua",
            "wt-visual.json",
            "zellij.kdl"
        ])
    );

    let plain_txt = String::from_utf8(sandbox.run_ok(&["--lang", "zh", "status"]).stdout).unwrap();
    for expected in [
        "▸ 当前状态",
        "主题             NERV UNIT-02 (nerv-eva, 暗色 (dark))",
        "渲染档位         Balanced (推荐)",
        "▸ 运行环境",
        "▸ 终端与适配器",
        "▸ 已编译产物",
        "· generated/ghostty.conf",
    ] {
        assert!(
            plain_txt.contains(expected),
            "missing {expected:?} in:\n{plain_txt}"
        );
    }
    assert!(!plain_txt.contains("按层混搭"));

    let plain_en = String::from_utf8(sandbox.run_ok(&["--lang", "en", "status"]).stdout).unwrap();
    for expected in [
        "▸ Current Status",
        "Theme                NERV UNIT-02 (nerv-eva, dark)",
        "Render Profile       Balanced (recommended)",
        "▸ Environment",
        "▸ Terminals & Adapters",
        "▸ Compiled Artifacts",
        "· generated/ghostty.conf",
    ] {
        assert!(
            plain_en.contains(expected),
            "missing {expected:?} in:\n{plain_en}"
        );
    }
    assert!(!plain_en.contains("Composition"));

    sandbox.run_ok(&[
        "compose",
        "--palette",
        "kyoto-sakura",
        "--atmosphere",
        "shinkai-rain",
        "--quiet",
    ]);
    let composed_json = sandbox.json(&["status", "--json"]);
    assert_eq!(
        composed_json["state"]["composition"]["palette"],
        "kyoto-sakura"
    );
    assert_eq!(
        composed_json["state"]["composition"]["atmosphere"],
        "shinkai-rain"
    );
    assert_eq!(composed_json["theme"]["accent"], "#FF9EC7");
    assert_eq!(composed_json["theme"]["base"], "#0F0B19");
    assert_eq!(composed_json["theme"]["foreground"], "#F7EBF4");
    assert_eq!(composed_json["theme"]["wallpaperOpacity"], 0.42);
    assert_eq!(composed_json["theme"]["windowOpacity"], 0.94);

    let composed_txt =
        String::from_utf8(sandbox.run_ok(&["--lang", "zh", "status"]).stdout).unwrap();
    assert!(
        composed_txt.contains(
            "按层混搭         palette=kyoto-sakura · atmosphere=shinkai-rain · typography=base"
        ),
        "missing composition line in:\n{composed_txt}"
    );
    let composed_en =
        String::from_utf8(sandbox.run_ok(&["--lang", "en", "status"]).stdout).unwrap();
    assert!(
        composed_en.contains(
            "Composition          palette=kyoto-sakura · atmosphere=shinkai-rain · typography=base"
        ),
        "missing EN composition line in:\n{composed_en}"
    );
}

#[test]
fn bilingual_help_theme_list_and_config_lang_work() {
    let sandbox = Sandbox::new();

    let help_en = String::from_utf8(sandbox.run_ok(&["--lang", "en", "--help"]).stdout).unwrap();
    assert!(
        help_en.contains("Universal anime-aesthetic terminal theming engine"),
        "{help_en}"
    );
    assert!(help_en.contains("Quickstart:"), "{help_en}");
    assert!(help_en.contains("Switch the active theme"), "{help_en}");

    let help_zh = String::from_utf8(sandbox.run_ok(&["--lang", "zh", "--help"]).stdout).unwrap();
    assert!(
        help_zh.contains("终端生态统一视觉与沉浸式主题引擎"),
        "{help_zh}"
    );
    assert!(help_zh.contains("快速开始:"), "{help_zh}");
    assert!(help_zh.contains("切换当前主题"), "{help_zh}");

    let themes_en =
        String::from_utf8(sandbox.run_ok(&["--lang", "en", "theme", "list"]).stdout).unwrap();
    assert!(themes_en.contains("Installed Themes"), "{themes_en}");
    assert!(
        themes_en.contains("Tactical crimson-amber HUD"),
        "expected English bundled tagline:\n{themes_en}"
    );

    let themes_zh =
        String::from_utf8(sandbox.run_ok(&["--lang", "zh", "theme", "list"]).stdout).unwrap();
    assert!(themes_zh.contains("已安装主题"), "{themes_zh}");
    assert!(
        themes_zh.contains("战术蓝图暗红橙"),
        "expected Chinese bundled tagline:\n{themes_zh}"
    );

    // Persisted `lang` in config.toml governs subsequent runs without `--lang`.
    sandbox.run_ok(&["--lang", "en", "init", "--non-interactive", "--render-only"]);
    let auto_status = String::from_utf8(
        sandbox
            .command()
            .env_remove("KISEKI_LANG")
            .env("LC_ALL", "zh_CN.UTF-8")
            .arg("status")
            .output()
            .unwrap()
            .stdout,
    )
    .unwrap();
    assert!(
        auto_status.contains("▸ Current Status"),
        "config.toml lang=en should override system LC_ALL:\n{auto_status}"
    );
}

#[test]
fn fonts_status_and_doctor_use_and_invalidate_font_cache() {
    let sandbox = Sandbox::new();
    let local_app_data = sandbox.home().join("AppData").join("Local");
    let run_ok = |args: &[&str]| {
        let output = sandbox
            .command()
            .env("LOCALAPPDATA", &local_app_data)
            .args(args)
            .output()
            .expect("kiseki binary runs");
        assert!(
            output.status.success(),
            "kiseki {args:?} failed ({}):\nstdout={}\nstderr={}",
            output.status,
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        output
    };
    let run_json = |args: &[&str]| -> Value {
        let output = run_ok(args);
        serde_json::from_slice(&output.stdout).unwrap()
    };

    run_ok(&["use", "nerv-eva", "--render-only", "--quiet"]);
    run_ok(&["--render-only", "font", "KisekiTestUniqueMono", "--quiet"]);

    let font_cache = sandbox.kiseki_home().join("cache/font-cache.json");
    let deps_cache = sandbox.kiseki_home().join("cache/deps-cache.json");
    let ghostty_version_cache = sandbox.kiseki_home().join("cache/ghostty-version.json");
    let _ = fs::remove_file(&font_cache);
    let _ = fs::remove_file(&deps_cache);
    let _ = fs::remove_file(&ghostty_version_cache);

    let dry = run_json(&["fonts", "status", "--dry-run", "--json"]);
    assert!(
        !font_cache.exists(),
        "dry-run must not write font-cache.json"
    );
    assert_eq!(dry["families"][0]["installed"], false);
    run_ok(&["doctor", "--dry-run", "--json"]);
    assert!(
        !font_cache.exists(),
        "doctor --dry-run must not write font-cache.json"
    );
    assert!(
        !deps_cache.exists(),
        "doctor --dry-run must not write deps-cache.json"
    );
    assert!(
        !ghostty_version_cache.exists(),
        "doctor --dry-run must not write ghostty-version.json"
    );

    let first = run_json(&["fonts", "status", "--json"]);
    assert!(
        font_cache.is_file(),
        "fonts status must populate font-cache.json"
    );
    assert_eq!(first["families"][0]["installed"], false);

    let user_font_dir = sandbox.home().join(if cfg!(target_os = "macos") {
        "Library/Fonts"
    } else if cfg!(target_os = "windows") {
        "AppData/Local/Microsoft/Windows/Fonts"
    } else {
        ".local/share/fonts"
    });
    fs::create_dir_all(&user_font_dir).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(50));
    let font_path = user_font_dir.join("KisekiTestUniqueMono.ttf");
    fs::write(&font_path, minimal_ttf_bytes("KisekiTestUniqueMono")).unwrap();

    let after_add = run_json(&["fonts", "status", "--json"]);
    assert_eq!(after_add["families"][0]["installed"], true);

    std::thread::sleep(std::time::Duration::from_millis(50));
    fs::remove_file(&font_path).unwrap();

    let doctor = run_json(&["doctor", "--json"]);
    let missing = doctor["checks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|check| check["name"] == "fonts.missing")
        .expect("fonts.missing check after deleting font");
    assert!(missing["message"]
        .as_str()
        .unwrap()
        .contains("KisekiTestUniqueMono"));

    let after_delete = run_json(&["fonts", "status", "--json"]);
    assert_eq!(after_delete["families"][0]["installed"], false);
}

#[test]
fn batch_durability_rollback_regenerates_generated_artifacts() {
    let sandbox = Sandbox::new();
    sandbox.run_ok(&["use", "kyoto-sakura", "--only", "ghostty", "--quiet"]);
    let ghostty_host_before = fs::read_to_string(sandbox.path("ghostty-config")).unwrap();
    let ghostty_gen_before =
        fs::read_to_string(sandbox.kiseki_home().join("generated/ghostty.conf")).unwrap();

    let report = sandbox.json(&["use", "starlight-8bit", "--only", "ghostty", "--json"]);
    let ghostty_target = report["targets"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["target"] == sandbox.path("ghostty-config").to_str().unwrap())
        .expect("ghostty host target recorded");
    assert_eq!(ghostty_target["status"], "applied");
    assert!(ghostty_target["notes"]
        .as_array()
        .unwrap()
        .iter()
        .any(|note| note.as_str().unwrap().contains("unchanged")));

    let journals = sandbox.json(&["rollback", "--list", "--json"]);
    let latest_tx = PathBuf::from(journals["journals"][0]["path"].as_str().unwrap());
    let manifest: Value =
        serde_json::from_str(&fs::read_to_string(latest_tx.join("manifest.json")).unwrap())
            .unwrap();
    let gen_entry = manifest["entries"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| {
            entry["target"]
                .as_str()
                .unwrap()
                .replace('\\', "/")
                .ends_with("generated/ghostty.conf")
        })
        .expect("generated/ghostty.conf journal entry");
    assert_eq!(gen_entry["regenerable"], true);
    assert!(gen_entry.get("backup").is_none());

    let host_entry = manifest["entries"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["target"] == sandbox.path("ghostty-config").to_str().unwrap())
        .expect("ghostty host journal entry");
    assert!(host_entry.get("backup").is_some());

    sandbox.run_ok(&["rollback", "--quiet"]);
    let status = sandbox.json(&["status", "--json"]);
    assert_eq!(status["state"]["activeTheme"], "kyoto-sakura");
    assert_eq!(
        fs::read_to_string(sandbox.path("ghostty-config")).unwrap(),
        ghostty_host_before
    );
    assert_eq!(
        fs::read_to_string(sandbox.kiseki_home().join("generated/ghostty.conf")).unwrap(),
        ghostty_gen_before
    );
}

#[test]
fn validation_cache_populates_invalidates_on_edit_and_respects_dry_run() {
    let sandbox = Sandbox::new();
    sandbox.run_ok(&[
        "use",
        "nerv-eva",
        "--dry-run",
        "--only",
        "ghostty",
        "--quiet",
    ]);
    assert!(
        !sandbox.kiseki_home().exists(),
        "--dry-run on fresh KISEKI_HOME must not create any directory or cache"
    );

    sandbox.run_ok(&["use", "nerv-eva", "--only", "ghostty", "--quiet"]);
    let validation_dir = sandbox.kiseki_home().join("cache/validation");
    let cache_files: Vec<_> = fs::read_dir(&validation_dir)
        .unwrap()
        .filter_map(|e| e.ok().map(|entry| entry.path()))
        .collect();
    assert!(
        !cache_files.is_empty(),
        "validation cache file should exist"
    );

    // 1-byte mutation that corrupts tokens.json invalidates the SHA-256 cache.
    let tokens_path = sandbox
        .kiseki_home()
        .join("data/themes/official/nerv-eva/tokens.json");
    let mut raw = fs::read(&tokens_path).unwrap();
    raw[0] = b'!';
    fs::write(&tokens_path, &raw).unwrap();

    let output = sandbox.run(&["use", "nerv-eva", "--only", "ghostty", "--quiet"]);
    assert!(
        !output.status.success(),
        "corrupted pack must bypass stale cache and fail"
    );
}

#[cfg(unix)]
#[test]
fn dry_run_with_ghostty_binary_writes_no_version_cache() {
    use std::os::unix::fs::PermissionsExt;

    let sandbox = Sandbox::new();
    let fake_ghostty = sandbox.dir.path().join("fake-ghostty");
    fs::write(
        &fake_ghostty,
        "#!/bin/sh\nif [ \"$1\" = \"--version\" ]; then\n  echo 'Ghostty 1.4.0'\n  exit 0\nfi\nif [ \"$1\" = \"+validate-config\" ]; then\n  exit 0\nfi\nexit 0\n",
    )
    .unwrap();
    fs::set_permissions(&fake_ghostty, fs::Permissions::from_mode(0o755)).unwrap();

    let run_ghostty_ok = |args: &[&str]| {
        let output = sandbox
            .command()
            .env("KISEKI_GHOSTTY_BIN", &fake_ghostty)
            .args(args)
            .output()
            .expect("kiseki binary runs");
        assert!(
            output.status.success(),
            "kiseki {args:?} failed ({}):\nstdout={}\nstderr={}",
            output.status,
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    };

    run_ghostty_ok(&[
        "use",
        "nerv-eva",
        "--dry-run",
        "--only",
        "ghostty",
        "--quiet",
    ]);
    run_ghostty_ok(&["doctor", "--dry-run", "--json"]);
    assert!(
        !sandbox.kiseki_home().exists(),
        "--dry-run with a real ghostty binary on fresh KISEKI_HOME must write nothing"
    );

    run_ghostty_ok(&["use", "nerv-eva", "--only", "ghostty", "--quiet"]);
    let ghostty_version_cache = sandbox.kiseki_home().join("cache/ghostty-version.json");
    let deps_cache = sandbox.kiseki_home().join("cache/deps-cache.json");
    let font_cache = sandbox.kiseki_home().join("cache/font-cache.json");
    if cfg!(target_os = "macos") {
        assert!(
            ghostty_version_cache.is_file(),
            "non-dry-run macOS use must populate ghostty-version.json"
        );
    }

    let _ = fs::remove_file(&ghostty_version_cache);
    let _ = fs::remove_file(&deps_cache);
    let _ = fs::remove_file(&font_cache);

    run_ghostty_ok(&[
        "use",
        "kyoto-sakura",
        "--dry-run",
        "--only",
        "ghostty",
        "--quiet",
    ]);
    run_ghostty_ok(&["doctor", "--dry-run", "--json"]);
    assert!(
        !ghostty_version_cache.exists(),
        "--dry-run must never write ghostty-version.json"
    );
    assert!(
        !deps_cache.exists(),
        "--dry-run must never write deps-cache.json"
    );
    assert!(
        !font_cache.exists(),
        "--dry-run must never write font-cache.json"
    );
}

#[test]
fn theme_init_scaffolds_valid_installable_packs() {
    let sandbox = Sandbox::new();
    let dark_dir = sandbox.path("my-dark-theme");
    let light_dir = sandbox.path("my-light-theme");

    // `--dry-run` creates nothing.
    sandbox.run_ok(&[
        "theme",
        "init",
        "my-dark-theme",
        "--dir",
        dark_dir.to_str().unwrap(),
        "--with-shader",
        "--dry-run",
        "--quiet",
    ]);
    assert!(!dark_dir.exists());

    // Scaffold dark + live shader and light static packs, validate, install, use.
    let created = sandbox.json(&[
        "theme",
        "init",
        "my-dark-theme",
        "--dir",
        dark_dir.to_str().unwrap(),
        "--author",
        "Test Author",
        "--with-shader",
        "--json",
    ]);
    assert_eq!(created["id"], "my-dark-theme");
    assert!(dark_dir.join("shaders/live.glsl").is_file());
    assert!(dark_dir.join("shaders/live.hlsl").is_file());

    let validation = sandbox.json(&["theme", "validate", dark_dir.to_str().unwrap(), "--json"]);
    assert_eq!(validation["valid"], true);

    sandbox.run_ok(&[
        "theme",
        "init",
        "my-light-theme",
        "--dir",
        light_dir.to_str().unwrap(),
        "--appearance",
        "light",
        "--quiet",
    ]);
    let light_val = sandbox.json(&["theme", "validate", light_dir.to_str().unwrap(), "--json"]);
    assert_eq!(light_val["valid"], true);

    sandbox.run_ok(&["theme", "install", dark_dir.to_str().unwrap(), "--quiet"]);
    sandbox.run_ok(&["use", "my-dark-theme", "--render-only", "--quiet"]);
    let status = sandbox.json(&["status", "--json"]);
    assert_eq!(status["state"]["activeTheme"], "my-dark-theme");
}

#[test]
fn tier1_new_terminals_and_shells_anchor_and_unhook_cleanly() {
    let sandbox = Sandbox::new();
    let kitty = sandbox.path("kitty.conf");
    let wezterm = sandbox.path("wezterm.lua");
    let alacritty = sandbox.path("alacritty.toml");
    let bashrc = sandbox.path(".bashrc");
    let fish = sandbox.path("config.fish");

    fs::write(&kitty, "font_size 12\n").unwrap();
    fs::write(
        &wezterm,
        "local wezterm = require 'wezterm'\nlocal cfg = wezterm.config_builder()\nreturn cfg\n",
    )
    .unwrap();
    fs::write(&alacritty, "[window]\ndecorations = \"full\"\n").unwrap();
    fs::write(&bashrc, "export EDITOR=vim\n").unwrap();
    fs::write(&fish, "set -g fish_greeting\n").unwrap();

    let run = |args: &[&str]| {
        let mut cmd = sandbox.command();
        cmd.env("KISEKI_KITTY_CONFIG", &kitty)
            .env("KISEKI_WEZTERM_CONFIG", &wezterm)
            .env("KISEKI_ALACRITTY_CONFIG", &alacritty)
            .env("KISEKI_BASHRC", &bashrc)
            .env("KISEKI_FISH_CONFIG", &fish)
            .args(args);
        let output = cmd.output().expect("run kiseki");
        assert!(
            output.status.success(),
            "kiseki {args:?} failed:\nstdout={}\nstderr={}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    };

    run(&["use", "nerv-eva", "--only", "wezterm,alacritty", "--quiet"]);
    assert!(fs::read_to_string(&wezterm).unwrap().contains("apply(cfg)"));
    assert!(fs::read_to_string(&alacritty)
        .unwrap()
        .contains("alacritty.toml"));

    if cfg!(not(windows)) {
        run(&["use", "nerv-eva", "--only", "kitty,bash,fish", "--quiet"]);
        assert!(fs::read_to_string(&kitty).unwrap().contains("include "));
        assert!(fs::read_to_string(&bashrc)
            .unwrap()
            .contains("PROMPT_COMMAND"));
        assert!(fs::read_to_string(&fish).unwrap().contains("fish_prompt"));
    }

    run(&["uninstall", "--quiet"]);
    assert!(!fs::read_to_string(&wezterm).unwrap().contains("kiseki"));
    assert!(!fs::read_to_string(&alacritty).unwrap().contains("kiseki"));
    if cfg!(not(windows)) {
        assert!(!fs::read_to_string(&kitty).unwrap().contains("kiseki"));
        assert!(!fs::read_to_string(&bashrc).unwrap().contains("kiseki"));
        assert!(!fs::read_to_string(&fish).unwrap().contains("kiseki"));
    }
}

#[test]
fn tier2_opt_in_adapters_only_write_host_dropins_when_explicitly_selected() {
    let sandbox = Sandbox::new();
    let nvim = sandbox.path("host/nvim/colors/kiseki.lua");
    let helix = sandbox.path("host/helix/themes/kiseki.toml");
    let bat = sandbox.path("host/bat/themes/Kiseki.tmTheme");
    let zellij = sandbox.path("host/zellij/themes/kiseki.kdl");
    let opencode = sandbox.path("host/opencode/themes/kiseki.json");
    let btop = sandbox.path("host/btop/themes/kiseki.theme");

    let run = |args: &[&str]| {
        let mut cmd = sandbox.command();
        cmd.env("KISEKI_NVIM_COLORS_FILE", &nvim)
            .env("KISEKI_HELIX_THEME_FILE", &helix)
            .env("KISEKI_BAT_THEME_FILE", &bat)
            .env("KISEKI_ZELLIJ_THEME_FILE", &zellij)
            .env("KISEKI_OPENCODE_THEME_FILE", &opencode)
            .env("KISEKI_BTOP_THEME_FILE", &btop)
            .args(args);
        let output = cmd.output().expect("run kiseki");
        assert!(
            output.status.success(),
            "kiseki {args:?} failed:\nstdout={}\nstderr={}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    };

    // Default `use` must NOT touch Tier 2 host directories, while still emitting `generated/*`.
    run(&["use", "nerv-eva", "--quiet"]);
    assert!(sandbox
        .kiseki_home()
        .join("generated/nvim/kiseki.lua")
        .is_file());
    assert!(sandbox
        .kiseki_home()
        .join("generated/bat/Kiseki.tmTheme")
        .is_file());
    assert!(!nvim.exists());
    assert!(!helix.exists());
    assert!(!bat.exists());

    // Explicit opt-in via `--only` writes every selected Tier 2 drop-in cleanly.
    run(&[
        "use",
        "nerv-eva",
        "--only",
        "neovim,helix,bat,zellij,opencode,btop",
        "--quiet",
    ]);
    assert!(nvim.is_file());
    assert!(helix.is_file());
    assert!(bat.is_file());
    assert!(zellij.is_file());
    assert!(opencode.is_file());
    assert!(btop.is_file());

    // Uninstall removes all Kiseki-owned Tier 2 drop-in files.
    run(&["uninstall", "--quiet"]);
    assert!(!nvim.exists());
    assert!(!helix.exists());
    assert!(!bat.exists());
    assert!(!zellij.exists());
    assert!(!opencode.exists());
    assert!(!btop.exists());
}

#[test]
fn gallery_search_info_install_archive_and_update_end_to_end() {
    let sandbox = Sandbox::new();
    let pack_src = sandbox.path("src/neon-harbor");
    let out = sandbox
        .command()
        .args([
            "theme",
            "init",
            "neon-harbor",
            "--dir",
            pack_src.to_str().unwrap(),
            "--with-shader",
            "--json",
        ])
        .output()
        .expect("init starter pack");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );

    // 1. Pack v1.0.0 & install directly from local `.kiseki.tar.gz` archive.
    let manifest_path = pack_src.join("manifest.json");
    let raw_manifest = std::fs::read_to_string(&manifest_path).unwrap();
    std::fs::write(
        &manifest_path,
        raw_manifest.replace("\"0.1.0\"", "\"1.0.0\""),
    )
    .unwrap();
    let tar_v1 = kiseki_gallery::pack_dir_tar_gz(&pack_src, Some("neon-harbor-v1")).unwrap();
    let sha_v1 = kiseki_gallery::sha256_hex(&tar_v1);
    let archive_v1 = sandbox.path("dist/neon-harbor-1.0.0.kiseki.tar.gz");
    std::fs::create_dir_all(archive_v1.parent().unwrap()).unwrap();
    std::fs::write(&archive_v1, &tar_v1).unwrap();

    let out = sandbox
        .command()
        .args(["theme", "install", archive_v1.to_str().unwrap(), "--json"])
        .output()
        .expect("install archive");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let installed_json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(installed_json["id"], "neon-harbor");
    assert_eq!(installed_json["source"], "archive");

    // Remove so we can test installing from Gallery index cleanly.
    let out = sandbox
        .command()
        .args(["theme", "remove", "neon-harbor", "--quiet"])
        .output()
        .expect("remove");
    assert!(out.status.success());

    // 2. Write a local Gallery index pointing at v1.0.0 archive.
    let index_path = sandbox.path("gallery/index.json");
    std::fs::create_dir_all(index_path.parent().unwrap()).unwrap();
    let write_index = |version: &str, commit: &str, archive: &std::path::Path, sha: &str| {
        let doc = serde_json::json!({
            "schemaVersion": 1,
            "generatedAt": "2026-11-28T10:00:00Z",
            "themes": [{
                "id": "neon-harbor",
                "name": "Neon Harbor",
                "subtitle": "Harbor glow community theme",
                "version": version,
                "appearance": "dark",
                "tags": ["dark", "live-shader"],
                "authors": [{ "name": "Alice" }],
                "license": "MIT",
                "repo": "alice/neon-harbor",
                "subpath": ".",
                "commit": commit,
                "createdAt": "2026-11-20T00:00:00Z",
                "updatedAt": "2026-11-28T00:00:00Z",
                "capabilities": {
                    "hasWallpaper": false,
                    "hasShader": true,
                    "shaderProfiles": ["eco", "balanced", "ultra"],
                    "wcagGrade": "AA"
                },
                "metrics": {
                    "stars": 88,
                    "stars7d": 12,
                    "downloads": 310,
                    "downloads30d": 200,
                    "trendingScore": 4.2
                },
                "download": {
                    "url": format!("file://{}", archive.display()),
                    "sha256": sha,
                    "bytes": 2048
                },
                "preview": {
                    "palette": {
                        "base": "#131722",
                        "surface0": "#1D2333",
                        "textPrimary": "#E9EEF8",
                        "accentPrimary": "#74C7EC",
                        "accentSecondary": "#F5A9B8",
                        "keyword": "#CBA6F7",
                        "string": "#A6E3A1",
                        "function": "#89B4FA"
                    }
                }
            }]
        });
        std::fs::write(&index_path, serde_json::to_vec_pretty(&doc).unwrap()).unwrap();
    };
    write_index("1.0.0", "1111aaaa", &archive_v1, &sha_v1);
    let gallery_src = format!("file://{}", index_path.display());

    // Search + info.
    let out = sandbox
        .command()
        .env("KISEKI_GALLERY_SOURCE", &gallery_src)
        .args([
            "gallery", "search", "harbor", "--sort", "stars", "--shader", "--json",
        ])
        .output()
        .expect("gallery search");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let search_json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(search_json["count"], 1);
    assert_eq!(search_json["themes"][0]["id"], "neon-harbor");

    let out = sandbox
        .command()
        .env("KISEKI_GALLERY_SOURCE", &gallery_src)
        .args(["gallery", "info", "neon-harbor", "--json"])
        .output()
        .expect("gallery info");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let info_json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(info_json["theme"]["version"], "1.0.0");

    // Install by flat short ID and activate.
    let out = sandbox
        .command()
        .env("KISEKI_GALLERY_SOURCE", &gallery_src)
        .args(["theme", "install", "neon-harbor", "--json"])
        .output()
        .expect("install from gallery");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let install_json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(install_json["source"], "gallery");
    assert_eq!(install_json["origin"]["commit"], "1111aaaa");

    let out = sandbox
        .command()
        .args(["use", "neon-harbor", "--quiet"])
        .output()
        .expect("use gallery theme");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );

    // 3. Publish v1.1.0 in index and run `kiseki theme update`.
    std::fs::write(
        &manifest_path,
        raw_manifest.replace("\"0.1.0\"", "\"1.1.0\""),
    )
    .unwrap();
    let tar_v2 = kiseki_gallery::pack_dir_tar_gz(&pack_src, Some("neon-harbor-v2")).unwrap();
    let sha_v2 = kiseki_gallery::sha256_hex(&tar_v2);
    let archive_v2 = sandbox.path("dist/neon-harbor-1.1.0.kiseki.tar.gz");
    std::fs::write(&archive_v2, &tar_v2).unwrap();
    write_index("1.1.0", "2222bbbb", &archive_v2, &sha_v2);

    let out = sandbox
        .command()
        .env("KISEKI_GALLERY_SOURCE", &gallery_src)
        .args(["theme", "update", "--all", "--json"])
        .output()
        .expect("theme update");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let update_json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(update_json["updates"][0]["status"], "updated");
    assert_eq!(update_json["updates"][0]["fromVersion"], "1.0.0");
    assert_eq!(update_json["updates"][0]["toVersion"], "1.1.0");
}

#[test]
fn gallery_scoped_namespaces_coexist_and_resolve_unambiguous_short_slugs() {
    let sandbox = Sandbox::new();
    let alice_src = sandbox.path("src/alice-yanami");
    let bob_src = sandbox.path("src/bob-yanami");
    sandbox.run_ok(&[
        "theme",
        "init",
        "yanami-anna",
        "--dir",
        alice_src.to_str().unwrap(),
        "--name",
        "Yanami Alice",
        "--author",
        "Alice",
    ]);
    sandbox.run_ok(&[
        "theme",
        "init",
        "yanami-anna",
        "--dir",
        bob_src.to_str().unwrap(),
        "--name",
        "Yanami Bob",
        "--author",
        "Bob",
    ]);
    // Scoped IDs are rejected when creating a brand-new pack manifest.
    let bad_init = sandbox.run(&["theme", "init", "@alice/yanami-anna"]);
    assert!(!bad_init.status.success());

    let tar_alice = kiseki_gallery::pack_dir_tar_gz(&alice_src, Some("alice-yanami")).unwrap();
    let sha_alice = kiseki_gallery::sha256_hex(&tar_alice);
    let tar_bob = kiseki_gallery::pack_dir_tar_gz(&bob_src, Some("bob-yanami")).unwrap();
    let sha_bob = kiseki_gallery::sha256_hex(&tar_bob);

    std::fs::create_dir_all(sandbox.path("dist")).unwrap();
    let archive_alice = sandbox.path("dist/alice-yanami.kiseki.tar.gz");
    let archive_bob = sandbox.path("dist/bob-yanami.kiseki.tar.gz");
    std::fs::write(&archive_alice, &tar_alice).unwrap();
    std::fs::write(&archive_bob, &tar_bob).unwrap();

    let index_path = sandbox.path("dist/index.json");
    let doc = serde_json::json!({
        "schemaVersion": 1,
        "generatedAt": "2026-06-01T00:00:00Z",
        "themes": [
            {
                "id": "yanami-anna",
                "owner": "alice",
                "qualifiedId": "@alice/yanami-anna",
                "name": "Yanami Alice",
                "version": "1.0.0",
                "appearance": "dark",
                "authors": [{"name": "Alice", "github": "alice"}],
                "license": "MIT",
                "repo": "alice/kiseki-theme-yanami-anna",
                "commit": "aaaa1111",
                "download": {
                    "url": format!("file://{}", archive_alice.display()),
                    "sha256": sha_alice,
                    "bytes": tar_alice.len()
                }
            },
            {
                "id": "yanami-anna",
                "owner": "bob",
                "qualifiedId": "@bob/yanami-anna",
                "name": "Yanami Bob",
                "version": "1.0.0",
                "appearance": "dark",
                "authors": [{"name": "Bob", "github": "bob"}],
                "license": "MIT",
                "repo": "bob/kiseki-theme-yanami-anna",
                "commit": "bbbb2222",
                "download": {
                    "url": format!("file://{}", archive_bob.display()),
                    "sha256": sha_bob,
                    "bytes": tar_bob.len()
                }
            }
        ]
    });
    std::fs::write(&index_path, serde_json::to_vec_pretty(&doc).unwrap()).unwrap();
    let gallery_src = format!("file://{}", index_path.display());

    // 1. Ambiguous short slug fails clearly in gallery info & install.
    let ambig_info = sandbox
        .command()
        .env("KISEKI_GALLERY_SOURCE", &gallery_src)
        .args(["gallery", "info", "yanami-anna"])
        .output()
        .unwrap();
    assert!(!ambig_info.status.success());
    let stderr = String::from_utf8_lossy(&ambig_info.stderr);
    assert!(
        stderr.contains("@alice/yanami-anna") && stderr.contains("@bob/yanami-anna"),
        "{stderr}"
    );

    // 2. Explicit `@alice/yanami-anna` installs cleanly.
    let out = sandbox
        .command()
        .env("KISEKI_GALLERY_SOURCE", &gallery_src)
        .args(["theme", "install", "@alice/yanami-anna", "--json"])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let install_json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(install_json["id"], "@alice/yanami-anna");

    // 3. While only Alice's copy is installed locally, short slug resolves unambiguously!
    sandbox.run_ok(&["use", "yanami-anna", "--render-only", "--quiet"]);
    let info = sandbox.json(&["theme", "info", "yanami-anna", "--json"]);
    assert_eq!(info["manifest"]["id"], "@alice/yanami-anna");
    assert_eq!(info["active"], true);

    // 4. Installing Bob's copy coexists side-by-side.
    let out = sandbox
        .command()
        .env("KISEKI_GALLERY_SOURCE", &gallery_src)
        .args(["theme", "install", "@bob/yanami-anna", "--json"])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let install_bob: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(install_bob["id"], "@bob/yanami-anna");

    // 5. Local short slug is now ambiguous, while explicit `@bob/yanami-anna` works.
    let ambig_use = sandbox.run(&["use", "yanami-anna", "--render-only"]);
    assert!(!ambig_use.status.success());
    let ambig_err = String::from_utf8_lossy(&ambig_use.stderr);
    assert!(
        ambig_err.contains("@alice/yanami-anna") && ambig_err.contains("@bob/yanami-anna"),
        "{ambig_err}"
    );

    sandbox.run_ok(&["use", "@bob/yanami-anna", "--render-only", "--quiet"]);
    let info_bob = sandbox.json(&["theme", "info", "--json"]);
    assert_eq!(info_bob["manifest"]["id"], "@bob/yanami-anna");

    // 6. Removing `@alice/yanami-anna` restores unambiguous short-slug lookup for Bob.
    sandbox.run_ok(&["theme", "remove", "@alice/yanami-anna", "--quiet"]);
    let info_after = sandbox.json(&["theme", "info", "yanami-anna", "--json"]);
    assert_eq!(info_after["manifest"]["id"], "@bob/yanami-anna");
}

#[test]
fn theme_info_supports_optional_id_and_postfix_syntax() {
    let sandbox = Sandbox::new();
    sandbox.run_ok(&["use", "kyoto-sakura", "--render-only", "--quiet"]);

    // `kiseki theme info` (no theme ID) inspects the active theme.
    let active_info = sandbox.json(&["theme", "info", "--json"]);
    assert_eq!(active_info["active"], true);
    assert_eq!(active_info["manifest"]["id"], "kyoto-sakura");
    assert_eq!(
        active_info["profiles"]["declaredShaderProfiles"],
        serde_json::json!(["eco", "balanced"])
    );
    assert_eq!(
        active_info["profiles"]["availableProfiles"],
        serde_json::json!(["static", "eco", "balanced", "accessibility"])
    );
    assert_eq!(active_info["profiles"]["defaultProfile"], "balanced");

    // `kiseki theme <theme-id> info` and `kiseki theme info <theme-id>` produce the same info.
    let postfix = sandbox.json(&["theme", "nerv-eva", "info", "--json"]);
    let prefix = sandbox.json(&["theme", "info", "nerv-eva", "--json"]);
    assert_eq!(postfix, prefix);
    assert_eq!(postfix["active"], false);
    assert_eq!(postfix["manifest"]["id"], "nerv-eva");
    assert_eq!(postfix["shader"]["glsl"], "shaders/live.glsl");
    assert_eq!(postfix["shader"]["hlsl"], "shaders/live.hlsl");

    // Human-readable output includes declared profiles and shader info.
    let human = sandbox.run_ok(&["theme", "nerv-eva", "info", "--lang", "zh"]);
    let text = String::from_utf8_lossy(&human.stdout);
    assert!(text.contains("NERV UNIT-02"), "{text}");
    assert!(text.contains("balanced"), "{text}");
    assert!(text.contains("eco"), "{text}");
    assert!(
        !text.contains("ultra"),
        "undeclared ultra must not appear:\n{text}"
    );
}

#[test]
fn declared_shader_profiles_enforce_selection_and_fallback_across_themes() {
    let sandbox = Sandbox::new();
    sandbox.run_ok(&["use", "nerv-eva", "--render-only", "--quiet"]);

    // `nerv-eva` only declares `eco` + `balanced`: requesting `ultra` explicitly fails clearly.
    let rejected = sandbox.run(&["profile", "ultra", "--render-only"]);
    assert!(!rejected.status.success());
    let stderr = String::from_utf8_lossy(&rejected.stderr);
    assert!(
        stderr.contains("ultra") && stderr.contains("balanced"),
        "{stderr}"
    );

    // `crt` command is removed.
    let crt = sandbox.run(&["crt", "on"]);
    assert!(!crt.status.success());

    // Create and install a community pack that explicitly declares `ultra`.
    let ultra_dir = sandbox.dir.path().join("ultra-pack");
    sandbox.run_ok(&[
        "theme",
        "init",
        "ultra-pack",
        "--dir",
        ultra_dir.to_str().unwrap(),
        "--with-shader",
        "--quiet",
    ]);
    let tokens_path = ultra_dir.join("tokens.json");
    let mut tokens: Value =
        serde_json::from_str(&fs::read_to_string(&tokens_path).unwrap()).unwrap();
    tokens["atmosphere"]["shader"]["profiles"] = serde_json::json!(["eco", "balanced", "ultra"]);
    fs::write(&tokens_path, serde_json::to_string_pretty(&tokens).unwrap()).unwrap();

    sandbox.run_ok(&[
        "theme",
        "install",
        ultra_dir.to_str().unwrap(),
        "--force",
        "--quiet",
    ]);
    sandbox.run_ok(&[
        "use",
        "ultra-pack",
        "--profile",
        "ultra",
        "--render-only",
        "--quiet",
    ]);
    let status = sandbox.json(&["status", "--json"]);
    assert_eq!(status["state"]["rendering"]["profile"], "ultra");

    // Switching from an ultra theme to `nerv-eva` (without `--profile`) gracefully falls back to `balanced`.
    sandbox.run_ok(&["use", "nerv-eva", "--render-only", "--quiet"]);
    let after = sandbox.json(&["status", "--json"]);
    assert_eq!(after["state"]["activeTheme"], "nerv-eva");
    assert_eq!(after["state"]["rendering"]["profile"], "balanced");
}

/// Slice out the top-level `<key>settings</key>` dictionary of a `.tmTheme`
/// plist, i.e. the *global* settings as opposed to the per-scope rules that
/// follow it. Scope rules legitimately carry `<key>background</key>` (diff rows,
/// inline code), so "no forced background" can only be asserted on this slice.
fn codex_global_settings(tmtheme: &str) -> &str {
    let start = tmtheme
        .find("<key>settings</key>")
        .expect(".tmTheme must carry a global settings dict");
    let body = &tmtheme[start..];
    let end = body
        .find("</dict>")
        .expect("global settings dict must close");
    &body[..end]
}

#[test]
fn coding_agent_theme_dual_slot_surface_and_targets_end_to_end() {
    let sandbox = Sandbox::new();
    let opencode_file = sandbox.path("opencode/themes/kiseki.json");
    let claude_file = sandbox.path("claude/themes/kiseki.json");
    let codex_file = sandbox.path("codex/themes/kiseki.tmTheme");

    let run_with_agents = |args: &[&str]| -> Output {
        let output = sandbox
            .command()
            .env("KISEKI_OPENCODE_THEME_FILE", &opencode_file)
            .env("KISEKI_CLAUDE_CODE_THEME_FILE", &claude_file)
            .env("KISEKI_CODEX_THEME_FILE", &codex_file)
            .args(args)
            .output()
            .expect("kiseki binary runs");
        assert!(
            output.status.success(),
            "kiseki {args:?} failed ({}):\nstdout={}\nstderr={}",
            output.status,
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        output
    };
    let json_with_agents = |args: &[&str]| -> Value {
        let out = run_with_agents(args);
        serde_json::from_slice(&out.stdout).expect("valid json output")
    };

    // 1. Activate a normal terminal theme and snapshot ghostty config.
    run_with_agents(&["use", "nerv-eva", "--only", "ghostty", "--quiet"]);
    let ghostty_before = fs::read_to_string(sandbox.path("ghostty-config")).unwrap();
    assert!(!opencode_file.exists());
    assert!(!claude_file.exists());
    assert!(!codex_file.exists());

    // 2. Scaffold, validate, and install a Coding Agent theme pack (without specifying any agent on install).
    let agent_dir = sandbox.dir.path().join("neon-agent");
    run_with_agents(&[
        "theme",
        "init",
        "neon-agent",
        "--dir",
        agent_dir.to_str().unwrap(),
        "--category",
        "agent",
        "--tuned-for",
        "claude-code,opencode,codex",
        "--quiet",
    ]);
    let val = json_with_agents(&["theme", "validate", agent_dir.to_str().unwrap(), "--json"]);
    assert_eq!(val["valid"], true, "{val}");
    assert!(
        val["contrast"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c["name"] == "markdown.heading"),
        "expected agent/markdown contrast checks in:\n{val}"
    );
    run_with_agents(&["theme", "install", agent_dir.to_str().unwrap(), "--quiet"]);

    // 3. Switching to the agent theme routes to the agent slot only; terminal slot & ghostty stay untouched.
    let switched = json_with_agents(&[
        "use",
        "neon-agent",
        "--only",
        "claude-code,opencode,codex",
        "--json",
    ]);
    assert_eq!(switched["slot"], "agent");
    assert_eq!(switched["agentTheme"]["id"], "neon-agent");
    assert_eq!(switched["agentTheme"]["category"], "agent");

    let ghostty_after = fs::read_to_string(sandbox.path("ghostty-config")).unwrap();
    assert_eq!(ghostty_before, ghostty_after);

    let status = json_with_agents(&["status", "--json"]);
    assert_eq!(status["state"]["activeTheme"], "nerv-eva");
    assert_eq!(status["state"]["agent"]["mode"], "independent");
    assert_eq!(status["state"]["agent"]["activeTheme"], "neon-agent");
    assert_eq!(status["agentTheme"]["id"], "neon-agent");

    // All three agent drop-ins were written with solid surfaces by default.
    let oc_solid: Value =
        serde_json::from_str(&fs::read_to_string(&opencode_file).unwrap()).unwrap();
    // OpenCode themes inline resolved hex values; `defs` stays empty.
    assert_eq!(oc_solid["theme"]["background"], "#131722");
    assert!(oc_solid["defs"].as_object().unwrap().is_empty());
    assert!(oc_solid["theme"]["markdownHeading"].is_string());
    assert!(oc_solid["theme"]["diffAddedBg"].is_string());
    assert!(oc_solid["theme"]["selectedListItemText"].is_string());

    let cc_solid: Value = serde_json::from_str(&fs::read_to_string(&claude_file).unwrap()).unwrap();
    assert_eq!(cc_solid["base"], "dark");
    assert!(cc_solid["overrides"]["claude"].is_string());

    let codex_solid = fs::read_to_string(&codex_file).unwrap();
    // Codex never reads the global `settings.background`, so Kiseki omits it in
    // every mode; the diff row backgrounds below are scope-level rules instead.
    assert!(
        !codex_global_settings(&codex_solid).contains("<key>background</key>"),
        "Codex global settings must never force a canvas background:\n{codex_solid}"
    );
    assert!(codex_solid.contains("<string>markup.inserted</string>"));
    assert!(codex_solid.contains("<string>codex.accent</string>"));

    // 4. Configure persistent targets and verify unchecking unhooks the removed agent cleanly.
    let set_two = json_with_agents(&[
        "agent",
        "targets",
        "--set",
        "claude-code,opencode",
        "--json",
    ]);
    assert_eq!(
        set_two["agentTargets"],
        serde_json::json!(["claude-code", "opencode"])
    );

    let set_one = json_with_agents(&["agent", "targets", "--set", "claude-code", "--json"]);
    assert_eq!(set_one["unhooked"], serde_json::json!(["opencode"]));
    assert!(
        !opencode_file.exists(),
        "unchecking opencode must remove its drop-in"
    );
    assert!(claude_file.exists());

    // 5. Re-enable all three and toggle `agent surface transparent` vs `solid`.
    run_with_agents(&[
        "agent",
        "targets",
        "--set",
        "claude-code,opencode,codex",
        "--quiet",
    ]);
    let trans = json_with_agents(&["agent", "surface", "transparent", "--json"]);
    assert_eq!(trans["effectiveSurface"], "transparent");

    let oc_trans: Value =
        serde_json::from_str(&fs::read_to_string(&opencode_file).unwrap()).unwrap();
    assert_eq!(oc_trans["theme"]["background"], "none");
    assert_eq!(oc_trans["theme"]["backgroundPanel"], "none");
    assert_eq!(oc_trans["theme"]["backgroundElement"], "none");

    let cc_trans: Value = serde_json::from_str(&fs::read_to_string(&claude_file).unwrap()).unwrap();
    assert_eq!(cc_trans["base"], "dark-ansi");

    let codex_trans = fs::read_to_string(&codex_file).unwrap();
    assert!(
        !codex_global_settings(&codex_trans).contains("<key>background</key>"),
        "transparent Codex theme must omit forced background:\n{codex_trans}"
    );

    let solid = json_with_agents(&["agent", "surface", "solid", "--json"]);
    assert_eq!(solid["effectiveSurface"], "solid");
    let oc_back: Value =
        serde_json::from_str(&fs::read_to_string(&opencode_file).unwrap()).unwrap();
    assert_eq!(oc_back["theme"]["background"], "#131722");

    // 6. `kiseki agent follow` returns agent slot to follow `nerv-eva`.
    let followed = json_with_agents(&["agent", "follow", "--json"]);
    assert_eq!(followed["mode"], "follow");
    assert_eq!(followed["activeTheme"], "nerv-eva");
    let oc_follow: Value =
        serde_json::from_str(&fs::read_to_string(&opencode_file).unwrap()).unwrap();
    assert_eq!(oc_follow["theme"]["background"], "#0B090A");

    // 7. `theme list --json` exposes category + tunedFor metadata.
    let list = json_with_agents(&["theme", "list", "--json"]);
    let agent_entry = list["themes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["id"] == "neon-agent")
        .expect("neon-agent listed");
    assert_eq!(agent_entry["category"], "agent");
    assert_eq!(
        agent_entry["tunedFor"],
        serde_json::json!(["claude-code", "opencode", "codex"])
    );
}

#[test]
fn coding_agent_phase2_pi_gemini_crush_agy_profile_and_phase3_import_end_to_end() {
    let sandbox = Sandbox::new();
    let pi_file = sandbox.path("pi/themes/kiseki.json");
    let gemini_settings = sandbox.path("gemini/settings.json");
    let crush_file = sandbox.path("crush/themes/kiseki.json");
    let agy_settings = sandbox.path("agy/settings.json");

    fs::create_dir_all(gemini_settings.parent().unwrap()).unwrap();
    fs::write(
        &gemini_settings,
        "{\n  // preserve user comment\n  \"selectedAuthType\": \"oauth-personal\",\n  \"ui\": {\n    \"customThemes\": {\n      \"MyOwn\": { \"name\": \"MyOwn\" }\n    }\n  }\n}\n",
    )
    .unwrap();
    fs::create_dir_all(agy_settings.parent().unwrap()).unwrap();
    fs::write(&agy_settings, "{\n  \"colorScheme\": \"dark\"\n}\n").unwrap();

    let run_env = |args: &[&str]| -> Output {
        let output = sandbox
            .command()
            .env("KISEKI_PI_THEME_FILE", &pi_file)
            .env("KISEKI_GEMINI_CLI_SETTINGS", &gemini_settings)
            .env("KISEKI_CRUSH_THEME_FILE", &crush_file)
            .env("KISEKI_AGY_SETTINGS", &agy_settings)
            .args(args)
            .output()
            .expect("kiseki binary runs");
        assert!(
            output.status.success(),
            "kiseki {args:?} failed ({}):\nstdout={}\nstderr={}",
            output.status,
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        output
    };
    let json_env = |args: &[&str]| -> Value {
        let out = run_env(args);
        serde_json::from_slice(&out.stdout).expect("valid json output")
    };

    // 1. Initialize terminal with nerv-eva + create an agent theme.
    run_env(&["use", "nerv-eva", "--only", "windows-terminal", "--quiet"]);
    let agent_dir = sandbox.dir.path().join("midnight-agent");
    run_env(&[
        "theme",
        "init",
        "midnight-agent",
        "--dir",
        agent_dir.to_str().unwrap(),
        "--category",
        "agent",
        "--tuned-for",
        "pi,gemini-cli,crush",
        "--quiet",
    ]);
    run_env(&["theme", "install", agent_dir.to_str().unwrap(), "--quiet"]);

    // 2. Opt into Pi, Gemini CLI, and Crush, switch to midnight-agent, then enable transparent mode.
    run_env(&[
        "agent",
        "targets",
        "--set",
        "pi,gemini-cli,crush",
        "--quiet",
    ]);
    run_env(&["use", "midnight-agent", "--quiet"]);
    let trans = json_env(&["agent", "surface", "transparent", "--json"]);
    assert_eq!(trans["effectiveSurface"], "transparent");

    let pi_json: Value = serde_json::from_str(&fs::read_to_string(&pi_file).unwrap()).unwrap();
    assert_eq!(pi_json["colors"]["userMessageBg"], "");
    assert_eq!(pi_json["colors"]["toolPendingBg"], "");

    let crush_json: Value =
        serde_json::from_str(&fs::read_to_string(&crush_file).unwrap()).unwrap();
    // Crush themes are a flat 57-key palette document — no `defs`/`theme`
    // wrapper — and `none`/`transparent` are illegal palette colours, so the
    // see-through surface is switched in crush.json instead of in the theme.
    assert!(crush_json["theme"].is_null());
    assert!(crush_json["defs"].is_null());
    assert!(crush_json["bg_base"].is_string());
    assert!(crush_json["fg_base"].is_string());
    let crush_settings = fs::read_to_string(sandbox.path(".config/crush/crush.json")).unwrap();
    assert!(
        crush_settings.contains("\"active_theme\": \"kiseki\""),
        "{crush_settings}"
    );
    assert!(
        crush_settings.contains("\"transparent\": true"),
        "{crush_settings}"
    );

    let gemini_raw = fs::read_to_string(&gemini_settings).unwrap();
    assert!(
        gemini_raw.contains("// preserve user comment"),
        "{gemini_raw}"
    );
    assert!(gemini_raw.contains("\"selectedAuthType\""), "{gemini_raw}");
    assert!(gemini_raw.contains("\"MyOwn\""), "{gemini_raw}");
    assert!(gemini_raw.contains("\"Kiseki\""), "{gemini_raw}");
    // Gemini CLI rejects `none`/`transparent` colours, so the theme always
    // carries a real hex `Background`; see-through comes from turning off the
    // background painting the input box and message bubbles do.
    assert!(
        !gemini_raw.contains("\"Background\": \"none\""),
        "{gemini_raw}"
    );
    assert!(
        gemini_raw.contains("\"useBackgroundColor\": false"),
        "{gemini_raw}"
    );

    // 3. Unchecking gemini-cli removes only Kiseki's entries while preserving user keys & comments.
    let unhooked = json_env(&["agent", "targets", "--set", "pi", "--json"]);
    assert_eq!(
        unhooked["unhooked"],
        serde_json::json!(["gemini-cli", "crush"])
    );
    assert!(!crush_file.exists());
    let gemini_after = fs::read_to_string(&gemini_settings).unwrap();
    assert!(
        gemini_after.contains("// preserve user comment"),
        "{gemini_after}"
    );
    assert!(
        gemini_after.contains("\"selectedAuthType\""),
        "{gemini_after}"
    );
    assert!(gemini_after.contains("\"MyOwn\""), "{gemini_after}");
    assert!(!gemini_after.contains("\"Kiseki\""), "{gemini_after}");

    // 4. Doctor detects agy without colorScheme=terminal and emits actionable hint.
    let doc = json_env(&["doctor", "--json"]);
    assert!(
        doc["checks"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c["name"] == "agent.agy.color-scheme"),
        "expected agy check in doctor output:\n{doc}"
    );

    // 5. Optional side-by-side `Kiseki Agent` Windows Terminal profile (`agent profile on` / `off`).
    let prof_on = json_env(&["agent", "profile", "on", "--json"]);
    assert_eq!(prof_on["enabled"], true);
    let wt_on = fs::read_to_string(sandbox.path("wt-settings.json")).unwrap();
    assert!(wt_on.contains("// keep this comment"), "{wt_on}");
    assert!(wt_on.contains("Kiseki Agent: Midnight Agent"), "{wt_on}");
    assert!(
        wt_on.contains("{b4f7c2a1-9e6d-4b3a-8c1e-5d2f7a8b9c0e}"),
        "{wt_on}"
    );

    let prof_off = json_env(&["agent", "profile", "off", "--json"]);
    assert_eq!(prof_off["enabled"], false);
    let wt_off = fs::read_to_string(sandbox.path("wt-settings.json")).unwrap();
    assert!(wt_off.contains("// keep this comment"), "{wt_off}");
    assert!(!wt_off.contains("Kiseki Agent: Midnight Agent"), "{wt_off}");
    assert!(
        !wt_off.contains("{b4f7c2a1-9e6d-4b3a-8c1e-5d2f7a8b9c0e}"),
        "{wt_off}"
    );

    // 6. Phase 3: `kiseki theme import --from opencode|claude-code|tmtheme` -> validate -> install.
    let oc_src = sandbox.dir.path().join("sample-opencode.json");
    fs::write(
        &oc_src,
        r##"{"defs":{"bg":"#181A24","fg":"#E5EAF5","acc":"#74C7EC"},"theme":{"background":"none","text":"fg","primary":"acc"}}"##,
    )
    .unwrap();
    let oc_out = sandbox.dir.path().join("imported-oc");
    let imported = json_env(&[
        "theme",
        "import",
        "--from",
        "opencode",
        oc_src.to_str().unwrap(),
        "--dir",
        oc_out.to_str().unwrap(),
        "--json",
    ]);
    assert_eq!(imported["valid"], true, "{imported}");
    assert_eq!(imported["surfaceMode"], "transparent");
    run_env(&["theme", "install", oc_out.to_str().unwrap(), "--quiet"]);
    run_env(&["use", "sample-opencode", "--quiet"]);

    let cc_src = sandbox.dir.path().join("sample-claude.json");
    fs::write(
        &cc_src,
        r##"{"name":"Amber Dusk","base":"dark-ansi","overrides":{"claude":"#F0A04B","text":"#F2ECE4"}}"##,
    )
    .unwrap();
    let cc_out = sandbox.dir.path().join("imported-cc");
    let imported_cc = json_env(&[
        "theme",
        "import",
        "--from",
        "claude-code",
        cc_src.to_str().unwrap(),
        "--dir",
        cc_out.to_str().unwrap(),
        "--json",
    ]);
    assert_eq!(imported_cc["valid"], true, "{imported_cc}");
    assert_eq!(imported_cc["id"], "amber-dusk");
    assert_eq!(imported_cc["surfaceMode"], "transparent");
}

#[cfg(target_os = "macos")]
#[test]
fn iterm2_unreadable_files_block_recovery_and_purge_but_allow_retry() {
    use std::os::unix::fs::PermissionsExt;

    let sandbox = Sandbox::new();
    let root = sandbox.kiseki_home();
    fs::create_dir_all(&root).unwrap();
    fs::write(
        root.join("config.toml"),
        "enabledAdapters = [\"iterm2\", \"pwsh\"]\n",
    )
    .unwrap();
    fs::create_dir_all(sandbox.home().join("Library/Application Support/iTerm2")).unwrap();
    // The explicit Active path can legitimately use the usual Agent filename.
    let host = sandbox.path("kiseki-agent.json");
    let cli = |args: &[&str]| {
        sandbox
            .command()
            .env("KISEKI_ITERM2_DYNAMIC_PROFILE", &host)
            .args(args)
            .arg("--json")
            .output()
            .unwrap()
    };
    let installed = cli(&["use", "kyoto-sakura", "--target", "terminal"]);
    assert!(installed.status.success());
    assert!(host.exists());
    let receipt = root
        .join("data/iterm2-profiles")
        .join(kiseki_tx::sha256_hex(host.as_os_str().as_encoded_bytes()));
    let good_receipt = fs::read(&receipt).unwrap();
    fs::write(&receipt, "{").unwrap();
    let out = cli(&["use", "nerv-eva", "--only", "iterm2,pwsh"]);
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    let targets = report["targets"].as_array().unwrap();
    assert!(targets
        .iter()
        .any(|t| t["adapter"] == "pwsh" && t["status"] == "applied"));
    assert!(targets
        .iter()
        .any(|t| t["adapter"] == "iterm2" && t["status"] == "render-only"));
    fs::write(&receipt, good_receipt).unwrap();

    let pid = std::process::id().to_string();
    assert!(cli(&["use", "starlight-8bit", "--target", "agent"])
        .status
        .success());
    assert!(cli(&["agent", "enter", "--agent", "pi", "--pid", &pid])
        .status
        .success());
    let leases = root.join("agent-sessions.json");
    let backup = root.join("agent-switch-restore/iterm2-terminal.json");
    let restore_data = fs::read(&backup).unwrap();
    for path in [&host, &backup] {
        fs::set_permissions(path, fs::Permissions::from_mode(0o200)).unwrap();
        if fs::read(path).is_err() {
            assert!(!cli(&["agent", "leave", "--pid", &pid]).status.success());
            assert!(leases.exists());
            assert!(backup.exists());
        }
        fs::set_permissions(path, fs::Permissions::from_mode(0o600)).unwrap();
    }
    assert!(cli(&["agent", "leave", "--pid", &pid]).status.success());
    assert_eq!(fs::read(&host).unwrap(), restore_data);
    assert!(!leases.exists());

    fs::set_permissions(&host, fs::Permissions::from_mode(0o200)).unwrap();
    if fs::read(&host).is_err() {
        // Root may read a write-only file.
        assert!(!cli(&["recover", "--safe"]).status.success());
        let out = cli(&["uninstall", "--purge"]);
        let report: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(report["incomplete"], true);
        assert_eq!(report["purged"], false);
        assert!(root.join("generated").is_dir());
        assert!(receipt.exists());
    }
    fs::set_permissions(&host, fs::Permissions::from_mode(0o600)).unwrap();
    let out = cli(&["uninstall", "--purge"]);
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(report["incomplete"], false);
    assert!(!host.exists());
}

#[test]
fn agent_leave_restores_filtered_terminal_apply_in_iterm2_and_wezterm() {
    check_filtered_terminal_apply(false);
}

#[test]
fn agent_prune_restores_filtered_terminal_apply_in_iterm2_and_wezterm() {
    check_filtered_terminal_apply(true);
}

fn check_filtered_terminal_apply(prune: bool) {
    let sandbox = Sandbox::new();
    let config_dir = sandbox.kiseki_home();
    fs::create_dir_all(&config_dir).unwrap();
    fs::write(
        config_dir.join("config.toml"),
        "enabledAdapters = [\"iterm2\", \"wezterm\", \"pwsh\"]\nagentTargets = []\n",
    )
    .unwrap();
    let iterm_profile = sandbox.path("kiseki-terminal.json");
    let wezterm_host = sandbox.path("wezterm.lua");
    let wezterm_live = config_dir.join("generated/wezterm.lua");
    fs::write(&wezterm_host, "local config = {}\nreturn config\n").unwrap();
    let cli = |args: &[&str]| {
        let output = sandbox
            .command()
            .env("KISEKI_ITERM2_DYNAMIC_PROFILE", &iterm_profile)
            .env("KISEKI_WEZTERM_CONFIG", &wezterm_host)
            .args(args)
            .arg("--json")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        serde_json::from_slice::<Value>(&output.stdout).unwrap()
    };
    let profile = || {
        serde_json::from_slice::<Value>(&fs::read(&iterm_profile).unwrap()).unwrap()["Profiles"][0]
            .clone()
    };
    cli(&[
        "use",
        "kyoto-sakura",
        "--target",
        "terminal",
        "--only",
        "wezterm,pwsh",
    ]);
    // Seed an existing managed host profile with its own parent on every test OS.
    let raw = fs::read_to_string(config_dir.join("generated/iterm2-dynamic-profile.json")).unwrap();
    let base = kiseki_compiler::iterm2::with_parent_name(&raw, "My Work Profile").unwrap();
    let paths = kiseki_platform::KisekiPaths::new(
        &config_dir,
        config_dir.join("cache"),
        config_dir.join("data"),
    );
    let platform = kiseki_platform::SystemPlatform::new(paths);
    kiseki_tx::iterm2::replace(&platform, &iterm_profile, None, base.as_bytes(), true).unwrap();
    cli(&["use", "starlight-8bit", "--target", "agent"]);
    let pid = if prune {
        let mut child = sandbox
            .command()
            .arg("--version")
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let pid = child.id();
        assert!(child.wait().unwrap().success());
        pid
    } else {
        std::process::id()
    }
    .to_string();
    cli(&["agent", "enter", "--agent", "pi", "--pid", &pid]);
    assert_eq!(profile()["Tags"][1], "starlight-8bit");
    assert!(fs::read_to_string(&wezterm_live)
        .unwrap()
        .contains("starlight-8bit"));

    cli(&["use", "nerv-eva", "--target", "terminal", "--only", "pwsh"]);
    assert_eq!(profile()["Tags"][1], "starlight-8bit");
    let latest_wezterm = fs::read_to_string(&wezterm_live).unwrap();
    assert!(latest_wezterm.contains("nerv-eva"));
    let left = if prune {
        cli(&["agent", "leave", "--prune"])
    } else {
        cli(&["agent", "leave", "--pid", &pid])
    };
    assert_eq!(left["themeId"], "nerv-eva");
    assert_eq!(profile()["Tags"][1], "nerv-eva");
    assert_eq!(profile()["Dynamic Profile Parent Name"], "My Work Profile");
    assert_eq!(fs::read_to_string(&wezterm_live).unwrap(), latest_wezterm);
}

#[test]
fn palette_agent_targets_generate_opt_in_hooks_and_preserve_model_settings() {
    let sandbox = Sandbox::new();
    let settings = sandbox.path(".qoder/settings.json");
    fs::create_dir(settings.parent().unwrap()).unwrap();
    let original = br#"{"model":"user-model","modelWindow":{"contextWindow":400000}}"#;
    fs::write(&settings, original).unwrap();
    sandbox.run_ok(&["use", "nerv-eva", "--target", "terminal", "--quiet"]);
    let targets = sandbox.json(&[
        "agent",
        "targets",
        "--set",
        "qoder,qwen-code,copilot",
        "--json",
    ]);
    assert_eq!(
        targets["agentTargets"],
        serde_json::json!(["qoder", "qwen-code", "copilot"])
    );
    let generated = sandbox.kiseki_home().join("generated");
    let hooks = |name| fs::read_to_string(generated.join(name)).unwrap();
    assert!(!hooks("env.ps1").contains("function global:qoder {"));
    sandbox.run_ok(&["agent", "switch", "on", "--quiet"]);
    for command in ["qoder", "qodercli", "qwen", "copilot"] {
        assert!(hooks("env.ps1").contains(&format!("function global:{command} {{")));
        assert!(hooks("env.bash").contains(&format!("{command}() {{")));
        assert!(hooks("env.zsh").contains(&format!("{command}() {{")));
        assert!(hooks("env.fish").contains(&format!("function {command} --wraps={command}")));
    }
    sandbox.run_ok(&["agent", "targets", "--set", "none", "--quiet"]);
    assert!(!hooks("env.ps1").contains("function global:qodercli {"));
    // Qoder is a Tier 2 agent: its own `ui.customThemes.Kiseki` entry and the
    // `ui.theme` activation key must be gone, and every user key must survive.
    // (The fixture is a single-line object, which the JSONC patcher re-lays-out
    // once, so this compares semantics rather than bytes.)
    let restored: Value = serde_json::from_slice(&fs::read(&settings).unwrap()).unwrap();
    let expected: Value = serde_json::from_slice(original).unwrap();
    assert_eq!(
        restored, expected,
        "unhook must leave the user's settings semantically untouched"
    );
    assert!(!fs::read_to_string(&settings).unwrap().contains("Kiseki"));
}

#[cfg(windows)]
#[test]
fn powershell_qoder_shim_receives_pipeline_arguments_and_preserves_exit_code() {
    let sandbox = Sandbox::new();
    sandbox.run_ok(&["agent", "targets", "--set", "qoder", "--quiet"]);
    sandbox.run_ok(&["agent", "switch", "on", "--quiet"]);
    fs::write(
        sandbox.path("qodercli.ps1"),
        r#"[ordered]@{ argv = [string[]]$args; stdin = @($input) } | ConvertTo-Json -Compress; exit 17"#,
    )
    .unwrap();
    let output = Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command",
            r#"$env:PATH = $env:PROBE_BIN; . $env:PROBE_HOOK; 'from the pipeline' | qodercli --context-window 400000 --model 'model with spaces'; exit $LASTEXITCODE"#])
        .env("PROBE_BIN", sandbox.home())
        .env("PROBE_HOOK", sandbox.kiseki_home().join("generated/env.ps1"))
        .env("KISEKI_NO_FETCH", "1")
        .output().unwrap();
    assert_eq!(output.status.code(), Some(17), "{output:?}");
    let observed: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(
        observed,
        serde_json::json!({
            "argv": ["--context-window", "400000", "--model", "model with spaces"],
            "stdin": ["from the pipeline"],
        })
    );
}

#[cfg(unix)]
#[test]
fn agy_activates_native_themes_only_on_supported_versions_and_preserves_user_choices() {
    use std::os::unix::fs::PermissionsExt;
    let sandbox = Sandbox::new();
    let launcher = sandbox.dir.path().join("bin/agy");
    let host = sandbox.path(".gemini/antigravity-cli");
    let settings = host.join("settings.json");
    let theme = host.join("themes/kiseki.json");
    fs::create_dir_all(&host).unwrap();
    let original =
        r#"{"colorScheme":"terminal","lightColorScheme":"light","darkColorScheme":"dark"}"#;
    fs::write(&settings, original).unwrap();
    let select = |value: &str| {
        sandbox.run_ok(&["agent", "targets", "--set", value, "--quiet"]);
    };
    let set_version = |version: &str| {
        fs::write(
            &launcher,
            format!("#!/bin/sh\n[ \"$1\" = --version ] || exit 1\necho '{version}'\n"),
        )
        .unwrap();
        fs::set_permissions(&launcher, fs::Permissions::from_mode(0o755)).unwrap();
    };
    set_version("1.6.0");
    sandbox.run_ok(&["use", "nerv-eva", "--only", "windows-terminal", "--quiet"]);
    select("agy");
    assert!(sandbox
        .kiseki_home()
        .join("generated/agents/agy.json")
        .exists());
    assert!(!theme.exists());
    assert_eq!(fs::read_to_string(&settings).unwrap(), original);

    set_version("1.6.1");
    sandbox.run_ok(&["agent", "surface", "transparent", "--quiet"]);
    let read = |path: &Path| serde_json::from_slice::<Value>(&fs::read(path).unwrap()).unwrap();
    assert_eq!(read(&theme)["colors"]["bg"], "none");
    assert_eq!(read(&settings)["colorScheme"], "kiseki");
    assert_eq!(read(&settings)["darkColorScheme"], "dark");
    assert_eq!(read(&settings)["lightColorScheme"], "light");
    let doctor = sandbox.json(&["doctor", "--json"]);
    assert!(doctor["checks"]
        .as_array()
        .unwrap()
        .iter()
        .any(|c| c["name"] == "agent.agy.color-scheme"
            && c["status"] == "ok"
            && c["message"].as_str().unwrap().contains("kiseki")));
    select("none");
    assert!(!theme.exists());
    assert!(read(&settings).get("colorScheme").is_none());
    select("agy");
    fs::write(&settings, original).unwrap();
    select("none");
    assert_eq!(fs::read_to_string(&settings).unwrap().trim_end(), original);
    assert!(!theme.exists());

    let personal = r#"{"name":"Personal","base":"dark"}"#;
    fs::write(&theme, personal).unwrap();
    select("agy");
    select("none");
    assert_eq!(fs::read_to_string(&theme).unwrap(), personal);
    assert_eq!(read(&settings)["colorScheme"], "terminal");
}

#[test]
fn new_agent_targets_install_only_selected_themes_and_remove_their_hooks() {
    let sandbox = Sandbox::new();
    let targets = ["kimi", "minimax-code", "stepcode"];
    let agent_dirs = [
        ("KIMI_CODE_HOME", "kimi", "themes/kiseki.json"),
        ("MINIMAX_DATA_DIR", "minimax", "tui/themes/kiseki.json"),
        ("STEP_CODING_AGENT_DIR", "stepcode", "themes/kiseki.json"),
    ];
    for (_, dir, _) in agent_dirs {
        fs::create_dir_all(sandbox.path(dir)).unwrap();
    }
    let run = |args: &[&str]| {
        let mut cmd = sandbox.command();
        for (var, dir, _) in agent_dirs {
            cmd.env(var, sandbox.path(dir));
        }
        let output = cmd.args(args).output().unwrap();
        assert!(
            output.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        output
    };
    run(&["use", "nerv-eva", "--target", "terminal"]);
    for (_, dir, theme) in agent_dirs {
        assert!(!sandbox.path(dir).join(theme).exists());
    }
    let output = run(&["agent", "targets", "--set", &targets.join(","), "--json"]);
    let selected: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(selected["agentTargets"], serde_json::json!(targets));
    let generated = sandbox.kiseki_home().join("generated");
    for ((_, dir, theme), id) in agent_dirs.iter().zip(targets) {
        assert_eq!(
            fs::read(sandbox.path(dir).join(theme)).unwrap(),
            fs::read(generated.join(format!("agents/{id}.json"))).unwrap()
        );
    }
    let assert_hooks = |enabled| {
        for (file, prefix, suffix) in [
            ("env.ps1", "function global:", " {"),
            ("env.zsh", "", "() {"),
            ("env.bash", "", "() {"),
            ("env.fish", "function ", " --wraps="),
        ] {
            let hooks = fs::read_to_string(generated.join(file)).unwrap();
            for cmd in ["kimi", "mcode", "step"] {
                assert_eq!(
                    hooks.contains(&format!("{prefix}{cmd}{suffix}")),
                    enabled,
                    "{file}: {cmd}"
                );
            }
        }
    };
    run(&["agent", "switch", "on"]);
    assert_hooks(true);
    run(&["agent", "targets", "--set", "none"]);
    for (_, dir, theme) in agent_dirs {
        assert!(!sandbox.path(dir).join(theme).exists());
    }
    assert_hooks(false);
}

#[test]
fn agent_auto_switch_and_pi_hud_end_to_end() {
    let sandbox = Sandbox::new();
    let pi_dir = sandbox.dir.path().join("pi-agent");
    let pi_theme = pi_dir.join("themes").join("kiseki.json");
    let pi_hud = pi_dir.join("extensions").join("kiseki-hud.ts");
    let wt_settings = sandbox.path("wt-settings.json");
    let env = vec![(
        "PI_CODING_AGENT_DIR".to_string(),
        pi_dir.to_string_lossy().into_owned(),
    )];

    let json_env = |args: &[&str]| -> Value {
        let mut cmd = sandbox.command();
        cmd.args(args);
        for (k, v) in &env {
            cmd.env(k, v);
        }
        let out = cmd.output().expect("run kiseki");
        assert!(
            out.status.success(),
            "kiseki {:?} failed:\nstdout: {}\nstderr: {}",
            args,
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        serde_json::from_slice(&out.stdout).expect("valid JSON")
    };

    // Terminal slot -> kyoto-sakura, Agent slot -> starlight-8bit (transparent)
    json_env(&["use", "kyoto-sakura", "--target", "terminal", "--json"]);
    json_env(&["agent", "targets", "--set", "pi", "--json"]);
    json_env(&[
        "use",
        "starlight-8bit",
        "--target",
        "agent",
        "--surface",
        "transparent",
        "--json",
    ]);

    // Enable Pi 8-Bit HUD extension
    let hud_on = json_env(&["agent", "hud", "on", "--json"]);
    assert_eq!(hud_on["enabled"], true);
    assert!(pi_theme.exists(), "kiseki.json must be written");
    assert!(pi_hud.exists(), "kiseki-hud.ts must be written");
    let hud_ts = fs::read_to_string(&pi_hud).unwrap();
    assert!(hud_ts.contains("class KisekiPixelEditor extends CustomEditor"));

    // Enable in-place auto-switch -> env.ps1 wraps `pi`
    let sw_on = json_env(&["agent", "switch", "on", "--json"]);
    assert_eq!(sw_on["enabled"], true);
    let env_ps1 = fs::read_to_string(sandbox.kiseki_home().join("generated/env.ps1")).unwrap();
    assert!(env_ps1.contains("function global:pi {"));
    assert!(env_ps1.contains("--use-theme"));

    // Simulate live shell entering & leaving Pi
    let my_pid = std::process::id().to_string();
    let entered = json_env(&[
        "agent", "enter", "--agent", "pi", "--pid", &my_pid, "--json",
    ]);
    assert_eq!(entered["action"], "switched-to-agent");
    assert_eq!(entered["themeId"], "starlight-8bit");
    let wt_agent = fs::read_to_string(&wt_settings).unwrap();
    assert!(wt_agent.contains("Kiseki: Starlight 8-Bit"), "{wt_agent}");
    assert!(wt_agent.contains("starlight-8bit"), "{wt_agent}");

    let left = json_env(&["agent", "leave", "--pid", &my_pid, "--json"]);
    assert_eq!(left["action"], "restored-terminal");
    assert_eq!(left["themeId"], "kyoto-sakura");
    let wt_restored = fs::read_to_string(&wt_settings).unwrap();
    assert!(
        wt_restored.contains("Kiseki: Kyoto Sakura"),
        "{wt_restored}"
    );
    assert!(!sandbox.kiseki_home().join("agent-sessions.json").exists());

    // Disabling HUD removes extension file cleanly
    let hud_off = json_env(&["agent", "hud", "off", "--json"]);
    assert_eq!(hud_off["enabled"], false);
    assert!(
        !pi_hud.exists(),
        "kiseki-hud.ts must be removed when hud off"
    );

    // Disabling switch removes `function global:pi` from env.ps1
    let sw_off = json_env(&["agent", "switch", "off", "--json"]);
    assert_eq!(sw_off["enabled"], false);
    let env_ps1_off = fs::read_to_string(sandbox.kiseki_home().join("generated/env.ps1")).unwrap();
    assert!(!env_ps1_off.contains("function global:pi {"));
}

#[cfg(windows)]
#[test]
fn windows_init_unblocks_motw_and_remote_signed_powershell_loads_profile() {
    use std::ffi::OsString;

    fn add_motw(path: &Path) {
        let mut ads = OsString::from(path.as_os_str());
        ads.push(":Zone.Identifier");
        fs::write(PathBuf::from(ads), "[ZoneTransfer]\r\nZoneId=3\r\n").unwrap();
    }

    let sandbox = Sandbox::new();
    let profile = sandbox.path("profile.ps1");
    let env_ps1 = sandbox.kiseki_home().join("generated").join("env.ps1");
    fs::create_dir_all(env_ps1.parent().unwrap()).unwrap();
    fs::write(&profile, "# existing user profile\r\n").unwrap();
    fs::write(&env_ps1, "# stale downloaded env.ps1\r\n").unwrap();
    add_motw(&profile);
    add_motw(&env_ps1);
    assert!(kiseki_platform::has_motw(&profile));
    assert!(kiseki_platform::has_motw(&env_ps1));

    sandbox.run_ok(&["init", "--non-interactive", "--quiet"]);

    assert!(!kiseki_platform::has_motw(&profile));
    assert!(!kiseki_platform::has_motw(&env_ps1));
    assert!(fs::read_to_string(&profile)
        .unwrap()
        .contains("# >>> kiseki >>>"));

    // Verify real Windows PowerShell 5.1 under RemoteSigned loads BOTH the
    // unblocked profile marker block and generated/env.ps1 without error.
    let ps_cmd = format!(
        "$ErrorActionPreference='Stop'; . '{}'; if ($script:KisekiEnvFile -and (Test-Path -LiteralPath $script:KisekiEnvFile)) {{ Write-Output 'KISEKI_LOADED_OK' }}",
        profile.display().to_string().replace('\'', "''")
    );
    let out = Command::new("powershell.exe")
        .args([
            "-NoLogo",
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "RemoteSigned",
            "-Command",
            &ps_cmd,
        ])
        .env("KISEKI_NO_FETCH", "1")
        .output()
        .expect("powershell.exe runs");
    assert!(
        out.status.success(),
        "RemoteSigned PS 5.1 failed to load unblocked profile/env.ps1:\nstdout={}\nstderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr),
    );
    assert!(
        String::from_utf8_lossy(&out.stdout).contains("KISEKI_LOADED_OK"),
        "stdout={}",
        String::from_utf8_lossy(&out.stdout),
    );

    // Re-adding MOTW externally is fixed by `kiseki doctor --fix` without
    // touching Execution Policy.
    add_motw(&profile);
    add_motw(&env_ps1);
    assert!(kiseki_platform::has_motw(&profile));
    assert!(kiseki_platform::has_motw(&env_ps1));
    sandbox.run_ok(&["doctor", "--fix", "--quiet"]);
    assert!(!kiseki_platform::has_motw(&profile));
    assert!(!kiseki_platform::has_motw(&env_ps1));
}

#[cfg(windows)]
#[test]
fn windows_cli_reports_pre_init_restricted_gpo_and_clean_ps7_distinctly() {
    let sandbox = Sandbox::new();
    let bin = sandbox.dir.path().join("fake-bin");
    fs::create_dir_all(&bin).unwrap();
    let log = sandbox.dir.path().join("ps-calls.log");
    let sys_root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".to_string());
    let comspec =
        std::env::var("ComSpec").unwrap_or_else(|_| format!(r"{sys_root}\System32\cmd.exe"));
    let fake_path = format!("{};{sys_root}\\System32", bin.display());

    let write_shim = |name: &str, lines: &[&str]| {
        let mut script = format!("@echo off\r\necho %*>>\"{}\"\r\n", log.display());
        for line in lines {
            script.push_str(&format!("echo {line}\r\n"));
        }
        fs::write(bin.join(name), script).unwrap();
    };

    let run_json = |args: &[&str], ps_module_path: Option<&str>| -> Value {
        let mut cmd = sandbox.command();
        cmd.env("PATH", &fake_path)
            .env("SystemRoot", &sys_root)
            .env("ComSpec", &comspec)
            .env("USERPROFILE", sandbox.home());
        if let Some(mp) = ps_module_path {
            cmd.env("PSModulePath", mp);
        }
        let out = cmd.args(args).output().unwrap();
        assert!(
            out.status.success(),
            "kiseki {args:?} failed:\nstdout={}\nstderr={}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr),
        );
        serde_json::from_slice(&out.stdout).unwrap()
    };

    // 1. Pre-init with LocalMachine=Restricted: must diagnose missing marker
    //    block (`adapter.pwsh.profile` = warning), NOT misreport Execution
    //    Policy as a warning.
    write_shim(
        "powershell.cmd",
        &[
            "MachinePolicy=Undefined",
            "UserPolicy=Undefined",
            "Process=Undefined",
            "CurrentUser=Undefined",
            "LocalMachine=Restricted",
            "Effective=Restricted",
        ],
    );
    let pre_doctor = run_json(&["doctor", "--json"], None);
    let pre_checks = pre_doctor["checks"].as_array().unwrap();
    let pre_profile = pre_checks
        .iter()
        .find(|c| c["name"] == "adapter.pwsh.profile")
        .unwrap();
    assert_eq!(pre_profile["status"], "warning", "{pre_profile}");
    assert!(pre_profile["message"]
        .as_str()
        .unwrap()
        .contains("kiseki init"));
    let pre_policy = pre_checks
        .iter()
        .find(|c| c["name"] == "adapter.pwsh.execution-policy.powershell")
        .unwrap();
    assert_eq!(pre_policy["status"], "info", "{pre_policy}");

    // 2. Post-init with LocalMachine=Restricted (no GPO): `init` and `doctor`
    //    both warn with `Set-ExecutionPolicy RemoteSigned -Scope CurrentUser`,
    //    never invoke Set-ExecutionPolicy without consent, and never write WT
    //    `commandline`.
    let init_restricted = run_json(&["init", "--non-interactive", "--json"], None);
    let ps_list = init_restricted["powershellPolicy"].as_array().unwrap();
    assert_eq!(ps_list.len(), 1);
    assert_eq!(ps_list[0]["edition"], "powershell");
    assert_eq!(ps_list[0]["effectivePolicy"], "Restricted");
    assert_eq!(ps_list[0]["gpoLocked"], false);
    assert_eq!(ps_list[0]["canFixCurrentUser"], true);
    assert_eq!(
        ps_list[0]["recommendedCommand"],
        "Set-ExecutionPolicy RemoteSigned -Scope CurrentUser"
    );
    assert_eq!(
        ps_list[0]["processBypassCommand"],
        "powershell.exe -ExecutionPolicy Bypass"
    );

    let wt_after = fs::read_to_string(sandbox.path("wt-settings.json")).unwrap();
    assert!(!wt_after.contains("\"commandline\""), "{wt_after}");

    let post_doctor = run_json(&["doctor", "--json"], None);
    let post_checks = post_doctor["checks"].as_array().unwrap();
    assert_eq!(
        post_checks
            .iter()
            .find(|c| c["name"] == "adapter.pwsh.profile")
            .unwrap()["status"],
        "ok"
    );
    let post_policy = post_checks
        .iter()
        .find(|c| c["name"] == "adapter.pwsh.execution-policy.powershell")
        .unwrap();
    assert_eq!(post_policy["status"], "warning", "{post_policy}");
    assert!(post_policy["hint"]
        .as_str()
        .unwrap()
        .contains("Set-ExecutionPolicy RemoteSigned -Scope CurrentUser"));

    // 3. Group Policy locked (`MachinePolicy=Restricted`): never suggests
    //    `Set-ExecutionPolicy`, gives only process-level Bypass without `-NoProfile`.
    write_shim(
        "powershell.cmd",
        &[
            "MachinePolicy=Restricted",
            "UserPolicy=Undefined",
            "Process=Undefined",
            "CurrentUser=RemoteSigned",
            "LocalMachine=RemoteSigned",
            "Effective=Restricted",
        ],
    );
    let init_gpo = run_json(&["init", "--non-interactive", "--json"], None);
    let gpo_entry = &init_gpo["powershellPolicy"][0];
    assert_eq!(gpo_entry["gpoLocked"], true);
    assert_eq!(gpo_entry["canFixCurrentUser"], false);
    assert!(gpo_entry["recommendedCommand"].is_null(), "{gpo_entry}");
    assert_eq!(
        gpo_entry["processBypassCommand"],
        "powershell.exe -ExecutionPolicy Bypass"
    );

    let gpo_doctor = run_json(&["doctor", "--json"], None);
    let gpo_policy = gpo_doctor["checks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == "adapter.pwsh.execution-policy.powershell")
        .unwrap();
    assert_eq!(gpo_policy["status"], "warning", "{gpo_policy}");
    let gpo_hint = gpo_policy["hint"].as_str().unwrap();
    assert!(gpo_hint.contains("powershell.exe -ExecutionPolicy Bypass"));
    assert!(!gpo_hint.contains("Set-ExecutionPolicy"));

    // 4. PowerShell 7 RemoteSigned with no MOTW: reports Ok with no hint.
    write_shim(
        "pwsh.cmd",
        &[
            "MachinePolicy=Undefined",
            "UserPolicy=Undefined",
            "Process=Undefined",
            "CurrentUser=RemoteSigned",
            "LocalMachine=Undefined",
            "Effective=RemoteSigned",
        ],
    );
    let ps7_doctor = run_json(
        &["doctor", "--json"],
        Some(r"C:\Users\alice\Documents\PowerShell\Modules;C:\Program Files\PowerShell\7\Modules"),
    );
    let ps7_policy = ps7_doctor["checks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == "adapter.pwsh.execution-policy.pwsh")
        .unwrap();
    assert_eq!(ps7_policy["status"], "ok", "{ps7_policy}");
    assert!(ps7_policy["hint"].is_null(), "{ps7_policy}");

    // Confirm Set-ExecutionPolicy was NEVER called in any non-consented run.
    let recorded = fs::read_to_string(&log).unwrap();
    assert!(
        !recorded.contains("Set-ExecutionPolicy"),
        "Set-ExecutionPolicy must never run without explicit consent:\n{recorded}"
    );
}

#[test]
fn prompt_toolchains_cli_lifecycle_updates_omp_starship_and_config() {
    let sb = Sandbox::new();
    sb.run_ok(&["--render-only", "use", "nerv-eva"]);

    // 1. Default status and list expose all 32 toolchains (19 enabled by default: T1 + T2).
    let status = sb.json(&["prompt", "--json"]);
    assert_eq!(status["promptPolicy"], "managed-template");
    assert_eq!(status["promptToolchains"]["preset"], "default");
    let enabled = status["promptToolchains"]["enabled"].as_array().unwrap();
    assert_eq!(enabled.len(), 19);
    assert!(enabled.iter().any(|v| v == "bun"));
    assert!(enabled.iter().any(|v| v == "uv"));
    assert!(enabled.iter().any(|v| v == "nix-shell"));
    assert!(!enabled.iter().any(|v| v == "docker"));

    let list = sb.json(&["prompt", "list", "--json"]);
    assert_eq!(list["toolchains"].as_array().unwrap().len(), 32);

    // `kiseki status --json` also exposes promptToolchains.
    let global_status = sb.json(&["status", "--json"]);
    assert_eq!(
        global_status["config"]["promptToolchains"]["preset"],
        "default"
    );

    // 2. Enable Tier 3 toolchains and verify both OMP and Starship artifacts update.
    let gen_before: u64 = fs::read_to_string(sb.kiseki_home().join("state.gen"))
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    let en_res = sb.json(&[
        "--render-only",
        "prompt",
        "enable",
        "docker",
        "k8s",
        "--json",
    ]);
    let en_list = en_res["promptToolchains"]["enabled"].as_array().unwrap();
    assert!(en_list.iter().any(|v| v == "docker"));
    assert!(en_list.iter().any(|v| v == "kubectl"));

    let gen_after: u64 = fs::read_to_string(sb.kiseki_home().join("state.gen"))
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    assert!(
        gen_after > gen_before,
        "state.gen must bump for live shell reload"
    );

    let omp: Value = serde_json::from_str(
        &fs::read_to_string(sb.kiseki_home().join("generated/prompt.omp.json")).unwrap(),
    )
    .unwrap();
    let segs = omp["blocks"][0]["segments"].as_array().unwrap();
    assert!(segs.iter().any(|s| s["type"] == "docker"));
    assert!(segs.iter().any(|s| s["type"] == "kubectl"));
    assert!(segs.iter().any(|s| s["type"] == "bun"));
    assert!(segs.iter().any(|s| s["alias"] == "Uv"));

    let starship =
        fs::read_to_string(sb.kiseki_home().join("generated/starship-palette.toml")).unwrap();
    assert!(starship.contains("[docker_context]"), "{starship}");
    assert!(starship.contains("[kubernetes]"), "{starship}");
    assert!(starship.contains("disabled = false"), "{starship}");
    assert!(!starship.contains("[custom."), "{starship}");

    // 3. Group shorthand `@tier3` enables all 32 toolchains, then disable specific ones.
    let all_res = sb.json(&["--render-only", "prompt", "enable", "@tier3", "--json"]);
    assert_eq!(
        all_res["promptToolchains"]["enabled"]
            .as_array()
            .unwrap()
            .len(),
        32
    );
    let dis_res = sb.json(&["--render-only", "prompt", "disable", "php,ruby", "--json"]);
    let dis_enabled = dis_res["promptToolchains"]["enabled"].as_array().unwrap();
    assert!(!dis_enabled.iter().any(|v| v == "php"));
    assert!(!dis_enabled.iter().any(|v| v == "ruby"));

    // 4. Non-interactive `--set` writes an exact minimal subset.
    let set_res = sb.json(&[
        "--render-only",
        "prompt",
        "toolchains",
        "--set",
        "rust,bun,uv",
        "--json",
    ]);
    assert_eq!(
        set_res["promptToolchains"]["enabled"],
        serde_json::json!(["rust", "bun", "uv"])
    );
    let omp_min: Value = serde_json::from_str(
        &fs::read_to_string(sb.kiseki_home().join("generated/prompt.omp.json")).unwrap(),
    )
    .unwrap();
    let min_segs = omp_min["blocks"][0]["segments"].as_array().unwrap();
    assert_eq!(min_segs.len(), 6); // text + path + git + rust + bun + uv
    let starship_min =
        fs::read_to_string(sb.kiseki_home().join("generated/starship-palette.toml")).unwrap();
    assert!(starship_min.contains("detect_files = [\"uv.lock\"]"));
    assert!(!starship_min.contains("[nodejs]"));

    // 5. Switch policy and reset toolchains back to built-in defaults.
    let pol = sb.json(&[
        "--render-only",
        "prompt",
        "policy",
        "palette-only",
        "--json",
    ]);
    assert_eq!(pol["promptPolicy"], "palette-only");
    let pol2 = sb.json(&[
        "--render-only",
        "prompt",
        "policy",
        "managed-template",
        "--json",
    ]);
    assert_eq!(pol2["promptPolicy"], "managed-template");

    let reset = sb.json(&["--render-only", "prompt", "reset", "--json"]);
    assert_eq!(reset["promptToolchains"]["preset"], "default");
    assert_eq!(
        reset["promptToolchains"]["enabled"]
            .as_array()
            .unwrap()
            .len(),
        19
    );
    let cfg_toml = fs::read_to_string(sb.kiseki_home().join("config.toml")).unwrap();
    assert!(
        !cfg_toml.contains("[prompt]"),
        "default prompt config should be omitted:\n{cfg_toml}"
    );
}
