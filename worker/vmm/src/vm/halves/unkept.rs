//! Which programs are left out of what home is told ([`super::kept`]).
//!
//! A lot has the bytes of every page that was written since the last one. For
//! the kernel's memory, and for most programs, that is little. A program that
//! writes tens of megabytes again and again would have the line full and its own
//! processor wait for most of its time: each page that it wrote has to be
//! protected and copied, over and over.
//!
//! So each program has room for so much in a second. One that writes more is
//! left out as a whole: what it has here is not looked at from then on, unless
//! its tables change. Home is told which pages these are, by their program: it
//! would be lost with this half, and nothing else.
//!
//! - Only memory that is a program's own is left out, by what the machine's
//!   kernel says of each page ([`super::frames`]). Of a file or of shared memory
//!   others may have seen something.
//! - A page that is its program's no more is told of again at once: the kernel
//!   may have it by now, and write it. After a fork all of them are a child's too,
//!   and go in several lots: until the last of these home could not go on.
//! - So is one that somebody else takes hold of: a device that is to read it, a
//!   pipe. Then the kernel writes that down where it keeps what it knows of the
//!   page, and that is a page that was written like any other.
//! - After a while some of the program's pages are looked at again for a moment.
//!   If few of them are written meanwhile, all come back, little by little, and
//!   home has it whole again. Else it stays out for twice as long.

use super::along::{Own, Seen};
use super::frames::Frames;
use super::memory::HOME;
use std::collections::{HashMap, HashSet};

use super::pages::Has;
use super::*;

/// How many pages a program may write at once, and in a second: 16 MiB, and
/// 64 MiB.
const AT_ONCE: f64 = 4096.0;
const PER_S: f64 = 16_384.0;
/// So many in each lot are not counted: lots may follow one another by a
/// millisecond, and one that writes the same few pages all along has them in
/// every one.
const SMALL: usize = 64;
/// And so many while the line has no room for more.
const SMALLEST: usize = 16;
/// How many pages go with a lot whosever they are.
pub(super) const FEW: usize = 64;
/// How long a program is left out before it is looked at again, at first and at
/// the most.
const REST: Duration = Duration::from_secs(1);
const LONGEST_REST: Duration = Duration::from_secs(30);
/// How many of its pages are looked at then, and for how long at the least.
const SOME: usize = 64;
const LOOKS_FOR: Duration = Duration::from_millis(20);
/// How many come back at a time, and how soon after one another.
const BACK: usize = 512;
const BACK_EVERY: Duration = Duration::from_millis(10);

/// Whether a program that writes more than the line takes is left out, and may be
/// lost. Else it is slowed to what the line takes ([`super::kept`]).
pub(super) fn may_lose() -> bool {
    static MAY: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *MAY.get_or_init(|| std::env::var("VIRTAX_MAY_LOSE").is_ok_and(|may| may == "1"))
}

/// On the far side.
#[derive(Default)]
pub struct Unkept {
    /// Each program by where its tables begin.
    programs: HashMap<u64, Program>,
    /// The kernel's own pages in which stands who has the pages that were left
    /// out, with which these are, and some that are not any more: once somebody
    /// takes hold of one, its page there is among those that were written.
    words: HashMap<u64, Vec<u64>>,
    /// Of both, the tables and these, the ones that may have changed with nobody
    /// here writing them: they went to home, which may change them from then on.
    changed: HashSet<u64>,
}

impl Unkept {
    /// The page goes from here, or is not to be read here any more. If it says what
    /// becomes of pages that were left out, home hears of all of those with the
    /// same lot, before it can change it.
    pub fn gives(&mut self, page: u64) {
        let is_table = |program: &Program| program.many > 0 && program.tables.has(page);
        if self.words.contains_key(&page) || self.programs.values().any(is_table) {
            self.changed.insert(page);
        }
    }
}

struct Program {
    /// Its pages that nobody looks at.
    left: Seen,
    /// The tables by which they were found to be its own.
    tables: Seen,
    many: usize,
    /// How many pages there is room for now, by when.
    room: f64,
    since: Instant,
    /// When it is looked at again, and how long after the last time that is.
    until: Instant,
    rest: Duration,
    /// Those that are looked at just now, since when.
    looks: Option<(Vec<u64>, Instant)>,
    /// It comes back: when some did last, and how many go with this lot.
    returns: Option<Instant>,
    back: usize,
}

