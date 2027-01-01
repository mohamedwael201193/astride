//! Where each part of a machine's memory has its place, and a machine with more
//! memory than any of its workers has room for.
//!
//! The memory is laid out whole in every half, and takes room there only where
//! there are pages. Each part of it has its house in one half, the one that
//! runs the processors of the same node: a kernel that is told of nodes gives
//! a program memory of the node it runs on.
//!
//! - Before the machine uses them, all pages go to their houses: those that
//!   nothing has written with no more than a bit for each. A program that
//!   begins there finds its memory there, and waits for none of it.
//!
//! That is all where each half has room for everything ([`Rooms::whole`]). Else a
//! half has room for all of its own part and for so many pages of the others'.
//! What it borrows beyond that, it gives back:
//!
//! - A page of another's that comes is listed. Once there are nearly too many,
//!   they are gone through, the one that came first at the beginning: its
//!   mapping is taken away and the page stays. If the machine uses it again,
//!   that is one fault, and it goes to the end of the list. If it is reached
//!   again and was not used, it goes.
//! - A far half gives it to home, and home sends it on to its house. That is
//!   the only place a page is ever sent to unasked for good, and there is
//!   always room for it there. So no two halves wait for each other's room.
//!
//! Home gives nothing back where it keeps the bytes of all that is elsewhere
//! ([`Rooms::kept`]), though it has not room for it: they are on its disk then, and so
//! is whatever else there it has no room for ([`super::disk`]).
//!
//! None of it is needed for the memory to be right: what goes, goes by the
//! rules by which any page does ([`super::pages`], [`super::star`]).
//!
//! The processors of the other nodes run at their houses from the beginning on
//! and stay there, whatever they do: their memory is there.

use std::collections::VecDeque;
use std::ops::Range;

use virtax_host_module::Untouched;

use super::memory::{HOME, Room};
use super::pages::{Has, Need, Page, Says};
use super::talk::Talk;
use super::*;

/// How many pages of the others are looked at in one step.
const STEP: usize = 64;
/// How full the room for them may be before some are given back.
const FULL: (usize, usize) = (7, 8);
/// How long one that has more than its room lets the other halves wait.
const WAITS: Duration = Duration::from_millis(20);
/// How many of the pages of another's part that the machine had written before
/// it was on several workers go there unasked, at the most: 64 MiB.
const FOLLOW: usize = 16_384;
/// How long it waits when nothing could go.
const LOOKS_AGAIN: Duration = Duration::from_micros(300);

/// Where each part of the memory has its house, in pages.
pub struct Rooms {
    /// This half's own part.
    pub own: Range<u64>,
    /// At home, the parts of the others, by the way to each.
    pub theirs: Vec<Range<u64>>,
    /// How many pages of the others may be here.
    pub others: usize,
    /// Each half has room for all of the memory: nothing has to go.
    pub whole: bool,
    /// Home keeps the bytes of what is elsewhere: in its memory where it has room for all,
    /// else with its disk for the rest.
    pub kept: bool,
}

impl Rooms {
    /// The other half that is the page's house.
    fn house(&self, page: u64) -> Option<usize> {
        self.theirs.iter().position(|part| part.contains(&page))
    }

    /// From how many on some are given back.
    fn full(&self) -> usize {
        self.others * FULL.0 / FULL.1
    }
}

/// The pages here that have their house elsewhere.
#[derive(Default)]
pub struct Others {
    listed: VecDeque<u64>,
    /// Whether each page is listed, and whether its mapping was taken away
    /// since it was used last.
    is_listed: Bits,
    is_idle: Bits,
}

#[derive(Default)]
struct Bits(Vec<u64>);

impl Bits {
    fn has(&self, page: u64) -> bool {
        self.0
            .get((page / 64) as usize)
            .is_some_and(|word| word >> (page % 64) & 1 == 1)
    }

    fn set(&mut self, page: u64, to: bool) {
        let at = (page / 64) as usize;
        if at >= self.0.len() {
            self.0.resize(at + 1, 0);
        }
        self.0[at] = self.0[at] & !(1 << (page % 64)) | u64::from(to) << (page % 64);
    }
}

impl Others {
    pub fn many(&self) -> usize {
        self.listed.len()
    }

