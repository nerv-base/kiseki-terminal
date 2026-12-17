use std::fs::File;
use std::io::{Read, Write};
use std::process::Child;
use std::time::{Duration, Instant};

use rustix::event::{poll, PollFd, PollFlags, Timespec};
use rustix::io::{fcntl_setfd, FdFlags};
use rustix::process::{kill_process, Pid, Signal};
use rustix::pty::{grantpt, openpt, ptsname, unlockpt, OpenptFlags};
use rustix::termios::{tcgetattr, tcsetwinsize, LocalModes, Winsize};

use super::Sandbox;

struct Session {
    child: Child,
    master: Option<File>,
    pending: Vec<u8>,
}

impl Session {
    fn start(sandbox: &Sandbox, args: &[&str]) -> Self {
        Self::start_with_env(sandbox, args, &[])
    }

    fn start_with_env(sandbox: &Sandbox, args: &[&str], env: &[(&str, &str)]) -> Self {
        let master = openpt(OpenptFlags::RDWR | OpenptFlags::NOCTTY).unwrap();
        fcntl_setfd(&master, FdFlags::CLOEXEC).unwrap();
        grantpt(&master).unwrap();
        unlockpt(&master).unwrap();
        let name = ptsname(&master, Vec::new()).unwrap();
        let slave = File::options()
            .read(true)
            .write(true)
            .open(name.to_str().unwrap())
            .unwrap();
        let size = Winsize {
            ws_col: 100,
            ws_row: 30,
            ws_xpixel: 800,
            ws_ypixel: 480,
        };
        tcsetwinsize(&slave, size).unwrap();
        let child = sandbox
            .command()
            .arg("--dry-run")
            .args(args)
            .env_remove("NO_COLOR")
            .env("TERM", "xterm-256color")
            .env("KISEKI_GALLERY_SOURCE", sandbox.path("missing-index"))
            .envs(env.iter().copied())
            .stdin(slave.try_clone().unwrap())
            .stdout(slave.try_clone().unwrap())
            .stderr(slave)
            .spawn()
            .unwrap();
        Self {
            child,
            master: Some(master.into()),
            pending: Vec::new(),
        }
    }

    fn expect(&mut self, marker: &str) {
        let master = self.master.as_mut().unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            assert!(!self.pending.windows(4).any(|bytes| bytes == b"\x1b[6n"));
            if let Some(index) = self
                .pending
                .windows(marker.len())
                .position(|bytes| bytes == marker.as_bytes())
            {
                self.pending.drain(..index + marker.len());
                return;
            }
            let mut fds = [PollFd::new(master, PollFlags::IN)];
            let remaining = deadline.saturating_duration_since(Instant::now());
            let timeout = Timespec::try_from(remaining).unwrap();
            assert!(
                !remaining.is_zero() && poll(&mut fds, Some(&timeout)).unwrap() > 0,
                "timed out waiting for {marker:?}"
            );
            let mut buffer = [0; 8192];
            let count = master.read(&mut buffer).unwrap();
            assert!(count > 0, "terminal closed before {marker:?}");
            self.pending.extend_from_slice(&buffer[..count]);
        }
    }

    fn send(&mut self, input: &[u8]) {
        self.master.as_mut().unwrap().write_all(input).unwrap();
    }

    fn expect_idle(&mut self) {
        self.expect("\x1b[?25l");
        assert!(self.pending.is_empty());
        let mut fds = [PollFd::new(self.master.as_ref().unwrap(), PollFlags::IN)];
        let timeout = Timespec::try_from(Duration::from_millis(550)).unwrap();
        assert_eq!(
            poll(&mut fds, Some(&timeout)).unwrap(),
            0,
            "unexpected redraw"
        );
    }

    fn expect_exit(&mut self, code: i32) {
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                assert_eq!(status.code(), Some(code));
                return;
            }
            assert!(Instant::now() < deadline, "TUI did not exit");
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[test]
fn closing_pty_exits_all_interactive_commands_without_sighup() {
    let sandbox = Sandbox::new();
    for args in [
        &["pick"][..],
        &["init"],
        &["agent", "targets"],
        &["prompt", "toolchains"],
    ] {
        let mut session = Session::start(&sandbox, args);
        session.expect("\x1b[2J");
        if args == ["pick"] {
            session.expect("\x1b[5n");
            session.send(b"\x1b[0n");
        }
        session.expect("\x1b[?25l");
        session.master.take();
        session.expect_exit(1);
    }
}

#[test]
fn closing_pty_during_image_probe_exits() {
    let sandbox = Sandbox::new();
    let mut session = Session::start(&sandbox, &["pick"]);
    session.expect("\x1b[5n");
    session.master.take();
    session.expect_exit(1);
}

#[test]
fn sighup_restores_live_terminal() {
    let sandbox = Sandbox::new();
    let mut session = Session::start(&sandbox, &["init"]);
    session.expect("\x1b[2J");
    session.expect("\x1b[?25l");
    kill_process(Pid::from_child(&session.child), Signal::HUP).unwrap();
    session.expect("\x1b[?1049l");
    session.expect("\x1b[?25h");
    session.expect_exit(1);
    let mode = tcgetattr(session.master.as_ref().unwrap()).unwrap();
    assert!(mode
        .local_modes
        .contains(LocalModes::ICANON | LocalModes::ECHO));
}

#[test]
fn picker_sleeps_after_render_and_gallery_load_but_wakes_on_resize() {
    let sandbox = Sandbox::new();
    let index = sandbox.path("index.json");
    std::fs::write(
        &index,
        r#"{"schemaVersion":1,"generatedAt":"2026-11-28T10:00:00Z","themes":[]}"#,
    )
    .unwrap();
    let source = format!("file://{}", index.display());
    let mut session = Session::start_with_env(
        &sandbox,
        &["pick"],
        &[
            ("KISEKI_NO_PREVIEW", "1"),
            ("KISEKI_GALLERY_SOURCE", &source),
        ],
    );
    session.expect("Local (");
    session.send(b"z\x1b[I\x1b[O");
    session.expect_idle();
    session.send(b"/");
    session.expect("Search Themes");
    session.send(b"\t");
    session.expect("(0/0)");
    session.expect_idle();

    let size = Winsize {
        ws_col: 22,
        ws_row: 10,
        ws_xpixel: 176,
        ws_ypixel: 160,
    };
    tcsetwinsize(session.master.as_ref().unwrap(), size).unwrap();
    kill_process(Pid::from_child(&session.child), Signal::WINCH).unwrap();
    session.expect("Window too small");
    session.send(b"q");
    session.expect_exit(0);
}

#[test]
fn lightbox_and_tab_redraw_without_cursor_queries() {
    let sandbox = Sandbox::new();
    let mut session = Session::start(&sandbox, &["pick"]);
    session.expect("\x1b[5n");
    session.send(b"\x1b[6;16;8t\x1b[0n");
    session.expect("Local (");
    for key in [b'p', b'p', b'\t', b'\t'] {
        session.send(&[key]);
        session.expect("\x1b[2J");
        session.expect("Local (");
    }
    session.send(b"q");
    session.expect("\x1b[?1049l");
    session.expect_exit(0);
}