impl Program {
    fn new(map: &twins::Map, now: Instant) -> Self {
        Self {
            left: Seen::of(map),
            tables: Seen::of(map),
            many: 0,
            room: AT_ONCE,
            since: now,
            until: now,
            rest: Duration::ZERO,
            looks: None,
            returns: None,
            back: 0,
        }
    }

    fn is_left_out(&self) -> bool {
        self.many > 0 && self.returns.is_none()
    }

    fn is_looked_at(&self, page: u64) -> bool {
        let some = self.looks.as_ref();
        some.is_some_and(|(some, _)| some.contains(&page))
    }

    /// Whether so many of its pages go with this lot, `few` of which are not counted.
    fn has_room(&mut self, pages: usize, few: usize, now: Instant) -> bool {
        if self.is_left_out() {
            return false;
        }
        let back = std::mem::take(&mut self.back);
        let pages = pages.saturating_sub(back).saturating_sub(few) as f64;
        self.room = (self.room + (now - self.since).as_secs_f64() * PER_S).min(AT_ONCE);
        self.since = now;
        let has = pages <= self.room;
        if has {
            self.room -= pages;
        }
        has
    }

    /// It is left out from now on, or once more.
    fn rests(&mut self, now: Instant) {
        self.rest = match self.rest {
            Duration::ZERO => REST,
            _ if now > self.until + LONGEST_REST => REST,
            rest => (rest * 2).min(LONGEST_REST),
        };
        self.until = now + self.rest;
        (self.looks, self.returns, self.back) = (None, None, 0);
    }

    fn leaves(&mut self, page: u64) {
        self.many += usize::from(self.left.insert(page));
    }

    /// The page is looked at again.
    fn takes(&mut self, page: u64) {
        self.many -= usize::from(self.left.remove(page));
    }

    /// How much of it is written in a second, when `written` says which pages
    /// were since those were looked at. None while that is too short to tell.
    fn writes(&self, written: impl Fn(u64) -> bool, now: Instant) -> Option<f64> {
        let (some, since) = self.looks.as_ref()?;
        let took = now - *since;
        if took < LOOKS_FOR || some.is_empty() {
            return None;
        }
        let seen = some.iter().filter(|page| written(**page)).count();
        let all = (self.many + some.len()) as f64;
        Some(seen as f64 / some.len() as f64 * all / took.as_secs_f64())
    }
}

/// Has home know that these pages are the program's whose tables begin at `top`,
/// and that it has not their bytes: or, with 0, that nobody misses them.
fn say(lot: &mut Vec<u8>, top: u64, pages: &[u64]) {
    for some in pages.chunks(1 << 17) {
        let head = Head {
            at: top,
            ..Head::new(Kind::Unkept)
        };
        let said: Vec<u8> = some.iter().flat_map(|page| page.to_le_bytes()).collect();
        wire::put(lot, head, &said);
    }
}

impl Half {
    /// Which of the kernel's own pages say who has each of these.
    fn names(
        &self,
        mut words: HashMap<u64, Vec<u64>>,
        frames: &mut Frames<'_>,
        pages: &[u64],
    ) -> HashMap<u64, Vec<u64>> {
        for page in pages {
            if let Some(at) = frames.words_of(*page) {
                let named = words.entry(at).or_default();
                if !named.contains(page) {
                    named.push(*page);
                }
            }
        }
        words
    }

    fn has_alone(&self, talk: &Talk, page: u64) -> bool {
        talk.pages.has(page).is_ok_and(|has| has == Has::Write) && !talk.twins.is_twin(page)
    }

