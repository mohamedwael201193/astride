//! What one half says to the others: the far half to home, and home to each
//! far half on a connection of its own. All of it is composed under one lock,
//! in steps: what a step gives up of the memory and what it says of that go
//! together, so nothing said later can overtake it, and what home says to all
//! of them has one order ([`super::star`]).
//!
//! What changed in the page tables that the halves keep in common ([`twins`])
//! goes ahead of whatever another half could learn of the change by. It is
//! looked for once for each step, at its end, when the last page of the step
//! has been taken from this half's processors.
//!
//! A step never waits for another half to read: what the connection does not
//! take at once is left to a thread that does nothing else. The two halves
//! would else wait for each other, each with its lock held. Nor does it fail
//! for one that is gone: whoever hears that one finds it out, and says what
//! comes of it.
//!
//! [`twins`]: super::twins

use std::collections::HashMap;
use std::io::{self, Write};
use std::net::TcpStream;
use std::os::fd::AsRawFd;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use super::pages::Pages;
use super::sealed::Seals;
use super::twins::{News, Twins};
use super::wire::{self, Head, Kind};
use crate::vm::bus::lock;

/// The most that may wait for the other half to read it: every page it asked
/// for at once, many times over. A half that asks and does not read is gone.
const MOST: usize = 256 << 20;
const TAKES_WITHIN: Duration = Duration::from_secs(5);
/// So much is given to the connection at a time.
const TAKES: usize = 1 << 20;

/// What is said to one other half, and what it is known to have heard.
pub struct Way {
    /// At home, the pages that far may put back still while its copy is old;
    /// on the far side, how many such words it heard.
    pub olds: super::pages::Olds,
    pub heard_olds: u64,
    /// The same of the pages that home made twins: far may have asked for one
    /// before it heard so, and asks no more since.
    pub made: super::pages::Olds,
    pub heard_made: u64,
    /// At home, what the machine goes on from without it.
    pub known: super::kept::Known,
    /// Said in this step so far.
    said: Vec<u8>,
    /// What was said in this step may tell of a change in the twins.
    tells: bool,
    /// Composed and not yet sealed.
    queue: Vec<u8>,
    seals: Seals,
    /// Sealed and not yet taken by the connection.
    sealed: Vec<u8>,
    /// At home: as the machine is brought together, what nothing had written is
    /// home from there.
    pub moved_out: bool,
    /// Some of what was said since the last flush shows what the processors of
    /// this half did.
    pub shows: bool,
    /// What goes with it, for home to go on without this half.
    lot: Option<Vec<u8>>,
    /// The writer has what was before, and takes what is in the queue next.
    behind: bool,
    /// When the other half last took all that was left to the writer, or that
    /// began.
    took: std::time::Instant,
    stream: Option<TcpStream>,
    /// Why nothing more reaches it, when that was found as it was spoken to.
    pub why: Option<String>,
    /// At home: it is lost, and the machine goes on without. Until then what
    /// was there alone may be missing, though its line is closed.
    pub is_seen_to: bool,
}

pub struct Talk {
    pub pages: Pages,
    /// The page tables that this half keeps with others.
    pub twins: Twins,
    pub ways: Vec<Way>,
    /// The pages that came to be written, with until when each is kept.
    pub kept: HashMap<u64, Instant>,
    /// When each page that has an ask out was asked for.
    pub since: HashMap<u64, Instant>,
    /// At home, who asked for a page and was not answered yet, the first one
    /// first.
    pub waits: HashMap<u64, Vec<usize>>,
    /// The pages that a processor of this half waits for: one that was asked
    /// back for another half alone goes on to it at once.
    pub mine: std::collections::HashSet<u64>,
    /// The pages a tick was waiting for, taken out as they come.
    pub awaited: std::collections::HashSet<u64>,
    /// While a tick is under way: the pages its processors asked for.
    pub during: Option<Vec<(u64, super::pages::Need)>>,
    /// Until when, at the most, the ticks under way keep the pages they have:
    /// home's processors tick twenty times as often, and would take each page
    /// back before a tick here is through with it.
    pub held: Option<Instant>,
    /// The pages that ticks are known to use: on the far side.
    pub habit: super::ahead::Habit,
    /// What followed each page that something here waited for.
    pub chains: super::chains::Chains,
    /// The pages here that have their house in another half.
    pub others: super::rooms::Others,
    /// On the far side: those that were tables until a moment ago. What they hold goes with
    /// the next lot, whether or not something writes them.
    pub untold: std::collections::HashSet<u64>,
    /// What home was told that some of the pages here hold.
    pub told: super::kept::Told,
    /// Home is to have what it needs to go on without this half.
    pub is_kept: bool,
}

