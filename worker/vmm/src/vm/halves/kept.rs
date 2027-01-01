//! Nobody sees anything of a far half that home could not go on from without
//! it. So a worker that lends may vanish at any moment, and the machine loses
//! nothing by it, the programs that ran there included.
//!
//! What a far half says that shows what its processors did, a page they wrote, an
//! entry of a table, an access of a device, an interrupt or a processor that
//! leaves, goes out as one message with what home needs ([`Kind::Lot`]), and home
//! acts on it once all of it is there, or not at all:
//!
//! - what each processor there is at, wherever in a program or in the kernel, at
//!   one instant at which all of them are out of the machine (the account);
//! - what every page that the half has alone holds at that instant, if it was
//!   written since the last lot. Home lays it into its own memory, where nothing
//!   can reach it for as long as the page is the other half's;
//!
//! A program that writes more than the line takes is slowed to what it does: the
//! processors that wrote the most of a lot stay out of the machine until the line has
//! taken it. The machine gains nothing by having such a program there, and it is
//! brought home for that ([`super::need`]).
//!
//! Home does not throw away what a page holds as it gives the page. So of each
//! page that is elsewhere it has what the page held at the last lot, or as home
//! gave it if that was later.
//!
//! When a half is lost ([`lost`]), its processors go on at home from the last
//! account, and the pages that it had are home's as they lie there. That is
//! right since nobody has seen anything of the half since: the machine goes on as
//! if those processors had been held still for a moment. One that is only cut
//! off and runs on shows nobody anything either, so nothing has to stop it.
//!
//! An access of a device is made once whatever happens. A write is over for the
//! processor before the account is taken, and home makes it because the lot has
//! it. A read the processor makes once more, before anything can interrupt it,
//! and home answers it with what it read the first time.

use std::collections::{HashMap, HashSet, VecDeque};

use virtax_host_module::{Control, RegionName};

use super::memory::HOME;
use super::pages::Has;
use super::still::Held;
use super::*;

/// How long the processors are given to come out of the machine for a lot. Their
/// waits for pages are cut short, so what is left is a worker that is busy with
/// something else, and that passes. Nothing is said meanwhile, not even that this half
/// is there: if it takes too long, home takes it for gone and goes on from the last
/// lot, and nothing is lost by it. It is longer than that for this reason alone.
const OUT_WITHIN: Duration = Duration::from_secs(1);
/// And for how long at once: whoever waits for them has the line, and one of them may
/// wait for a page that comes over it, which nothing cuts short where KVM itself reads or
/// writes it for the processor. What was said goes with a later lot then. They come out in
/// some microseconds, so this is for a worker that is busy; with fifty milliseconds here
/// both workers stood still that long, some times in a second.
const TRIES_FOR: Duration = Duration::from_millis(2);
/// From when on it is said in the log that a lot was put off for long.
const LONG_OUT: Duration = Duration::from_millis(20);
/// How soon their waits for pages are cut short.
const HURRIES_AFTER: Duration = Duration::from_micros(15);
/// How often they are called again.
const CALLS_EVERY: Duration = Duration::from_micros(200);
/// How long nothing need be said before a lot goes out all the same: as much
/// of what programs compute is done once more when the half is lost.
const EVERY: Duration = Duration::from_millis(50);
/// A lot that takes long is not followed as soon by another that nobody asked for: this
/// many times as long after it, and after so long at the latest. What the programs there
/// did since the last is done once more if the half is lost, and that is all it costs.
const SELDOMER: u32 = 30;
const SELDOM: Duration = Duration::from_millis(500);
/// After a lot, for so many times as long as it took, what home asks for is left: it is
/// answered with the next one then, and the processors here have the most of the time to
/// themselves whatever a lot costs. One that costs next to nothing is followed at once.
const QUIET: u32 = 2;
const LONGEST_QUIET: Duration = Duration::from_millis(10);
/// How soon after one that home cannot go on from another is tried.
const SOON: Duration = Duration::from_millis(1);
/// How many pages are looked at for each lot rather than protected: 128 MiB. The processors
/// wait for it, and so does whoever asked for a page: with twice as many a lot took 80 ms.
/// The lender has a second copy of each, as home was told it. With more than that all are
/// protected.
const LOOKED_AT: usize = 32_768;
/// So many pages are worth a thread of their own to compare them, or to say what changed:
/// all processors of the machine wait for it, and leave the worker's to these meanwhile.
const WORTH_A_THREAD: usize = if cfg!(test) { 4 } else { 192 };
/// What the next write to a page costs that is protected, a fault of the machine's and of
/// this worker's, while that has not been measured here ([`super::faults`]).
const FAULT: Duration = Duration::from_micros(30);
/// How the host module says that nothing has used a page yet since it came.
const UNUSED: u32 = 8;
/// How often it is looked how much was written, and from how much on the next lot
/// goes at once: until it has gone nobody can be told anything.
pub(super) const LOOKS_EVERY: Duration = Duration::from_millis(5);
const MOST_AT_ONCE: u64 = 8 << 20;
/// From how many pages in a lot on it is asked who wrote them.
const MUCH: usize = 256;
/// How soon one that is slowed looks again.
const PAYS_FOR: Duration = Duration::from_micros(300);
/// Of how many pages it is remembered what home was told.
const REMEMBERED: usize = if cfg!(test) {
    40
} else {
    LOOKED_AT + LOOKED_AT / 4
};
/// With this much on its way none here goes in, whoever wrote it and whoever waits
/// for it: the line takes that without any of them.
const TOO_MUCH: usize = 64 << 20;
/// The largest lot.
const MOST_LOT: u32 = 1 << 30;
/// Those that wrote much go on once no more than this is on its way still.
const ROOM: usize = 4 << 20;
/// From how much on that waits for the line those are slowed too that have the kernel
/// write for them.
const MOST_WAITS: usize = 16 << 20;

/// What a far half has for its lots.
pub(super) struct Keeper {
    control: Control,
    region: RegionName,
    size: virtax_machine::Bytes,
    /// Each processor of the machine, on a descriptor of its own: it is read by
    /// whoever makes a lot, while its thread waits outside of the machine.
    vcpus: Vec<Option<VcpuFd>>,
    /// What home was told of each that the last account named.
    told: Mutex<Vec<Option<saved::Processor>>>,
    last: Mutex<Last>,
    /// Which of the pages that were written stay open ([`marks`]); and whether the host
    /// module is one that cannot protect some of them alone. Then this is how long it
    /// took to look at pages in vain, since all were protected last.
    marks: Mutex<marks::Marks>,
    all_or_none: AtomicBool,
    in_vain: Mutex<Duration>,
    /// The processors that wrote the most of the last lot, if that was much.
    writers: Mutex<Vec<usize>>,
    looked: Mutex<Instant>,
    /// How many pages stayed marked as written after the last lot, though home has
    /// been told of them.
    marked: std::sync::atomic::AtomicU64,
    /// What was written is not known any more, as the host module failed.
    broken: AtomicBool,
}

