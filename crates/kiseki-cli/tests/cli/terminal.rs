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
    for args in [&["pick"][..], &["init"], &["agent", "targets"]] {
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
