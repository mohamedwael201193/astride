//! The threads that hear the other halves, one for each, in the order it speaks. Pages that
//! came together are taken in together, and what was asked for together is
//! answered with one sending.

use std::io::{self, Read};

use super::memory::{Left, Room};
use super::sealed::{AT_ONCE, Heard};
use super::*;

/// Whether the next message is here whole, or as much of it as there can be.
fn has_next(from: &Heard) -> io::Result<bool> {
    let Some(head) = from.buffer().first_chunk() else {
        return Ok(false);
    };
    let whole = wire::HEAD + Head::decode(head)?.bytes as usize;
    Ok(from.buffer().len() >= whole || whole > AT_ONCE)
}

impl Half {
    /// Hears the half at the other end of `way` until the machine is whole.
    pub(super) fn hear(self: &Arc<Self>, way: usize, mut from: Heard) -> anyhow::Result<()> {
        // A half that goes silent in the middle of a message is as gone as
        // one that does between two.
        let silent = match self.side == Side::Home && self.is_kept() {
            true if self.is_housed() => SILENT_AFTER_WITH_DISK,
            true => SILENT_AFTER,
            false => GONE_AFTER,
        };
        from.stream().set_read_timeout(Some(silent))?;
        let quick = from.stream().try_clone()?;
        let mut room = Room::new();
        let mut left = Left::default();
        let mut step = None;
        let mut held = None;
        loop {
            if !has_next(&from)? {
                let more_came = step.is_some();
                // Nothing is held while the rest of a message is on its way.
                if let Some(talk) = step.take() {
                    self.ends(talk);
                }
                held = None;
                if more_came {
                    self.waits_for_room();
                }
                if from.buffer().is_empty()
                    && !self.wait_to_hear(&quick, silent, &mut left, &mut room)?
                {
                    return Ok(());
                }
                while !has_next(&from)? {
                    from.fill()?;
                }
            }
            let head = wire::receive(&mut from)?;
            if head.kind == Kind::Lot {
                if let Some(talk) = step.take() {
                    self.ends(talk);
                }
                held = None;
                // Nothing of it is acted on before all of it is here.
                let lot = kept::lot(&mut from, &head)?;
                self.waits_for_disk();
                let _inside = self.gate.enters();
                match self.hear_lot(way, &lot, &mut left, &mut room) {
                    Ok(true) => continue,
                    Ok(false) => {}
                    // A part of it was acted on: there is nothing to go on from.
                    Err(error) => self.fall(&format!("{error:#}")),
                }
                return Ok(());
            }
            if head.kind.is_of_a_page() {
                if step.is_none() {
                    self.waits_for_disk();
                }
                let talk = step.get_or_insert_with(|| {
                    let talk = self.line.lock();
                    // What came with it is taken in the same step.
                    if gives_up(&head, from.buffer()) >= still::MANY {
                        held = Some(self.hold_still());
                    }
                    talk
                });
                self.hear_of_page(talk, way, &head, &mut from, &mut left, &mut room)?;
                // Whoever asked is not left waiting for as long as more comes.
                if left.is_due() {
                    self.answer_left(talk, &mut left, &mut room)?;
                }
            } else {
                if let Some(talk) = step.take() {
                    self.ends(talk);
                }
                held = None;
                if !self.hear_of_the_rest(way, &head, &mut from)? {
                    return Ok(());
                }
            }
        }
    }

    /// At home: hears what the half at the other end of `way` asks for, on the line that
    /// is for that alone, until the machine is whole. That it is gone is for the other line
    /// to find.
    pub(super) fn hear_asks(&self, way: usize, mut from: Heard) -> anyhow::Result<()> {
        from.stream().set_read_timeout(None)?;
        let quick = from.stream().try_clone()?;
        let mut room = Room::new();
        let mut left = Left::default();
        loop {
            while !has_next(&from)? {
                // What was left for a moment is seen to meanwhile.
                while !left.is_empty() && !readable(&quick, Duration::from_micros(25))? {
                    self.step(|talk| self.answer_left(talk, &mut left, &mut room))?;
                }
                if left.is_empty() && !readable(&quick, LOOKS_FOR_IT)? {
                    if self.is_done() {
                        return Ok(());
                    }
                    continue;
                }
                if from.fill().is_err() {
                    return Ok(());
                }
            }
            // All that came together is answered together.
            let mut asks = Vec::new();
            while has_next(&from)? {
                let head = wire::receive(&mut from)?;
                anyhow::ensure!(head.bytes == 0, "{:?} with a body, for an ask", head.kind);
                asks.push(head);
            }
            let many = asks.iter().filter(|head| head.kind == Kind::Want).count();
            self.step(|talk| {
                let _held = (many >= still::MANY).then(|| self.hold_still());
                for head in &asks {
                    match head.kind {
                        Kind::Want => {
                            let none = &mut std::io::empty();
                            self.hear_of_page(talk, way, head, none, &mut left, &mut room)?;
                        }
                        Kind::Made => talk.ways[way].made.heard(head.more),
                        other => anyhow::bail!("{other:?} for an ask"),
                    }
                }
                Ok(())
            })?;
        }
    }

