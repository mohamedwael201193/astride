//! What goes along with a processor that goes over: the pages its program
//! uses, before it asks for them.
//!
//! One that arrives with nothing asks for all of it, page after page, each a
//! way there and back while it stands still. The machine's page tables say
//! what it will ask for: a processor marks each entry it goes by (used). So
//! the program's half of them is gone through as the processor leaves, and
//! what is marked goes ahead of it on the wire. A mark is a hint and may be an
//! old one: for a program with a great deal of memory the pages nearest to its
//! stack go, and no more than are sent faster than they would be asked for.
//!
//! What the program wrote is to be the other half's alone, unless another
//! processor that stays runs in the same memory; the rest both may read.
//!
//! With them goes what the kernel keeps for that processor alone: its queue of
//! threads, its timers, its counts. It lies in one place for each, and its next
//! tick uses all of it.
//!
//! And before any goes, while the machine is on two workers and nothing waits,
//! what the kernel never writes is sent, its code above all: every processor
//! runs it.

use std::collections::HashSet;

use super::memory::Room;
use super::pages::{Has, Need};
use super::twins::{Entry, Map};
use super::*;

/// The most that goes along with one processor, in pages.
const MOST: usize = 1024;
/// The most of what the kernel never writes, once for a machine, how much of
/// it at a time, and how long it leaves the machine alone in between.
const MOST_CODE: usize = 8192;
const STEP_CODE: usize = 32;
const PAUSE_CODE: Duration = Duration::from_millis(1);
/// The most the kernel keeps for one processor, in pages.
const MOST_OWN: u64 = 512;
/// How many go in one step: others speak in between.
const STEP: usize = 128;
/// The most tables that are looked at for one processor: this many, or one
/// for every so many pages that are looked for.
const TABLES: usize = 256;
const PAGES_A_TABLE: usize = 32;
/// How long the processors are given to say in which memory they run.
const SAID_WITHIN: Duration = Duration::from_millis(2);

/// The program's pages that its processors went by, from the end of its memory,
/// where its stack is, to the beginning, `most` of them: each with what it is
/// needed for. `here` says whether a page is in this half: a table that is not
/// is passed over.
pub(super) fn used(
    map: &Map,
    top: u64,
    levels: u8,
    most: usize,
    here: &dyn Fn(u64) -> bool,
) -> Vec<(u64, Need)> {
    used_and_tables(map, top, levels, most, here).0
}

/// The same, and the tables that name them, from the first on.
pub(super) fn used_and_tables(
    map: &Map,
    top: u64,
    levels: u8,
    most: usize,
    here: &dyn Fn(u64) -> bool,
) -> (Vec<(u64, Need)>, Vec<u64>) {
    let mut walk = Walk {
        map,
        here,
        most,
        tables: TABLES.max(most / PAGES_A_TABLE),
        seen: Seen::of(map),
        found: Vec::new(),
        gone_through: Vec::new(),
    };
    walk.table(top, levels, 0..256, &|entry| {
        (entry.is_used() && entry.is_programs()).then(|| match entry.is_written() {
            true => Need::Write,
            false => Need::Read,
        })
    });
    (walk.found, walk.gone_through)
}

/// The pages of the kernel's that are never written.
fn code(map: &Map, top: u64, levels: u8, here: &dyn Fn(u64) -> bool) -> Vec<(u64, Need)> {
    let mut walk = Walk {
        map,
        here,
        most: MOST_CODE,
        tables: TABLES,
        seen: Seen::of(map),
        found: Vec::new(),
        gone_through: Vec::new(),
    };
    walk.table(top, levels, 256..512, &|entry| {
        (entry.is_used() && !entry.may_be_written()).then_some(Need::Read)
    });
    walk.found
}

/// The page at the kernel's address `at`, if the tables to it are here.
pub(super) fn page_at(
    map: &Map,
    top: u64,
    levels: u8,
    at: u64,
    here: &dyn Fn(u64) -> bool,
) -> Option<u64> {
    let mut table = top;
    for level in (1..=levels).rev() {
        let page = map.page(table & twins::FRAME).filter(|page| here(*page))?;
        let place = (at >> (12 + 9 * u32::from(level - 1)) & 511) as usize;
        let entry = map.entries(page, place..place + 1).pop()?;
        if let Some(below) = entry.below(level) {
            table = below;
            continue;
        }
        let (from, pages) = entry.maps(level)?;
        return map.page(from + (at & ((pages << 12) - 1)));
    }
    None
}