struct Last {
    at: Instant,
    /// How long the processors here were held out for it.
    took: Duration,
    /// Home could go on from it.
    good: bool,
    /// How often each processor had slept by then, and whether it did.
    slept: Vec<(u64, bool)>,
}

impl Keeper {
    /// Whether home could not go on without this half any more: something that it
    /// would need for that could not be told it.
    pub fn is_broken(&self) -> bool {
        self.broken.load(Ordering::Acquire)
    }

    /// `control` tells what was written of the region, which has this `size`.
    pub fn new(
        control: Control,
        (region, size): (RegionName, virtax_machine::Bytes),
        vcpus: Vec<Option<VcpuFd>>,
    ) -> Self {
        Self {
            control,
            region,
            size,
            told: Mutex::new(vcpus.iter().map(|_| None).collect()),
            last: Mutex::new(Last {
                at: Instant::now(),
                took: Duration::ZERO,
                good: true,
                slept: Vec::new(),
            }),
            vcpus,
            marks: Mutex::default(),
            all_or_none: AtomicBool::new(false),
            in_vain: Mutex::default(),
            writers: Mutex::default(),
            looked: Mutex::new(Instant::now()),
            marked: std::sync::atomic::AtomicU64::new(0),
            broken: AtomicBool::new(false),
        }
    }

    /// Whether so much was written since the last lot that the next one is to go now.
    /// Looked at now and then.
    fn is_much(&self) -> bool {
        let mut looked = lock(&self.looked);
        if looked.elapsed() < LOOKS_EVERY {
            return false;
        }
        *looked = Instant::now();
        let written = self.control.looks_written(&self.region, LOOKED_AT);
        written.is_ok_and(|written| {
            written.is_ok_and(|written| {
                let bytes: u64 = written.runs.iter().map(|run| run.size.0).sum();
                let before = self.marked.load(Ordering::Relaxed) * wire::PAGE as u64;
                bytes.saturating_sub(before) >= MOST_AT_ONCE || written.next.is_some()
            })
        })
    }

    /// The pages `written` were looked at and those `alone` differed, while no processor
    /// here is in the machine: those that did not for long are protected.
    fn protects_some(&self, written: &[u64], alone: &[u64], fault: Duration) -> anyhow::Result<()> {
        if self.all_or_none.load(Ordering::Relaxed) || self.marked.load(Ordering::Relaxed) == 0 {
            return Ok(());
        }
        let mut differ = alone.iter().copied().peekable();
        let pages = written
            .iter()
            .map(|page| (*page, differ.next_if_eq(page).is_some()));
        let cold = lock(&self.marks).looked(pages, fault);
        for pages in cold {
            let done = self
                .control
                .protects(&self.region, pages.start, pages.end)?
                .map_err(|failed| anyhow::anyhow!("{failed:?}"))?;
            if !done {
                self.all_or_none.store(true, Ordering::Relaxed);
                break;
            }
        }
        Ok(())
    }

    /// The pages that may have been written since the last lot.
    ///
    /// To be told of the next write to a page costs a protect now and a fault
    /// then, and what is written is written again and again, most often. So the
    /// pages are left as they are, and each is looked at for every lot whether it
    /// is as home was told ([`Told`]). Only once there are many, or that has
    /// taken as long in vain as the faults would, all are protected, and it
    /// begins anew. That is done before they are named here, so that a write
    /// after it is told of the next time.
    fn written(&self, fault: Duration) -> anyhow::Result<Vec<u64>> {
        const PAGE: u64 = wire::PAGE as u64;
        let failed = |error| anyhow::anyhow!("{error:?}");
        let few = self
            .control
            .looks_written(&self.region, LOOKED_AT)?
            .map_err(failed)?;
        let many: u64 = few.runs.iter().map(|run| run.size.0 / PAGE).sum();
        let is_worth_it = !self.all_or_none.load(Ordering::Relaxed)
            || *lock(&self.in_vain) < fault.mul_f64(many as f64);
        let runs = match is_worth_it && few.next.is_none() && many <= LOOKED_AT as u64 {
            true => {
                self.marked.store(many, Ordering::Relaxed);
                few.runs
            }
            false => {
                self.marked.store(0, Ordering::Relaxed);
                *lock(&self.in_vain) = Duration::ZERO;
                self.control
                    .written(&self.region, self.size)?
                    .map_err(failed)?
            }
        };
        Ok(runs
            .iter()
            .flat_map(|run| run.from.0 / PAGE..(run.from.0 + run.size.0) / PAGE)
            .collect())
    }
}

/// On the far side: what home was told that some pages hold, or told this half,
/// those that were here alone ever since.
#[derive(Default)]
pub struct Told {
    pages: HashMap<u64, Box<Knows>>,
    /// All of them were forgotten since home was told of one.
    forgot: bool,
    /// Those that came since the last lot. A fault may wait for such a page
    /// still, and it is lent to nobody before that has used it: so it is not to
    /// be touched here before.
    came: std::collections::HashSet<u64>,
}

struct Knows {
    holds: parts::Words,
    /// Home has it at hand, as these words are.
    at_hand: bool,
}

impl Default for Knows {
    fn default() -> Self {
        Self {
            holds: [0; parts::WORDS],
            at_hand: false,
        }
    }
}

impl Told {
    /// The page goes to another half: what it holds is not this one's to know.
    pub fn leaves(&mut self, page: u64) {
        self.pages.remove(&page);
        self.came.remove(&page);
    }

    /// The page has come with these bytes, to be written here.
    pub fn comes(&mut self, page: u64, holds: &PageBuffer) {
        self.came.insert(page);
        let words = holds
            .0
            .as_chunks()
            .0
            .iter()
            .map(|word| u64::from_ne_bytes(*word));
        let told = self.of(page);
        told.at_hand = false;
        told.holds
            .iter_mut()
            .zip(words)
            .for_each(|(told, word)| *told = word);
    }

    /// Whether these bytes of the page are what home was told.
    pub fn has(&self, page: u64, holds: &PageBuffer) -> bool {
        let words = holds
            .0
            .as_chunks()
            .0
            .iter()
            .map(|word| u64::from_ne_bytes(*word));
        let told = self.pages.get(&page);
        told.is_some_and(|told| told.holds.iter().copied().eq(words))
    }