    /// As a lot begins: which of the pages that were left out are their program's
    /// alone no more, by what was `written` since the last one, and some that may be
    /// looked at again. All of these are told of from now on. `top`: the tables of
    /// any program, by which the kernel's memory can be read.
    pub(super) fn takes_up(
        &self,
        talk: &mut Talk,
        written: &[u64],
        top: Option<u64>,
    ) -> anyhow::Result<()> {
        let now = Instant::now();
        let moved = talk.twins.moved();
        let mut unkept = std::mem::take(&mut talk.unkept);
        let changed = std::mem::take(&mut unkept.changed);
        let mut back = Vec::new();
        let named = written.iter().chain(&changed);
        let named: Vec<u64> = named
            .filter(|page| unkept.words.contains_key(page))
            .copied()
            .collect();
        let mut gone = match top {
            Some(top) => self.are_held(talk, &mut unkept, &named, top),
            // Nobody is here by whose tables they could be read: the next time.
            None => {
                unkept.changed.extend(named);
                Vec::new()
            }
        };
        let mut frames = top.map(|top| Frames::new(self, talk, top));
        unkept.programs.retain(|top, program| {
            let page = self.map.page(top & twins::FRAME);
            let is_one =
                page.is_some_and(|page| talk.is_here(page) && talk.twins.is_still_top(page));
            // A table that is no twin is a page as any other, and may have gone to
            // home and been changed there.
            let has_changed = moved.as_ref().is_none_or(|moved| {
                let mut tables = moved.iter().chain(written).chain(&changed);
                tables.any(|page| program.tables.has(*page))
            });
            if program.many > 0 && (has_changed || !is_one) {
                let own = match is_one {
                    true => self.of_program(talk, *top),
                    false => Own::none(&self.map),
                };
                for page in program.left.without(&own.writes) {
                    // After a fork it may only read them, until it writes each: they
                    // are its own all the same once the other has none of them.
                    let mut is_its = |page| {
                        let frames = frames.as_mut();
                        own.reads.has(page) && frames.is_some_and(|frames| frames.is_alone(page))
                    };
                    if !is_its(page) {
                        program.takes(page);
                        gone.push(page);
                    }
                }
                program.tables = own.tables;
            }
            program.back = 0;
            if program.is_left_out() && program.looks.is_none() && now >= program.until {
                let every = (program.many / SOME).max(1);
                let some: Vec<u64> = program.left.pages().step_by(every).take(SOME).collect();
                some.iter().for_each(|page| program.takes(*page));
                back.extend(&some);
                program.looks = Some((some, now));
            }
            if program.returns.is_some_and(|last| now - last >= BACK_EVERY) {
                let some: Vec<u64> = program.left.pages().take(BACK).collect();
                some.iter().for_each(|page| program.takes(*page));
                program.back = some.len();
                back.extend(some);
                program.returns = (program.many > 0).then_some(now);
            }
            is_one
        });
        let missing = frames.map(|frames| frames.missing).unwrap_or_default();
        if unkept.programs.values().all(|program| program.many == 0) {
            unkept.words.clear();
            unkept.changed.clear();
        }
        talk.unkept = unkept;
        for page in missing {
            self.need(talk, page, super::pages::Need::Read)?;
        }
        self.memory.leave(&gone, false)?;
        self.memory.leave(&back, false)?;
        // Home has what they held before they were left out, or less: they go
        // with this lot whether or not they were written since.
        talk.untold.extend(gone.into_iter().chain(back));
        Ok(())
    }

    /// Which pages that were left out somebody else has taken hold of, by what the
    /// kernel wrote since the last lot into these of its own: a device may be told of
    /// them with this one. Where one of its own is not here any more, all of which it
    /// says something: home may write there that somebody has them.
    fn are_held(&self, talk: &Talk, unkept: &mut Unkept, named: &[u64], top: u64) -> Vec<u64> {
        if named.is_empty() {
            return Vec::new();
        }
        let mut frames = Frames::new(self, talk, top);
        let named = named.iter().filter_map(|page| unkept.words.get(page));
        let held: Vec<u64> = named
            .flatten()
            .copied()
            .filter(|page| {
                unkept
                    .programs
                    .values()
                    .any(|program| program.left.has(*page))
            })
            .filter(|page| frames.is_held(*page))
            .collect();
        for page in &held {
            for program in unkept.programs.values_mut() {
                program.takes(*page);
            }
        }
        held
    }