impl Way {
    pub fn new(stream: TcpStream, seals: Seals) -> Self {
        Self {
            olds: super::pages::Olds::default(),
            heard_olds: 0,
            made: super::pages::Olds::default(),
            heard_made: 0,
            known: super::kept::Known::default(),
            said: Vec::new(),
            tells: false,
            queue: Vec::new(),
            seals,
            sealed: Vec::new(),
            moved_out: false,
            shows: false,
            lot: None,
            behind: false,
            took: std::time::Instant::now(),
            stream: Some(stream),
            why: None,
            is_seen_to: false,
        }
    }

    /// Says something the other half learns nothing of the machine by.
    pub fn say(&mut self, head: Head, body: &[u8]) {
        if self.is_there() {
            wire::put(&mut self.said, head, body);
        }
    }

    /// Says something the other half may learn of a change by.
    pub fn tell(&mut self, head: Head, body: &[u8]) {
        self.tells = true;
        self.shows(head, body);
    }

    /// As [`Way::tell`], of something that home knows already: with the news of
    /// the twins ahead of it, and no lot if there is none.
    pub fn tells_again(&mut self, head: Head, body: &[u8]) {
        self.tells = true;
        self.say(head, body);
    }

    /// Whether what was said may have to go with news of the twins, and shows
    /// nothing itself.
    pub fn may_show(&self) -> bool {
        self.tells && !self.shows
    }

    /// Says something that shows what this half's processors did.
    pub fn shows(&mut self, head: Head, body: &[u8]) {
        self.shows = true;
        self.say(head, body);
    }

    /// Nothing was said since the last flush.
    pub fn is_silent(&self) -> bool {
        self.said.is_empty() && self.queue.is_empty()
    }

    /// All that is said until the next flush goes as one, with this at its end:
    /// the other half takes it in whole or not at all.
    pub fn has_lot(&mut self, lot: Vec<u8>) {
        self.tells = true;
        self.lot = Some(lot);
    }

    /// Puts what was said so far in its place on the wire, the news of the
    /// twins ahead of it: what is said from now on comes after both.
    pub fn compose(&mut self, news: Vec<News>) {
        self.shows |= !news.is_empty();
        for news in news {
            let (page, kind, body) = match news {
                News::Untwinned(page) => (page, Kind::Untwin, Vec::new()),
                News::Changed(page, entries) => {
                    let body = entries
                        .iter()
                        .flat_map(|(at, entry)| {
                            let mut bytes = [0; 10];
                            bytes[..2].copy_from_slice(&at.to_le_bytes());
                            bytes[2..].copy_from_slice(&entry.to_le_bytes());
                            bytes
                        })
                        .collect();
                    (page, Kind::Changed, body)
                }
            };
            let head = Head {
                at: page,
                ..Head::new(kind)
            };
            wire::put(&mut self.queue, head, &body);
        }
        self.tells = false;
        match self.queue.is_empty() {
            true => std::mem::swap(&mut self.queue, &mut self.said),
            false => self.queue.append(&mut self.said),
        }
    }

