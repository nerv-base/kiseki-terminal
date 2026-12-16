use std::io::{self, IsTerminal};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use crossterm::event;
use rustix::event::{poll, PollFd, PollFlags, Timespec};
use rustix::termios::{tcgetattr, tcgetpgrp, tcsetattr, OptionalActions, SpecialCodeIndex};
use signal_hook::consts::SIGHUP;

pub(crate) struct HangupGuard {
    received: Arc<AtomicBool>,
    registration: signal_hook::SigId,
    had_controlling_tty: bool,
}

impl HangupGuard {
    pub fn new() -> io::Result<Self> {
        let received = Arc::new(AtomicBool::new(false));
        let registration = signal_hook::flag::register(SIGHUP, received.clone())?;
        let guard = Self {
            received,
            registration,
            had_controlling_tty: tcgetpgrp(io::stdin()).is_ok(),
        };
        guard.check()?;
        Ok(guard)
    }

    pub fn check(&self) -> io::Result<()> {
        if self.received.load(Ordering::SeqCst)
            || (self.had_controlling_tty && tcgetpgrp(io::stdin()).is_err())
        {
            return Err(disconnected());
        }
        poll_stdio(Duration::ZERO)
    }

    pub fn poll_event(&self, timeout: Duration) -> io::Result<bool> {
        const DRAIN: Duration = Duration::from_millis(1);
        self.check()?;
        let ready = if event::poll(DRAIN)? {
            true
        } else {
            poll_stdio(timeout)?;
            event::poll(DRAIN)?
        };
        self.check()?;
        Ok(ready)
    }
}

impl Drop for HangupGuard {
    fn drop(&mut self) {
        signal_hook::low_level::unregister(self.registration);
    }
}

fn disconnected() -> io::Error {
    io::Error::new(io::ErrorKind::UnexpectedEof, "terminal disconnected")
}

pub(crate) fn poll_stdio(timeout: Duration) -> io::Result<()> {
    let stdin = io::stdin();
    let stdout = io::stdout();
    if !stdin.is_terminal() || !stdout.is_terminal() {
        return Err(disconnected());
    }
    let mut fds = [
        PollFd::new(&stdin, PollFlags::IN),
        PollFd::new(&stdout, PollFlags::HUP),
    ];
    let timeout = Timespec::try_from(timeout).map_err(io::Error::other)?;
    match poll(&mut fds, Some(&timeout)) {
        Ok(_) | Err(rustix::io::Errno::INTR) => {}
        Err(err) => return Err(err.into()),
    }
    if fds.iter().any(|fd| {
        fd.revents()
            .intersects(PollFlags::HUP | PollFlags::ERR | PollFlags::NVAL)
    }) {
        return Err(disconnected());
    }
    Ok(())
}

pub(crate) fn configure_poll_reads() -> io::Result<()> {
    let stdin = io::stdin();
    let mut mode = tcgetattr(&stdin)?;
    mode.special_codes[SpecialCodeIndex::VMIN] = 0;
    mode.special_codes[SpecialCodeIndex::VTIME] = 0;
    tcsetattr(&stdin, OptionalActions::Now, &mode)?;
    Ok(())
}