    /// Of the programs that were looked at again: whether they come back, now that
    /// it is known which pages `differ` from what home was told then, in their
    /// order. Which of these are left out once more.
    pub(super) fn judges_unkept(
        &self,
        talk: &mut Talk,
        differ: &[u64],
        lot: &mut Vec<u8>,
    ) -> anyhow::Result<Vec<u64>> {
        let now = Instant::now();
        let mut out = Vec::new();
        let mut unkept = std::mem::take(&mut talk.unkept);
        for (top, program) in &mut unkept.programs {
            let is_written = |page: u64| differ.binary_search(&page).is_ok();
            let Some(writes) = program.writes(is_written, now) else {
                continue;
            };
            let some = program.looks.take().map_or_else(Vec::new, |(some, _)| some);
            tracing::debug!(
                top,
                writes,
                "a program that was left out writes so many pages in a second"
            );
            if writes <= PER_S / 2.0 {
                program.returns = Some(now - BACK_EVERY);
                program.room = AT_ONCE;
                continue;
            }
            program.rests(now);
            // Some may have been given back meanwhile, and be anybody's.
            let own = self.of_program(talk, *top);
            let mut frames = Frames::new(self, talk, *top);
            let some: Vec<u64> = some
                .into_iter()
                .filter(|page| own.writes.has(*page) && self.has_alone(talk, *page))
                .filter(|page| frames.is_private(*page) && !frames.is_held(*page))
                .collect();
            unkept.words = self.names(std::mem::take(&mut unkept.words), &mut frames, &some);
            program.tables = own.tables;
            some.iter().for_each(|page| program.leaves(*page));
            say(lot, *top, &some);
            out.extend(some);
        }
        talk.unkept = unkept;
        for page in &out {
            talk.told.leaves(*page);
        }
        self.memory.leave(&out, true)?;
        out.sort_unstable();
        Ok(out)
    }

