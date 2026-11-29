use super::{fs, Path, Sandbox, Value};
use std::{io::Write, process::Stdio};

const TERMINAL: &str = "Kiseki: Kyoto Sakura";
const AGENT: &str = "Kiseki: Starlight 8-Bit";

fn set_render_only(sandbox: &Sandbox, render_only: bool) {
    fs::write(
        sandbox.kiseki_home().join("config.toml"),
        format!("enabledAdapters = [\"windows-terminal\"]\nrenderOnly = {render_only}\n"),
    )
    .unwrap();
}

fn fixture() -> Sandbox {
    let sandbox = Sandbox::new();
    fs::create_dir_all(sandbox.kiseki_home()).unwrap();
    set_render_only(&sandbox, false);
    fs::write(sandbox.path("wt-settings.json"), "{}").unwrap();
    sandbox.run_ok(&["use", "kyoto-sakura", "--only", "windows-terminal"]);
    sandbox.run_ok(&[
        "use",
        "starlight-8bit",
        "--target",
        "agent",
        "--render-only",
    ]);
    sandbox
}

fn scheme(path: &Path) -> String {
    let settings: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    settings["profiles"]["defaults"]["colorScheme"]
        .as_str()
        .unwrap()
        .to_owned()
}

fn run_at(sandbox: &Sandbox, host: &Path, args: &[&str]) -> Value {
    let out = sandbox
        .command()
        .env("KISEKI_WT_SETTINGS", host)
        .args(args)
        .arg("--json")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).unwrap()
}

fn check_render_only(persistent: bool) {
    let sandbox = fixture();
    let stable = sandbox.path("wt-settings.json");
    let owner = std::process::id().to_string();
    let lease = sandbox.kiseki_home().join("agent-sessions.json");
    let switch = |op: &str, restricted: bool| {
        set_render_only(&sandbox, persistent && restricted);
        let mut args = vec!["agent", op, "--pid", owner.as_str(), "--json"];
        if restricted && !persistent {
            args.push("--render-only");
        }
        sandbox.json(&args)
    };
    let terminal = fs::read(&stable).unwrap();
    let enter = switch("enter", true);
    assert_eq!(scheme(&stable), TERMINAL, "render-only enter modified WT");
    assert_eq!(enter["action"], "noop");
    assert!(!lease.exists());
    assert_eq!(fs::read(&stable).unwrap(), terminal);

    switch("enter", false);
    let pending = fs::read(&lease).unwrap();
    let agent = fs::read(&stable).unwrap();
    assert_eq!(scheme(&stable), AGENT);
    let leave = switch("leave", true);
    assert_eq!(scheme(&stable), AGENT, "render-only leave modified WT");
    assert_eq!(leave["action"], "noop");
    assert_eq!(fs::read(&stable).unwrap(), agent);
    assert_eq!(fs::read(&lease).unwrap(), pending);
    switch("leave", false);
    assert_eq!(scheme(&stable), TERMINAL);
    assert!(!lease.exists());
}

#[test]
fn render_only_flag_preserves_agent_host_and_pending_restore() {
    check_render_only(false);
}

#[test]
fn render_only_config_preserves_agent_host_and_pending_restore() {
    check_render_only(true);
}

fn enter_legacy(sandbox: &Sandbox) -> String {
    let owner = std::process::id().to_string();
    sandbox.run_ok(&["agent", "enter", "--pid", &owner]);
    let lease = sandbox.kiseki_home().join("agent-sessions.json");
    let mut doc: Value = serde_json::from_slice(&fs::read(&lease).unwrap()).unwrap();
    doc.as_object_mut()
        .unwrap()
        .remove("windowsTerminalSettings")
        .unwrap();
    fs::write(&lease, serde_json::to_vec(&doc).unwrap()).unwrap();
    owner
}

fn enter_next_channel(sandbox: &Sandbox, preview: &Path) {
    if !preview.exists() {
        fs::write(preview, "{}").unwrap();
    }
    let mut child = sandbox
        .command()
        .args(["agent", "session-pids"])
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    let pid = child.id().to_string();
    let entered = run_at(sandbox, preview, &["agent", "enter", "--pid", &pid]);
    child.stdin.take().unwrap().write_all(b"{}").unwrap();
    assert!(child.wait().unwrap().success());
    assert_eq!(entered["activeSessions"], 2);
    assert_eq!(scheme(preview), AGENT);
}

