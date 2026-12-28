//! The thread that hears the other half, in the order it speaks. Pages that
//! came together are taken in together, and what was asked for together is
//! answered with one sending.

use std::io::BufReader;

use super::memory::{Left, Room};
use super::*;

/// How much is read of the connection at once.
const AT_ONCE: usize = 256 << 10;

impl Half {
    pub(super) fn hear(self: &Arc<Self>, stream: TcpStream) -> anyhow::Result<()> {
        // A half that goes silent in the middle of a message is as gone as
        // one that does between two.
        stream.set_read_timeout(Some(GONE_AFTER))?;
        let quick = stream.try_clone()?;
        let mut from = BufReader::with_capacity(AT_ONCE, stream);
        let mut room = Room::new();
        let mut left = Left::default();
        let mut step = None;
        let mut held = None;
        loop {
            if from.buffer().len() < wire::HEAD {
                if let Some(talk) = step.take() {
                    self.line.end(talk)?;
                }
                held = None;
                if from.buffer().is_empty() && !self.wait_to_hear(&quick, &mut left, &mut room)? {
                    return Ok(());
                }
            }
            let head = wire::receive(&mut from)?;
            if head.kind.is_of_a_page() {
                let talk = step.get_or_insert_with(|| {
                    let talk = self.line.lock();
                    // What came with it is taken in the same step.
                    if gives_up(&head, from.buffer()) >= still::MANY && !flag("nostill") {
                        held = Some(self.hold_still());
                    }
                    talk
                });
                self.hear_of_page(talk, &head, &mut from, &mut left, &mut room)?;
            } else {
                if let Some(talk) = step.take() {
                    self.line.end(talk)?;
                }
                held = None;
                if !self.hear_of_the_rest(&head, &mut from)? {
                    return Ok(());
                }
            }
        }
    }

    /// Waits until the other half says something, answering meanwhile what
    /// was left for a moment: false once the machine is not in two halves any
    /// more.
    fn wait_to_hear(&self, quick: &TcpStream, left: &mut Left, room: &mut Room) -> anyhow::Result<bool> {
        let silent = Instant::now();
        while !left.is_empty() {
            self.line.step(|talk| self.answer_left(talk, left, room))?;
            if readable(quick, Duration::from_micros(25))? {
                return Ok(true);
            }
        }
        while silent.elapsed() < self.awake_for() {
            if readable(quick, Duration::ZERO)? {
                return Ok(true);
            }
            std::hint::spin_loop();
        }
        while !readable(quick, BEATS)? {
            if self.is_done() {
                return Ok(false);
            }
            anyhow::ensure!(
                silent.elapsed() < GONE_AFTER,
                "nothing was heard of it for {GONE_AFTER:?}"
            );
        }
        Ok(true)
    }

    /// What is not of a page: false when the machine is whole again.
    fn hear_of_the_rest(self: &Arc<Self>, head: &Head, from: &mut impl std::io::Read) -> anyhow::Result<bool> {
        match head.kind {
            Kind::Beat => {
                let said = wire::body(from, head)?;
                self.hear_did(&said);
            }
            Kind::Time => self.hear_of_time(head)?,
            Kind::Timers => self.timers.store(head.at, Ordering::Release),
            Kind::Interrupt => self.interrupt(head.cpu as usize, u8::try_from(head.how)?)?,
            Kind::Kick => {
                let seat = self.seat(head.cpu as usize)?;
                seat.kicked.store(true, Ordering::Release);
                seat.nudge();
            }
            Kind::Io => self.hear_of_access(head, from)?,
            Kind::IoDone => {
                let read = wire::body(from, head)?;
                let seat = self.seat(head.cpu as usize)?;
                *lock(&seat.answer) = Some(read);
                seat.answered.notify_all();
            }
            Kind::Processor => {
                let state = saved::Processor::decode(wire::body(from, head)?.as_slice())?;
                self.comes(head.cpu as usize, state)?;
            }
            Kind::Arrived => {
                let seat = self.seat(head.cpu as usize)?;
                seat.changed.notify_all();
                *lock(&seat.answer) = Some(Vec::new());
                seat.answered.notify_all();
            }
            Kind::Recall => {
                anyhow::ensure!(self.side == Side::Far, "home was asked for a processor back");
                self.goes_home(head.cpu as usize)?;
            }
            Kind::End => {
                let why = wire::body(from, head)?;
                anyhow::ensure!(why.is_empty(), "{}", String::from_utf8_lossy(&why));
                anyhow::ensure!(self.side == Side::Far, "it left with a part of the machine");
                self.over.store(true, Ordering::Release);
                self.wake_all();
                return Ok(false);
            }
            other => anyhow::bail!("{other:?} out of turn"),
        }
        Ok(true)
    }
}

/// How many pages this half gives up for this message and those that came with
/// it, `rest`.
fn gives_up(first: &Head, mut rest: &[u8]) -> usize {
    let gives = |kind: Kind| usize::from(matches!(kind, Kind::Want | Kind::Old));
    let mut many = gives(first.kind);
    let mut body = first.bytes as usize;
    while let Some((head, after)) = rest.get(body..).and_then(<[u8]>::split_first_chunk) {
        let Ok(head) = Head::decode(head) else { break };
        if !head.kind.is_of_a_page() {
            break;
        }
        many += gives(head.kind);
        body = head.bytes as usize;
        rest = after;
    }
    many
}

pub(super) fn readable(stream: &TcpStream, within: Duration) -> std::io::Result<bool> {
    let mut poll = libc::pollfd {
        fd: std::os::fd::AsRawFd::as_raw_fd(stream),
        events: libc::POLLIN,
        revents: 0,
    };
    let wait = libc::timespec {
        tv_sec: i64::try_from(within.as_secs()).unwrap_or(i64::MAX),
        tv_nsec: i64::from(within.subsec_nanos()),
    };
    // SAFETY: one pollfd and one timespec, both living through the call, and no signal mask.
    let ready = unsafe { libc::ppoll(&raw mut poll, 1, &raw const wait, std::ptr::null()) };
    if ready < 0 {
        let error = std::io::Error::last_os_error();
        return match error.kind() {
            std::io::ErrorKind::Interrupted => Ok(false),
            _ => Err(error),
        };
    }
    Ok(ready > 0)
}
