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
//! - which of those pages are left out, as more was written than a lot carries.
//!   They are programs' own, and lost with the half until a later lot has them.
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

use std::collections::{HashMap, VecDeque};

use virtax_host_module::{Control, RegionName};

use super::memory::HOME;
use super::pages::Has;
use super::still::Held;
use super::*;

/// How long the processors are given to come out of the machine for a lot. One
/// that does not may wait for a page that comes only after this lot has gone.
const OUT_WITHIN: Duration = Duration::from_millis(3);
/// How soon their waits for pages are cut short.
const HURRIES_AFTER: Duration = Duration::from_micros(15);
/// How often they are called again.
const CALLS_EVERY: Duration = Duration::from_micros(200);
/// How long nothing need be said before a lot goes out all the same: as much
/// of what programs compute is done once more when the half is lost.
const EVERY: Duration = Duration::from_millis(50);
/// How soon after one that home cannot go on from another is tried.
const SOON: Duration = Duration::from_millis(1);
/// How many pages of programs a lot carries at the most: 8 MiB. When more were
/// written they are left out, and go with later ones as there is room.
const MOST_KEPT: f64 = 2048.0;
/// And how many in a second, when each has to be protected for it: 32 MiB.
const KEPT_PER_S: f64 = 8192.0;
/// How long those that are left out are left out at least, at first and at the
/// most.
const REST: Duration = Duration::from_secs(1);
const LONGEST_REST: Duration = Duration::from_secs(30);
/// How many pages are looked at for each lot rather than protected.
const LOOKED_AT: usize = 256;
/// How the host module says that nothing has used a page yet since it came.
const UNUSED: u32 = 8;
/// Of how many pages it is remembered what home was told.
const REMEMBERED: usize = 4 * LOOKED_AT;
/// How much of a list goes in one message.
const MOST_SAID: usize = 1 << 20;
/// The largest lot.
const MOST_LOT: u32 = 1 << 30;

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
    /// What was written is not known any more, as the host module failed.
    broken: AtomicBool,
}

struct Last {
    at: Instant,
    /// Home could go on from it.
    good: bool,
    /// How often each processor had slept by then, and whether it did.
    slept: Vec<(u64, bool)>,
}

impl Keeper {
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
                good: true,
                slept: Vec::new(),
            }),
            vcpus,
            broken: AtomicBool::new(false),
        }
    }

    /// The pages that may have been written since the last lot.
    ///
    /// To be told of the next write to a page costs a protect now and a fault
    /// then, and what the machine's kernel writes it writes again and again. So
    /// while there are few they are left as they are, and each is looked at for
    /// every lot whether it is as home was told ([`Told`]). Only once there are
    /// many are all protected, and it begins anew. That is done before they are
    /// named here, so that a write after it is told of the next time.
    ///
    /// Whether they were protected is said with them.
    fn written(&self) -> anyhow::Result<(Vec<u64>, bool)> {
        const PAGE: u64 = wire::PAGE as u64;
        let failed = |error| anyhow::anyhow!("{error:?}");
        let few = self
            .control
            .looks_written(&self.region, LOOKED_AT)?
            .map_err(failed)?;
        let many: u64 = few.runs.iter().map(|run| run.size.0 / PAGE).sum();
        let is_few = few.next.is_none() && many <= LOOKED_AT as u64;
        let runs = match is_few {
            true => few.runs,
            false => self
                .control
                .written(&self.region, self.size)?
                .map_err(failed)?,
        };
        let pages = runs
            .iter()
            .flat_map(|run| run.from.0 / PAGE..(run.from.0 + run.size.0) / PAGE)
            .collect();
        Ok((pages, !is_few))
    }
}

/// On the far side: the pages of programs that are left out of the lots, as the
/// programs write more than the line has room for beside all else. What such a
/// program has there is lost with this half.
pub struct Unkept {
    /// By where the tables begin of the program that has them. Nothing looks
    /// whether they are written, which would cost the program a fault for each
    /// page and lot.
    pages: HashMap<u64, Vec<u64>>,
    /// How many pages of programs there is room for now, by when.
    room: f64,
    since: Instant,
    /// When it is tried again whether what was left out fits, and how long after
    /// that once it did not.
    until: Instant,
    rest: Duration,
}