    /// What was composed goes out, or is left to the writer. Whether it was.
    /// It is sealed once, in the order in which it goes.
    fn flush(&mut self) -> bool {
        self.shows = false;
        let lot = self.lot.take();
        let Some(stream) = &self.stream else {
            self.queue.clear();
            return false;
        };
        if let Some(mut lot) = lot {
            let mut all = std::mem::take(&mut self.queue);
            all.append(&mut lot);
            wire::put(&mut self.queue, Head::new(Kind::Lot), &all);
        }
        let sealed = self.seals.seal(&self.queue, &mut self.sealed);
        self.queue.clear();
        if let Err(error) = sealed {
            self.is_lost(&error.to_string());
            return false;
        }
        if self.sealed.is_empty() || self.behind {
            if self.sealed.len() > MOST && self.took.elapsed() > TAKES_WITHIN {
                self.is_lost("it asks and does not read");
            }
            return false;
        }
        let mut sent = 0;
        while sent < self.sealed.len() {
            match at_once(stream, &self.sealed[sent..]) {
                Ok(more) => sent += more,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => break,
                Err(error) => {
                    self.is_lost(&format!("it is not reached: {error}"));
                    return false;
                }
            }
        }
        if sent == self.sealed.len() {
            self.sealed.clear();
            return false;
        }
        self.sealed.drain(..sent);
        self.behind = true;
        self.took = std::time::Instant::now();
        true
    }

    /// Whether no more than `most` bytes are on their way: what is said now is
    /// heard soon.
    pub fn has_room(&self, most: usize) -> bool {
        let Some(stream) = &self.stream else {
            return true;
        };
        let mut waits: libc::c_int = 0;
        // SAFETY: the order writes one int, which lives through the call.
        let asked = unsafe { libc::ioctl(stream.as_raw_fd(), libc::TIOCOUTQ, &raw mut waits) };
        !self.behind
            && (asked != 0 || usize::try_from(waits).unwrap_or(0) + self.sealed.len() <= most)
    }

    /// How many bytes wait here for the connection to take them.
    pub fn waits(&self) -> usize {
        self.sealed.len()
    }

    /// So much waits for the line, in a test.
    #[cfg(test)]
    pub fn has_waiting(&mut self, many: usize) {
        self.sealed = vec![0; many];
    }

    /// Whether what is said is said to somebody.
    pub fn is_there(&self) -> bool {
        self.stream.is_some()
    }

    /// Nothing reaches it any more: the thread that hears it learns so too.
    fn is_lost(&mut self, why: &str) {
        self.why.get_or_insert_with(|| why.to_owned());
        self.leave();
    }

    /// The other half is gone: what is said from now on is said to nobody.
    pub fn leave(&mut self) {
        if let Some(stream) = self.stream.take() {
            let _ = stream.shutdown(std::net::Shutdown::Both);
        }
        self.said.clear();
        self.queue.clear();
        self.sealed.clear();
        self.behind = false;
    }

    /// Nothing more is said. The far half ends the connection once it heard
    /// so, whether or not all of it went at once.
    pub fn close(&mut self) {
        if !self.behind
            && let Some(stream) = self.stream.take()
        {
            let _ = stream.shutdown(std::net::Shutdown::Write);
        }
    }
}

impl Talk {
    pub fn new(pages: Pages, twins: Twins, ways: Vec<Way>) -> Self {
        Self {
            pages,
            twins,
            ways,
            kept: HashMap::new(),
            since: HashMap::new(),
            waits: HashMap::new(),
            mine: std::collections::HashSet::new(),
            awaited: std::collections::HashSet::new(),
            during: None,
            held: None,
            habit: super::ahead::Habit::default(),
            chains: super::chains::Chains::default(),
            others: super::rooms::Others::default(),
            untold: std::collections::HashSet::new(),
            told: super::kept::Told::default(),
            is_kept: false,
        }
    }

    /// Puts what was said so far to the half at the other end of `way` in its
    /// place, with the news of the twins ahead of it whatever was said.
    pub fn settle(&mut self, way: usize) {
        self.twins.look();
        let news = self.news(way);
        self.ways[way].compose(news);
    }

    fn news(&mut self, way: usize) -> Vec<News> {
        let news = self.twins.news(way);
        for news in news.iter().filter(|_| self.is_kept) {
            if let News::Untwinned(page) = news {
                self.untold.insert(*page);
            }
        }
        news
    }