    /// Those of the pages that do not hold what home was told, in their order: found by
    /// as many threads as this host has processors, for those of the machine wait for it
    /// and most of the time goes into reading the memory.
    fn differ(&self, pages: &[(u64, &parts::Shared)], cpus: usize) -> Vec<u64> {
        let of = |some: &[(u64, &parts::Shared)]| -> Vec<u64> {
            some.iter()
                .filter(|(page, holds)| !self.is_so(*page, holds))
                .map(|(page, _)| *page)
                .collect()
        };
        let each = pages.len().div_ceil(cpus.max(1)).max(WORTH_A_THREAD);
        let mut chunks = pages.chunks(each);
        let first = chunks.next().unwrap_or(&[]);
        std::thread::scope(|threads| {
            let others: Vec<_> = chunks
                .map(|some| {
                    let thread = std::thread::Builder::new();
                    (some, thread.spawn_scoped(threads, move || of(some)))
                })
                .collect();
            let mut all = of(first);
            for (some, other) in others {
                match other.map(std::thread::ScopedJoinHandle::join) {
                    Ok(Ok(differ)) => all.extend(differ),
                    // It is not known of any: all are said.
                    Ok(Err(_)) => all.extend(some.iter().map(|(page, _)| *page)),
                    // This server makes no more threads.
                    Err(_) => all.extend(of(some)),
                }
            }
            all
        })
    }

    /// Whether the page holds what home was told.
    fn is_so(&self, page: u64, holds: &[AtomicU64; twins::ENTRIES]) -> bool {
        let told = self.pages.get(&page);
        told.is_some_and(|told| twins::is_same(holds, &told.holds))
    }

    fn of(&mut self, page: u64) -> &mut Knows {
        if self.pages.len() >= REMEMBERED && !self.pages.contains_key(&page) {
            self.pages.clear();
            self.forgot = true;
        }
        self.pages.entry(page).or_insert_with(|| Box::default())
    }

    /// Home is told now, behind what is in the lot: of what changed, if it has the page at
    /// hand, or of all of it, and is to have it at hand then.
    fn now(&mut self, page: u64, holds: &[AtomicU64; twins::ENTRIES], lot: &mut Vec<u8>) {
        let _ = self.of(page);
        // None is at hand since they were forgotten, so this one is said whole then.
        let how = match std::mem::take(&mut self.forgot) {
            true => parts::AT_HAND_ALONE,
            false => parts::AT_HAND,
        };
        self.of(page).says(page, how, holds, lot);
    }

    /// The same for all of these, by as many threads as this host has processors, in their
    /// order.
    fn all_now(
        &mut self,
        pages: &[(u64, &parts::Shared)],
        cpus: usize,
        lot: &mut Vec<u8>,
    ) -> anyhow::Result<()> {
        let each = pages.len().div_ceil(cpus.max(1)).max(WORTH_A_THREAD);
        let is_new = |(page, _): &&(u64, &parts::Shared)| !self.pages.contains_key(page);
        let is_full = self.pages.len() + pages.iter().filter(is_new).count() > REMEMBERED;
        if pages.len() <= each || self.forgot || is_full {
            for (page, holds) in pages {
                self.now(*page, holds, lot);
            }
            return Ok(());
        }
        let mut all: Vec<(u64, &parts::Shared, Box<Knows>)> = pages
            .iter()
            .map(|(page, holds)| (*page, *holds, self.pages.remove(page).unwrap_or_default()))
            .collect();
        let of = |some: &mut [(u64, &parts::Shared, Box<Knows>)]| {
            let mut lot = Vec::with_capacity(some.len() * (wire::PAGE + wire::HEAD));
            for (page, holds, knows) in some {
                knows.says(*page, parts::AT_HAND, holds, &mut lot);
            }
            lot
        };
        let said = std::thread::scope(|threads| {
            let mut chunks = all.chunks_mut(each);
            let first = chunks.next().unwrap_or_default();
            let others: Vec<_> = chunks.map(|some| threads.spawn(move || of(some))).collect();
            let mut said = vec![of(first)];
            for other in others {
                said.push(
                    other
                        .join()
                        .map_err(|_| anyhow::anyhow!("a thread of a lot failed"))?,
                );
            }
            anyhow::Ok(said)
        })?;
        lot.reserve(said.iter().map(Vec::len).sum());
        said.iter().for_each(|said| lot.extend_from_slice(said));
        self.pages
            .extend(all.into_iter().map(|(page, _, knows)| (page, knows)));
        Ok(())
    }
}

impl Knows {
    /// Puts into the lot what the page holds now, and remembers it: as [`Told::now`].
    fn says(&mut self, page: u64, how: u32, holds: &parts::Shared, lot: &mut Vec<u8>) {
        let told = self;
        let from = lot.len();
        let head = Head {
            at: page,
            ..Head::new(Kind::Part)
        };
        if told.at_hand {
            wire::put(lot, head, &[]);
            let begins = lot.len();
            if parts::differ(&mut told.holds, holds, lot) {
                let bytes = u32::try_from(lot.len() - begins).unwrap_or(u32::MAX);
                lot.splice(from..begins, Head { bytes, ..head }.encode());
                return;
            }
            lot.truncate(from);
        } else {
            for (told, holds) in told.holds.iter_mut().zip(holds) {
                *told = holds.load(Ordering::Relaxed);
            }
        }
        told.at_hand = true;
        let body: &[u8] = match told.holds.iter().all(|word| *word == 0) {
            true => &[],
            // SAFETY: the words are whole bytes of a page, and live through the call.
            false => unsafe { std::slice::from_raw_parts(told.holds.as_ptr().cast(), wire::PAGE) },
        };
        let head = Head {
            how,
            kind: Kind::Kept,
            ..head
        };
        wire::put(lot, head, body);
    }
}

/// On the far side: how many interrupts came from home. Held while one is passed
/// on, and while a lot is made.
#[derive(Default)]
pub(super) struct Accounts {
    pub interrupts: Mutex<u64>,
}

/// A processor's state on its way from here, and the like: its thread has the
/// lock while it changes the processor outside of the machine.
#[derive(Default)]
pub(super) struct Own {
    /// It has left, and home has not been told what it is at.
    pub leaves: Option<Box<saved::Processor>>,
}

/// What came of a lot that was to go with what was said.
enum Lot<'a> {
    Made(Held<'a>),
    None,
    /// A processor does not come out yet: what was said waits for the next.
    Later,
}

/// What the processors of a far half are at.
enum At {
    Known(Vec<proto::HalvesLeft>),
    /// One is not out of the machine, or its thread is in the middle of something.
    Inside,
    /// One is in a state that nobody else can go on from.
    Unknown,
}

impl Half {
    /// Whether the page holds what home was told of it, as far as a look can tell while
    /// it may be written.
    pub(super) fn is_as_told(&self, talk: &Talk, page: u64) -> anyhow::Result<bool> {
        let holds = self.map.table(page).context("a page of no memory")?;
        Ok(!talk.told.came.contains(&page) && talk.told.is_so(page, holds))
    }