struct Walk<'a> {
    map: &'a Map,
    here: &'a dyn Fn(u64) -> bool,
    most: usize,
    tables: usize,
    seen: Seen,
    found: Vec<(u64, Need)>,
    gone_through: Vec<u64>,
}

/// The pages that the program whose tables begin at `top` may write, wherever each
/// is. A table that is not in this half is passed over. The machine's kernel writes the
/// tables as it likes: one that is named again and again is gone through once at each
/// level, and no more of them than would map all of the memory twice.
pub(super) fn program(map: &Map, top: u64, levels: u8, here: &dyn Fn(u64) -> bool) -> Seen {
    let mut writable = Writable {
        map,
        here,
        gone_through: HashSet::new(),
        found: Seen::of(map),
    };
    writable.table(top, levels, 0..256);
    writable.found
}

struct Writable<'a> {
    map: &'a Map,
    here: &'a dyn Fn(u64) -> bool,
    gone_through: HashSet<(u64, u8)>,
    found: Seen,
}

impl Writable<'_> {
    fn table(&mut self, at: u64, level: u8, entries: std::ops::Range<usize>) {
        let page = self.map.page(at & twins::FRAME);
        let Some(page) = page.filter(|page| (self.here)(*page)) else {
            return;
        };
        let most = TABLES.max(2 * self.found.0.len() * 64 / PAGES_A_TABLE);
        if self.gone_through.len() >= most || !self.gone_through.insert((page, level)) {
            return;
        }
        for entry in self.map.entries(page, entries) {
            if !entry.may_be_written() || !entry.is_programs() {
                continue;
            }
            if let Some(below) = entry.below(level) {
                self.table(below, level - 1, 0..512);
            } else if let Some((from, many)) = entry.maps(level).filter(|(_, many)| *many <= 512)
                && let Some(first) = self.map.page(from)
            {
                for page in first..first + many {
                    self.found.insert(page);
                }
            }
        }
    }
}

/// Which pages of the memory were found, a bit for each.
pub(super) struct Seen(Vec<u64>);

impl Seen {
    pub(super) fn of(map: &Map) -> Self {
        let end = map
            .0
            .iter()
            .map(|stretch| stretch.offset + stretch.size)
            .max();
        Self(vec![0; (end.unwrap_or(0) >> 12).div_ceil(64) as usize])
    }

    pub(super) fn has(&self, page: u64) -> bool {
        self.0
            .get((page / 64) as usize)
            .is_some_and(|word| word >> (page % 64) & 1 == 1)
    }

    /// All of them, in their order.
    #[cfg(test)]
    fn pages(&self) -> impl Iterator<Item = u64> {
        let words = self.0.iter().enumerate().filter(|(_, word)| **word != 0);
        words.flat_map(|(at, word)| {
            let bits = (0..64).filter(move |bit| word >> bit & 1 == 1);
            bits.map(move |bit| at as u64 * 64 + bit)
        })
    }

    /// Whether it is new.
    pub(super) fn insert(&mut self, page: u64) -> bool {
        let Some(word) = self.0.get_mut((page / 64) as usize) else {
            return false;
        };
        let was = *word;
        *word |= 1 << (page % 64);
        was != *word
    }
}

impl Walk<'_> {
    /// Goes through these entries of the table at `at`, last to first.
    fn table(
        &mut self,
        at: u64,
        level: u8,
        entries: std::ops::Range<usize>,
        needs: &dyn Fn(Entry) -> Option<Need>,
    ) {
        let Some(page) = self
            .map
            .page(at & twins::FRAME)
            .filter(|page| (self.here)(*page))
        else {
            return;
        };
        if self.tables == 0 {
            return;
        }
        self.tables -= 1;
        self.gone_through.push(page);
        for entry in self.map.entries(page, entries).into_iter().rev() {
            if self.found.len() >= self.most {
                return;
            }
            if let Some(below) = entry.below(level) {
                self.table(below, level - 1, 0..512, needs);
                continue;
            }
            let Some((from, many)) = entry.maps(level).filter(|(_, many)| *many <= 512) else {
                continue;
            };
            let (Some(first), Some(need)) = (self.map.page(from), needs(entry)) else {
                continue;
            };
            for page in first..first + many {
                if self.found.len() < self.most && self.seen.insert(page) {
                    self.found.push((page, need));
                }
            }
        }
    }
}

