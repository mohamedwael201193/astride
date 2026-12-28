//! The threads that hear the other halves, one for each, in the order it speaks. Pages that
//! came together are taken in together, and what was asked for together is
//! answered with one sending.

use std::io::{self, Read};

use super::memory::{Left, Room};
use super::*;

/// How much is read of the connection at once.
const AT_ONCE: usize = 256 << 10;

/// What was read of the connection and is not heard yet.
struct Heard {
    stream: TcpStream,
    bytes: Box<[u8]>,
    from: usize,
    to: usize,
}

impl Heard {
    fn new(stream: TcpStream) -> Self {
        Self {
            stream,
            bytes: vec![0; AT_ONCE].into(),
            from: 0,
            to: 0,
        }
    }

    fn buffer(&self) -> &[u8] {
        &self.bytes[self.from..self.to]
    }

    /// Whether the next message is here whole, or as much of it as there can
    /// be.
    fn has_next(&self) -> io::Result<bool> {
        let Some(head) = self.buffer().first_chunk() else {
            return Ok(false);
        };
        let whole = wire::HEAD + Head::decode(head)?.bytes as usize;
        Ok(self.buffer().len() >= whole || whole > self.bytes.len())
    }

    /// Reads what comes next, once something does.
    fn fill(&mut self) -> io::Result<()> {
        if self.bytes.len() - self.to < wire::HEAD + wire::PAGE {
            self.bytes.copy_within(self.from..self.to, 0);
            self.to -= self.from;
            self.from = 0;
        }
        match self.stream.read(&mut self.bytes[self.to..])? {
            0 => Err(io::ErrorKind::UnexpectedEof.into()),
            more => {
                self.to += more;
                Ok(())
            }
        }
    }
}

impl Read for Heard {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        if self.from == self.to {
            return self.stream.read(into);
        }
        let many = self.buffer().read(into)?;
        self.from += many;
        Ok(many)
    }
}

impl Half {
    /// Hears the half at the other end of `way` until the machine is whole.
    pub(super) fn hear(self: &Arc<Self>, way: usize, stream: TcpStream) -> anyhow::Result<()> {
        // A half that goes silent in the middle of a message is as gone as
        // one that does between two.
        stream.set_read_timeout(Some(GONE_AFTER))?;
        let quick = stream.try_clone()?;
        let mut from = Heard::new(stream);
        let mut room = Room::new();
        let mut left = Left::default();
        let mut step = None;
        let mut held = None;
        loop {
            if !from.has_next()? {
                // Nothing is held while the rest of a message is on its way.
                if let Some(talk) = step.take() {
                    self.line.end(talk);
                }
                held = None;
                if from.buffer().is_empty() && !self.wait_to_hear(&quick, &mut left, &mut room)? {
                    return Ok(());
                }
                while !from.has_next()? {
                    from.fill()?;
                }
            }
            let head = wire::receive(&mut from)?;
            if head.kind.is_of_a_page() {
                let talk = step.get_or_insert_with(|| {
                    let talk = self.line.lock();
                    // What came with it is taken in the same step.
                    if gives_up(&head, from.buffer()) >= still::MANY {
                        held = Some(self.hold_still());
                    }
                    talk
                });
                self.hear_of_page(talk, way, &head, &mut from, &mut left, &mut room)?;
            } else {
                if let Some(talk) = step.take() {
                    self.line.end(talk);
                }
                held = None;
                if !self.hear_of_the_rest(way, &head, &mut from)? {
                    return Ok(());
                }
            }
        }
    }

    /// Waits until the other half says something, answering meanwhile what
    /// was left for a moment: false once the machine is not in two halves any
    /// more.
    fn wait_to_hear(
        &self,
        quick: &TcpStream,
        left: &mut Left,
        room: &mut Room,
    ) -> anyhow::Result<bool> {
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
    fn hear_of_the_rest(
        self: &Arc<Self>,
        way: usize,
        head: &Head,
        from: &mut impl Read,
    ) -> anyhow::Result<bool> {
        match head.kind {
            Kind::Beat => {
                let said = wire::body(from, head)?;
                let mut talk = self.line.lock();
                talk.ways[way].olds.heard(head.more);
                talk.ways[way].made.heard(head.at);
                drop(talk);
                self.hear_did(way, &said);
            }
            Kind::Time => self.hear_of_time(way, head)?,
            Kind::Timers => self.timers.store(head.at, Ordering::Release),
            Kind::Interrupt => self.interrupt(head.cpu as usize, u8::try_from(head.how)?)?,
            Kind::Io => self.hear_of_access(way, head, from)?,
            Kind::IoDone => {
                let read = wire::body(from, head)?;
                let seat = self.seat(head.cpu as usize)?;
                *lock(&seat.answer) = Some(read);
                seat.answered.notify_all();
            }
            Kind::Processor => {
                let state = saved::Processor::decode(wire::body(from, head)?.as_slice())?;
                self.own.store(head.more, Ordering::Release);
                self.comes(head.cpu as usize, state)?;
            }
            Kind::Arrived => {
                let seat = self.seat(head.cpu as usize)?;
                seat.changed.notify_all();
                *lock(&seat.answer) = Some(Vec::new());
                seat.answered.notify_all();
            }
            Kind::Recall => {
                anyhow::ensure!(
                    self.side == Side::Far,
                    "home was asked for a processor back"
                );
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

#[cfg(test)]
mod tests {
    use std::io::Write;

    use super::*;

    /// Messages of every size up to a page and a bit, cut at every place the
    /// connection may cut them, are each heard whole and in their order.
    #[test]
    fn a_message_is_heard_once_all_of_it_is_here() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a port");
        let mut says =
            TcpStream::connect(listener.local_addr().expect("an address")).expect("a connection");
        let mut from = Heard::new(listener.accept().expect("accepted").0);
        let size = |at: u64| (at * 613 % 5000) as usize;
        let speaks = std::thread::spawn(move || {
            let mut all = Vec::new();
            for at in 0..400 {
                let head = Head {
                    at,
                    ..Head::new(Kind::Give)
                };
                wire::put(&mut all, head, &vec![at as u8; size(at)]);
            }
            for (at, piece) in all.chunks(4099).enumerate() {
                says.write_all(piece).expect("said");
                if at % 16 == 0 {
                    std::thread::sleep(Duration::from_millis(1));
                }
            }
        });
        for at in 0..400 {
            while !from.has_next().expect("a head") {
                from.fill().expect("more");
            }
            let here = from.buffer().len();
            let head = wire::receive(&mut from).expect("a message");
            let body = wire::body(&mut from, &head).expect("its body");
            assert_eq!((head.at, body.len()), (at, size(at)));
            assert!(body.iter().all(|byte| *byte == at as u8));
            assert_eq!(
                from.buffer().len(),
                here - wire::HEAD - body.len(),
                "none was waited for"
            );
        }
        speaks.join().expect("all said");
        assert_eq!(
            from.fill().expect_err("it is over").kind(),
            io::ErrorKind::UnexpectedEof
        );
    }
}
