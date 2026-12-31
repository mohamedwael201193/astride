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
//! A kernel that guards itself against Meltdown has two tops for each program, side by
//! side: its own, and one that the processor goes by while the program runs, with hardly
//! anything of the kernel in it. Both name the same tables. What is under them is followed
//! by the first; the second is a twin with nothing under it. Not known for one, it went to
//! and fro at every step of a processor's walk, and all processors of the program with it.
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
//!
//! Home keeps a table with any number of far halves. It is one twin for all of
//! them: what one of them or home itself changed is noted for each of the
//! others, and said to it before anything else that is ([`Twins::look`],
//! [`Twins::news`]). So looking for changes takes as long with many far halves
//! as with one.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering, fence};
use std::time::{Duration, Instant};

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
/// The asks for a table to write after which it becomes a twin, and how long
/// after the last one they are forgotten: one that crosses now and then costs
/// less than a twin, which is looked at each time that anything is said.
const HOT: u32 = 3;
const FADES: Duration = Duration::from_secs(1);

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

    /// Where the machine has the page of the memory.
    pub fn at(&self, page: u64) -> Option<u64> {
        let offset = page << 12;
        self.0
            .iter()
            .find(|stretch| offset >= stretch.offset && offset - stretch.offset < stretch.size)
            .map(|stretch| offset - stretch.offset + stretch.at)
    }

    /// Where the machine has the page of the memory, and where this vmm does.
    pub fn both(&self, page: u64) -> Option<(u64, usize)> {
        let offset = page << 12;
        let stretch = self
            .0
            .iter()
            .find(|stretch| offset >= stretch.offset && offset - stretch.offset < stretch.size)?;
        let within = offset - stretch.offset;
        Some((stretch.at + within, stretch.here + within as usize))
    }

    /// The words of 32 bits of a page, which the machine's kernel reads and
    /// writes too.
    pub fn halves(&self, page: u64) -> Option<&[std::sync::atomic::AtomicU32; 2 * ENTRIES]> {
        let words = std::ptr::from_ref(self.table(page)?);
        // SAFETY: the same bytes of a live mapping, as twice as many words of half the size, and read and written
        // atomically alone as well.
        Some(unsafe { &*words.cast() })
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

    /// Sets the byte at the machine's address `at` to 0: as [`Map::word`].
    pub fn clears(&self, at: u64) {
        if let Some(table) = self.page(at).and_then(|page| self.table(page)) {
            let byte = 0xffu64 << (8 * (at % 8));
            table[(at >> 3) as usize % ENTRIES].fetch_and(!byte, Ordering::SeqCst);
        }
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
    pub fn table(&self, page: u64) -> Option<&[AtomicU64; ENTRIES]> {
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
    /// What every second top has there, of a kernel that guards itself against Meltdown.
    pub second: Option<[u64; HALF]>,
}

/// The level that a second top is kept as: nothing is looked for under it.
const SECOND: u8 = 1;
/// The second top of a program lies one page after the first.
const APART: u64 = 1 << 12;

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

    /// As the top of which level `page` is kept with these entries, if it is one.
    fn level_of(&self, map: &Map, page: u64, entries: &[u64; ENTRIES]) -> Option<u8> {
        let is_a_programs = || entries[..HALF].iter().any(|entry| entry & PRESENT != 0);
        if is_half(entries, &self.kernel) {
            let is_so = self.is_kernels_own(map, page) || is_a_programs();
            return is_so.then_some(self.levels);
        }
        let second = self.second.as_ref()?;
        (is_half(entries, second) && is_a_programs()).then_some(SECOND)
    }

    /// The last entry of either kind of top, which few other pages end with.
    fn may_end_with(&self, entry: u64) -> bool {
        let last =
            |half: &[u64; HALF]| half[HALF - 1] != 0 && (entry ^ half[HALF - 1]) & !MARKS == 0;
        last(&self.kernel) || self.second.as_ref().is_some_and(last)
    }

    /// Of where a processor's tables begin, what says whose they are: the same for both tops
    /// of a program.
    pub fn whose(&self) -> u64 {
        match self.second {
            Some(_) => FRAME & !APART,
            None => FRAME,
        }
    }
}

/// Whether the kernel's half of these entries is `half`, the last first: it tells the most.
fn is_half(entries: &[u64; ENTRIES], half: &[u64; HALF]) -> bool {
    let differs = |at: usize| (entries[HALF + at] ^ half[at]) & !MARKS != 0;
    !differs(HALF - 1) && !(0..HALF).any(differs)
}

/// The page of the kernel's own top, whose half is `kernel`, and what the page after it has
/// there: nothing, or what every second top has.
fn kernels_own(map: &Map, kernel: &[u64; HALF], levels: u8) -> Option<[u64; HALF]> {
    let first = below(levels, kernel[HALF - 1]).and_then(|at| map.page(at))?;
    let half = |page: u64| -> Option<[u64; HALF]> {
        let entries = map.table(page)?;
        Some(std::array::from_fn(|at| {
            entries[HALF + at].load(Ordering::Acquire)
        }))
    };
    let is_same = |other: &[u64; HALF]| {
        let mut both = kernel.iter().zip(other);
        both.all(|(one, other)| (one ^ other) & !MARKS == 0)
    };
    let own = (1..=OWN_TOP_WITHIN).filter_map(|before| first.checked_sub(before));
    let own = own.filter(|page| half(*page).as_ref().is_some_and(is_same));
    // A kernel that was built without a guard may have its first table there.
    own.filter(|page| page + 1 < first)
        .find_map(|page| half(page + 1))
}

/// Some of the other halves, a bit for each way to one.
type Ways = u16;

struct Twin {
    page: u64,
    table: Table,
    /// The entries as they were when this half looked last: whatever is not
    /// noted as untold, all who keep the twin have like this.
    agreed: Box<[u64; ENTRIES]>,
    /// The halves that keep it too.
    with: Ways,
}

/// What one other half was not told yet.
#[derive(Default)]
struct Untold {
    /// The pages that are no twins any more.
    ended: Vec<u64>,
    /// The entries that changed, a bit for each.
    changed: BTreeMap<u64, [u64; ENTRIES / 64]>,
}

/// So many tables are kept that changed since somebody asked which did.
const MOVED: usize = 4096;

#[derive(Default)]
pub struct Twins {
    map: Map,
    tops: Option<Tops>,
    tables: HashMap<u64, Table>,
    /// The tables known under each.
    under: HashMap<u64, HashSet<u64>>,
    twins: Vec<Twin>,
    /// Where each twin is among them.
    places: HashMap<u64, usize>,
    asks: HashMap<u64, (u32, Instant)>,
    untold: Vec<Untold>,
    /// The tables of which an entry changed since this was asked last, whoever
    /// changed it, and those that became twins or are none any more.
    moved: HashSet<u64>,
    /// Entries that two halves had changed: the kernel's own locks keep that
    /// from happening, so any is worth a look.
    pub crossed: u64,
}

/// Whether the table is as it was agreed. The machine's processors write it
/// meanwhile: what they do while this looks is found at the next look.
pub fn is_same(entries: &[AtomicU64; ENTRIES], agreed: &[u64; ENTRIES]) -> bool {
    #[cfg(target_arch = "x86_64")]
    if std::arch::is_x86_feature_detected!("avx2") && entries.as_ptr().addr().is_multiple_of(32) {
        // SAFETY: the processor has AVX2, and the entries are aligned to four of them.
        return unsafe { is_same_by_fours(entries, agreed) };
    }
    entries
        .iter()
        .zip(agreed)
        .fold(0, |differ, (entry, agreed)| {
            differ | (entry.load(Ordering::Relaxed) ^ agreed)
        })
        == 0
}

/// As [`is_same`], four entries at a time: every table is looked at each time
/// that anything is said, and most of that time went into it.
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
unsafe fn is_same_by_fours(entries: &[AtomicU64; ENTRIES], agreed: &[u64; ENTRIES]) -> bool {
    use std::arch::x86_64::{
        __m256i, _mm256_load_si256, _mm256_loadu_si256, _mm256_or_si256, _mm256_setzero_si256,
        _mm256_testz_si256, _mm256_xor_si256,
    };
    let mut differ = _mm256_setzero_si256();
    for (some, agreed) in entries
        .as_chunks::<4>()
        .0
        .iter()
        .zip(agreed.as_chunks::<4>().0)
    {
        // SAFETY: both are four words, and the first are aligned, as whoever calls this has seen. These are the
        // machine's words, which its processors write: a load of aligned words finds each of them whole.
        differ = unsafe {
            let now = _mm256_load_si256(some.as_ptr().cast::<__m256i>());
            let was = _mm256_loadu_si256(agreed.as_ptr().cast::<__m256i>());
            _mm256_or_si256(differ, _mm256_xor_si256(now, was))
        };
    }
    _mm256_testz_si256(differ, differ) == 1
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

/// What the kernel's half of the table at `top`, of `levels` levels, holds: read while no
/// processor runs. Whose table it is may end right after, and its page be anything.
///
/// A processor that was in its program goes by the second top of a guarded kernel: what is
/// told is the first one's all the same.
pub fn kernel_half(map: &Map, top: u64, levels: u8) -> Option<[u64; ENTRIES - HALF]> {
    let half = |top: u64| -> Option<[u64; HALF]> {
        let entries = map.table(map.page(top)?)?;
        Some(std::array::from_fn(|at| {
            entries[HALF + at].load(Ordering::Acquire)
        }))
    };
    let top = top & FRAME;
    let first = (top & APART != 0).then(|| half(top & !APART)).flatten();
    first
        .filter(|first| {
            let second = kernels_own(map, first, levels);
            second.is_some_and(|second| second[HALF - 1] & PRESENT != 0)
        })
        .or_else(|| half(top))
}

/// Every table of the kernel's half of the address space, whose top of `levels` levels holds
/// that: read while all of the memory is here.
pub fn kernel_tables(
    map: &Map,
    kernel: Option<[u64; ENTRIES - HALF]>,
    levels: u8,
) -> (Option<Tops>, Vec<(u64, Table)>) {
    let mut found = Vec::new();
    let Some(kernel) = kernel else {
        return (None, found);
    };
    let second = kernels_own(map, &kernel, levels)
        .filter(|second| second.iter().any(|entry| entry & PRESENT != 0));
    let tops = Some(Tops {
        levels,
        kernel,
        second,
    });
    let mut next: Vec<(u64, u8, Option<u64>)> = Vec::new();
    for entry in kernel.into_iter().chain(second.into_iter().flatten()) {
        if let Some(at) = below(levels, entry)
            && let Some(page) = map.page(at)
        {
            next.push((page, levels - 1, None));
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

/// The entry, which was `found` so, as the others are to have it: one of a
/// program that maps memory it may write is marked written, that no half can
/// set the mark without the other. What it may have become since is found at
/// the next look.
fn mark(table: &Table, entry: &AtomicU64, found: u64) -> u64 {
    let maps = table.level == 1 || found & LEAF != 0;
    let is_clean = |entry: u64| entry & (PRESENT | WRITABLE | WRITTEN) == PRESENT | WRITABLE;
    if !table.program || !maps || table.is_top() || !is_clean(found) {
        return found;
    }
    let mut now = found;
    // The processors here walk it and write it meanwhile.
    while is_clean(now) && (now ^ found) & !MARKS == 0 {
        match entry.compare_exchange(now, now | WRITTEN, Ordering::AcqRel, Ordering::Acquire) {
            Ok(_) => break,
            Err(other) => now = other,
        }
    }
    found | WRITTEN
}

/// The way of each bit.
fn each(ways: Ways) -> impl Iterator<Item = usize> {
    (0..Ways::BITS as usize).filter(move |way| ways >> way & 1 == 1)
}

impl Twins {
    /// `ways`: how many other halves this one speaks to.
    pub fn new(
        map: Map,
        tops: Option<Tops>,
        tables: impl IntoIterator<Item = (u64, Table)>,
        ways: usize,
    ) -> Self {
        let mut twins = Self {
            map,
            tops,
            untold: std::iter::repeat_with(Untold::default).take(ways).collect(),
            ..Self::default()
        };
        for (page, table) in tables {
            twins.knows(page, table);
        }
        twins
    }

    /// See [`Tops::whose`].
    pub fn whose(&self) -> u64 {
        self.tops.as_ref().map_or(FRAME, Tops::whose)
    }

    /// How many levels the machine's tables have, once that is known.
    pub fn levels(&self) -> Option<u8> {
        self.tops.as_ref().map(|tops| tops.levels)
    }

    fn at(&self, page: u64) -> Option<usize> {
        self.places.get(&page).copied()
    }

    /// Whether any other half keeps the page as a table too.
    pub fn is_twin(&self, page: u64) -> bool {
        self.places.contains_key(&page)
    }

    /// Whether this one does.
    pub fn is_with(&self, page: u64, way: usize) -> bool {
        self.at(page)
            .is_some_and(|at| self.twins[at].with >> way & 1 == 1)
    }

    /// How many there are.
    pub fn many(&self) -> usize {
        self.twins.len()
    }

    /// What table the page is, by what is known of it.
    pub fn table(&self, page: u64) -> Option<Table> {
        match self.at(page) {
            Some(at) => Some(self.twins[at].table),
            None => self.tables.get(&page).copied(),
        }
    }

    fn knows(&mut self, page: u64, table: Table) {
        self.knows_not(page);
        self.tables.insert(page, table);
        if let Some(above) = table.above {
            self.under.entry(above).or_default().insert(page);
        }
    }

    /// The page is no table that is known: what is under it stays so.
    fn knows_not(&mut self, page: u64) {
        let above = self.tables.remove(&page).and_then(|table| table.above);
        if let Some(above) = above
            && let Some(under) = self.under.get_mut(&above)
        {
            under.remove(&page);
            if under.is_empty() {
                self.under.remove(&above);
            }
        }
    }

    fn put(&mut self, page: u64, table: Table, agreed: Box<[u64; ENTRIES]>, way: usize) {
        self.has_moved(page);
        self.places.insert(page, self.twins.len());
        self.twins.push(Twin {
            page,
            table,
            agreed,
            with: 1 << way,
        });
    }

    /// Nobody asks on a half that tells home nothing: then it is enough to know
    /// that there were many.
    fn has_moved(&mut self, page: u64) {
        if self.moved.len() < MOVED {
            self.moved.insert(page);
        }
    }

    /// The tables that changed since this was asked last: none if they were too
    /// many to keep, and any may have.
    pub fn moved(&mut self) -> Option<HashSet<u64>> {
        let moved = std::mem::take(&mut self.moved);
        (moved.len() < MOVED).then_some(moved)
    }

    fn take(&mut self, page: u64) {
        self.has_moved(page);
        let Some(at) = self.places.remove(&page) else {
            return;
        };
        self.twins.swap_remove(at);
        if let Some(moved) = self.twins.get(at) {
            self.places.insert(moved.page, at);
        }
    }

    /// The half at the other end of `way` asks for `page` to write it: whether
    /// both are to have it from now on.
    pub fn is_hot(&mut self, page: u64, way: usize) -> bool {
        let Some(table) = self.tables.get(&page).copied() else {
            return false;
        };
        let now = Instant::now();
        let (asks, last) = self.asks.entry(page).or_insert((0, now));
        if now - std::mem::replace(last, now) > FADES {
            *asks = 0;
        }
        *asks += 1;
        if *asks < HOT {
            return false;
        }
        if !self.is_named(page, &table) {
            // It was let go of while it was no twin: any other page now.
            if table.above.is_some_and(|above| self.is_twin(above)) {
                self.end(page, 0);
            }
            return false;
        }
        table.above.is_none_or(|above| self.is_with(above, way))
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

    /// Whether the table above named it at the last look. What was put there
    /// since is not known to anybody else, and were it taken out again before
    /// the next look, none would find that it ever went.
    pub fn was_named(&self, page: u64, table: &Table) -> bool {
        let Some(above) = table.above else {
            return true;
        };
        let names = |entry: &u64| {
            below(table.level + 1, *entry).and_then(|at| self.map.page(at)) == Some(page)
        };
        self.at(above)
            .is_some_and(|at| self.twins[at].agreed.iter().any(names))
    }

    /// The page was let go of, and with it every table under it: none is known
    /// any more, nor a twin, but with those of `keep`: these say so themselves.
    fn end(&mut self, page: u64, keep: Ways) {
        let mut next = vec![page];
        while let Some(page) = next.pop() {
            if let Some(at) = self.at(page) {
                let twin = &mut self.twins[at];
                for way in each(twin.with & !keep) {
                    self.untold[way].ended.push(page);
                    self.untold[way].changed.remove(&page);
                }
                twin.with &= keep;
                if twin.with == 0 {
                    self.take(page);
                }
            }
            self.knows_not(page);
            self.asks.remove(&page);
            next.extend(self.under.remove(&page).unwrap_or_default());
        }
    }

    /// Whether these are the entries of the top of a program's address space:
    /// it has the kernel's half every top has, and in the program's half at
    /// least one entry, each either nothing at all or a table of the
    /// machine's. A program that ends has every entry taken out before its top
    /// is given back, so whatever is in the page after that was put there
    /// since.
    fn level_of_top(&self, page: u64, entries: &[u64; ENTRIES]) -> Option<u8> {
        const TABLE: u64 = PRESENT | WRITABLE | USER;
        let level = self.tops.as_ref()?.level_of(&self.map, page, entries)?;
        let are_tables = entries[..HALF].iter().all(|entry| {
            *entry == 0
                || (entry & !(FRAME | MARKS | NOT_RUN) == TABLE
                    && self.map.page(entry & FRAME).is_some())
        });
        are_tables.then_some(level)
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
        if !tops.may_end_with(entry(ENTRIES - 1)) {
            // No top now, whatever it was.
            if self.tables.get(&page).is_some_and(Table::is_top) {
                self.knows_not(page);
                self.asks.remove(&page);
            }
            return;
        }
        if self.tables.contains_key(&page) {
            return;
        }
        if let Some(level) = self.level_of_top(page, &std::array::from_fn(entry)) {
            let top = Table {
                level,
                above: None,
                program: true,
            };
            self.knows(page, top);
        }
    }

    /// Makes the table in `page`, which is here and which nothing writes for
    /// now, a twin with the half at the other end of `way`: its entries are
    /// what that one gets. None when it is no table any more.
    pub fn twin(&mut self, page: u64, way: usize) -> Option<(Table, Box<[u64; ENTRIES]>)> {
        if let Some(at) = self.at(page) {
            // What changed since the last look is noted at the next.
            let twin = &mut self.twins[at];
            twin.with |= 1 << way;
            return Some((twin.table, twin.agreed.clone()));
        }
        let table = *self.tables.get(&page)?;
        let entries = self.map.table(page)?;
        let agreed: Box<[u64; ENTRIES]> = Box::new(std::array::from_fn(|at| {
            mark(&table, &entries[at], entries[at].load(Ordering::Acquire))
        }));
        if table.is_top() && self.level_of_top(page, &agreed) != Some(table.level) {
            self.knows_not(page);
            self.asks.remove(&page);
            return None;
        }
        self.learn(page, &table, agreed.iter().copied().enumerate());
        self.put(page, table, agreed.clone(), way);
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
                let table = Table {
                    level: table.level - 1,
                    above: Some(page),
                    program: table.program,
                };
                self.knows(under, table);
            }
        }
    }

    /// The other half has `page` too, as `entries`, which are laid here
    /// already.
    pub fn twinned(&mut self, page: u64, table: Table, entries: &[u64; ENTRIES], way: usize) {
        self.knows(page, table);
        self.learn(page, &table, entries.iter().copied().enumerate());
        self.put(page, table, Box::new(*entries), way);
    }

    /// Notes what changed here since the last look, to be told to each half
    /// that keeps the table: before it hears anything that it could learn of
    /// the change by.
    ///
    /// From the top down: a page whose table above let it go may hold anything
    /// by now, and is not read as a table, let alone written. A table that is
    /// named at another place than before ends, and is known as a table there:
    /// so all that ends does before anything is learned.
    pub fn look(&mut self) {
        // What was written before the pages were given up is found.
        fence(Ordering::SeqCst);
        let map = &self.map;
        let differs = |twin: &&Twin| {
            map.table(twin.page)
                .is_some_and(|entries| !is_same(entries, &twin.agreed))
        };
        let mut order: Vec<(u8, u64)> = self
            .twins
            .iter()
            .filter(differs)
            .map(|twin| (twin.table.level, twin.page))
            .collect();
        order.sort_unstable_by(|one, other| other.cmp(one));
        let mut found = Vec::new();
        for (_, page) in order {
            let changes = self.changes(page);
            if changes.is_empty() {
                continue;
            }
            let Some(at) = self.at(page) else { continue };
            let table = self.twins[at].table;
            let agreed = &self.twins[at].agreed;
            let gone: Vec<u64> = changes
                .iter()
                .filter(|(at, now)| below(table.level, agreed[*at]) != below(table.level, *now))
                .filter_map(|(at, _)| self.map.page(below(table.level, agreed[*at])?))
                .collect();
            if table.is_top() && !self.is_still_top(page, table.level) {
                self.end(page, 0);
                continue;
            }
            if !self.is_named(page, &table) {
                // It was let go of this moment, and by nothing that is said
                // now: at the next look it ends.
                continue;
            }
            for gone in gone {
                self.end(gone, 0);
            }
            self.notes(page, &table, &changes);
            found.push((page, table, changes));
        }
        for (page, table, changes) in found {
            if self.is_twin(page) {
                self.learn(page, &table, changes.into_iter());
            }
        }
    }

    /// The entries of the twin in `page` that differ from what was agreed by
    /// more than what stays where it was set.
    fn changes(&mut self, page: u64) -> Vec<(usize, u64)> {
        let (Some(at), Some(entries)) = (self.at(page), self.map.table(page)) else {
            return Vec::new();
        };
        let twin = &mut self.twins[at];
        let stays = match twin.table.program {
            true => USED,
            false => MARKS,
        };
        let mut changes = Vec::new();
        for (at, (entry, agreed)) in entries.iter().zip(twin.agreed.iter_mut()).enumerate() {
            let now = entry.load(Ordering::Acquire);
            match (now ^ *agreed) & !stays {
                0 => *agreed = now,
                _ => changes.push((at, now)),
            }
        }
        changes
    }

    /// These entries of the twin are as they are from now on, and all who keep
    /// it are to be told.
    fn notes(&mut self, page: u64, table: &Table, changes: &[(usize, u64)]) {
        self.has_moved(page);
        let (Some(at), Some(entries)) = (self.at(page), self.map.table(page)) else {
            return;
        };
        let twin = &mut self.twins[at];
        for (at, now) in changes {
            twin.agreed[*at] = mark(table, &entries[*at], *now);
            for way in each(twin.with) {
                self.untold[way].changed.entry(page).or_default()[at / 64] |= 1 << (at % 64);
            }
        }
    }

    /// Whether the page is the top of a program's address space still, kept as of this level.
    fn is_still_top(&self, page: u64, level: u8) -> bool {
        self.map.table(page).is_some_and(|entries| {
            let entries = std::array::from_fn(|at| entries[at].load(Ordering::Acquire));
            self.level_of_top(page, &entries) == Some(level)
        })
    }

    /// What the half at the other end of `way` is to hear before anything it
    /// could learn of the changes by, as of the last look.
    pub fn news(&mut self, way: usize) -> Vec<News> {
        let untold = std::mem::take(&mut self.untold[way]);
        let changed = untold.changed.into_iter().filter_map(|(page, bits)| {
            let agreed = &self.twins[self.at(page)?].agreed;
            let entries = (0..ENTRIES)
                .filter(|at| bits[at / 64] >> (at % 64) & 1 == 1)
                .map(|at| (at as u16, agreed[at]))
                .collect();
            Some(News::Changed(page, entries))
        });
        untold
            .ended
            .into_iter()
            .map(News::Untwinned)
            .chain(changed)
            .collect()
    }

    /// The half at the other end of `way` says that the page is a twin with it
    /// no more: it is one with nobody then, as nobody's table names it.
    pub fn untwinned(&mut self, page: u64, way: usize) {
        self.parts(page, way);
        self.end(page, 1 << way);
    }

    /// The half at the other end of `way` keeps the table no more: whoever else
    /// does keeps it on.
    pub fn parts(&mut self, page: u64, way: usize) {
        self.untold[way].changed.remove(&page);
        if let Some(at) = self.at(page) {
            self.twins[at].with &= !(1 << way);
            if self.twins[at].with == 0 {
                self.take(page);
            }
        }
    }

    /// There is no half at the other end of `way` any more.
    pub fn loses(&mut self, way: usize) {
        let pages: Vec<u64> = self.places.keys().copied().collect();
        for page in pages {
            self.parts(page, way);
        }
        self.untold[way] = Untold::default();
    }

    /// Sets what the half at the other end of `way` changed in the twin in
    /// `page`: the others are to be told.
    pub fn changed(&mut self, page: u64, entries: &[(u16, u64)], way: usize) -> anyhow::Result<()> {
        let at = self
            .at(page)
            .ok_or_else(|| anyhow::anyhow!("page {page:#x} is no twin"))?;
        self.has_moved(page);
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
            let kept = loop {
                // A mark set here stays with the memory it is about.
                let same = now & new & PRESENT != 0 && (now ^ new) & FRAME == 0;
                let stays = match (same, new & WRITABLE != 0) {
                    (true, true) => MARKS,
                    (true, false) => USED,
                    _ => 0,
                };
                let kept = new | (now & stays);
                match entry.compare_exchange(now, kept, Ordering::AcqRel, Ordering::Acquire) {
                    Ok(_) => break kept,
                    Err(other) => now = other,
                }
            };
            let bit = 1 << (place % 64);
            let untold = self.untold[way].changed.get_mut(&page);
            let crossed = untold.is_some_and(|untold| {
                let was = untold[place / 64];
                untold[place / 64] &= !bit;
                was & bit != 0
            });
            if crossed || (now ^ twin.agreed[place]) & !MARKS != 0 {
                self.crossed += 1;
            }
            twin.agreed[place] = kept;
            for other in each(twin.with & !(1 << way)) {
                self.untold[other].changed.entry(page).or_default()[place / 64] |= bit;
            }
        }
        for gone in gone {
            // It may be named elsewhere by now, as was heard before this.
            if self
                .table(gone)
                .is_some_and(|table| table.above == Some(page))
            {
                self.end(gone, 1 << way);
            }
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
        let (tops, tables) = kernel_tables(&a, kernel_half(&a, 12 << 12, 4), 4);
        let twins = |map: &Map| Twins::new(map.clone(), tops, tables.clone(), 1);
        let (ta, tb) = (twins(&a), twins(&b));
        (a, ta, b, tb)
    }

    /// The program whose tables a processor went by ends as soon as the machine goes on, and
    /// their page is given to something else before they are gone through.
    #[test]
    fn the_kernels_tables_are_those_from_before_the_machine_went_on() {
        let (map, ..) = halves();
        let kernel = kernel_half(&map, 12 << 12, 4);
        let (_, right) = kernel_tables(&map, kernel, 4);
        assert_eq!(right.len(), 3);
        // Data that reads like an entry: it names page 7, which is no table.
        (HALF..ENTRIES).for_each(|at| set(&map, 12, at, 7 << 12 | 3));
        let (tops, tables) = kernel_tables(&map, kernel, 4);
        let pages =
            |tables: &[(u64, Table)]| tables.iter().map(|(page, _)| *page).collect::<Vec<_>>();
        assert_eq!(pages(&tables), pages(&right));
        assert_eq!(tops.expect("tops").kernel[ENTRIES - HALF - 1], 2 << 12 | 3);
    }

    fn twin(of: &mut Twins, with: &mut Twins, page: u64) {
        let hot = (0..HOT).filter(|_| of.is_hot(page, 0)).count();
        assert_eq!(hot, 1, "hot at the last ask, not before");
        let (table, entries) = of.twin(page, 0).expect("a table");
        for (at, entry) in entries.iter().enumerate() {
            set(&with.map.clone(), page, at, *entry);
        }
        with.twinned(page, table, &entries, 0);
    }

    fn says(from: &mut Twins, way: usize) -> Vec<News> {
        from.look();
        from.news(way)
    }

    fn pass(from: &mut Twins, to: &mut Twins) -> Vec<News> {
        let news = says(from, 0);
        for one in &news {
            match one {
                News::Untwinned(page) => to.untwinned(*page, 0),
                News::Changed(page, entries) => to.changed(*page, entries, 0).expect("a twin"),
            }
        }
        news
    }

    #[test]
    fn only_the_kernels_half_is_found_with_each_level() {
        let (a, ..) = halves();
        let (tops, mut found) = kernel_tables(&a, kernel_half(&a, 12 << 12, 4), 4);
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
            assert!(!ta.is_hot(3, 0), "the table above is no twin");
            assert!(!ta.is_hot(9, 0), "a table of the user's half");
        }
        twin(&mut ta, &mut tb, 2);
        assert!(ta.is_hot(3, 0));
    }

    #[test]
    fn whoever_changes_a_table_it_is_known_which_did() {
        let (a, mut ta, _, mut tb) = halves();
        twin(&mut ta, &mut tb, 2);
        let moved = |twins: &mut Twins| {
            let moved = twins.moved().expect("few did");
            let mut moved: Vec<u64> = moved.into_iter().collect();
            moved.sort_unstable();
            moved
        };
        assert_eq!(
            (moved(&mut ta), moved(&mut tb)),
            (vec![2], vec![2]),
            "twins now"
        );
        set(&a, 2, 0, get(&a, 2, 0) | MARKS);
        pass(&mut ta, &mut tb);
        assert!(moved(&mut ta).is_empty() && moved(&mut tb).is_empty());
        set(&a, 2, 9, 6 << 12 | 3);
        pass(&mut ta, &mut tb);
        assert_eq!((moved(&mut ta), moved(&mut tb)), (vec![2], vec![2]));
        (0..MOVED as u64).for_each(|page| ta.has_moved(page));
        assert_eq!(ta.moved(), None, "any may have");
        assert!(moved(&mut ta).is_empty());
    }

    #[test]
    fn a_change_is_passed_on_once_and_the_processors_marks_are_not() {
        let (a, mut ta, b, mut tb) = halves();
        twin(&mut ta, &mut tb, 2);
        set(&a, 2, 0, get(&a, 2, 0) | MARKS);
        assert!(says(&mut ta, 0).is_empty());
        set(&a, 2, 9, 6 << 12 | 3);
        assert_eq!(
            pass(&mut ta, &mut tb),
            [News::Changed(2, vec![(9, 6 << 12 | 3)])]
        );
        assert_eq!(get(&b, 2, 9), 6 << 12 | 3);
        assert!(says(&mut ta, 0).is_empty() && says(&mut tb, 0).is_empty());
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
        let hot = |of: &mut Twins, page| (0..HOT).any(|_| of.is_hot(page, 0));
        assert!(!hot(&mut ta, 9) && hot(&mut ta, 12));
        set(&a, 12, 5, 0);
        assert!(ta.twin(12, 0).is_none(), "no program has an empty half");
    }

    #[test]
    fn the_kernels_own_top_is_one_though_no_program_has_it() {
        let a = memory(16);
        // The last entry names the table in page 8; the own top is two before.
        for (page, user) in [(6, 0), (2, 0), (3, 9 << 12 | 7)] {
            set(&a, page, 511, 8 << 12 | 3);
            set(&a, page, 7, user);
        }
        let (tops, tables) = kernel_tables(&a, kernel_half(&a, 6 << 12, 4), 4);
        let mut twins = Twins::new(a.clone(), tops, tables, 1);
        for page in [6, 2, 3] {
            twins.seen(page, &bytes(&a, page));
        }
        let known = |page| twins.tables.contains_key(&page);
        assert_eq!((known(6), known(2), known(3)), (true, false, true));
    }

    /// The memory of a kernel that guards itself against Meltdown: its own two tops in pages
    /// 6 and 7, right before its first table in 8, and a program's in 12 and 13. The second
    /// ones have one entry of the kernel's half, with a table of their own in 10.
    fn guarded() -> Map {
        let a = memory(16);
        for first in [6, 12] {
            set(&a, first, 511, 8 << 12 | 3);
            set(&a, first, 300, 9 << 12 | 3);
            set(&a, first + 1, 511, 10 << 12 | 3);
        }
        set(&a, 10, 3, 11 << 12 | 3);
        // In the kernel's own of the two the program's memory cannot be run.
        set(&a, 12, 5, 14 << 12 | 7 | NOT_RUN);
        set(&a, 13, 5, 14 << 12 | 7);
        a
    }

    #[test]
    fn both_tops_of_a_program_are_known_where_the_kernel_guards_itself() {
        let a = guarded();
        for (top, found) in [(12, 8), (13, 8), (6, 8), (7, 8)] {
            let half = kernel_half(&a, top << 12, 4).expect("a half");
            assert_eq!(half[HALF - 1], found << 12 | 3, "by the top in {top}");
        }
        let (tops, tables) = kernel_tables(&a, kernel_half(&a, 13 << 12, 4), 4);
        let second = tops.expect("tops").second.expect("a second one");
        assert_eq!((second[HALF - 1], second[0]), (10 << 12 | 3, 0));
        let of_kernel: Vec<u64> = tables.iter().map(|(page, _)| *page).collect();
        for page in [8, 9, 10, 11] {
            assert!(of_kernel.contains(&page), "{page} of {of_kernel:?}");
        }
        let mut twins = Twins::new(a.clone(), tops, tables, 1);
        assert_eq!(twins.whose() & (13 << 12), 12 << 12, "one program");
        for page in [12, 13] {
            twins.seen(page, &bytes(&a, page));
        }
        let first = twins.twin(12, 0).expect("the first is a twin").0;
        let second = twins.twin(13, 0).expect("and the second").0;
        assert_eq!((first.level, second.level), (4, SECOND));
        // What both name is known by the first alone.
        let under = twins.table(14).expect("a table under it");
        assert_eq!((under.level, under.above), (3, Some(12)));
        // It is let go of in both, as the program ends: neither is a top any more.
        set(&a, 13, 5, 0);
        set(&a, 12, 5, 0);
        twins.look();
        let ended = |news: &News| matches!(news, News::Untwinned(12 | 13));
        assert_eq!(twins.news(0).iter().filter(|news| ended(news)).count(), 2);
        assert!(!twins.is_twin(12) && !twins.is_twin(13));
    }

    #[test]
    fn a_change_of_the_second_top_is_told_as_any_other() {
        let build = || {
            let a = guarded();
            let (tops, tables) = kernel_tables(&a, kernel_half(&a, 12 << 12, 4), 4);
            let mut twins = Twins::new(a.clone(), tops, tables, 1);
            for page in [12, 13] {
                twins.seen(page, &bytes(&a, page));
            }
            (a, twins)
        };
        let ((a, mut ta), (b, mut tb)) = (build(), build());
        for page in [12, 13] {
            twin(&mut ta, &mut tb, page);
        }
        for page in [12, 13] {
            set(&a, page, 6, 15 << 12 | 7);
        }
        pass(&mut ta, &mut tb);
        assert_eq!(
            (get(&b, 12, 6), get(&b, 13, 6)),
            (15 << 12 | 7, 15 << 12 | 7)
        );
        assert!(tb.is_twin(13) && ta.is_twin(13));
    }

    #[test]
    fn a_kernel_that_does_not_guard_itself_has_one_top_for_each_program() {
        let a = guarded();
        for page in [7, 13] {
            for at in 0..ENTRIES {
                set(&a, page, at, 0);
            }
        }
        let (tops, _) = kernel_tables(&a, kernel_half(&a, 12 << 12, 4), 4);
        assert!(tops.expect("tops").second.is_none());
        let twins = Twins::new(a.clone(), tops, [], 1);
        assert_eq!(
            twins.whose(),
            FRAME,
            "two pages side by side are two programs"
        );
        // One that was built without has its own top right before its first table.
        for at in [300, 511] {
            set(&a, 7, at, get(&a, 6, at));
            set(&a, 6, at, 0);
        }
        set(&a, 8, 511, 9 << 12 | 3);
        let (tops, _) = kernel_tables(&a, kernel_half(&a, 12 << 12, 4), 4);
        assert!(tops.expect("tops").second.is_none(), "a table is no top");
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
        assert!((0..HOT * 2).all(|_| !ta.is_hot(10, 0)));
        // Known from before and never told of: what the table above names now decides.
        ta.knows(
            11,
            Table {
                level: 2,
                above: Some(9),
                program: true,
            },
        );
        assert!((0..HOT * 2).all(|_| !ta.is_hot(11, 0)));
    }

    /// Home with two far halves, which all keep the table in page 2 and the one
    /// in 3 under it.
    fn star() -> [(Map, Twins); 3] {
        let (home, _, far, one) = halves();
        let (_, _, other, two) = halves();
        let (tops, tables) = kernel_tables(&home, kernel_half(&home, 12 << 12, 4), 4);
        let mut twins = Twins::new(home.clone(), tops, tables, 2);
        let mut fars = [one, two];
        for page in [2, 3] {
            for (way, far) in fars.iter_mut().enumerate() {
                assert!((0..HOT).any(|_| way == 1 || twins.is_hot(page, way)));
                let (table, entries) = twins.twin(page, way).expect("a table");
                far.twinned(page, table, &entries, 0);
            }
        }
        let [one, two] = fars;
        [(home, twins), (far, one), (other, two)]
    }

    /// Home hears a far half, and then tells the others.
    fn heard(home: &mut Twins, way: usize, news: Vec<News>) {
        for one in news {
            match one {
                News::Untwinned(page) => home.untwinned(page, way),
                News::Changed(page, entries) => {
                    home.changed(page, &entries, way).expect("a twin");
                }
            }
        }
    }

    #[test]
    fn what_one_far_half_changed_home_tells_the_other_and_not_the_one() {
        let [(home, mut twins), (a, mut ta), (b, mut tb)] = star();
        set(&a, 3, 20, 0x7000 | LEAF | 3);
        heard(&mut twins, 0, says(&mut ta, 0));
        assert_eq!(get(&home, 3, 20), 0x7000 | LEAF | 3);
        assert!(says(&mut twins, 0).is_empty(), "it knows");
        // Home changes another entry of it: that goes to both.
        set(&home, 3, 21, 0x8000 | LEAF | 3);
        for (way, far) in [(0, &mut ta), (1, &mut tb)] {
            for news in says(&mut twins, way) {
                let News::Changed(page, entries) = news else {
                    panic!("{news:?}");
                };
                assert_eq!(entries.len(), 1 + way);
                far.changed(page, &entries, 0).expect("a twin");
            }
        }
        for map in [&a, &b] {
            assert_eq!(get(map, 3, 20), 0x7000 | LEAF | 3);
            assert_eq!(get(map, 3, 21), 0x8000 | LEAF | 3);
        }
        assert_eq!((twins.crossed, ta.crossed, tb.crossed), (0, 0, 0));
    }

    #[test]
    fn what_one_far_half_let_go_of_is_no_twin_with_the_other_either() {
        let [(_, mut twins), (a, mut ta), (_, mut tb)] = star();
        assert!(twins.is_with(3, 0) && twins.is_with(3, 1));
        set(&a, 2, 0, 0);
        let news = says(&mut ta, 0);
        assert_eq!(news[0], News::Untwinned(3));
        heard(&mut twins, 0, news);
        assert!(!twins.is_twin(3) && twins.is_with(2, 1));
        let told = says(&mut twins, 1);
        assert_eq!(told[0], News::Untwinned(3), "before the change itself");
        heard(&mut tb, 0, told);
        assert!(!tb.is_twin(3) && tb.table(3).is_none());
        assert!(says(&mut twins, 0).is_empty());
    }

    #[test]
    fn a_half_that_is_lost_keeps_no_twin_and_the_others_do() {
        let [(home, mut twins), ..] = star();
        set(&home, 3, 30, 0x9000 | LEAF | 3);
        twins.look();
        twins.loses(0);
        assert!(twins.news(0).is_empty());
        assert!(!twins.is_with(2, 0) && twins.is_with(2, 1));
        assert_eq!(twins.news(1).len(), 1);
    }

    #[test]
    fn a_table_that_moves_is_known_at_its_new_place() {
        // From an entry of a table to one of another, before and after it.
        for (from, to) in [(9, 13), (13, 9)] {
            let (a, mut ta, b, mut tb) = halves();
            for map in [&a, &b] {
                set(map, 12, 6, 13 << 12 | 7);
                set(map, from, 0, 10 << 12 | 7);
                set(map, to, 3, 14 << 12 | 7);
            }
            ta.seen(12, &bytes(&a, 12));
            for page in [12, 9, 13, 10] {
                twin(&mut ta, &mut tb, page);
            }
            set(&a, from, 0, 0);
            set(&a, to, 5, 10 << 12 | 7);
            let news = pass(&mut ta, &mut tb);
            assert_eq!(news[0], News::Untwinned(10));
            for twins in [&ta, &tb] {
                assert!(!twins.is_twin(10));
                let known = twins.table(10).expect("known still");
                assert_eq!((known.level, known.above), (2, Some(to)));
            }
            twin(&mut ta, &mut tb, 10);
        }
    }

    #[test]
    fn a_page_of_text_that_ends_as_a_top_does_is_none() {
        let (a, mut ta, ..) = halves();
        let mut text = bytes(&a, 12);
        text[40..48].copy_from_slice(b"abc and!");
        ta.seen(12, &text);
        assert!(ta.table(12).is_none());
    }

    /// The look for what changed is made each time that anything is said, and
    /// a program that ends takes all of its tables with it at once: neither
    /// may take longer than the other half waits. Printed, as a debug build
    /// says nothing of the time.
    #[test]
    fn many_tables_are_looked_at_and_let_go_of_soon() {
        const TABLES: usize = 20_000;
        let map = memory(TABLES + 100);
        set(&map, 1, 511, 3);
        set(&map, 1, 0, 3 << 12 | 7);
        let uppers = TABLES.div_ceil(ENTRIES);
        for upper in 0..uppers {
            set(&map, 3, upper, ((4 + upper) as u64) << 12 | 7);
        }
        for table in 0..TABLES {
            let page = 4 + uppers + table;
            let at = (4 + table / ENTRIES) as u64;
            set(&map, at, table % ENTRIES, (page as u64) << 12 | 7);
        }
        let (tops, tables) = kernel_tables(&map, kernel_half(&map, 1 << 12, 4), 4);
        let mut twins = Twins::new(map.clone(), tops, tables, 1);
        twins.seen(1, &bytes(&map, 1));
        for page in [1].into_iter().chain(3..(4 + uppers + TABLES) as u64) {
            assert!(twins.twin(page, 0).is_some(), "{page}");
        }
        let took = |twins: &mut Twins| {
            let since = Instant::now();
            twins.look();
            (since.elapsed(), twins.news(0).len())
        };
        let nothing = took(&mut twins);
        set(&map, (4 + uppers) as u64, 7, 0x5000 | 7);
        let one = took(&mut twins);
        set(&map, 1, 0, 0);
        let all = took(&mut twins);
        println!(
            "{TABLES} tables: {nothing:?} with nothing new, {one:?} with one, {all:?} let go of"
        );
        assert_eq!((nothing.1, one.1), (0, 1));
        assert_eq!(all.1, TABLES + uppers + 2);
        assert_eq!(twins.many(), 0);
        assert!(all.0 < Duration::from_secs(3));
    }

    #[test]
    fn what_was_to_be_said_to_a_half_that_is_lost_is_not_kept() {
        let (a, mut ta, _, mut tb) = halves();
        twin(&mut ta, &mut tb, 2);
        twin(&mut ta, &mut tb, 3);
        // The table under it is one no more, and that is to be said.
        set(&a, 2, 0, 0);
        ta.look();
        ta.loses(0);
        assert!(ta.news(0).is_empty());
    }

    #[test]
    fn asks_long_apart_do_not_make_a_table_often_asked_for() {
        let (_, mut ta, ..) = halves();
        for _ in 1..HOT {
            assert!(!ta.is_hot(2, 0));
        }
        std::thread::sleep(FADES + Duration::from_millis(50));
        assert!(!ta.is_hot(2, 0), "the first asks are long ago");
    }
}