    fn lists(&mut self, page: u64) {
        self.is_idle.set(page, false);
        if !self.is_listed.has(page) {
            self.is_listed.set(page, true);
            self.listed.push_back(page);
        }
    }
}

impl Half {
    /// A page is here from now on: whether it is one of the others'.
    pub(super) fn lodges(&self, talk: &mut Talk, page: u64) {
        let Some(rooms) = self.little_room() else {
            return;
        };
        if rooms.own.contains(&page) {
            return;
        }
        talk.others.lists(page);
        if talk.others.many() > rooms.full() {
            self.crowded.notify_one();
        }
    }

    /// The houses, if this half is to give back what it borrowed of the others' parts.
    fn little_room(&self) -> Option<&Rooms> {
        let has_disk = |rooms: &Rooms| self.side == Side::Home && rooms.kept;
        let rooms = self.rooms.as_ref();
        rooms.filter(|rooms| !rooms.whole && !has_disk(rooms))
    }

    /// Whether the memory has its houses, as there is no worker that has room for all of it.
    pub fn is_housed(&self) -> bool {
        self.rooms.as_ref().is_some_and(|rooms| !rooms.whole)
    }

    /// Whether home keeps the bytes of all that is elsewhere, and can go on without any of
    /// the others.
    pub fn is_kept(&self) -> bool {
        self.rooms.as_ref().is_none_or(|rooms| rooms.kept)
    }

    /// Waits for a moment while there are more pages of the others here than
    /// there is room for, so that no more come than go: what can, goes
    /// meanwhile. With no lock held.
    pub(super) fn waits_for_room(&self) {
        let Some(rooms) = self.little_room() else {
            return;
        };
        let until = Instant::now() + WAITS;
        while self.line.lock().others.many() > rooms.others
            && Instant::now() < until
            && !self.is_done()
        {
            std::thread::sleep(LOOKS_AGAIN);
        }
    }

    /// A thread of its own: sees that no more pages of the others are here than
    /// there is room for.
    pub(super) fn keeps_room(&self) -> anyhow::Result<()> {
        let Some(rooms) = &self.rooms else {
            return Ok(());
        };
        if self.side == Side::Home {
            self.moves_in(rooms)?;
        }
        let Some(rooms) = self.little_room() else {
            return Ok(());
        };
        let mut room = Room::new();
        while !self.is_done() {
            let talk = self.line.lock();
            let (talk, waited) = self
                .crowded
                .wait_timeout_while(talk, BEATS, |talk| talk.others.many() <= rooms.full())
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            drop(talk);
            if waited.timed_out() {
                continue;
            }
            if self.makes_room(rooms, &mut room)? == 0 {
                std::thread::sleep(LOOKS_AGAIN);
            }
        }
        Ok(())
    }

    /// Goes through some of the others' pages: how many went.
    fn makes_room(&self, rooms: &Rooms, room: &mut Room) -> anyhow::Result<usize> {
        self.step(|talk| {
            let _held = self.hold_still();
            let mut went = 0;
            for _ in 0..STEP {
                let Some(page) = talk.others.listed.pop_front() else {
                    break;
                };
                if self.goes_home_or_stays(talk, rooms, page, room)? {
                    talk.others.is_listed.set(page, false);
                    went += 1;
                } else {
                    talk.others.listed.push_back(page);
                }
            }
            Ok(went)
        })
    }

    /// Whether the page of another's is here no more: as it went already, or as
    /// it goes now.
    fn goes_home_or_stays(
        &self,
        talk: &mut Talk,
        rooms: &Rooms,
        page: u64,
        room: &mut Room,
    ) -> anyhow::Result<bool> {
        let has = talk.pages.has(page)?;
        // A table that others keep too is looked at all the time.
        if talk.twins.is_twin(page) {
            return Ok(false);
        }
        if has == Has::Nothing {
            return Ok(true);
        }
        const FRESH: u32 = 8;
        let is_used = self.memory.look(page, &mut room.goes)? & FRESH == 0;
        if is_used || !talk.others.is_idle.has(page) {
            // Its mapping goes and the page stays: whether it is used is seen
            // by the fault.
            self.memory
                .lend(page, Holds::Shared, false, &mut room.goes)?;
            let holds = match has {
                Has::Write => Holds::Sole,
                _ => Holds::Shared,
            };
            self.memory.come(page, holds, &Came::AsItIs)?;
            talk.others.is_idle.set(page, true);
            return Ok(false);
        }
        match (self.side, rooms.house(page)) {
            (Side::Far, _) => {
                self.put_back(talk, page, &mut room.goes)?;
            }
            (Side::Home, Some(house)) => {
                if has == Has::Read {
                    // It is home's alone before it goes, whoever read it.
                    self.need(talk, page, Need::Write)?;
                }
                if talk.ways[house].has_room(follows::ON_ITS_WAY) {
                    self.sends(talk, house, page, Need::Write, 0, &mut room.goes)?;
                }
            }
            (Side::Home, None) => {}
        }
        Ok(talk.pages.has(page)? == Has::Nothing)
    }