impl Half {
    /// Has each processor that is here say in which memory it runs, one that
    /// sleeps only if `all` are to: it runs in none.
    pub(super) fn learns_tops(&self, all: bool) {
        let here: Vec<&Seat> = self
            .seats
            .iter()
            .flatten()
            .filter(|seat| seat.here.load(Ordering::Acquire))
            .collect();
        for seat in &here {
            seat.top.store(0, Ordering::Release);
            if all || !seat.clock.is_halted() {
                seat.says_top.store(true, Ordering::Release);
                seat.nudge();
            }
        }
        let since = Instant::now();
        while here
            .iter()
            .any(|seat| seat.says_top.load(Ordering::Acquire))
            && since.elapsed() < SAID_WITHIN
        {
            std::thread::sleep(Duration::from_micros(50));
        }
        let mut own: Vec<u64> = here
            .iter()
            .map(|seat| seat.own.load(Ordering::Acquire))
            .filter(|own| *own != 0)
            .collect();
        own.sort_unstable();
        // The kernel lays them out one after the other, all as large.
        if let Some(apart) = own
            .windows(2)
            .map(|two| (two[1] - two[0]) >> 12)
            .filter(|apart| *apart != 0)
            .min()
        {
            self.own.store(apart, Ordering::Release);
        }
    }

    /// Whether another processor of this half runs in the memory whose tables
    /// begin at `top`, by what was last seen of it.
    pub(super) fn runs_elsewhere(&self, id: usize, top: u64) -> bool {
        self.seats.iter().enumerate().any(|(other, seat)| {
            other != id
                && seat
                    .as_ref()
                    .is_some_and(|seat| (seat.top.load(Ordering::Acquire) ^ top) & self.whose == 0)
        })
    }

    /// At home, once the machine's kernel has started: sends what it never
    /// writes, a little at a time. Whether that is done.
    pub(super) fn sends_code(&self) -> anyhow::Result<bool> {
        self.learns_tops(true);
        let seats = self.seats.iter().flatten();
        let top = seats
            .map(|seat| seat.top.load(Ordering::Acquire))
            .find(|top| *top != 0);
        let mut pages = Vec::new();
        let mut ways = 0;
        self.step(|talk| {
            if let Some((top, levels)) = top.zip(talk.twins.levels()) {
                pages = code(&self.map, top, levels, &|page| talk.is_here(page));
            }
            ways = talk.ways.len();
            Ok(())
        })?;
        for some in pages.chunks(STEP_CODE) {
            if self.is_done() {
                break;
            }
            (0..ways).try_for_each(|way| self.send_all(way, some, 0))?;
            std::thread::sleep(PAUSE_CODE);
        }
        Ok(!pages.is_empty())
    }

    /// The pages in which the kernel keeps what is the leaving processor's
    /// alone.
    fn own(&self, talk: &Talk, state: &saved::Processor, top: u64, levels: u8) -> Vec<(u64, Need)> {
        let many = self.own.load(Ordering::Acquire);
        let Some(from) = arch::own_area(state).filter(|_| many <= MOST_OWN) else {
            return Vec::new();
        };
        let here = |page: u64| talk.is_here(page);
        (0..many)
            .filter_map(|page| page_at(&self.map, top, levels, from + (page << 12), &here))
            .map(|page| (page, Need::Write))
            .collect()
    }

    /// On the thread of processor `id`, which has just left this half in this
    /// `state`, before the other half hears of it: what it uses goes ahead.
    pub(super) fn sends_along(&self, id: usize, state: &saved::Processor) -> anyhow::Result<()> {
        let (top, levels) = arch::page_tables(state)?;
        let shares = self.runs_elsewhere(id, top);
        let mut pages = Vec::new();
        self.step(|talk| {
            pages = used(&self.map, top, levels, MOST, &|page| talk.is_here(page));
            if shares {
                // Those that stay use them on: far keeps what it has, and home
                // sends copies.
                pages.retain(|_| self.side == Side::Home);
                pages.iter_mut().for_each(|(_, need)| *need = Need::Read);
            }
            pages.extend(self.own(talk, state, top, levels));
            Ok(())
        })?;
        self.send_all(self.seat(id)?.way(), &pages, 0)
    }