    /// Puts what was said so far to the half at the other end of `way` in its
    /// place, with no look for what changed: whatever is found from now on is
    /// said after it.
    pub fn places(&mut self, way: usize) {
        self.ways[way].compose(Vec::new());
    }

    /// Ends the step. Whether any of it is left to a writer.
    fn ends(&mut self) -> bool {
        if self.ways.iter().any(|way| way.tells) {
            self.twins.look();
        }
        let mut left = false;
        for at in 0..self.ways.len() {
            let news = match self.ways[at].tells {
                true => self.news(at),
                false => Vec::new(),
            };
            let way = &mut self.ways[at];
            let is_nothing =
                news.is_empty() && way.said.is_empty() && way.queue.is_empty() && way.lot.is_none();
            if !is_nothing {
                way.compose(news);
                left |= way.flush();
            }
            way.tells = false;
        }
        left
    }

    /// Whether the page, a table's perhaps, can be read here.
    pub fn is_here(&self, page: u64) -> bool {
        self.pages
            .has(page)
            .is_ok_and(|has| has != super::pages::Has::Nothing)
    }
}

fn at_once(stream: &TcpStream, bytes: &[u8]) -> io::Result<usize> {
    // SAFETY: the bytes live through the call, which reads as many as it is told there are.
    let sent = unsafe {
        libc::send(
            stream.as_raw_fd(),
            bytes.as_ptr().cast(),
            bytes.len(),
            libc::MSG_DONTWAIT | libc::MSG_NOSIGNAL,
        )
    };
    usize::try_from(sent).map_err(|_| io::Error::last_os_error())
}

/// The connections as every thread of this half speaks on them.
pub struct Line {
    talk: Mutex<Talk>,
    writes: Condvar,
}

impl Line {
    pub fn new(talk: Talk) -> Self {
        Self {
            talk: Mutex::new(talk),
            writes: Condvar::new(),
        }
    }

