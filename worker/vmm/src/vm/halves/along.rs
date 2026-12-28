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
//! With the first that goes over, the kernel's own code goes too: every
//! processor runs it, and it is never written but to be patched.

use std::collections::HashSet;

use super::memory::Room;
use super::pages::{Has, Need};
use super::twins::{Entry, Map};
use super::*;

/// The most that goes along with one processor, in pages.
const MOST: usize = 1024;
/// The most of the kernel's code, once for a machine.
const MOST_CODE: usize = 8192;
/// How many go in one step: others speak in between.
const STEP: usize = 128;
/// The most tables that are looked at for one processor.
const TABLES: usize = 256;
/// How long the processors are given to say in which memory they run.
const SAID_WITHIN: Duration = Duration::from_millis(2);

/// The program's pages that its processors went by, from the end of its memory,
/// where its stack is, to the beginning, `most` of them: each with what it is
/// needed for. `here` says whether a page is in this half: a table that is not
/// is passed over.
fn used(
    map: &Map,
    top: u64,
    levels: u8,
    most: usize,
    here: &dyn Fn(u64) -> bool,
) -> Vec<(u64, Need)> {
    let mut walk = Walk { map, here, most, tables: TABLES, seen: HashSet::new(), found: Vec::new() };
    walk.table(top, levels, 0..256, &|entry| {
        (entry.is_used() && entry.is_programs()).then(|| match entry.is_written() {
            true => Need::Write,
            false => Need::Read,
        })
    });
    walk.found
}

/// The pages of the kernel's code.
fn code(map: &Map, top: u64, levels: u8, here: &dyn Fn(u64) -> bool) -> Vec<(u64, Need)> {
    let mut walk = Walk { map, here, most: MOST_CODE, tables: TABLES, seen: HashSet::new(), found: Vec::new() };
    walk.table(top, levels, 256..512, &|entry| {
        (entry.is_used() && entry.runs() && !entry.may_be_written()).then_some(Need::Read)
    });
    walk.found
}

struct Walk<'a> {
    map: &'a Map,
    here: &'a dyn Fn(u64) -> bool,
    most: usize,
    tables: usize,
    seen: HashSet<u64>,
    found: Vec<(u64, Need)>,
}