    /// Sends these pages to the half at the other end of `way`, unasked: `of` a program,
    /// named by the page its tables begin with, or of none with 0.
    pub(super) fn send_all(
        &self,
        way: usize,
        pages: &[(u64, Need)],
        of: u32,
    ) -> anyhow::Result<()> {
        let mut room = Room::new();
        for some in pages.chunks(STEP) {
            self.step(|talk| {
                let _held = (some.len() >= still::MANY).then(|| self.hold_still());
                for (page, need) in some {
                    match self.side {
                        Side::Home => self.sends(talk, way, *page, *need, of, &mut room.goes)?,
                        Side::Far if talk.pages.has(*page)? == Has::Write => {
                            self.put_back(talk, *page, &mut room.goes)?;
                        }
                        Side::Far => {}
                    }
                }
                Ok(())
            })?;
        }
        Ok(())
    }

    /// Sends the page unasked, if no other half has to do with it.
    pub(super) fn sends(
        &self,
        talk: &mut Talk,
        way: usize,
        page: u64,
        need: Need,
        of: u32,
        room: &mut PageBuffer,
    ) -> anyhow::Result<()> {
        let to = &talk.ways[way];
        let crossed = to.olds.crossed(page);
        if !to.is_there() || talk.twins.is_twin(page) {
            return Ok(());
        }
        let goes = talk.pages.all(page, |each| {
            star::may_go_along(each, way, need)
                .then(|| each[way].goes_along(need, crossed))
                .flatten()
        })?;
        if goes.is_none() {
            return Ok(());
        }
        let lent = self
            .memory
            .lend(page, need.into(), false, room)
            .with_context(|| format!("the host module does not lend page {page:#x}"))?;
        let body: &[u8] = match lent {
            Lent::Bytes => &room.0,
            Lent::Zeros => &[],
            other => anyhow::bail!(
                "page {page:#x} is here by the rules and not in the host module ({other:?})"
            ),
        };
        if need == Need::Write && lent == Lent::Bytes {
            talk.twins.seen(page, &room.0);
        }
        self.counts.along.fetch_add(1, Ordering::Relaxed);
        let head = Head {
            how: Holds::from(need).code(),
            at: page,
            cpu: of,
            ..Head::new(Kind::Along)
        };
        tracing::trace!(page, way, "goes along");
        talk.ways[way].tell(head, body);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PRESENT: u64 = 1;
    const WRITABLE: u64 = 2;
    const USER: u64 = 4;
    const USED: u64 = 1 << 5;
    const WRITTEN: u64 = 1 << 6;
    const LARGE: u64 = 1 << 7;
    const NOT_RUN: u64 = 1 << 63;
    const PROGRAM: u64 = PRESENT | USER | USED;

    /// A memory of 2 MiB and 4096 pages after it at the machine's address 0,
    /// with these words in it: (page, entry, value).
    fn memory(words: &[(usize, usize, u64)]) -> Map {
        #[repr(align(4096))]
        #[derive(Clone)]
        struct Page([u64; 512]);
        let mut pages = vec![Page([0; 512]); 4608];
        for (page, entry, value) in words {
            pages[*page].0[*entry] = *value;
        }
        let size = (pages.len() as u64) << 12;
        let here = pages.leak().as_ptr().expose_provenance();
        Map(vec![twins::Stretch {
            at: 0,
            size,
            offset: 0,
            here,
        }])
    }

    /// Of four levels, the top at page 1: a stack at the end of the program's
    /// half, its text and data at the beginning, and the kernel's half.
    fn machine() -> Map {
        let table = PRESENT | WRITABLE | USER;
        memory(&[
            (1, 255, 2 << 12 | table),
            (2, 511, 3 << 12 | table),
            (3, 511, 4 << 12 | table),
            (4, 511, 100 << 12 | PROGRAM | WRITABLE | WRITTEN),
            (4, 510, 101 << 12 | PROGRAM | WRITABLE | WRITTEN),
            (4, 509, 102 << 12 | PRESENT | USER | WRITABLE),
            (1, 0, 5 << 12 | table),
            (5, 0, 6 << 12 | table),
            (6, 0, 7 << 12 | table),
            (7, 0, 103 << 12 | PROGRAM),
            (7, 1, 104 << 12 | PROGRAM | WRITABLE | NOT_RUN),
            (7, 2, 100 << 12 | PROGRAM),
            (1, 511, 8 << 12 | PRESENT | WRITABLE),
            (8, 510, 9 << 12 | PRESENT | WRITABLE),
            (9, 8, 0x20_0000 | PRESENT | USED | LARGE),
            (9, 9, 0x40_0000 | PRESENT | USED | LARGE | NOT_RUN),
            (9, 10, 0x60_0000 | PRESENT | WRITABLE | USED | LARGE),
        ])
    }

    #[test]
    fn a_programs_pages_go_that_it_used_its_stack_first() {
        let found = used(&machine(), 1 << 12 | 5, 4, MOST, &|_| true);
        assert_eq!(
            found,
            [
                (100, Need::Write),
                (101, Need::Write),
                (104, Need::Read),
                (103, Need::Read),
            ],
            "each once, and none that no processor went by"
        );
        let two = used(&machine(), 1 << 12, 4, 2, &|_| true);
        assert_eq!(two, found[..2], "and no more than may");
    }

    #[test]
    fn what_a_program_may_write_is_its_own_and_not_what_it_only_reads() {
        let map = machine();
        let own = program(&map, 1 << 12 | 5, 4, &|_| true);
        // 102 it may write and has not: it may at any moment.
        assert_eq!(own.pages().collect::<Vec<_>>(), [100, 101, 102, 104]);
        let own = program(&map, 1 << 12 | 5, 4, &|page| page != 6);
        assert!(!own.has(104), "it is said by a table that is elsewhere");
    }

    #[test]
    fn a_table_that_the_other_half_has_is_passed_over() {
        let found = used(&machine(), 1 << 12, 4, MOST, &|page| page != 6);
        assert_eq!(found, [(100, Need::Write), (101, Need::Write)]);
        assert!(used(&machine(), 1 << 12, 4, MOST, &|_| false).is_empty());
    }

    #[test]
    fn what_the_kernel_never_writes_goes_and_nothing_else() {
        let found = code(&machine(), 1 << 12, 4, &|_| true);
        assert_eq!(found.len(), 1024);
        assert!(
            found
                .iter()
                .all(|(page, need)| (512..1536).contains(page) && *need == Need::Read)
        );
    }

    #[test]
    fn an_address_of_the_kernels_is_found_in_a_large_page_and_a_small_one() {
        let at = |at: u64| page_at(&machine(), 1 << 12, 4, at, &|_| true);
        let large = 511 << 39 | 510 << 30 | 9 << 21;
        assert_eq!(at(0xffff << 48 | large | 0x7_3010), Some(1024 + 0x73));
        assert_eq!(at(0x7fff_ffff_f000), Some(100));
        assert_eq!(at(0xffff << 48 | 511 << 39), None);
    }

    #[test]
    fn tables_that_name_themselves_or_nothing_there_end() {
        let table = PRESENT | WRITABLE | USER;
        let round: Vec<_> = (0..256).map(|entry| (1, entry, 1 << 12 | table)).collect();
        assert!(used(&memory(&round), 1 << 12, 5, MOST, &|_| true).is_empty());
        let wild = [
            (1, 0, 0x000f_ffff_ffff_f000 | table),
            (1, 1, 2 << 12 | PROGRAM | LARGE),
        ];
        assert!(used(&memory(&wild), 1 << 12, 4, MOST, &|_| true).is_empty());
    }

    #[test]
    fn four_tables_that_name_one_another_everywhere_are_gone_through_once() {
        let table = PRESENT | WRITABLE | USER;
        let names = |from: usize, many: usize| {
            (0..many).map(move |entry| (from, entry, (from as u64 + 1) << 12 | table))
        };
        let entries: Vec<_> = names(1, 256)
            .chain(names(2, 512))
            .chain(names(3, 512))
            .chain(names(4, 512))
            .collect();
        // Without an end to it these are 34 billion entries.
        let began = std::time::Instant::now();
        let found = program(&memory(&entries), 1 << 12, 4, &|_| true);
        assert_eq!(found.pages().collect::<Vec<_>>(), [5]);
        assert!(began.elapsed() < std::time::Duration::from_secs(5));
    }
}