    /// One step: whatever `step` gives up and says, together, and with what
    /// home needs to go on without this half.
    pub(super) fn step<R>(
        &self,
        step: impl FnOnce(&mut Talk) -> anyhow::Result<R>,
    ) -> anyhow::Result<R> {
        let mut talk = self.line.lock();
        let done = step(&mut talk)?;
        self.ends(talk);
        Ok(done)
    }

    pub(super) fn ends(&self, mut talk: std::sync::MutexGuard<'_, Talk>) {
        match self.makes_lot(&mut talk) {
            Lot::Later => return,
            Lot::Made(held) => {
                // They are held out until all that they did is in its place, the tables' last
                // changes too: nothing of what they do from then on is in this lot, or can be
                // ahead of it. To seal and send it takes longer than to make it, and they
                // need not wait for that.
                talk.is_whole();
                self.slows_writers(&talk);
                drop(held);
            }
            Lot::None => {}
        }
        self.line.end(talk);
    }

    fn makes_lot(&self, talk: &mut Talk) -> Lot<'_> {
        let Some(keeper) = self.keeper.get() else {
            return Lot::None;
        };
        // What a half that ends is at may be what ended it: home goes on from before.
        if !talk.ways[HOME].is_there() || self.falling.load(Ordering::Acquire) {
            return Lot::None;
        }
        if talk.ways[HOME].may_show() {
            talk.settle(HOME);
        }
        if !talk.ways[HOME].shows {
            return Lot::None;
        }
        if talk.is_tried(OUT_WITHIN) {
            talk.asks();
            return Lot::Later;
        }
        // What a processor here waits for is asked for now: that tells of nothing, and a lot
        // takes ten times as long as the way there and back.
        talk.asks();
        let began = Instant::now();
        // One that is passed on from here on is counted after this lot, and one
        // that was before is in what the processors are at.
        let interrupts = lock(&self.accounts.interrupts);
        let held = self.still.hold();
        let slept = self.slept();
        let left = match self.are_at(keeper) {
            Ok(At::Known(left)) => Some(left),
            Ok(At::Unknown) => None,
            Ok(At::Inside) if talk.is_put_off(OUT_WITHIN) => {
                // Nothing of it is on its way, so home has all of the lot before, and what
                // is said until the next goes with that one.
                *lock(&keeper.last) = Last {
                    at: Instant::now(),
                    took: began.elapsed(),
                    good: false,
                    slept,
                };
                self.counts.late_lots.fetch_add(1, Ordering::Relaxed);
                return Lot::Later;
            }
            Ok(At::Inside) => None,
            Err(error) => {
                tracing::debug!(%error, "it is not known what the processors here are at");
                None
            }
        };
        if let Some((since, _)) = talk.put_off.take()
            && since.elapsed() > LONG_OUT
        {
            tracing::info!(took = ?since.elapsed(), good = left.is_some(), "the processors here took long to come out for a lot");
        }
        // Nothing changes any more: what did in the tables goes ahead of all.
        talk.settle(HOME);
        let good = left.is_some() && !keeper.broken.load(Ordering::Acquire);
        if !good && talk.ways[HOME].is_silent() {
            // Home goes on from what it was told before, until there is more to
            // say.
            talk.ways[HOME].shows = false;
            *lock(&keeper.last) = Last {
                at: Instant::now(),
                took: began.elapsed(),
                good,
                slept,
            };
            return Lot::None;
        }
        let mut lot = Vec::new();
        if good {
            match self.keeps(keeper, talk, left.as_deref().unwrap_or(&[]), &mut lot) {
                Ok(()) => {}
                Err(error) => {
                    // Some may be marked as told of that were not.
                    keeper.broken.store(true, Ordering::Release);
                    tracing::error!(
                        "home has not all that the machine needs without this half: {error:#}"
                    );
                }
            }
        }
        let good = good && !keeper.broken.load(Ordering::Acquire);
        let account = proto::HalvesAccount {
            left: match good {
                true => self.not_told(keeper, left.unwrap_or_default()),
                false => Vec::new(),
            },
            interrupts: *interrupts,
            unknown: !good,
        };
        wire::put(&mut lot, Head::new(Kind::Account), &account.encode_to_vec());
        talk.ways[HOME].has_lot(lot);
        *lock(&keeper.last) = Last {
            at: Instant::now(),
            took: began.elapsed(),
            good,
            slept,
        };
        talk.quiet = Some(Instant::now() + (began.elapsed() * QUIET).min(LONGEST_QUIET));
        self.counts.lots.fetch_add(1, Ordering::Relaxed);
        self.counts
            .bad_lots
            .fetch_add(u64::from(!good), Ordering::Relaxed);
        let took = u64::try_from(began.elapsed().as_micros()).unwrap_or(u64::MAX);
        self.counts.lots_us.fetch_add(took, Ordering::Relaxed);
        Lot::Made(held)
    }

    /// Which of these processors wrote these pages, more or less: those that are in a
    /// program which may write a good part of them. One that is in the kernel may have
    /// written them for its program, and may hold what others wait for: it is one of
    /// these only if a great deal waits for the line. If it was none of all these, those
    /// that are in a program. One that was kept out all along wrote nothing.
    pub(super) fn writers(
        &self,
        talk: &Talk,
        pages: &[u64],
        left: &[proto::HalvesLeft],
    ) -> anyhow::Result<Vec<usize>> {
        let mut known: HashMap<u64, bool> = HashMap::new();
        let (mut some, mut all, mut kernel) = (Vec::new(), Vec::new(), Vec::new());
        for left in left {
            let state = left.state.as_ref().context("no state")?;
            let was_out = self
                .seat(left.cpu as usize)
                .is_ok_and(|seat| seat.slowed.load(Ordering::Acquire));
            if left.leaves || was_out || arch::slept(state)? {
                continue;
            }
            if arch::was_in_kernel(state)? {
                kernel.push(left.cpu as usize);
                continue;
            }
            let (top, _) = arch::page_tables(state)?;
            let writes = *known.entry(top).or_insert_with(|| {
                let own = self.of_program(talk, top);
                let many = pages.iter().filter(|page| own.has(**page)).count();
                many >= pages.len() / 8
            });
            all.push(left.cpu as usize);
            if writes {
                some.push(left.cpu as usize);
            }
        }
        if some.is_empty() && kernel.is_empty() {
            return Ok(all);
        }
        if talk.ways[HOME].waits() > MOST_WAITS {
            some.append(&mut kernel);
        }
        Ok(some)
    }

    /// Those that wrote much of what has just been said wait until the line has taken
    /// it: whatever they compute meanwhile would only be further from what home has.
    fn slows_writers(&self, talk: &Talk) {
        let Some(keeper) = self.keeper.get() else {
            return;
        };
        let mut writers = std::mem::take(&mut *lock(&keeper.writers));
        let (has_room, waits) = (talk.ways[HOME].has_room(ROOM), talk.ways[HOME].waits());
        if waits > TOO_MUCH {
            writers = (0..self.seats.len()).collect();
        }
        if has_room {
            return;
        }
        for seat in writers.iter().filter_map(|id| self.seat(*id).ok()) {
            seat.slowed.store(true, Ordering::Release);
        }
    }

    /// On the thread of a processor, before it goes into the machine: waits for as
    /// long as it is slowed. One that somebody waits for goes in once for that, and is
    /// slowed still when it comes out: else whoever is asked often is never slowed.
    pub(super) fn pays(&self, seat: &Seat) {
        if !seat.slowed.load(Ordering::Acquire) {
            return;
        }
        let since = Instant::now();
        let is_out = loop {
            let (has_room, waits) = {
                let talk = self.line.lock();
                (talk.ways[HOME].has_room(ROOM), talk.ways[HOME].waits())
            };
            if has_room || self.is_done() || !seat.here.load(Ordering::Acquire) {
                break false;
            }
            if lock(&seat.turn).ask.is_some() {
                break true;
            }
            if waits <= TOO_MUCH && seat.is_called.swap(false, Ordering::AcqRel) {
                break true;
            }
            std::thread::sleep(PAYS_FOR);
        };
        seat.slowed.store(is_out, Ordering::Release);
        let took = u64::try_from(since.elapsed().as_nanos()).unwrap_or(u64::MAX);
        seat.slowed_ns.fetch_add(took, Ordering::Relaxed);
    }

    /// How often each processor has slept and whether it does.
    fn slept(&self) -> Vec<(u64, bool)> {
        let of = |seat: &Seat| {
            let halts = seat.clock.halts.get();
            (
                halts.map_or(0, clock::Halts::count),
                seat.here.load(Ordering::Acquire) && !seat.clock.is_halted(),
            )
        };
        self.seats
            .iter()
            .map(|seat| seat.as_ref().map_or((0, false), of))
            .collect()
    }

    /// On the thread that keeps the time: a lot goes out now and then, if a
    /// processor here has run since the last.
    pub(super) fn keeps_up(&self) -> anyhow::Result<()> {
        let Some(keeper) = self.keeper.get() else {
            return Ok(());
        };
        let last = lock(&keeper.last);
        let mut every = match last.good {
            true => (last.took * SELDOMER).clamp(EVERY, SELDOM),
            false => SOON,
        };
        if last.runs() && last.at.elapsed() < every && keeper.is_much() {
            every = Duration::ZERO;
        }
        if last.at.elapsed() < every || last.good && last.slept == self.slept() && !last.runs() {
            return Ok(());
        }
        drop(last);
        self.step(|talk| {
            talk.ways[HOME].shows = true;
            Ok(())
        })
    }

    /// What each processor whose state home has not been told is at, once none
    /// of them is in the machine.
    fn are_at(&self, keeper: &Keeper) -> anyhow::Result<At> {
        let since = Instant::now();
        if !self.are_out(since) {
            return Ok(At::Inside);
        }
        let mut all = Vec::new();
        for (id, seat) in self.seats.iter().enumerate() {
            let Some(seat) = seat else { continue };
            let own = loop {
                match seat.own_state.try_lock() {
                    Ok(own) => break own,
                    Err(_) if since.elapsed() > TRIES_FOR => return Ok(At::Inside),
                    Err(_) => std::thread::sleep(Duration::from_micros(2)),
                }
            };
            let state = match &own.leaves {
                Some(state) => state.as_ref().clone(),
                None if !seat.here.load(Ordering::Acquire) => continue,
                None => {
                    let vcpu = keeper.vcpus.get(id).and_then(Option::as_ref);
                    let vcpu = vcpu.context("a processor that cannot be read")?;
                    let Some(mut state) = arch::watch_processor(vcpu, &self.host)? else {
                        return Ok(At::Unknown);
                    };
                    self.gives_timer_back(seat, &mut state);
                    lock(&seat.written_for).given(&mut state);
                    if !arch::slept(&state)? {
                        self.is_run(arch::page_tables(&state)?.0 & self.whose);
                    }
                    state
                }
            };
            tracing::trace!(id, at = arch::is_at(&state), "a processor in a lot");
            all.push(proto::HalvesLeft {
                cpu: id as u32,
                state: Some(state),
                reads: seat.reads.load(Ordering::Acquire),
                writes: lock(&seat.writes).iter().cloned().collect(),
                leaves: own.leaves.is_some(),
            });
        }
        Ok(At::Known(all))
    }

    /// Calls the processors here out of the machine, where they are held. Each
    /// has to be seen outside once: from then on it only looks whether it may go
    /// in again, and says for that moment that it is inside.
    fn are_out(&self, since: Instant) -> bool {
        let is_inside =
            |seat: &&Seat| seat.inside.load(Ordering::SeqCst) && seat.here.load(Ordering::Acquire);
        let mut inside: Vec<&Seat> = self.seats.iter().flatten().filter(is_inside).collect();
        let mut called = None;
        let mut hurries = false;
        while !inside.is_empty() && since.elapsed() < TRIES_FOR {
            if called.is_none_or(|called: Instant| called.elapsed() > CALLS_EVERY) {
                inside.iter().for_each(|seat| seat.nudge());
                called = Some(Instant::now());
                if hurries {
                    let _ = self.memory.hurry(true);
                }
            }
            if !hurries && since.elapsed() > HURRIES_AFTER {
                hurries = true;
                let _ = self.memory.hurry(true);
            }
            match since.elapsed() < HURRIES_AFTER {
                true => std::hint::spin_loop(),
                // This thread goes before theirs, and has to leave them the
                // worker's processors to come out on.
                false => std::thread::sleep(Duration::from_micros(3)),
            }
            inside.retain(is_inside);
        }
        if hurries {
            let _ = self.memory.hurry(false);
        }
        for seat in &inside {
            let task = seat.task.load(Ordering::Acquire);
            let at = std::fs::read_to_string(format!("/proc/self/task/{task}/stack"));
            let at = at.unwrap_or_default().lines().take(12).collect::<String>();
            tracing::debug!(task, at, "a processor does not come out");
        }
        inside.is_empty()
    }

    /// Puts into the lot what the pages hold that were written since the last
    /// one and that this half has alone.
    fn keeps(
        &self,
        keeper: &Keeper,
        talk: &mut Talk,
        left: &[proto::HalvesLeft],
        lot: &mut Vec<u8>,
    ) -> anyhow::Result<()> {
        let began = Instant::now();
        let fault = match self.fault_ns.load(Ordering::Relaxed) {
            0 => FAULT,
            measured => Duration::from_nanos(measured),
        };
        let mut written = keeper.written(fault)?;
        let (many, asked) = (written.len(), began.elapsed());
        // What a page holds that was a table until now was never told of.
        written.extend(std::mem::take(&mut talk.untold));
        written.sort_unstable();
        written.dedup();
        let is_alone = |talk: &Talk, page: u64| -> anyhow::Result<bool> {
            Ok(talk.pages.has(page)? == Has::Write && !talk.twins.is_twin(page))
        };
        let mut looked = PageBuffer([0; wire::PAGE]);
        let mut own = Vec::with_capacity(written.len());
        for page in &written {
            let page = *page;
            if !is_alone(talk, page)? {
                continue;
            }
            if talk.told.came.contains(&page) {
                if self.memory.look(page, &mut looked)? & UNUSED != 0 {
                    continue;
                }
                talk.told.came.remove(&page);
            }
            let holds = self.map.table(page).context("a page of no memory")?;
            own.push((page, holds));
        }
        let alone = talk.told.differ(&own, self.cpus);
        keeper.protects_some(&written, &alone, fault)?;
        let differ = alone.len();
        // Those that were tables until now differ too, and were not among the written.
        let in_vain = many.saturating_sub(differ) as f64 / many.max(1) as f64;
        *lock(&keeper.in_vain) += (began.elapsed() - asked).mul_f64(in_vain);
        if differ > MUCH {
            *lock(&keeper.writers) = self.writers(talk, &alone, left)?;
        }
        let mut tells = Vec::with_capacity(differ);
        for page in &alone {
            tells.push((*page, self.map.table(*page).context("a page of no memory")?));
        }
        talk.told.all_now(&tells, self.cpus, lot)?;
        if differ > MUCH {
            tracing::debug!(
                written = many,
                differ,
                bytes = lot.len(),
                ?asked,
                took = ?began.elapsed(),
                "a lot with many pages"
            );
        }
        self.counts
            .kept
            .fetch_add(alone.len() as u64, Ordering::Relaxed);
        Ok(())
    }

    /// Processor `id` is home's to tell of from now on.
    pub(super) fn forgets(&self, id: usize) {
        if let Some(keeper) = self.keeper.get()
            && let Some(told) = lock(&keeper.told).get_mut(id)
        {
            *told = None;
        }
    }

    /// What home does not know of these processors yet.
    fn not_told(&self, keeper: &Keeper, left: Vec<proto::HalvesLeft>) -> Vec<proto::HalvesLeft> {
        let mut told = lock(&keeper.told);
        let mut now: Vec<Option<saved::Processor>> = told.iter().map(|_| None).collect();
        let mut new = Vec::with_capacity(left.len());
        for left in left {
            let Some((state, at)) = left.state.zip(now.get_mut(left.cpu as usize)) else {
                continue;
            };
            let was = told[left.cpu as usize].take();
            let changed = was.as_ref().map(|was| arch::changed(&state, was));
            new.push(proto::HalvesLeft {
                state: Some(changed.unwrap_or_else(|| state.clone())),
                ..left
            });
            *at = Some(state);
        }
        *told = now;
        new
    }
}