    /// The lock itself: for what says nothing, and for a step that
    /// [`Line::end`] ends.
    pub fn lock(&self) -> std::sync::MutexGuard<'_, Talk> {
        lock(&self.talk)
    }

    #[cfg(test)]
    pub fn step<R>(&self, step: impl FnOnce(&mut Talk) -> anyhow::Result<R>) -> anyhow::Result<R> {
        let mut talk = self.lock();
        let done = step(&mut talk)?;
        self.end(talk);
        Ok(done)
    }

    pub fn end(&self, mut talk: std::sync::MutexGuard<'_, Talk>) {
        if talk.ends() {
            self.writes.notify_all();
        }
    }

    /// The writer of one connection: sends what it did not take at once, until
    /// `over` says that nobody waits for it any more.
    pub fn write(self: &Arc<Self>, way: usize, over: impl Fn() -> bool) {
        let mut bytes = Vec::new();
        let mut talk = self.lock();
        // What was said before the end is sent still.
        while talk.ways[way].behind || !over() {
            let here = &mut talk.ways[way];
            if !here.behind || here.sealed.is_empty() {
                here.behind = false;
                talk = self
                    .writes
                    .wait_timeout(talk, Duration::from_millis(100))
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .0;
                continue;
            }
            std::mem::swap(&mut bytes, &mut here.sealed);
            let stream = here.stream.as_ref().map(TcpStream::try_clone);
            for some in bytes.chunks(TAKES) {
                let sent = match &stream {
                    None => return,
                    Some(Err(error)) => Err(io::Error::from(error.kind())),
                    Some(Ok(stream)) => {
                        drop(talk);
                        let mut stream = stream;
                        let sent = stream.write_all(some);
                        talk = self.lock();
                        sent
                    }
                };
                // It reads, however much there still is for it.
                talk.ways[way].took = std::time::Instant::now();
                if let Err(error) = sent {
                    return talk.ways[way].is_lost(&format!("it is not reached: {error}"));
                }
            }
            bytes.clear();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io::Read;

    use super::*;
    use crate::vm::halves::pages::Page;

    #[test]
    fn a_half_that_does_not_read_holds_up_no_step_and_reads_all_in_order() {
        let (one, other) = crate::vm::halves::sealed::pair();
        let stream = one.stream().try_clone().expect("the same");
        let (seals, _heard) = one.parts();
        let (_, mut other) = other.parts();
        let line = Arc::new(Line::new(Talk::new(
            Pages::new(1, 1, Page::home()),
            Twins::default(),
            vec![Way::new(stream, seals)],
        )));
        let writer = line.clone();
        let done = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let over = done.clone();
        let thread = std::thread::spawn(move || {
            writer.write(0, || over.load(std::sync::atomic::Ordering::Acquire))
        });
        const SAID: u64 = 6000;
        let began = Instant::now();
        for at in 0..SAID {
            line.step(|talk| {
                talk.ways[0].say(
                    Head {
                        at,
                        ..Head::new(Kind::Give)
                    },
                    &[at as u8; 4096],
                );
                Ok(())
            })
            .expect("a step");
        }
        assert!(
            began.elapsed() < Duration::from_secs(5),
            "a step waited for the other half"
        );
        for at in 0..SAID {
            let head = wire::receive(&mut other).expect("a head");
            assert_eq!(head.at, at);
            let mut body = [0; 4096];
            other.read_exact(&mut body).expect("a body");
            assert!(body.iter().all(|byte| *byte == at as u8));
        }
        done.store(true, std::sync::atomic::Ordering::Release);
        thread.join().expect("the writer");
    }

    #[test]
    fn a_lot_goes_as_one_message_with_what_it_counts_on_first() {
        let (one, other) = crate::vm::halves::sealed::pair();
        let stream = one.stream().try_clone().expect("the same");
        let (seals, _heard) = one.parts();
        let (_, mut other) = other.parts();
        let line = Line::new(Talk::new(
            Pages::new(1, 1, Page::home()),
            Twins::new(Default::default(), None, [], 1),
            vec![Way::new(stream, seals)],
        ));
        line.step(|talk| {
            talk.ways[0].shows(Head::new(Kind::Give), &[]);
            let mut account = Vec::new();
            wire::put(&mut account, Head::new(Kind::Account), &[]);
            talk.ways[0].has_lot(account);
            Ok(())
        })
        .expect("a step");
        let lot = wire::receive(&mut other).expect("a head");
        assert_eq!(lot.kind, Kind::Lot);
        for kind in [Kind::Give, Kind::Account] {
            assert_eq!(wire::receive(&mut other).expect("in the lot").kind, kind);
        }
    }

    #[test]
    fn a_table_that_is_one_no_more_is_a_page_home_was_never_told_of() {
        use crate::vm::halves::twins::{ENTRIES, Map, Stretch, Table};
        use std::sync::atomic::{AtomicU64, Ordering};

        #[repr(align(4096))]
        struct Memory([[AtomicU64; ENTRIES]; 4]);
        let memory = Box::leak(Box::new(Memory(std::array::from_fn(|_| {
            std::array::from_fn(|_| AtomicU64::new(0))
        }))));
        let map = Map(vec![Stretch {
            at: 0,
            size: 4 << 12,
            offset: 0,
            here: memory.0.as_ptr().expose_provenance(),
        }]);
        memory.0[2][0].store(3 << 12 | 3, Ordering::Release);
        let table = |level, above| Table {
            level,
            above,
            program: false,
        };
        let tables = [(2, table(2, None)), (3, table(1, Some(2)))];
        let mut twins = Twins::new(map, None, tables, 1);
        twins.twin(2, 0).expect("a table");
        twins.twin(3, 0).expect("a table under it");
        let (one, other) = crate::vm::halves::sealed::pair();
        let stream = one.stream().try_clone().expect("the same");
        let (seals, _heard) = one.parts();
        let _other = other;
        let mut talk = Talk::new(
            Pages::new(4, 1, Page::home()),
            twins,
            vec![Way::new(stream, seals)],
        );
        talk.is_kept = true;
        memory.0[2][0].store(0, Ordering::Release);
        talk.settle(0);
        assert!(talk.untold.contains(&3), "what it holds is to be told yet");
    }
}