    /// At home, as the machine begins to be on several workers: every page goes
    /// to its house. What was written until now goes with its bytes.
    fn moves_in(&self, rooms: &Rooms) -> anyhow::Result<()> {
        let began = Instant::now();
        let (mut untouched, mut written) = (0u64, Vec::new());
        for (way, part) in rooms.theirs.iter().enumerate() {
            let mut from = part.start;
            let before = written.len();
            while from < part.end && !self.is_done() {
                let many = Untouched::MANY.min(part.end - from);
                self.step(|talk| {
                    if !talk.ways[way].is_there() {
                        // It is lost already, and the machine goes on without it:
                        // what would go there now would be missed by nobody.
                        return Ok(());
                    }
                    let mut some = Untouched::none();
                    for at in 0..many {
                        let page = from + at;
                        let may = !talk.twins.is_twin(page)
                            && !talk.ways[way].olds.crossed(page)
                            && talk.pages.all(page, |each| {
                                star::may_go_along(each, way, Need::Write)
                                    && each[way] == Page::home()
                            })?;
                        if may {
                            some.put(at);
                        }
                    }
                    self.memory.pass_untouched(from, &mut some, true)?;
                    for at in (0..many).filter(|at| some.has(*at)) {
                        let gone = talk
                            .pages
                            .change(from + at, way, |page| page.goes_along(Need::Write, false))?;
                        anyhow::ensure!(gone.is_some(), "a page went that could not go");
                    }
                    untouched += u64::from(some.many());
                    written.extend((0..many).filter(|at| !some.has(*at)).map(|at| from + at));
                    let head = Head {
                        at: from,
                        ..Head::new(Kind::Untouched)
                    };
                    let body: Vec<u8> = some.0.iter().flat_map(|word| word.to_le_bytes()).collect();
                    talk.ways[way].tell(head, &body);
                    Ok(())
                })?;
                from += many;
            }
            if rooms.kept {
                self.follows_in(way, &written[before..])?;
            }
        }
        // The rest is listed as any page of another's, and goes when there is
        // no room for it: what the kernel wrote as it began is little.
        self.step(|talk| {
            for page in &written {
                if talk.pages.has(*page)? != Has::Nothing {
                    self.lodges(talk, *page);
                }
            }
            Ok(())
        })?;
        tracing::info!(
            untouched,
            written = written.len(),
            took = ?began.elapsed(),
            "the machine's memory is at its houses"
        );
        Ok(())
    }

    /// What the machine's kernel wrote of that half's part as it began, what it
    /// keeps for each processor of that node above all, goes after the rest.
    fn follows_in(&self, way: usize, written: &[u64]) -> anyhow::Result<()> {
        for some in written[..written.len().min(FOLLOW)].chunks(STEP) {
            while !self.is_done() && !self.line.lock().ways[way].has_room(follows::ON_ITS_WAY) {
                std::thread::sleep(LOOKS_AGAIN);
            }
            if self.is_done() {
                break;
            }
            let some: Vec<(u64, Need)> = some.iter().map(|page| (*page, Need::Write)).collect();
            self.send_all(way, &some, 0)?;
        }
        Ok(())
    }

    /// On the far side, as the machine is brought together: what nothing has
    /// written goes home as it came, with a bit for each page.
    pub(super) fn moves_out(&self) -> anyhow::Result<()> {
        let own = self.rooms.as_ref().map_or(0..0, |rooms| rooms.own.clone());
        let mut from = own.start;
        while from < own.end && !self.is_done() {
            from = self.step(|talk| self.gives_untouched(talk, from, own.end))?;
        }
        self.say(HOME, Head::new(Kind::MovedOut), &[]);
        Ok(())
    }