impl Last {
    /// Whether a processor was awake at the last lot, and may have run since.
    fn runs(&self) -> bool {
        self.slept.iter().any(|(_, runs)| *runs)
    }
}

/// An access that a processor away made of a device, as home remembers it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Made {
    /// Which of that processor's it was.
    pub number: u64,
    pub port: bool,
    pub at: u64,
    pub read: Vec<u8>,
}

/// At home, what is known of one far half.
#[derive(Default)]
pub struct Known {
    /// What each processor there was at by the last account.
    left: HashMap<u32, proto::HalvesLeft>,
    /// Home could not go on from the last account.
    unknown: bool,
    came: Option<Instant>,
    /// What those were at that went there since and are in no account yet.
    sent: HashMap<u32, saved::Processor>,
    /// The interrupts sent there, each with its number and for which processor,
    /// that may be in nothing home has.
    interrupts: VecDeque<(u64, u32, u8)>,
    interrupts_said: u64,
    /// The last read of a device that each processor there made.
    made: HashMap<u32, Made>,
    /// Those that came home from there with all they are, whether their threads here
    /// have taken that in or not.
    back: HashSet<u32>,
}

/// A processor that goes on at home.
pub struct GoesOn {
    pub state: saved::Processor,
    /// It was in no account yet: it goes on as it was sent.
    pub was_sent: bool,
    /// It was in the middle of reading a device, with what it read if home
    /// had made the access.
    pub reads: Option<Option<Made>>,
    /// It had written to one, and home has yet to make that.
    pub writes: Vec<proto::HalvesWrite>,
}