impl Walk<'_> {
    /// Goes through these entries of the table at `at`, last to first.
    fn table(&mut self, at: u64, level: u8, entries: std::ops::Range<usize>, needs: &dyn Fn(Entry) -> Option<Need>) {
        let Some(page) = self.map.page(at).filter(|page| (self.here)(*page)) else {
            return;
        };
        if self.tables == 0 {
            return;
        }
        self.tables -= 1;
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
    /// Has each processor that is here and awake say in which memory it runs.
    pub(super) fn learns_tops(&self) {
        let here: Vec<&Seat> = self
            .seats
            .iter()
            .flatten()
            .filter(|seat| seat.here.load(Ordering::Acquire))
            .collect();
        for seat in &here {
            seat.top.store(0, Ordering::Release);
            // One that sleeps runs nothing.
            if !seat.clock.is_halted() {
                seat.says_top.store(true, Ordering::Release);
                seat.nudge();
            }
        }
        let since = Instant::now();
        while here.iter().any(|seat| seat.says_top.load(Ordering::Acquire)) && since.elapsed() < SAID_WITHIN {
            std::thread::sleep(Duration::from_micros(50));
        }
    }

    /// Whether another processor of this half runs in the memory whose tables
    /// begin at `top`, by what was last seen of it.
    fn runs_elsewhere(&self, id: usize, top: u64) -> bool {
        self.seats.iter().enumerate().any(|(other, seat)| {
            other != id
                && seat
                    .as_ref()
                    .is_some_and(|seat| (seat.top.load(Ordering::Acquire) ^ top) & twins::FRAME == 0)
        })
    }

    /// At home, before the first processor goes over: sends the kernel's code.
    pub(super) fn sends_code(&self) -> anyhow::Result<()> {
        let top = self
            .seats
            .iter()
            .flatten()
            .map(|seat| seat.top.load(Ordering::Acquire))
            .find(|top| *top != 0);
        let Some(top) = top else { return Ok(()) };
        let mut pages = Vec::new();
        self.line.step(|talk| {
            if let Some(levels) = talk.twins.levels().filter(|_| !talk.has_code) {
                talk.has_code = true;
                pages = code(talk.twins.map(), top, levels, &|page| is_here(talk, page));
            }
            Ok(())
        })?;
        self.send_all(&pages)
    }

    /// On the thread of processor `id`, which has just left this half in this
    /// `state`, before the other half hears of it: what it uses goes ahead.
    pub(super) fn sends_along(&self, id: usize, state: &saved::Processor) -> anyhow::Result<()> {
        let (top, levels) = arch::page_tables(state)?;
        let shares = self.runs_elsewhere(id, top);
        let mut pages = Vec::new();
        self.line.step(|talk| {
            pages = used(talk.twins.map(), top, levels, MOST, &|page| is_here(talk, page));
            Ok(())
        })?;
        if shares {
            pages.iter_mut().for_each(|(_, need)| *need = Need::Read);
        }
        match self.side {
            Side::Home => self.send_all(&pages),
            // What its program had here alone is home's again.
            Side::Far if !shares => self.send_all(&pages),
            Side::Far => Ok(()),
        }
    }

    fn send_all(&self, pages: &[(u64, Need)]) -> anyhow::Result<()> {
        let mut room = Room::new();
        for some in pages.chunks(STEP) {
            self.line.step(|talk| {
                let _held = (some.len() >= still::MANY).then(|| self.hold_still());
                for (page, need) in some {
                    match self.side {
                        Side::Home => self.sends(talk, *page, *need, &mut room.goes)?,
                        Side::Far if talk.pages.get(*page)?.has == Has::Write => {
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

    /// Sends the page unasked, if this half alone has it.
    fn sends(&self, talk: &mut Talk, page: u64, need: Need, room: &mut PageBuffer) -> anyhow::Result<()> {
        let crossed = talk.olds.crossed(page);
        if talk.twins.is_twin(page) || talk.pages.change(page, |page| page.goes_along(need, crossed))?.is_none() {
            return Ok(());
        }
        let lent = self
            .memory
            .lend(page, need.into(), false, room)
            .with_context(|| format!("the host module does not lend page {page:#x}"))?;
        let body: &[u8] = match lent {
            Lent::Bytes => &room.0,
            Lent::Zeros => &[],
            other => anyhow::bail!("page {page:#x} is here by the rules and not in the host module ({other:?})"),
        };
        if need == Need::Write && lent == Lent::Bytes {
            talk.twins.seen(page, &room.0);
        }
        self.counts.along.fetch_add(1, Ordering::Relaxed);
        let head = Head {
            how: Holds::from(need).code(),
            at: page,
            ..Head::new(Kind::Along)
        };
        talk.tell(head, body);
        Ok(())
    }
}

/// Whether the page, a table's perhaps, can be read here.
fn is_here(talk: &Talk, page: u64) -> bool {
    talk.twins.is_twin(page) || talk.pages.get(page).is_ok_and(|page| page.has != Has::Nothing)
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
        Map(vec![twins::Stretch { at: 0, size, offset: 0, here }])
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
    fn a_table_that_the_other_half_has_is_passed_over() {
        let found = used(&machine(), 1 << 12, 4, MOST, &|page| page != 6);
        assert_eq!(found, [(100, Need::Write), (101, Need::Write)]);
        assert!(used(&machine(), 1 << 12, 4, MOST, &|_| false).is_empty());
    }

    #[test]
    fn the_kernels_code_goes_and_nothing_it_writes_or_only_reads() {
        let found = code(&machine(), 1 << 12, 4, &|_| true);
        assert_eq!(found.len(), 512);
        assert!(found.iter().all(|(page, need)| (512..1024).contains(page) && *need == Need::Read));
    }

    #[test]
    fn tables_that_name_themselves_or_nothing_there_end() {
        let table = PRESENT | WRITABLE | USER;
        let round: Vec<_> = (0..256).map(|entry| (1, entry, 1 << 12 | table)).collect();
        assert!(used(&memory(&round), 1 << 12, 5, MOST, &|_| true).is_empty());
        let wild = [(1, 0, 0x000f_ffff_ffff_f000 | table), (1, 1, 2 << 12 | PROGRAM | LARGE)];
        assert!(used(&memory(&wild), 1 << 12, 4, MOST, &|_| true).is_empty());
    }
}