    /// On the far side: home needs this page, which nothing has written, as its own part
    /// is full. It gets all such pages around it, with a bit for each: one after the
    /// other they would come at a fraction of the speed at which a program there takes
    /// new memory.
    pub(super) fn gives_those_around(&self, talk: &mut Talk, page: u64) -> anyhow::Result<()> {
        // One that has no room for all takes no more than it uses.
        let rooms = self.rooms.as_ref().filter(|rooms| rooms.whole);
        let Some(rooms) = rooms.filter(|rooms| rooms.own.contains(&page)) else {
            return Ok(());
        };
        let own = rooms.own.clone();
        let from = (page - page % Untouched::MANY).max(own.start);
        self.gives_untouched(talk, from, own.end).map(drop)
    }

    /// What nothing has written of the pages from `from` on, up to where a stretch that
    /// goes as one ends or to `end`: where that is.
    fn gives_untouched(&self, talk: &mut Talk, from: u64, end: u64) -> anyhow::Result<u64> {
        let many = (Untouched::MANY - from % Untouched::MANY).min(end - from);
        let mut some = Untouched::none();
        for at in 0..many {
            let page = from + at;
            if talk.pages.with(page, HOME)? == Page::home() && !talk.twins.is_twin(page) {
                some.put(at);
            }
        }
        if some.many() > 0 {
            self.memory.pass_untouched(from, &mut some, true)?;
        }
        if some.many() == 0 {
            return Ok(from + many);
        }
        for page in (0..many).filter(|at| some.has(*at)).map(|at| from + at) {
            let says = talk.pages.change(page, HOME, Page::put_back)?;
            anyhow::ensure!(says.is_some(), "a page went that could not go");
            talk.told.leaves(page);
            talk.kept.remove(&page);
        }
        let head = Head {
            at: from,
            ..Head::new(Kind::Untouched)
        };
        let body: Vec<u8> = some.0.iter().flat_map(|word| word.to_le_bytes()).collect();
        // They are zeros to home as well: this shows nothing of what was done here.
        talk.ways[HOME].tells_again(head, &body);
        Ok(from + many)
    }

    /// The other half gave these pages, which nothing has written.
    pub(super) fn hear_of_untouched(
        &self,
        talk: &mut Talk,
        way: usize,
        from: u64,
        body: &[u8],
    ) -> anyhow::Result<()> {
        let home = self.side == Side::Home;
        let mut some = Untouched::none();
        anyhow::ensure!(
            body.len() == size_of_val(&some.0),
            "pages that nothing wrote, said in {} bytes",
            body.len()
        );
        for (word, bytes) in some.0.iter_mut().zip(body.as_chunks::<8>().0) {
            *word = u64::from_le_bytes(*bytes);
        }
        for page in (0..Untouched::MANY)
            .filter(|at| some.has(*at))
            .map(|at| from.saturating_add(at))
        {
            if home {
                talk.ways[way].at_hand.leaves(page);
            }
            let says = match home {
                true => Says::Back { bytes: true },
                false => Says::Along(Need::Write),
            };
            talk.pages
                .change(page, way, |page| page.hears(says, home))??;
        }
        self.memory
            .pass_untouched(from, &mut some, false)
            .context("pages that nothing wrote are not taken in")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_of_anothers_is_listed_once_and_its_house_is_known() {
        let rooms = Rooms {
            own: 0..100,
            theirs: vec![100..180, 180..200],
            others: 40,
            whole: false,
            kept: false,
        };
        assert_eq!(rooms.full(), 35);
        let houses: Vec<_> = [0, 99, 100, 179, 180, 199, 200]
            .map(|page| rooms.house(page))
            .into();
        assert_eq!(
            houses,
            [None, None, Some(0), Some(0), Some(1), Some(1), None]
        );
        let mut others = Others::default();
        others.lists(130);
        others.is_idle.set(130, true);
        others.lists(130);
        others.lists(64);
        assert_eq!(others.many(), 2);
        assert!(!others.is_idle.has(130), "it came again: it is used");
        assert!(others.is_listed.has(64) && !others.is_listed.has(65));
    }
}