    /// Acts on what a far half says together, all of which is here: false when the
    /// machine is whole again.
    fn hear_lot(
        self: &Arc<Self>,
        way: usize,
        mut lot: &[u8],
        left: &mut Left,
        room: &mut Room,
    ) -> anyhow::Result<bool> {
        let mut step = None;
        let mut held = None;
        while !lot.is_empty() {
            let head = wire::receive(&mut lot)?;
            if head.kind.is_of_a_page() {
                let talk = step.get_or_insert_with(|| {
                    let talk = self.line.lock();
                    if gives_up(&head, lot) >= still::MANY {
                        held = Some(self.hold_still());
                    }
                    talk
                });
                self.hear_of_page(talk, way, &head, &mut lot, left, room)?;
                continue;
            }
            if let Some(talk) = step.take() {
                self.ends(talk);
            }
            held = None;
            if !self.hear_of_the_rest(way, &head, &mut lot)? {
                return Ok(false);
            }
        }
        if let Some(talk) = step.take() {
            self.ends(talk);
        }
        drop(held);
        Ok(true)
    }

    /// Waits until the other half says something, answering meanwhile what
    /// was left for a moment: false once the machine is not in two halves any
    /// more.
    fn wait_to_hear(
        &self,
        quick: &TcpStream,
        gone_after: Duration,
        left: &mut Left,
        room: &mut Room,
    ) -> anyhow::Result<bool> {
        let silent = Instant::now();
        while !left.is_empty() {
            let mut quiet = false;
            self.step(|talk| {
                quiet = talk.quiet.is_some_and(|until| Instant::now() < until);
                self.answer_left(talk, left, room)
            })?;
            // What is left until the next lot is not looked at all the time.
            if readable(quick, Duration::from_micros(if quiet { 200 } else { 25 }))? {
                return Ok(true);
            }
        }
        while silent.elapsed() < self.awake_for() {
            if readable(quick, Duration::ZERO)? {
                return Ok(true);
            }
            std::hint::spin_loop();
        }
        // By the looks that were made: a worker that stood still itself for a while
        // heard nobody meanwhile.
        let mut heard_nothing = Duration::ZERO;
        loop {
            let look = Instant::now();
            if readable(quick, LOOKS_FOR_IT)? {
                break;
            }
            if self.is_done() {
                return Ok(false);
            }
            heard_nothing += look.elapsed().min(2 * LOOKS_FOR_IT);
            anyhow::ensure!(
                heard_nothing < gone_after,
                "nothing was heard of it for {gone_after:?}"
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
                talk.ways[way].alone.heard(head.at);
                drop(talk);
                self.hear_did(way, &said);
            }
            Kind::Timers => {
                let last = head.at.saturating_add(self.seats.len() as u64);
                anyhow::ensure!(
                    last <= self.memory.size().0 / wire::PAGE as u64,
                    "the timers are past the memory"
                );
                self.timers.store(head.at, Ordering::Release);
                self.is_sent_threads.store(head.cpu != 0, Ordering::Release);
            }
            Kind::Account => {
                let account = proto::HalvesAccount::decode(wire::body(from, head)?.as_slice())?;
                let runs = {
                    let known = &mut self.line.lock().ways[way].known;
                    known.hears(account);
                    known.runs(self.whose)
                };
                self.follow_programs(way, &runs);
            }
            Kind::MoveOut => {
                anyhow::ensure!(self.side == Side::Far, "home's memory has its place there");
                self.moves_out()?;
            }
            Kind::MovedOut => self.line.lock().ways[way].moved_out = true,
            Kind::Interrupt => {
                // Passed on and counted, with no account in between.
                let mut heard = lock(&self.accounts.interrupts);
                self.interrupt(head.cpu as usize, u8::try_from(head.how)?)?;
                *heard += 1;
            }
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
                // It may have been on its way when these were sent to it.
                let missed = match self.side {
                    Side::Home => self.line.lock().ways[way].known.is_back(head.cpu),
                    Side::Far => Vec::new(),
                };
                self.comes(head.cpu as usize, state, missed)?;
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
        let (mut says, hears) = sealed::pair();
        let (_, mut from) = hears.parts();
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
            while !has_next(&from).expect("a head") {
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

    #[test]
    fn every_page_given_up_by_what_came_together_is_counted() {
        let put = |all: &mut Vec<u8>, kind, bytes: usize| {
            wire::put(all, Head::new(kind), &vec![0; bytes]);
        };
        // The first head was read: its body is what comes next.
        let first = Head {
            bytes: 8,
            ..Head::new(Kind::Want)
        };
        let mut rest = vec![0; 8];
        put(&mut rest, Kind::Old, 3);
        put(&mut rest, Kind::Give, wire::PAGE);
        put(&mut rest, Kind::Want, 0);
        // What is of no page ends the step.
        put(&mut rest, Kind::Beat, 0);
        put(&mut rest, Kind::Want, 0);
        assert_eq!(gives_up(&first, &rest), 3);
    }
}