impl Known {
    pub fn sends(&mut self, cpu: u32, vector: u8) {
        self.interrupts_said += 1;
        self.interrupts
            .push_back((self.interrupts_said, cpu, vector));
    }

    /// The processor goes there, and is this.
    pub fn sent(&mut self, cpu: u32, state: saved::Processor) {
        self.back.remove(&cpu);
        self.sent.insert(cpu, state);
    }

    /// The processor has come back from there: the interrupts that it may not
    /// have had.
    pub fn is_back(&mut self, cpu: u32) -> Vec<u8> {
        self.back.insert(cpu);
        self.sent.remove(&cpu);
        self.left.remove(&cpu);
        let mut may_have_missed = Vec::new();
        self.interrupts.retain(|(_, of, vector)| {
            let is_its = *of == cpu;
            if is_its {
                may_have_missed.push(*vector);
            }
            !is_its
        });
        may_have_missed
    }

    /// Whether the processor has come from there with all it is: it goes on by
    /// itself, whatever becomes of that half.
    pub fn has_come(&self, cpu: usize) -> bool {
        u32::try_from(cpu).is_ok_and(|cpu| self.back.contains(&cpu))
    }

    pub fn made(&mut self, cpu: u32, made: Made) {
        self.made.insert(cpu, made);
    }

    pub fn hears(&mut self, account: proto::HalvesAccount) {
        self.unknown = account.unknown;
        self.came = Some(Instant::now());
        if account.unknown {
            return;
        }
        let mut before = std::mem::take(&mut self.left);
        for now in account.left {
            let state = match (before.remove(&now.cpu), now.state) {
                (Some(before), Some(changed)) => {
                    let mut state = before.state.unwrap_or_default();
                    arch::change(&mut state, changed);
                    Some(state)
                }
                (_, state) => state,
            };
            self.sent.remove(&now.cpu);
            self.left
                .insert(now.cpu, proto::HalvesLeft { state, ..now });
        }
        // What came for one that did not run there then may be with its
        // stand-in there, or wait for it to arrive.
        let ran = |cpu: &u32| self.left.get(cpu).is_some_and(|left| !left.leaves);
        self.interrupts
            .retain(|(number, cpu, _)| *number > account.interrupts || !ran(cpu));
    }