    /// More than a few pages are to go with this lot: whose are they? The
    /// programs that `ran` here, by their tops, and have no room for theirs are
    /// left out, with all that they have here. `taken` are pages, in their order,
    /// that may have been left out until now: home is told of those that nobody
    /// has, and of no other page that nobody has. What goes.
    pub(super) fn leaves_out(
        &self,
        talk: &mut Talk,
        mut alone: Vec<u64>,
        ran: &[u64],
        taken: &[u64],
        lot: &mut Vec<u8>,
    ) -> anyhow::Result<Vec<u64>> {
        let now = Instant::now();
        let few = match talk.ways[HOME].has_room(kept::ROOM) {
            true => SMALL,
            false => SMALLEST,
        };
        let mut missing = std::collections::BTreeSet::new();
        for top in ran {
            let own = self.of_program(talk, *top);
            let mut unkept = std::mem::take(&mut talk.unkept);
            let program = unkept
                .programs
                .entry(*top)
                .or_insert_with(|| Program::new(&self.map, now));
            let is_its = |page: &u64| own.has(*page) && !program.is_looked_at(*page);
            let many = alone.iter().filter(|page| is_its(page)).count();
            if many == 0 || program.has_room(many, few, now) {
                talk.unkept = unkept;
                continue;
            }
            let mut frames = Frames::new(self, talk, *top);
            let mut is_new = |page: &u64| {
                !program.left.has(*page)
                    && !program.is_looked_at(*page)
                    && self.has_alone(talk, *page)
                    && match own.writes.has(*page) {
                        true => frames.is_private(*page) && !frames.is_held(*page),
                        false => frames.is_alone(*page),
                    }
            };
            let mut out: Vec<u64> = own.writes.pages().filter(&mut is_new).collect();
            let reads = own.reads.without(&own.writes);
            out.extend(reads.into_iter().filter(&mut is_new));
            unkept.words = self.names(std::mem::take(&mut unkept.words), &mut frames, &out);
            program.tables = own.tables;
            missing.append(&mut frames.missing);
            if !program.is_left_out() && !out.is_empty() {
                program.rests(now);
            }
            out.iter().for_each(|page| program.leaves(*page));
            self.memory.leave(&out, true)?;
            say(lot, *top, &out);
            let left = &program.left;
            alone.retain(|page| !left.has(*page));
            talk.unkept = unkept;
            for page in &out {
                talk.told.leaves(*page);
                talk.untold.remove(page);
            }
        }
        if alone.len() > FEW
            && let Some(top) = ran.first()
        {
            let mut frames = Frames::new(self, talk, *top);
            let mut free = Vec::new();
            alone.retain(|page| {
                let is_free = frames.is_free(*page);
                if is_free {
                    free.push(*page);
                }
                !is_free
            });
            missing.append(&mut frames.missing);
            free.iter().for_each(|page| talk.told.leaves(*page));
            // It would count one of them as missing.
            free.retain(|page| taken.binary_search(page).is_ok());
            say(lot, 0, &free);
        }
        // What is known of the others can be read the next time.
        for page in missing {
            self.need(talk, page, super::pages::Need::Read)?;
        }
        Ok(alone)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn program() -> (Program, Instant) {
        let now = Instant::now();
        let map = twins::Map(vec![twins::Stretch {
            at: 0,
            size: 1 << 30,
            offset: 0,
            here: 0,
        }]);
        (Program::new(&map, now), now)
    }

    #[test]
    fn a_program_has_room_for_so_much_in_a_second() {
        let (mut program, start) = program();
        let after = |ms| start + Duration::from_millis(ms);
        assert!(program.has_room(AT_ONCE as usize, SMALL, after(0)));
        assert!(!program.has_room(300, SMALL, after(1)), "it had it all");
        assert!(
            program.has_room(SMALL, SMALL, after(1)),
            "so few are not counted"
        );
        assert!(program.has_room(100, SMALL, after(50)));
        // 400 pages at each of 20 lots in a second are within it.
        let mut had = 0;
        for lot in 0..100 {
            had += usize::from(program.has_room(400, SMALL, after(1000 + 50 * lot)));
        }
        assert_eq!(had, 100);
        assert!((0..10).any(|lot| !program.has_room(2000, SMALL, after(7000 + 50 * lot))));
    }

    #[test]
    fn one_that_is_left_out_comes_back_once_it_writes_little() {
        let (mut program, start) = program();
        let after = |ms| start + Duration::from_millis(ms);
        program.rests(start);
        (0..10_000).for_each(|page| program.leaves(page));
        program.leaves(5);
        assert_eq!(program.many, 10_000);
        assert!(!program.has_room(1, SMALL, after(5000)));
        let some: Vec<u64> = (0..SOME as u64).map(|page| page * 100).collect();
        some.iter().for_each(|page| program.takes(*page));
        program.looks = Some((some, after(1000)));
        assert!(program.is_looked_at(300) && !program.is_looked_at(301));
        let nothing = |_: u64| false;
        assert_eq!(program.writes(nothing, after(1010)), None, "too soon");
        assert_eq!(program.writes(nothing, after(1020)), Some(0.0));
        // Half of what it has in a tenth of a second.
        let half = program.writes(|page| page < 3200, after(1100));
        assert!(half.is_some_and(|writes| (writes - 50_000.0).abs() < 1.0));
        program.rests(after(1100));
        assert_eq!(program.rest, 2 * REST);
        program.rests(after(3100));
        assert_eq!(program.rest, 4 * REST);
        program.rests(after(200_000));
        assert_eq!(program.rest, REST, "it was whole for long");
    }

    #[test]
    fn what_comes_back_is_not_what_it_writes() {
        let (mut program, start) = program();
        (0..1000).for_each(|page| program.leaves(page));
        program.returns = Some(start);
        program.room = 10.0;
        program.back = BACK;
        assert!(program.has_room(BACK + 5, SMALL, start));
        assert!(!program.has_room(BACK, SMALL, start));
    }

    #[test]
    fn what_goes_to_home_may_be_changed_there() {
        let (mut program, _) = program();
        program.tables.insert(7);
        let mut unkept = Unkept::default();
        unkept.programs.insert(1 << 12, program);
        unkept.words.insert(9, vec![100]);
        unkept.gives(7);
        assert!(unkept.changed.is_empty(), "nothing is left out by it");
        unkept.programs.get_mut(&(1 << 12)).expect("it").leaves(100);
        [7, 8, 9].into_iter().for_each(|page| unkept.gives(page));
        assert_eq!(unkept.changed, [7, 9].into());
    }

    #[test]
    fn home_is_told_of_pages_by_their_program() {
        let mut lot = Vec::new();
        say(&mut lot, 77 << 12, &[4, 9]);
        say(&mut lot, 0, &[]);
        let mut from = lot.as_slice();
        let head = wire::receive(&mut from).expect("a head");
        assert_eq!(
            (head.kind, head.at, head.bytes),
            (Kind::Unkept, 77 << 12, 16)
        );
        assert_eq!(from.len(), 16, "of nothing nothing is said");
    }
}
