//! The machine's page tables, which both halves keep.
//!
//! An AMD processor walks a machine's page tables as if it wrote them, even
//! only to read an entry: a table can never be shared to read, as any other
//! page can, and the few tables every processor walks would go to and fro
//! for ever. So each half keeps one of its own of those, a twin, that its
//! processors may walk and write at will. Before anything goes to the other
//! half by which it could learn what was done here (a page, an interrupt, a
//! processor, an answer), what changed in the twins goes first. Whoever sees
//! the consequence of a change of a table so has the change, and that is all
//! a processor is ever promised: it may hold an old entry in its TLB until it
//! is told to drop it, and it is told by an interrupt.
//!
//! A page is a twin only while it is a table:
//!
//! - A table is a twin only under one that is, up to the top. It goes out of
//!   use by a change of the entry above it, which the half that made it sees
//!   before it says anything more, and it says first that the page is no twin
//!   any longer.
//! - The top of a program's address space goes out of use only once every
//!   entry of the program's half was taken out: it ends when none is left, or
//!   when what is there is no table's entry.
//!
//! And of the marks that processors set in an entry themselves:
//!
//! - That memory was written (dirty) must never be missed: the kernel would
//!   throw the writing away. An entry of a program's memory that may be
//!   written is marked so before the other half has it, so no processor there
//!   ever sets a mark that the kernel here could not see. It costs writing
//!   back a page that nothing changed.
//! - That it was used (accessed) is a hint to the kernel, and stays where it
//!   was set.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};

pub(super) const ENTRIES: usize = 512;
const PRESENT: u64 = 1;
/// The entry maps memory itself, above the last level.
const LEAF: u64 = 1 << 7;
const WRITABLE: u64 = 1 << 1;
const USER: u64 = 1 << 2;
const NOT_RUN: u64 = 1 << 63;
const USED: u64 = 1 << 5;
const WRITTEN: u64 = 1 << 6;
const MARKS: u64 = USED | WRITTEN;
const HALF: usize = ENTRIES / 2;
pub const FRAME: u64 = 0x000f_ffff_ffff_f000;
/// The asks for a table to write after which it becomes a twin.
const HOT: u32 = 3;

/// Where the machine's memory is mapped in this vmm: stretches of
/// (machine's address, size, offset in the memory, address here).
#[derive(Debug, Clone, Default)]
pub struct Map(pub Vec<Stretch>);

#[derive(Debug, Clone, Copy)]
pub struct Stretch {
    pub at: u64,
    pub size: u64,
    pub offset: u64,
    pub here: usize,
}

impl Map {
    /// The page of the memory that is at the machine's address `at`.
    pub fn page(&self, at: u64) -> Option<u64> {
        self.0
            .iter()
            .find(|stretch| at >= stretch.at && at - stretch.at < stretch.size)
            .map(|stretch| (at - stretch.at + stretch.offset) >> 12)
    }

    /// The byte at the machine's address `at`, as [`Map::word`].
    pub fn byte(&self, at: u64) -> Option<u8> {
        self.word(at)
            .map(|word| word.to_le_bytes()[usize::from(at as u8 % 8)])
    }

    /// The word at the machine's address `at`: on a processor's own thread
    /// alone, since the page may be with the other half.
    pub fn word(&self, at: u64) -> Option<u64> {
        let table = self.table(self.page(at)?)?;
        Some(table[usize::try_from(at >> 3).ok()? % ENTRIES].load(Ordering::Acquire))
    }

