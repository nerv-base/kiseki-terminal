use std::io::{self, IsTerminal};
use std::os::unix::net::UnixStream;
use std::time::Duration;

use crossterm::event;
use rustix::event::{poll, PollFd, PollFlags, Timespec};
use rustix::termios::{tcgetattr, tcgetpgrp, tcsetattr, OptionalActions, SpecialCodeIndex};
use signal_hook::consts::{SIGHUP, SIGWINCH};
use signal_hook::iterator::{backend::SignalDelivery, exfiltrator::SignalOnly};

pub(crate) struct HangupGuard {
    signals: SignalDelivery<UnixStream, SignalOnly>,
    had_controlling_tty: bool,
}

impl HangupGuard {
    pub fn new() -> io::Result<Self> {
        let (read, write) = UnixStream::pair()?;
        let mut guard = Self {
            signals: SignalDelivery::with_pipe(read, write, SignalOnly, [SIGHUP, SIGWINCH])?,
            had_controlling_tty: tcgetpgrp(io::stdin()).is_ok(),
        };
        guard.check()?;
        Ok(guard)
    }

    pub fn check(&mut self) -> io::Result<()> {
        if self.signals.pending().any(|signal| signal == SIGHUP)
            || (self.had_controlling_tty && tcgetpgrp(io::stdin()).is_err())
        {
            return Err(disconnected());
        }
        check_stdio()
    }

    pub fn poll_event(&mut self, timeout: Option<Duration>) -> io::Result<bool> {
        const DRAIN: Duration = Duration::from_millis(1);
        self.check()?;
        let ready = if event::poll(DRAIN)? {
            true
        } else {
            poll_fds(
                &mut [
                    PollFd::new(&io::stdin(), PollFlags::IN),
                    PollFd::new(&io::stdout(), PollFlags::HUP),
                    PollFd::new(self.signals.get_read(), PollFlags::IN),
                ],
                timeout,
            )?;
            self.check()?;
            event::poll(DRAIN)?
        };
        self.check()?;
        Ok(ready)
    }
}

fn disconnected() -> io::Error {
    io::Error::new(io::ErrorKind::UnexpectedEof, "terminal disconnected")
}

pub(crate) fn check_stdio() -> io::Result<()> {
    let stdin = io::stdin();
    let stdout = io::stdout();
    if !stdin.is_terminal() || !stdout.is_terminal() {
        return Err(disconnected());
    }
    poll_fds(
        &mut [
            PollFd::new(&stdin, PollFlags::IN),
            PollFd::new(&stdout, PollFlags::HUP),
        ],
        Some(Duration::ZERO),
    )
}

fn poll_fds(fds: &mut [PollFd<'_>], timeout: Option<Duration>) -> io::Result<()> {
    let timeout = timeout
        .map(Timespec::try_from)
        .transpose()
        .map_err(io::Error::other)?;
    match poll(fds, timeout.as_ref()) {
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