impl Default for Unkept {
    fn default() -> Self {
        let now = Instant::now();
        Self {
            pages: HashMap::new(),
            room: MOST_KEPT,
            since: now,
            until: now,
            rest: REST,
        }
    }
}

impl Unkept {
    /// Whether so many go with this lot.
    fn has_room(&mut self, pages: usize) -> bool {
        let now = Instant::now();
        let more = (now - self.since).as_secs_f64() * KEPT_PER_S;
        self.room = (self.room + more).min(MOST_KEPT);
        self.since = now;
        let has = pages as f64 <= self.room;
        if has {
            self.room -= pages as f64;
        }
        has
    }

    fn extends(&mut self, top: u64, pages: Vec<u64>) {
        let now = Instant::now();
        if self.pages.is_empty() && now > self.until + LONGEST_REST {
            self.rest = REST;
        } else if now >= self.until {
            self.rest = (self.rest * 2).min(LONGEST_REST);
        }
        self.pages.entry(top).or_default().extend(pages);
        self.until = now + self.rest;
    }

    /// Once it is time, some of them are told as written again, and go with
    /// this lot or are left out anew. And at any time each that is its program's
    /// no more: the kernel may have it by now, and write it. `owns` says whether
    /// a program still has a page.
    fn tries_again(
        &mut self,
        memory: &Memory,
        owns: impl Fn(u64) -> Box<dyn Fn(u64) -> bool>,
    ) -> std::io::Result<()> {
        let mut again = Vec::new();
        for (top, pages) in &mut self.pages {
            let owns = owns(*top);
            pages.retain(|page| {
                let is_its = owns(*page);
                if !is_its {
                    again.push(*page);
                }
                is_its
            });
            if Instant::now() >= self.until {
                let many = pages.len().min(MOST_KEPT as usize / 2);
                again.extend(pages.drain(pages.len() - many..));
            }
        }
        self.pages.retain(|_, pages| !pages.is_empty());
        memory.leave(&again, false)
    }
}