    /// What the processors there run, by the last account: whose tables these are is in the
    /// bits `whose` of where they begin.
    pub fn runs(&self, whose: u64) -> Vec<Runs> {
        let of = |left: &proto::HalvesLeft| {
            let state = left.state.as_ref().filter(|_| !left.leaves)?;
            let (top, levels) = arch::page_tables(state).ok()?;
            Some(Runs {
                cpu: left.cpu as usize,
                top: top & whose,
                levels,
                in_program: arch::was_in_program(state).unwrap_or(false),
            })
        };
        self.left.values().filter_map(of).collect()
    }

    /// Why home cannot go on without that half, whose are these processors.
    pub fn cannot(&self, there: &[usize]) -> Option<String> {
        if self.unknown {
            let ago = self.came.map(|came| came.elapsed()).unwrap_or_default();
            return Some(format!(
                "it is not known what a processor there was at {ago:.0?} ago"
            ));
        }
        let is_known = |cpu: usize| {
            let cpu = cpu as u32;
            self.left.contains_key(&cpu) || self.sent.contains_key(&cpu)
        };
        there
            .iter()
            .find(|cpu| !is_known(**cpu))
            .map(|cpu| format!("nothing is known of processor {cpu}"))
    }

    /// What the processor goes on from.
    pub fn goes_on(&mut self, cpu: u32) -> Option<GoesOn> {
        if let Some(state) = self.sent.remove(&cpu) {
            return Some(GoesOn {
                state,
                was_sent: true,
                reads: None,
                writes: Vec::new(),
            });
        }
        let left = self.left.remove(&cpu)?;
        let made = self.made.remove(&cpu);
        Some(GoesOn {
            state: left.state?,
            was_sent: false,
            writes: left.writes,
            reads: (left.reads != 0).then(|| made.filter(|made| made.number == left.reads)),
        })
    }

    /// Whether the processor could go on from what is known of it with nothing else done
    /// before: no access of a device of it is under way.
    pub fn is_between(&self, cpu: u32) -> Result<(), String> {
        if self.unknown {
            return Err("it is not known what its processors there are at".into());
        }
        if self.sent.contains_key(&cpu) {
            return Ok(());
        }
        match self.left.get(&cpu) {
            None => Err(format!("nothing is known of processor {cpu}")),
            Some(left) if left.leaves => Err(format!("processor {cpu} is on its way")),
            Some(left) if left.reads != 0 || !left.writes.is_empty() => {
                Err(format!("processor {cpu} is at a device"))
            }
            Some(_) => Ok(()),
        }
    }

    /// The same that [`Known::goes_on`] has the processor go on from, and nothing is
    /// taken out.
    pub fn shows(&self, cpu: u32) -> Option<super::point::Away> {
        let sent = self.sent.get(&cpu);
        let left = || self.left.get(&cpu).and_then(|left| left.state.as_ref());
        Some(super::point::Away {
            state: sent.or_else(left)?.clone(),
            was_sent: sent.is_some(),
            missed: self
                .interrupts
                .iter()
                .filter(|(_, of, _)| *of == cpu)
                .map(|(.., vector)| *vector)
                .collect(),
        })
    }

    /// The interrupts that are in nothing home has.
    pub fn interrupts(&mut self) -> Vec<(u32, u8)> {
        std::mem::take(&mut self.interrupts)
            .into_iter()
            .map(|(_, cpu, vector)| (cpu, vector))
            .collect()
    }
}

/// What a processor of another half was last known to run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Runs {
    pub cpu: usize,
    /// Where the tables of its memory begin.
    pub top: u64,
    pub levels: u8,
    /// It was in the program itself, not in the kernel.
    pub in_program: bool,
}