#[test]
fn last_legacy_exit_restores_evidenced_old_and_new_channels() {
    let sandbox = fixture();
    let stable = sandbox.path("wt-settings.json");
    let preview = sandbox.path("preview.json");
    let unrelated = sandbox.path("managed-but-idle.json");
    fs::write(&unrelated, "{}").unwrap();
    run_at(
        &sandbox,
        &unrelated,
        &["use", "kyoto-sakura", "--only", "windows-terminal"],
    );
    let idle = fs::read(&unrelated).unwrap();
    let owner = enter_legacy(&sandbox);
    enter_next_channel(&sandbox, &preview);
    // The last caller has no KISEKI_WT_SETTINGS. Only the previously captured
    // Stable host using the Agent scheme and the newly recorded Preview were touched.
    let last = sandbox
        .command()
        .env_remove("KISEKI_WT_SETTINGS")
        .args(["agent", "leave", "--pid", &owner])
        .output()
        .unwrap();
    assert!(
        last.status.success(),
        "{}",
        String::from_utf8_lossy(&last.stderr)
    );
    assert_eq!(
        scheme(&stable),
        TERMINAL,
        "legacy Stable remained on the Agent theme"
    );
    assert_eq!(scheme(&preview), TERMINAL);
    assert_eq!(fs::read(&unrelated).unwrap(), idle);
    assert!(!sandbox.kiseki_home().join("agent-sessions.json").exists());
}

#[test]
fn explicit_reentry_on_the_already_active_old_channel_survives_a_missing_baseline() {
    let sandbox = fixture();
    let stable = sandbox.path("wt-settings.json");
    let owner = enter_legacy(&sandbox);
    fs::remove_file(sandbox.kiseki_home().join("data/journal/wt-baseline.json")).unwrap();
    enter_next_channel(&sandbox, &stable);
    run_at(&sandbox, &stable, &["agent", "leave", "--pid", &owner]);
    assert_eq!(scheme(&stable), TERMINAL);
    assert!(!sandbox.kiseki_home().join("agent-sessions.json").exists());
}

#[test]
fn ambiguous_legacy_exit_keeps_retry_until_old_channel_is_identified() {
    let sandbox = fixture();
    let stable = sandbox.path("wt-settings.json");
    let preview = sandbox.path("preview.json");
    let owner = enter_legacy(&sandbox);
    // Old agent enter could be the first host writer and did not capture a WT baseline.
    fs::remove_file(sandbox.kiseki_home().join("data/journal/wt-baseline.json")).unwrap();
    enter_next_channel(&sandbox, &preview);
    let lease = sandbox.kiseki_home().join("agent-sessions.json");
    let unknown = sandbox
        .command()
        .env_remove("KISEKI_WT_SETTINGS")
        .args(["agent", "leave", "--pid", &owner])
        .output()
        .unwrap();
    assert!(
        !unknown.status.success(),
        "reported complete with an unrecorded old channel"
    );
    assert!(String::from_utf8_lossy(&unknown.stderr).contains("KISEKI_WT_SETTINGS"));
    assert!(lease.exists());
    assert_eq!(scheme(&stable), AGENT);
    let json_failure = sandbox
        .command()
        .env("KISEKI_WT_SETTINGS", &preview)
        .args(["agent", "leave", "--pid", &owner, "--json"])
        .output()
        .unwrap();
    assert!(!json_failure.status.success());
    let diagnostic: Value = serde_json::from_slice(&json_failure.stdout).unwrap();
    assert!(diagnostic["error"]
        .as_str()
        .unwrap()
        .contains("KISEKI_WT_SETTINGS"));
    assert!(lease.exists());

    // Identifying Stable must survive a failed write to another recorded channel.
    let preview_agent = fs::read(&preview).unwrap();
    fs::write(&preview, b"invalid JSONC").unwrap();
    let explicit = sandbox.run(&["agent", "leave", "--pid", &owner]);
    assert!(!explicit.status.success());
    assert!(lease.exists());
    fs::write(&preview, preview_agent).unwrap();
    let retry = sandbox
        .command()
        .env_remove("KISEKI_WT_SETTINGS")
        .args(["agent", "leave", "--prune"])
        .output()
        .unwrap();
    assert!(
        retry.status.success(),
        "{}",
        String::from_utf8_lossy(&retry.stderr)
    );
    assert_eq!(scheme(&stable), TERMINAL);
    assert_eq!(scheme(&preview), TERMINAL);
    assert!(!lease.exists());
}