/// On the far side: what home was told that some pages hold, or told this half,
/// those that were here alone ever since.
#[derive(Default)]
pub struct Told {
    pages: HashMap<u64, Box<[u64; twins::ENTRIES]>>,
    /// Those that came since the last lot. A fault may wait for such a page
    /// still, and it is lent to nobody before that has used it: so it is not to
    /// be touched here before.
    came: std::collections::HashSet<u64>,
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
        told.iter_mut()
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
        told.is_some_and(|told| told.iter().copied().eq(words))
    }

    /// Whether the page holds what home was told.
    fn is_so(&self, page: u64, holds: &[AtomicU64; twins::ENTRIES]) -> bool {
        let told = self.pages.get(&page);
        told.is_some_and(|told| twins::is_same(holds, told))
    }

    fn of(&mut self, page: u64) -> &mut [u64; twins::ENTRIES] {
        if self.pages.len() >= REMEMBERED && !self.pages.contains_key(&page) {
            self.pages.clear();
        }
        self.pages
            .entry(page)
            .or_insert_with(|| Box::new([0; twins::ENTRIES]))
    }

    /// Home is told now.
    fn now(&mut self, page: u64, holds: &[AtomicU64; twins::ENTRIES]) -> &[u64; twins::ENTRIES] {
        let told = self.of(page);
        for (told, holds) in told.iter_mut().zip(holds) {
            *told = holds.load(Ordering::Relaxed);
        }
        told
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

impl Half {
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
        // They are held out until what they did is on its way.
        let held = self.makes_lot(&mut talk);
        self.line.end(talk);
        drop(held);
    }

    fn makes_lot(&self, talk: &mut Talk) -> Option<Held<'_>> {
        let keeper = self.keeper.get()?;
        if !talk.ways[HOME].is_there() {
            return None;
        }
        if talk.ways[HOME].may_show() {
            talk.settle(HOME);
        }
        if !talk.ways[HOME].shows {
            return None;
        }
        let began = Instant::now();
        // One that is passed on from here on is counted after this lot, and one
        // that was before is in what the processors are at.
        let interrupts = lock(&self.accounts.interrupts);
        let held = self.still.hold();
        let slept = self.slept();
        let left = match self.are_at(keeper) {
            Ok(left) => left,
            Err(error) => {
                tracing::debug!(%error, "it is not known what the processors here are at");
                None
            }
        };
        // Nothing changes any more: what did in the tables goes ahead of all.
        talk.settle(HOME);
        let good = left.is_some() && !keeper.broken.load(Ordering::Acquire);
        if !good && talk.ways[HOME].is_silent() {
            // Home goes on from what it was told before, until there is more to
            // say.
            talk.ways[HOME].shows = false;
            *lock(&keeper.last) = Last {
                at: Instant::now(),
                good,
                slept,
            };
            return None;
        }
        let mut lot = Vec::new();
        if good
            && let Err(error) = self.keeps(keeper, talk, left.as_deref().unwrap_or(&[]), &mut lot)
        {
            // Some may be marked as told of that were not.
            keeper.broken.store(true, Ordering::Release);
            tracing::error!("home has not all that the machine needs without this half: {error:#}");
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
            good,
            slept,
        };
        self.counts.lots.fetch_add(1, Ordering::Relaxed);
        self.counts
            .bad_lots
            .fetch_add(u64::from(!good), Ordering::Relaxed);
        let took = u64::try_from(began.elapsed().as_micros()).unwrap_or(u64::MAX);
        self.counts.lots_us.fetch_add(took, Ordering::Relaxed);
        Some(held)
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
        let every = if last.good { EVERY } else { SOON };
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
    /// of them is in the machine: none when one does not come out.
    fn are_at(&self, keeper: &Keeper) -> anyhow::Result<Option<Vec<proto::HalvesLeft>>> {
        let since = Instant::now();
        if !self.are_out(since) {
            return Ok(None);
        }
        let mut all = Vec::new();
        for (id, seat) in self.seats.iter().enumerate() {
            let Some(seat) = seat else { continue };
            let own = loop {
                match seat.own_state.try_lock() {
                    Ok(own) => break own,
                    Err(_) if since.elapsed() > OUT_WITHIN => return Ok(None),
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
                        return Ok(None);
                    };
                    self.gives_timer_back(seat, &mut state);
                    lock(&seat.written_for).given(&mut state);
                    state
                }
            };
            all.push(proto::HalvesLeft {
                cpu: id as u32,
                state: Some(state),
                reads: seat.reads.load(Ordering::Acquire),
                writes: lock(&seat.writes).iter().cloned().collect(),
                leaves: own.leaves.is_some(),
            });
        }
        Ok(Some(all))
    }

    /// Calls the processors here out of the machine, where they are held.
    fn are_out(&self, since: Instant) -> bool {
        let inside = || {
            let seats = self.seats.iter().flatten();
            seats.filter(|seat| {
                seat.inside.load(Ordering::SeqCst) && seat.here.load(Ordering::Acquire)
            })
        };
        let mut called = None;
        let mut hurries = false;
        while inside().next().is_some() && since.elapsed() < OUT_WITHIN {
            if called.is_none_or(|called: Instant| called.elapsed() > CALLS_EVERY) {
                inside().for_each(Seat::nudge);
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
        }
        if hurries {
            let _ = self.memory.hurry(false);
        }
        inside().next().is_none()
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
        let mut unkept = std::mem::take(&mut talk.unkept);
        unkept.tries_again(&self.memory, |top| {
            let page = self.map.page(top & twins::FRAME);
            let is_one =
                page.is_some_and(|page| talk.is_here(page) && talk.twins.is_still_top(page));
            let own = is_one.then(|| self.of_programs(talk, &[top]));
            Box::new(move |page| own.as_ref().is_some_and(|own| own.has(page)))
        })?;
        talk.unkept = unkept;
        let (mut written, is_much) = keeper.written()?;
        // What a page holds that was a table until now was never told of.
        written.extend(talk.untold.drain());
        written.sort_unstable();
        written.dedup();
        let is_alone = |talk: &Talk, page: u64| -> anyhow::Result<bool> {
            Ok(talk.pages.has(page)? == Has::Write && !talk.twins.is_twin(page))
        };
        let mut looked = PageBuffer([0; wire::PAGE]);
        let mut alone = Vec::with_capacity(written.len());
        for page in written.drain(..) {
            if !is_alone(talk, page)? {
                continue;
            }
            if talk.told.came.contains(&page) {
                if self.memory.look(page, &mut looked)? & UNUSED != 0 {
                    continue;
                }
                talk.told.came.remove(&page);
            }
            // Its bytes are home's already, but for one that was left out.
            let holds = self.map.table(page).context("a page of no memory")?;
            if !talk.told.is_so(page, holds) {
                alone.push(page);
            }
        }
        // What little is written goes with each lot. Of more it is asked whose
        // it is, and how much of that there is room for.
        if is_much {
            for top in lost::tops_of(left)? {
                let program = self.of_programs(talk, &[top]);
                let (own, rest): (Vec<u64>, Vec<u64>) =
                    alone.iter().partition(|page| program.has(**page));
                if talk.unkept.has_room(own.len()) {
                    continue;
                }
                self.memory.leave(&own, true)?;
                let said: Vec<u8> = own.iter().flat_map(|page| page.to_le_bytes()).collect();
                for said in said.chunks(MOST_SAID) {
                    let head = Head {
                        at: top,
                        ..Head::new(Kind::Unkept)
                    };
                    wire::put(lot, head, said);
                }
                own.iter().for_each(|page| talk.told.leaves(*page));
                talk.unkept.extends(top, own);
                alone = rest;
            }
        }
        for page in &alone {
            let holds = self.map.table(*page).context("a page of no memory")?;
            let holds = talk.told.now(*page, holds);
            let head = Head {
                at: *page,
                ..Head::new(Kind::Kept)
            };
            let body: &[u8] = match holds.iter().all(|word| *word == 0) {
                true => &[],
                // SAFETY: the words are whole bytes of a page, and live through the call.
                false => unsafe { std::slice::from_raw_parts(holds.as_ptr().cast(), wire::PAGE) },
            };
            wire::put(lot, head, body);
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
    /// The pages that are there alone and whose bytes home has not, with where
    /// the tables begin of the program that has each.
    unkept: HashMap<u64, u64>,
    /// The last read of a device that each processor there made.
    made: HashMap<u32, Made>,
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
        self.sent.insert(cpu, state);
    }

    /// The processor has come back from there: the interrupts that it may not
    /// have had.
    pub fn is_back(&mut self, cpu: u32) -> Vec<u8> {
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

    pub fn made(&mut self, cpu: u32, made: Made) {
        self.made.insert(cpu, made);
    }

    /// The page's bytes are here from now on, or it is none of that half's.
    pub fn has_kept(&mut self, page: u64) {
        self.unkept.remove(&page);
    }

    pub fn is_unkept(&mut self, top: u64, pages: impl IntoIterator<Item = u64>) {
        self.unkept
            .extend(pages.into_iter().map(|page| (page, top)));
    }

    pub fn unkept(&self) -> &HashMap<u64, u64> {
        &self.unkept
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

    pub fn left(&self) -> impl Iterator<Item = &proto::HalvesLeft> {
        self.left.values()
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

    /// The interrupts that are in nothing home has.
    pub fn interrupts(&mut self) -> Vec<(u32, u8)> {
        std::mem::take(&mut self.interrupts)
            .into_iter()
            .map(|(_, cpu, vector)| (cpu, vector))
            .collect()
    }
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
        assert_eq!(known.cannot(&[]).is_some(), true, "a page may be too new");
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
}