/// Reads a lot to its end.
pub(super) fn lot(from: &mut impl std::io::Read, head: &Head) -> anyhow::Result<Vec<u8>> {
    anyhow::ensure!(head.bytes <= MOST_LOT, "a lot of {} bytes", head.bytes);
    let mut said = vec![0; head.bytes as usize];
    from.read_exact(&mut said)?;
    Ok(said)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn left(cpu: u32, regs: u8) -> proto::HalvesLeft {
        proto::HalvesLeft {
            cpu,
            state: Some(saved::Processor {
                regs: vec![regs],
                ..Default::default()
            }),
            ..Default::default()
        }
    }

    fn account(left: Vec<proto::HalvesLeft>, interrupts: u64) -> proto::HalvesAccount {
        proto::HalvesAccount {
            left,
            interrupts,
            unknown: false,
        }
    }

    #[test]
    fn a_processor_goes_on_from_the_last_account_or_as_it_was_sent() {
        let mut known = Known::default();
        assert!(known.cannot(&[2]).is_some());
        known.sent(2, left(2, 1).state.expect("a state"));
        assert_eq!(known.cannot(&[2]), None);
        known.hears(account(vec![left(3, 5)], 0));
        assert_eq!(known.cannot(&[2, 3]), None, "it is on its way still");
        known.hears(account(vec![left(2, 2), left(3, 6)], 0));
        // Only what changed is said.
        let mut same = left(3, 0);
        same.state = Some(saved::Processor {
            xsave: vec![9],
            ..Default::default()
        });
        known.hears(account(vec![left(2, 3), same], 0));
        let on = known.goes_on(3).expect("known");
        assert_eq!((on.state.regs, on.state.xsave), (vec![6], vec![9]));
        assert!(!on.was_sent);
        known.hears(proto::HalvesAccount {
            unknown: true,
            ..Default::default()
        });
        assert!(known.cannot(&[2]).is_some());
        assert!(known.cannot(&[]).is_some(), "a page may be too new");
        known.hears(account(vec![left(2, 4)], 0));
        assert_eq!(known.goes_on(2).expect("known").state.regs, [4]);
    }

    #[test]
    fn an_interrupt_is_forgotten_once_its_processor_has_it() {
        let mut known = Known::default();
        for (cpu, vector) in [(2, 50), (3, 51), (2, 52)] {
            known.sends(cpu, vector);
        }
        known.hears(account(vec![left(2, 0)], 2));
        // That of processor 3 was heard, and it was not there then, nor is it
        // in what it is at as it leaves.
        let leaves = proto::HalvesLeft {
            leaves: true,
            ..left(3, 0)
        };
        known.hears(account(vec![left(2, 0), leaves], 2));
        assert_eq!(known.is_back(3), [51]);
        assert_eq!(known.interrupts(), [(2, 52)]);
        assert!(known.interrupts().is_empty());
    }

    #[test]
    fn a_read_is_answered_with_what_it_read_and_no_other_is() {
        let made = |number| Made {
            number,
            port: false,
            at: 0xd000_0000,
            read: vec![number as u8],
        };
        let reads = |number| proto::HalvesLeft {
            reads: number,
            ..left(2, 0)
        };
        let mut known = Known::default();
        for (number, last, again) in [
            (1, 1, Some(Some(made(1)))),
            (3, 2, Some(None)),
            (0, 3, None),
        ] {
            known.hears(account(vec![reads(number)], 0));
            known.made(2, made(last));
            let on = known.goes_on(2).expect("known");
            assert_eq!(on.reads, again, "in access {number} after {last}");
        }
    }

    /// It is on its way in its own thread here, which takes in what it is.
    #[test]
    fn a_processor_that_has_come_home_goes_on_by_itself() {
        let mut known = Known::default();
        known.hears(account(vec![left(2, 1), left(3, 1)], 0));
        assert!(!known.has_come(2));
        known.is_back(2);
        assert!(known.has_come(2) && !known.has_come(3));
        assert_eq!(known.cannot(&[3]), None);
        // It goes there again, and comes no more.
        known.sent(2, left(2, 1).state.expect("a state"));
        assert!(!known.has_come(2));
        assert_eq!(known.cannot(&[2, 3]), None);
    }

    #[test]
    fn what_home_knew_stays_through_an_account_it_cannot_go_on_from() {
        let mut known = Known::default();
        known.hears(account(vec![left(2, 1)], 0));
        known.hears(proto::HalvesAccount {
            unknown: true,
            ..Default::default()
        });
        // The next one says only what changed since the last good one.
        let mut changed = left(2, 0);
        changed.state = Some(saved::Processor {
            xsave: vec![9],
            ..Default::default()
        });
        known.hears(account(vec![changed], 0));
        let on = known.goes_on(2).expect("known").state;
        assert_eq!((on.regs, on.xsave), (vec![1], vec![9]));
    }

    #[test]
    fn the_last_interrupt_that_an_account_counts_is_not_sent_again() {
        let mut known = Known::default();
        known.sends(2, 50);
        known.sends(2, 51);
        known.hears(account(vec![left(2, 0)], 1));
        assert_eq!(known.interrupts(), [(2, 51)]);
    }

    /// A far half's pages are written and told of over and over, and more of them than it
    /// remembers; and some go away and come back with something else in them. Whatever is
    /// said of them, in whole or in part, home has each as it is.
    #[test]
    fn what_is_said_of_changed_pages_has_home_know_them_as_they_are() {
        const PAGES: usize = 64;
        let mut state = 7u64;
        let mut some = |of: usize| {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            (state >> 33) as usize % of
        };
        let pages: Vec<[AtomicU64; parts::WORDS]> = (0..PAGES)
            .map(|_| std::array::from_fn(|_| AtomicU64::new(0)))
            .collect();
        let mut home = vec![[0; wire::PAGE]; PAGES];
        let (mut told, mut at_hand) = (Told::default(), parts::AtHand::default());
        let (mut parts_said, mut wholes) = (0, 0);
        for round in 0..3000 {
            // For a while some few are written, and then any.
            let of = if round / 100 % 2 == 0 { 20 } else { PAGES };
            let page = some(of);
            let many = [1, 3, 40, parts::WORDS][some(4)];
            for _ in 0..many {
                pages[page][some(parts::WORDS)].store(some(5) as u64, Ordering::Relaxed);
            }
            if some(30) == 0 {
                told.leaves(page as u64);
                at_hand.leaves(page as u64);
            }
            if told.is_so(page as u64, &pages[page]) {
                continue;
            }
            let mut lot = Vec::new();
            told.now(page as u64, &pages[page], &mut lot);
            let mut from = lot.as_slice();
            let head = wire::receive(&mut from).expect("a word");
            let body = wire::body(&mut from, &head).expect("its body");
            assert!(from.is_empty() && head.at == page as u64);
            if head.kind == Kind::Part {
                parts_said += 1;
                home[page] = at_hand.changes(head.at, &body).expect("at hand").0;
            } else {
                wholes += 1;
                home[page].fill(0);
                home[page][..body.len()].copy_from_slice(&body);
                at_hand.is_whole(head.at, head.how, &PageBuffer(home[page]));
            }
            let is: Vec<u8> = pages[page]
                .iter()
                .flat_map(|word| word.load(Ordering::Relaxed).to_ne_bytes())
                .collect();
            assert!(home[page][..] == is[..], "round {round}, page {page}");
            assert!(
                at_hand.many() <= REMEMBERED,
                "home keeps no more than was said"
            );
        }
        assert!(
            parts_said > 500 && wholes > 500,
            "{parts_said} and {wholes}"
        );
    }

    #[test]
    fn many_threads_say_of_a_lot_what_one_says() {
        const PAGES: usize = 64;
        let mut state = 11u64;
        let mut some = |of: usize| {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            (state >> 33) as usize % of
        };
        let pages: Vec<parts::Shared> = (0..PAGES)
            .map(|_| std::array::from_fn(|_| AtomicU64::new(0)))
            .collect();
        let (mut one, mut many) = (Told::default(), Told::default());
        let mut at_once = 0;
        for round in 0..400 {
            // Few enough to remember all, and then more.
            let of = if round / 50 % 2 == 0 { 30 } else { PAGES };
            for _ in 0..some(200) {
                pages[some(of)][some(parts::WORDS)].store(some(5) as u64, Ordering::Relaxed);
            }
            let from = some(4);
            let written: Vec<_> = (from..of).map(|at| (at as u64, &pages[at])).collect();
            let differ = one.differ(&written, 1);
            assert_eq!(many.differ(&written, 4), differ, "round {round}");
            let tells: Vec<_> = (differ.iter())
                .map(|at| (*at, &pages[*at as usize]))
                .collect();
            at_once += usize::from(tells.len() > WORTH_A_THREAD && !many.forgot);
            let (mut by_one, mut by_many) = (Vec::new(), Vec::new());
            for (page, holds) in &tells {
                one.now(*page, holds, &mut by_one);
            }
            many.all_now(&tells, 4, &mut by_many).expect("a lot");
            assert!(by_one == by_many, "round {round}");
            assert!(one.pages.len() == many.pages.len() && many.pages.len() <= REMEMBERED);
        }
        assert!(at_once > 200, "{at_once} by many threads");
    }

    #[test]
    fn what_home_was_told_of_a_page_is_forgotten_once_it_goes() {
        let mut told = Told::default();
        let holds = PageBuffer([7; wire::PAGE]);
        told.comes(3, &holds);
        assert!(told.has(3, &holds));
        told.leaves(3);
        assert!(!told.has(3, &holds), "another half writes it now");
    }

    #[test]
    fn a_lot_larger_than_any_is_refused_before_it_is_read() {
        let head = Head {
            bytes: MOST_LOT + 1,
            ..Head::new(Kind::Lot)
        };
        let why = lot(&mut [].as_slice(), &head).expect_err("too large");
        assert!(why.to_string().starts_with("a lot of"), "{why}");
    }
}