    /// Some of the entries of the table in `page`, which is in this half.
    pub fn entries(&self, page: u64, some: std::ops::Range<usize>) -> Vec<Entry> {
        self.table(page)
            .and_then(|table| table.get(some))
            .map(|some| {
                some.iter()
                    .map(|entry| Entry(entry.load(Ordering::Acquire)))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The entries of the table in `page`, as the machine's processors see them.
    fn table(&self, page: u64) -> Option<&[AtomicU64; ENTRIES]> {
        let offset = page << 12;
        let stretch = self
            .0
            .iter()
            .find(|stretch| offset >= stretch.offset && offset - stretch.offset < stretch.size)?;
        let here = stretch.here + usize::try_from(offset - stretch.offset).ok()?;
        // SAFETY: the stretch is a live mapping of the machine's memory for as long as the half is, the page is
        // whole inside it, and its words are only ever read and written atomically here.
        Some(unsafe { &*std::ptr::with_exposed_provenance::<[AtomicU64; ENTRIES]>(here) })
    }
}

/// One entry of a table, to look at.
#[derive(Debug, Clone, Copy)]
pub struct Entry(u64);

impl Entry {
    /// A processor went by it.
    pub fn is_used(self) -> bool {
        self.0 & USED != 0
    }

    pub fn is_written(self) -> bool {
        self.0 & WRITTEN != 0
    }

    pub fn may_be_written(self) -> bool {
        self.0 & WRITABLE != 0
    }

    /// What it maps is a program's, and not the kernel's alone.
    pub fn is_programs(self) -> bool {
        self.0 & USER != 0
    }

    /// What it maps may be run.
    pub fn runs(self) -> bool {
        self.0 & NOT_RUN == 0
    }

    /// Where the table is that it names, in a table of this level.
    pub fn below(self, level: u8) -> Option<u64> {
        below(level, self.0)
    }

    /// The machine's address of the memory it maps, in a table of this level,
    /// and how many pages.
    pub fn maps(self, level: u8) -> Option<(u64, u64)> {
        if self.0 & PRESENT == 0 || (level > 1 && self.0 & LEAF == 0) {
            return None;
        }
        let pages = 1u64 << (9 * u32::from(level - 1));
        Some((self.0 & FRAME & !((pages << 12) - 1), pages))
    }
}

/// A table: its level (1 maps pages), the table above it unless that is a
/// top, and whether it is of a program's half of the address space. A
/// program's top is `program` too, with nothing above it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Table {
    pub level: u8,
    pub above: Option<u64>,
    pub program: bool,
}

impl Table {
    /// For a message: all but the table above.
    pub fn code(&self) -> u32 {
        u32::from(self.level) | u32::from(self.program) << 8
    }

    pub fn of(code: u32, above: Option<u64>) -> Self {
        Self {
            level: code as u8,
            above,
            program: code >> 8 & 1 == 1,
        }
    }

    fn is_top(&self) -> bool {
        self.program && self.above.is_none()
    }
}

/// What every top has in the kernel's half, and how many levels there are.
#[derive(Debug, Clone, Copy)]
pub struct Tops {
    pub levels: u8,
    pub kernel: [u64; HALF],
}

/// How far before the first table of the kernel's image its own top lies at
/// most: they are laid out one after the other in its data, the top first.
const OWN_TOP_WITHIN: u64 = 4;

impl Tops {
    /// Whether `page` is where the kernel's own top is, the one that no
    /// program has and that is never given back: right before the table that
    /// the last entry of every top names, in the kernel's image. A top the
    /// kernel made for a program is never there, so an empty program's half
    /// says nothing about it.
    fn is_kernels_own(&self, map: &Map, page: u64) -> bool {
        below(self.levels, self.kernel[HALF - 1])
            .and_then(|at| map.page(at))
            .is_some_and(|first| page < first && first - page <= OWN_TOP_WITHIN)
    }

    fn is_top(&self, map: &Map, page: u64, entries: &[u64; ENTRIES]) -> bool {
        let differs = |at: usize| (entries[HALF + at] ^ self.kernel[at]) & !MARKS != 0;
        !differs(HALF - 1)
            && !(0..HALF).any(differs)
            && (self.is_kernels_own(map, page)
                || entries[..HALF].iter().any(|entry| entry & PRESENT != 0))
    }
}

struct Twin {
    page: u64,
    table: Table,
    agreed: Box<[u64; ENTRIES]>,
}

#[derive(Default)]
pub struct Twins {
    map: Map,
    tops: Option<Tops>,
    tables: HashMap<u64, Table>,
    twins: Vec<Twin>,
    /// Where each twin is among them.
    places: HashMap<u64, usize>,
    asks: HashMap<u64, u32>,
    /// Entries that both halves had changed: the kernel's own locks keep that
    /// from happening, so any is worth a look.
    pub crossed: u64,
}

impl Twin {
    fn agrees(&self, map: &Map) -> bool {
        let Some(entries) = map.table(self.page) else {
            return true;
        };
        entries
            .iter()
            .zip(self.agreed.iter())
            .fold(0, |differ, (entry, agreed)| {
                differ | (entry.load(Ordering::Relaxed) ^ agreed)
            })
            == 0
    }
}

/// What goes to the other half ahead of anything else.
#[derive(Debug, PartialEq, Eq)]
pub enum News {
    /// The page is no table any more: it is this half's alone.
    Untwinned(u64),
    /// Entries of the twin in this page, each with its place.
    Changed(u64, Vec<(u16, u64)>),
}

fn below(level: u8, entry: u64) -> Option<u64> {
    (level > 1 && entry & PRESENT != 0 && entry & LEAF == 0).then_some(entry & FRAME)
}

/// Every table of the kernel's half of the address space whose top is at
/// `top`, of `levels` levels: read while all of the memory is here.
pub fn kernel_tables(map: &Map, top: u64, levels: u8) -> (Option<Tops>, Vec<(u64, Table)>) {
    let mut found = Vec::new();
    let Some(page) = map.page(top & FRAME) else {
        return (None, found);
    };
    let tops = map.table(page).map(|entries| Tops {
        levels,
        kernel: std::array::from_fn(|at| entries[HALF + at].load(Ordering::Acquire)),
    });
    let mut next: Vec<(u64, u8, Option<u64>)> = Vec::new();
    if let Some(entries) = map.table(page) {
        for entry in &entries[HALF..] {
            if let Some(at) = below(levels, entry.load(Ordering::Acquire))
                && let Some(page) = map.page(at)
            {
                next.push((page, levels - 1, None));
            }
        }
    }
    let mut seen = std::collections::HashSet::new();
    while let Some((page, level, above)) = next.pop() {
        if !seen.insert(page) {
            continue;
        }
        found.push((
            page,
            Table {
                level,
                above,
                program: false,
            },
        ));
        let Some(entries) = map.table(page) else {
            continue;
        };
        for entry in entries {
            if let Some(at) = below(level, entry.load(Ordering::Acquire))
                && let Some(under) = map.page(at)
            {
                next.push((under, level - 1, Some(page)));
            }
        }
    }
    (tops, found)
}

/// An entry of a program that maps memory it may write, not marked written:
/// marked so, that no half can set the mark without the other.
fn marked(table: &Table, entry: u64) -> Option<u64> {
    let maps = table.level == 1 || entry & LEAF != 0;
    (table.program
        && maps
        && !table.is_top()
        && entry & (PRESENT | WRITABLE | WRITTEN) == PRESENT | WRITABLE)
        .then_some(entry | WRITTEN)
}

impl Twins {
    pub fn new(
        map: Map,
        tops: Option<Tops>,
        tables: impl IntoIterator<Item = (u64, Table)>,
    ) -> Self {
        Self {
            map,
            tops,
            tables: tables.into_iter().collect(),
            ..Self::default()
        }
    }

    pub fn map(&self) -> &Map {
        &self.map
    }

    /// How many levels the machine's tables have, once that is known.
    pub fn levels(&self) -> Option<u8> {
        self.tops.as_ref().map(|tops| tops.levels)
    }

    fn at(&self, page: u64) -> Option<usize> {
        self.places.get(&page).copied()
    }

    fn put(&mut self, twin: Twin) {
        self.places.insert(twin.page, self.twins.len());
        self.twins.push(twin);
    }

    /// Whether it was one.
    fn take(&mut self, page: u64) -> bool {
        let Some(at) = self.places.remove(&page) else {
            return false;
        };
        self.twins.swap_remove(at);
        if let Some(moved) = self.twins.get(at) {
            self.places.insert(moved.page, at);
        }
        true
    }

    pub fn is_twin(&self, page: u64) -> bool {
        self.at(page).is_some()
    }

    /// What table the page is, by what is known of it.
    pub fn table(&self, page: u64) -> Option<Table> {
        self.tables.get(&page).copied()
    }

    /// The page is such a table: what the half that keeps one with another
    /// knows before it keeps it with this one as well.
    pub fn knows(&mut self, page: u64, table: Table) {
        self.tables.insert(page, table);
    }

    /// Some other half let go of the page: it is no table any more, nor are
    /// those under it, and these were twins.
    pub fn ends(&mut self, page: u64) -> Vec<u64> {
        let mut ended = Vec::new();
        self.end(page, &mut ended);
        ended
    }

    /// The other half asks for `page` to write it: whether both are to have it
    /// from now on.
    pub fn is_hot(&mut self, page: u64) -> bool {
        let Some(table) = self.tables.get(&page).copied() else {
            return false;
        };
        let asks = self.asks.entry(page).or_default();
        *asks += 1;
        if *asks < HOT {
            return false;
        }
        match self.is_named(page, &table) {
            true => true,
            false => {
                // It was let go of while it was no twin: any other page now.
                if table.above.is_some_and(|above| self.is_twin(above)) {
                    self.forget(page);
                }
                false
            }
        }
    }

    /// Whether the table above, a twin, names the page as a table now.
    pub fn is_named(&self, page: u64, table: &Table) -> bool {
        let Some(above) = table.above else {
            return true;
        };
        self.is_twin(above)
            && self.map.table(above).is_some_and(|entries| {
                entries.iter().any(|entry| {
                    below(table.level + 1, entry.load(Ordering::Acquire))
                        .and_then(|at| self.map.page(at))
                        == Some(page)
                })
            })
    }

    /// The page and the tables under it are known no more, unless they are
    /// twins: those end when the half that let go of them says so.
    fn forget(&mut self, page: u64) {
        if self.is_twin(page) {
            return;
        }
        self.tables.remove(&page);
        self.asks.remove(&page);
        let under: Vec<u64> = self
            .tables
            .iter()
            .filter(|(_, table)| table.above == Some(page))
            .map(|(page, _)| *page)
            .collect();
        for page in under {
            self.forget(page);
        }
    }

    /// A page goes to the other half to be written there, with these bytes:
    /// when it is the top of a program's address space, it may be a twin.
    pub fn seen(&mut self, page: u64, bytes: &[u8; 4096]) {
        let Some(tops) = &self.tops else { return };
        let entry = |at: usize| {
            let mut word = [0; 8];
            word.copy_from_slice(&bytes[at * 8..at * 8 + 8]);
            u64::from_le_bytes(word)
        };
        if (entry(ENTRIES - 1) ^ tops.kernel[HALF - 1]) & !MARKS != 0 || tops.kernel[HALF - 1] == 0
        {
            // No top now, whatever it was.
            if self.tables.get(&page).is_some_and(Table::is_top) {
                self.tables.remove(&page);
                self.asks.remove(&page);
            }
            return;
        }
        if tops.is_top(&self.map, page, &std::array::from_fn(entry)) {
            let level = tops.levels;
            self.tables.entry(page).or_insert(Table {
                level,
                above: None,
                program: true,
            });
        }
    }

    /// Makes the table in `page`, which is here and which nothing writes for
    /// now, a twin: its entries are what the other half gets. None when it is
    /// no table any more.
    pub fn twin(&mut self, page: u64) -> Option<(Table, Box<[u64; ENTRIES]>)> {
        let table = *self.tables.get(&page)?;
        let entries = self.map.table(page)?;
        let agreed: Box<[u64; ENTRIES]> = Box::new(std::array::from_fn(|at| {
            // The processors here walk it and write it meanwhile.
            let mut entry = entries[at].load(Ordering::Acquire);
            while let Some(marked) = marked(&table, entry) {
                match entries[at].compare_exchange(
                    entry,
                    marked,
                    Ordering::AcqRel,
                    Ordering::Acquire,
                ) {
                    Ok(_) => entry = marked,
                    Err(other) => entry = other,
                }
            }
            entry
        }));
        if table.is_top()
            && !self
                .tops
                .as_ref()
                .is_some_and(|tops| tops.is_top(&self.map, page, &agreed))
        {
            self.tables.remove(&page);
            self.asks.remove(&page);
            return None;
        }
        self.learn(page, &table, agreed.iter().copied().enumerate());
        self.put(Twin {
            page,
            table,
            agreed: agreed.clone(),
        });
        Some((table, agreed))
    }

    /// The tables that entries of the twin in `page` name.
    fn learn(&mut self, page: u64, table: &Table, entries: impl Iterator<Item = (usize, u64)>) {
        for (at, entry) in entries {
            if table.is_top() && at >= HALF {
                continue;
            }
            if let Some(at) = below(table.level, entry)
                && let Some(under) = self.map.page(at)
            {
                self.tables.insert(
                    under,
                    Table {
                        level: table.level - 1,
                        above: Some(page),
                        program: table.program,
                    },
                );
            }
        }
    }

    /// The other half has `page` too, as `entries`, which are laid here
    /// already.
    pub fn twinned(&mut self, page: u64, table: Table, entries: &[u64; ENTRIES]) {
        self.tables.insert(page, table);
        self.learn(page, &table, entries.iter().copied().enumerate());
        self.put(Twin {
            page,
            table,
            agreed: Box::new(*entries),
        });
    }

    /// Whether the page is the top of a program's address space still: it has
    /// the kernel's half every top has, and in the program's half at least
    /// one entry, each either nothing at all or a table of the machine's. A
    /// program that ends has every entry taken out before its top is given
    /// back, so whatever is in the page after that was put there since.
    fn is_still_top(&self, page: u64) -> bool {
        const TABLE: u64 = PRESENT | WRITABLE | 1 << 2;
        let (Some(tops), Some(entries)) = (&self.tops, self.map.table(page)) else {
            return false;
        };
        let entries: Box<[u64; ENTRIES]> = Box::new(std::array::from_fn(|at| {
            entries[at].load(Ordering::Acquire)
        }));
        tops.is_top(&self.map, page, &entries)
            && entries[..HALF].iter().all(|entry| {
                *entry == 0
                    || (entry & !(FRAME | MARKS) == TABLE && self.map.page(entry & FRAME).is_some())
            })
    }

    /// The page and every table under it are twins no more, nor known.
    fn end(&mut self, page: u64, ended: &mut Vec<u64>) {
        if self.take(page) {
            ended.push(page);
        }
        self.tables.remove(&page);
        self.asks.remove(&page);
        let under: Vec<u64> = self
            .tables
            .iter()
            .filter(|(_, table)| table.above == Some(page))
            .map(|(page, _)| *page)
            .collect();
        for page in under {
            self.end(page, ended);
        }
    }

    /// What changed here since the halves last agreed: said to the other half
    /// before anything it could learn of the change by. From the top down: a
    /// page whose table above let it go may hold anything by now, and is not
    /// read as a table.
    pub fn news(&mut self) -> Vec<News> {
        let mut news = Vec::new();
        if self.twins.iter().all(|twin| twin.agrees(&self.map)) {
            return news;
        }
        let mut order: Vec<(u8, u64)> = self
            .twins
            .iter()
            .map(|twin| (twin.table.level, twin.page))
            .collect();
        order.sort_unstable_by(|one, other| other.cmp(one));
        for (_, page) in order {
            let Some(at) = self.at(page) else { continue };
            let twin = &mut self.twins[at];
            let table = twin.table;
            let Some(entries) = self.map.table(page) else {
                continue;
            };
            let mut told = Vec::new();
            for (at, (entry, agreed)) in entries.iter().zip(twin.agreed.iter_mut()).enumerate() {
                let mut now = entry.load(Ordering::Acquire);
                if now == *agreed {
                    continue;
                }
                while let Some(marked) = marked(&table, now) {
                    match entry.compare_exchange(now, marked, Ordering::AcqRel, Ordering::Acquire) {
                        Ok(_) => now = marked,
                        Err(other) => now = other,
                    }
                }
                if (now ^ *agreed) & !USED != 0 && (table.program || (now ^ *agreed) & !MARKS != 0)
                {
                    told.push((at, *agreed, now));
                }
                *agreed = now;
            }
            if told.is_empty() {
                continue;
            }
            let mut ended = Vec::new();
            if table.is_top() && !self.is_still_top(page) {
                self.end(page, &mut ended);
                news.extend(ended.into_iter().map(News::Untwinned));
                continue;
            }
            for (_, was, now) in &told {
                let (was, now) = (below(table.level, *was), below(table.level, *now));
                if was != now
                    && let Some(gone) = was.and_then(|at| self.map.page(at))
                {
                    self.end(gone, &mut ended);
                }
            }
            news.extend(ended.into_iter().map(News::Untwinned));
            self.learn(page, &table, told.iter().map(|(at, _, now)| (*at, *now)));
            news.push(News::Changed(
                page,
                told.into_iter()
                    .map(|(at, _, now)| (at as u16, now))
                    .collect(),
            ));
        }
        news
    }

    /// The other half's page is no twin any more, nor here.
    pub fn untwinned(&mut self, page: u64) {
        self.take(page);
        self.tables.remove(&page);
        self.asks.remove(&page);
        self.tables.retain(|_, table| table.above != Some(page));
    }

    /// Sets what the other half changed in the twin in `page`.
    pub fn changed(&mut self, page: u64, entries: &[(u16, u64)]) -> anyhow::Result<()> {
        let at = self
            .at(page)
            .ok_or_else(|| anyhow::anyhow!("page {page:#x} is no twin"))?;
        let twin = &mut self.twins[at];
        let known = twin.table;
        let table = self
            .map
            .table(page)
            .ok_or_else(|| anyhow::anyhow!("page {page:#x} is not in the machine"))?;
        let mut gone = Vec::new();
        for (place, new) in entries {
            let place = usize::from(*place) % ENTRIES;
            let (was, now) = (
                below(known.level, twin.agreed[place]),
                below(known.level, *new),
            );
            if was != now {
                gone.extend(was.and_then(|at| self.map.page(at)));
            }
            let entry = &table[place];
            let mut now = entry.load(Ordering::Acquire);
            loop {
                // A mark set here stays with the memory it is about.
                let same = now & new & PRESENT != 0 && (now ^ new) & FRAME == 0;
                let stays = match (same, new & WRITABLE != 0) {
                    (true, true) => MARKS,
                    (true, false) => USED,
                    _ => 0,
                };
                let kept = new | (now & stays);
                match entry.compare_exchange(now, kept, Ordering::AcqRel, Ordering::Acquire) {
                    Ok(_) => {
                        if (now ^ twin.agreed[place]) & !MARKS != 0 {
                            self.crossed += 1;
                        }
                        twin.agreed[place] = kept;
                        break;
                    }
                    Err(other) => now = other,
                }
            }
        }
        for page in gone {
            self.forget(page);
        }
        self.learn(
            page,
            &known,
            entries
                .iter()
                .map(|(at, new)| (usize::from(*at) % ENTRIES, *new)),
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A memory of `pages` pages at the machine's address 0.
    fn memory(pages: usize) -> Map {
        #[repr(align(4096))]
        struct Page {
            _entries: [AtomicU64; ENTRIES],
        }
        let made: Vec<Page> = (0..pages)
            .map(|_| Page {
                _entries: std::array::from_fn(|_| AtomicU64::new(0)),
            })
            .collect();
        let here = made.leak().as_ptr().expose_provenance();
        Map(vec![Stretch {
            at: 0,
            size: (pages as u64) << 12,
            offset: 0,
            here,
        }])
    }

    fn set(map: &Map, page: u64, at: usize, value: u64) {
        map.table(page).expect("a table")[at].store(value, Ordering::Release);
    }

    fn get(map: &Map, page: u64, at: usize) -> u64 {
        map.table(page).expect("a table")[at].load(Ordering::Acquire)
    }

    /// Two halves: a program's top at page 12, with the kernel's tables one
    /// under the other at 2, 3 and 4.
    fn halves() -> (Map, Twins, Map, Twins) {
        let build = || {
            let map = memory(16);
            set(&map, 12, 511, 2 << 12 | 3);
            set(&map, 12, 5, 9 << 12 | 7);
            set(&map, 2, 0, 3 << 12 | 3);
            set(&map, 3, 7, 4 << 12 | 3);
            set(&map, 3, 8, 0x20_0000 | LEAF | 3);
            set(&map, 4, 1, 0x5000 | 3);
            map
        };
        let (a, b) = (build(), build());
        let (tops, tables) = kernel_tables(&a, 12 << 12, 4);
        let twins = |map: &Map| Twins::new(map.clone(), tops, tables.clone());
        let (ta, tb) = (twins(&a), twins(&b));
        (a, ta, b, tb)
    }

    fn twin(of: &mut Twins, with: &mut Twins, page: u64) {
        let hot = (0..HOT).filter(|_| of.is_hot(page)).count();
        assert_eq!(hot, 1, "hot at the last ask, not before");
        let (table, entries) = of.twin(page).expect("a table");
        for (at, entry) in entries.iter().enumerate() {
            set(&with.map().clone(), page, at, *entry);
        }
        with.twinned(page, table, &entries);
    }

    fn pass(from: &mut Twins, to: &mut Twins) -> Vec<News> {
        let news = from.news();
        for one in &news {
            match one {
                News::Untwinned(page) => to.untwinned(*page),
                News::Changed(page, entries) => to.changed(*page, entries).expect("a twin"),
            }
        }
        news
    }

    #[test]
    fn only_the_kernels_half_is_found_with_each_level() {
        let (a, ..) = halves();
        let (tops, mut found) = kernel_tables(&a, 12 << 12, 4);
        assert_eq!(tops.expect("a top").levels, 4);
        found.sort_by_key(|(page, _)| *page);
        let table = |level, above| Table {
            level,
            above,
            program: false,
        };
        assert_eq!(
            found,
            [
                (2, table(3, None)),
                (3, table(2, Some(2))),
                (4, table(1, Some(3)))
            ]
        );
    }

    #[test]
    fn a_table_is_a_twin_once_asked_for_often_and_only_under_one() {
        let (_, mut ta, _, mut tb) = halves();
        for _ in 0..10 {
            assert!(!ta.is_hot(3), "the table above is no twin");
            assert!(!ta.is_hot(9), "a table of the user's half");
        }
        twin(&mut ta, &mut tb, 2);
        assert!(ta.is_hot(3));
    }

    #[test]
    fn a_change_is_passed_on_once_and_the_processors_marks_are_not() {
        let (a, mut ta, b, mut tb) = halves();
        twin(&mut ta, &mut tb, 2);
        set(&a, 2, 0, get(&a, 2, 0) | MARKS);
        assert!(ta.news().is_empty());
        set(&a, 2, 9, 6 << 12 | 3);
        assert_eq!(
            pass(&mut ta, &mut tb),
            [News::Changed(2, vec![(9, 6 << 12 | 3)])]
        );
        assert_eq!(get(&b, 2, 9), 6 << 12 | 3);
        assert!(ta.news().is_empty() && tb.news().is_empty());
        assert!(
            tb.tables.contains_key(&6),
            "the new table under it is known there too"
        );
    }

    #[test]
    fn a_mark_set_there_stays_when_the_entry_changes_here() {
        let (a, mut ta, b, mut tb) = halves();
        twin(&mut ta, &mut tb, 2);
        set(&b, 2, 0, get(&b, 2, 0) | MARKS);
        set(&a, 2, 0, get(&a, 2, 0) | 1 << 1 | 1 << 8);
        pass(&mut ta, &mut tb);
        assert_eq!(get(&b, 2, 0) & (MARKS | 1 << 8), MARKS | 1 << 8);
        assert_eq!(tb.crossed, 0);
    }

    #[test]
    fn a_table_taken_out_is_no_twin_before_its_page_can_be_anything_else() {
        let (a, mut ta, _, mut tb) = halves();
        for page in [2, 3, 4] {
            twin(&mut ta, &mut tb, page);
        }
        set(&a, 3, 7, 0);
        let news = pass(&mut ta, &mut tb);
        assert_eq!(news[0], News::Untwinned(4), "said before the change itself");
        assert!(!ta.is_twin(4) && !tb.is_twin(4));
        assert!(ta.is_twin(3) && tb.is_twin(3));
    }

    #[test]
    fn what_both_changed_at_different_places_is_the_same_on_both_after() {
        let (a, mut ta, b, mut tb) = halves();
        twin(&mut ta, &mut tb, 2);
        set(&a, 2, 20, 0x7000 | LEAF | 3);
        set(&b, 2, 21, 0x8000 | LEAF | 3);
        pass(&mut ta, &mut tb);
        pass(&mut tb, &mut ta);
        for map in [&a, &b] {
            assert_eq!(
                (get(map, 2, 20), get(map, 2, 21)),
                (0x7000 | LEAF | 3, 0x8000 | LEAF | 3)
            );
        }
        assert_eq!((ta.crossed, tb.crossed), (0, 0));
    }

    fn bytes(map: &Map, page: u64) -> Box<[u8; 4096]> {
        let mut bytes = Box::new([0; 4096]);
        for at in 0..ENTRIES {
            bytes[at * 8..at * 8 + 8].copy_from_slice(&get(map, page, at).to_le_bytes());
        }
        bytes
    }

    /// The program's side too: entry 5 of its top names 9, and under it are 10
    /// and 11.
    fn program() -> (Map, Twins, Map, Twins) {
        let (a, mut ta, b, mut tb) = halves();
        for map in [&a, &b] {
            set(map, 9, 0, 10 << 12 | 7);
            set(map, 10, 0, 11 << 12 | 7);
            set(map, 11, 0, 0x5000 | 7);
            set(map, 11, 1, 0x6000 | 5);
        }
        ta.seen(12, &bytes(&a, 12));
        for page in [12, 9, 10, 11] {
            twin(&mut ta, &mut tb, page);
        }
        (a, ta, b, tb)
    }

    #[test]
    fn a_programs_top_is_known_by_the_kernels_half_every_top_has() {
        let (a, mut ta, ..) = halves();
        ta.seen(9, &bytes(&a, 9));
        ta.seen(12, &bytes(&a, 12));
        let hot = |of: &mut Twins, page| (0..HOT).any(|_| of.is_hot(page));
        assert!(!hot(&mut ta, 9) && hot(&mut ta, 12));
        set(&a, 12, 5, 0);
        assert!(ta.twin(12).is_none(), "no program has an empty half");
    }

    #[test]
    fn the_kernels_own_top_is_one_though_no_program_has_it() {
        let a = memory(16);
        // The last entry names the table in page 8; the own top is two before.
        for (page, user) in [(6, 0), (2, 0), (3, 9 << 12 | 7)] {
            set(&a, page, 511, 8 << 12 | 3);
            set(&a, page, 7, user);
        }
        let (tops, tables) = kernel_tables(&a, 6 << 12, 4);
        let mut twins = Twins::new(a.clone(), tops, tables);
        for page in [6, 2, 3] {
            twins.seen(page, &bytes(&a, page));
        }
        let known = |page| twins.tables.contains_key(&page);
        assert_eq!((known(6), known(2), known(3)), (true, false, true));
    }

    #[test]
    fn what_a_program_may_write_is_marked_written_before_the_other_half_has_it() {
        let (a, mut ta, b, mut tb) = program();
        assert_eq!(get(&a, 11, 0) & WRITTEN, WRITTEN);
        assert_eq!(get(&b, 11, 0) & WRITTEN, WRITTEN);
        assert_eq!(
            get(&b, 11, 1) & WRITTEN,
            0,
            "read only: written and not writable means another thing"
        );
        // The kernel makes it clean and leaves it writable (MADV_FREE).
        set(&a, 11, 0, 0x5000 | 7);
        set(&a, 11, 2, 0x7000 | 7);
        pass(&mut ta, &mut tb);
        for map in [&a, &b] {
            assert_eq!(get(map, 11, 0) & WRITTEN, WRITTEN);
            assert_eq!(get(map, 11, 2) & WRITTEN, WRITTEN);
        }
    }

    #[test]
    fn a_program_that_ends_takes_its_tables_with_it_and_the_page_may_hold_anything() {
        let (a, mut ta, _, mut tb) = program();
        // It ends, and its top's page is used for something else at once: what
        // is left there of the kernel's half still looks like a top's.
        set(&a, 12, 5, 0x1234_5678_9abc_def1);
        set(&a, 9, 3, 0xffff_ffff_ffff_ffff);
        let news = pass(&mut ta, &mut tb);
        assert!(
            news.iter().all(|news| matches!(news, News::Untwinned(_))),
            "{news:?}"
        );
        for page in [12, 9, 10, 11] {
            assert!(!ta.is_twin(page) && !tb.is_twin(page));
        }
    }

    #[test]
    fn a_program_that_grows_keeps_its_twins() {
        let (a, mut ta, b, mut tb) = program();
        set(&a, 12, 6, 13 << 12 | 7);
        pass(&mut ta, &mut tb);
        assert_eq!(get(&b, 12, 6), 13 << 12 | 7);
        assert!(ta.is_twin(12) && tb.is_twin(11));
    }

    #[test]
    fn a_mark_never_moves_to_other_memory() {
        let (a, mut ta, b, mut tb) = program();
        set(&b, 11, 0, get(&b, 11, 0) | USED);
        set(&a, 11, 0, 0x9000 | 5);
        pass(&mut ta, &mut tb);
        assert_eq!(get(&b, 11, 0), 0x9000 | 5);
    }

    #[test]
    fn a_program_that_lets_go_of_a_part_keeps_the_rest() {
        let (a, mut ta, b, mut tb) = program();
        for map in [&a, &b] {
            set(map, 12, 7, 13 << 12 | 7);
        }
        pass(&mut ta, &mut tb);
        pass(&mut tb, &mut ta);
        // The other half has just set an entry, and has not said so yet.
        set(&b, 11, 9, 0xa000 | 5);
        set(&a, 12, 7, 0);
        pass(&mut ta, &mut tb);
        pass(&mut tb, &mut ta);
        assert!(ta.is_twin(12) && ta.is_twin(11) && tb.is_twin(11));
        assert_eq!(
            get(&a, 11, 9),
            0xa000 | 5,
            "nothing it had not said is lost"
        );
    }

    #[test]
    fn a_table_let_go_of_by_the_other_half_before_it_was_a_twin_is_none_here() {
        let (a, mut ta, b, mut tb) = halves();
        for map in [&a, &b] {
            set(map, 9, 0, 10 << 12 | 7);
        }
        ta.seen(12, &bytes(&a, 12));
        twin(&mut ta, &mut tb, 12);
        twin(&mut ta, &mut tb, 9);
        // 10 is known on both sides and no twin. The other half frees it, and
        // its page is data from now on.
        set(&b, 9, 0, 0);
        assert!(ta.tables.contains_key(&10));
        pass(&mut tb, &mut ta);
        assert!(!ta.tables.contains_key(&10));
        assert!((0..HOT * 2).all(|_| !ta.is_hot(10)));
        // Known from before and never told of: what the table above names now decides.
        ta.tables.insert(
            11,
            Table {
                level: 2,
                above: Some(9),
                program: true,
            },
        );
        assert!((0..HOT * 2).all(|_| !ta.is_hot(11)));
    }
}
