//! A machine goes on without a worker that is lost while some of its processors
//! run there: as a server does when some of its memory breaks, it loses the
//! programs that used it and nothing else.
//!
//! What only that worker knew is gone. While that is no more than what programs
//! had computed, the kernel of the machine can do without it. So a far half
//! sees to it that it has nothing of the kernel's alone, whenever it can, and
//! gives home an account ([`Half::gives_account`]):
//!
//! - Its processors are held out for a moment. Each has to be between two
//!   instructions of a program, or asleep. If one is in the kernel, it is
//!   tried again a little later.
//! - Every page that it has alone goes back home, but for those that a program
//!   which runs there may write by its page tables.
//! - Each processor's state goes home, and stays there as well.
//!
//! The account holds for as long as no processor there enters the kernel, and
//! home need not be told when one does: whatever enters the kernel first
//! writes to a stack of the kernel's, and that page has to come from home. So
//! home looks through what it has given since, and finds a page of the
//! kernel's among it, or none.
//!
//! When the far half is lost and its account holds ([`Half::contains`]):
//!
//! 1. Interrupts for its processors are kept from here on, behind those that
//!    were sent to them since the account.
//! 2. The machine's guest module kills every program that ran there. What
//!    their threads did since the account is not known, so none may go on.
//! 3. The lost pages that were these programs' alone are empty ones at home
//!    from now on, and the processors go on at home from the account. Before
//!    any of them comes to an instruction of its program the kernel ends it.
//! 4. The lost pages that others have as well, of files and of shared memory,
//!    the module gives up, as the kernel does with memory that broke.
//!
//! Else the machine ends, as it cannot be said what of the kernel is lost.

use std::sync::atomic::AtomicU32;

use super::along::{Seen, programs};
use super::memory::{HOME, Room};
use super::pages::{Has, Page};
use super::*;

/// How long the far half leaves the pages it was given before it looks whether
/// it can give an account, and how long it waits at the most while pages keep
/// coming.
const QUIET: Duration = Duration::from_millis(2);
const AT_LEAST: Duration = Duration::from_millis(50);
/// How soon it is tried again when a processor was in the kernel, at first and
/// at the most.
const AGAIN: Duration = Duration::from_millis(1);
const LATEST_AGAIN: Duration = Duration::from_millis(32);
/// How long the processors are given to say what they are at.
const SAID_WITHIN: Duration = Duration::from_millis(2);
/// How many pages go home in one step, and with the processors held out.
const STEP: usize = 64;
/// How often in a row it is tried, when a great deal is to go home first.
const BULKS: usize = 4;
/// The most pages given since an account that home keeps in mind.
const MOST: usize = 1 << 20;
/// How long the machine's guest module is given for each question.
const ANSWERS_WITHIN: Duration = Duration::from_secs(3);
/// How long the processors are given to be at home.
const HERE_WITHIN: Duration = Duration::from_secs(2);

/// On the far side: when an account was given last, and what is new since.
#[derive(Default)]
pub(super) struct Accounts {
    /// Whether each processor is to say what it is at.
    asked: AtomicBool,
    /// How many interrupts came from home: held while an account is made, that
    /// each one is in it or counted after it.
    pub interrupts: Mutex<u64>,
    /// What changed here that an account tells of, counted.
    pub news: AtomicU64,
}

/// When the far half tries again: kept by the thread that keeps the time.
pub(super) struct Tries {
    given: u64,
    seen: u64,
    changed: Instant,
    last: Instant,
    not_before: Instant,
    again: Duration,
    at_once: bool,
}

impl Tries {
    pub fn new() -> Self {
        let now = Instant::now();
        Self {
            given: 0,
            seen: 0,
            changed: now,
            last: now,
            not_before: now,
            again: AGAIN,
            at_once: false,
        }
    }

    /// There is no need to see whether more comes.
    pub fn at_once(&mut self) {
        let now = Instant::now();
        self.not_before = now;
        self.changed = now - QUIET;
        self.at_once = true;
    }

    /// Whether to try now, when `news` are what changed so far.
    fn is_due(&mut self, news: u64, now: Instant) -> bool {
        if std::mem::take(&mut self.at_once) {
            self.seen = news;
        }
        if news != self.seen {
            (self.seen, self.changed) = (news, now);
        }
        news != self.given
            && now >= self.not_before
            && (now - self.changed >= QUIET || now - self.last >= AT_LEAST)
    }

    /// It was tried: whether an account was given, of what had changed then.
    fn tried(&mut self, given: Option<u64>, now: Instant) {
        self.last = now;
        self.again = match given {
            Some(_) => AGAIN,
            None => (self.again * 2).min(LATEST_AGAIN),
        };
        self.given = given.unwrap_or(self.given);
        self.not_before = now + self.again;
    }
}

/// What a processor on the far side said it is at.
#[derive(Default)]
pub(super) enum Said {
    #[default]
    Nothing,
    InTheKernel,
    At(Box<proto::HalvesLeft>),
}

/// At home, what is known of one far half since its last account.
#[derive(Default)]
pub struct Known {
    account: Option<proto::HalvesAccount>,
    /// When it came.
    came: Option<Instant>,
    /// The pages it was given to write, and the interrupts it was sent, each
    /// with its number: those that it had not heard yet by its last account.
    given: std::collections::VecDeque<(u64, u64)>,
    interrupts: std::collections::VecDeque<(u64, u32, u8)>,
    /// How many of each there were in all.
    pages_said: u64,
    interrupts_said: u64,
}

impl Known {
    /// The page goes there, to be written there.
    pub fn gives(&mut self, page: u64) {
        self.pages_said += 1;
        if self.account.is_none() {
            return;
        }
        self.given.push_back((self.pages_said, page));
        if self.given.len() > MOST {
            // It has not given one for so long that the last one is worth
            // nothing, most likely.
            self.account = None;
            self.given.clear();
        }
    }

    pub fn sends(&mut self, cpu: u32, vector: u8) {
        self.interrupts_said += 1;
        self.interrupts
            .push_back((self.interrupts_said, cpu, vector));
        if self.interrupts.len() > MOST {
            (self.account, self.interrupts) = (None, Default::default());
        }
    }

    pub fn hears(&mut self, account: proto::HalvesAccount) {
        while self
            .given
            .pop_front_if(|(number, _)| *number <= account.given)
            .is_some()
        {}
        while self
            .interrupts
            .pop_front_if(|(number, ..)| *number <= account.interrupts)
            .is_some()
        {}
        // What was given while there was no account to go by was not kept.
        let kept = self
            .given
            .front()
            .map_or(self.pages_said + 1, |(first, _)| *first);
        self.account = (kept <= account.given + 1).then_some(account);
        self.came = Some(Instant::now());
    }
}

/// What the guest module sees to (guest/kernel/c/lost.c), in words of 32 bits
/// from here on in the page that it shares with this vmm.
struct Asks<'a> {
    words: &'a [AtomicU32; 1024],
    /// The processors that are at home: one of them can take an interrupt.
    cpus: Vec<usize>,
}

const LOST_AT: usize = 640 / 4;
const WORDS_AT: usize = LOST_AT + 4;
const WORDS: usize = 40;
const KILLED_AT: usize = WORDS_AT + 2 * WORDS;
const REFUSED_AT: usize = KILLED_AT + 2;
/// Where the module says what it knows, and that it knows of this.
const KNOWS_AT: usize = 96 / 4;
const KNOWS_LOST: u32 = 4;
/// How soon the processors are told again while nothing is answered.
const TELLS_AGAIN: Duration = Duration::from_millis(1);

#[derive(Clone, Copy)]
enum Question {
    /// Kill the programs whose tables begin there.
    Programs = 1,
    /// Say which of these pages others have too.
    Look = 2,
    /// Give those up.
    Pages = 3,
}

impl Asks<'_> {
    fn is_known(&self) -> bool {
        self.words[KNOWS_AT].load(Ordering::Acquire) & KNOWS_LOST != 0
    }

    /// Asks this, in as many parts as it takes, and waits until it is done.
    /// What was written over the words by then.
    fn asks(&self, vm: &VmFd, question: Question, of: &[u64]) -> anyhow::Result<Vec<u64>> {
        let mut answers = Vec::with_capacity(of.len());
        let at = |word: usize| [WORDS_AT + 2 * word, WORDS_AT + 2 * word + 1];
        for some in of.chunks(WORDS) {
            for (word, value) in some.iter().enumerate() {
                let [low, high] = at(word);
                self.words[low].store(*value as u32, Ordering::Relaxed);
                self.words[high].store((*value >> 32) as u32, Ordering::Relaxed);
            }
            self.words[LOST_AT + 2].store(question as u32, Ordering::Relaxed);
            self.words[LOST_AT + 3].store(some.len() as u32, Ordering::Relaxed);
            let asked = self.words[LOST_AT].load(Ordering::Relaxed).wrapping_add(1);
            self.words[LOST_AT].store(asked, Ordering::Release);
            let since = Instant::now();
            let mut told: Option<Instant> = None;
            while self.words[LOST_AT + 1].load(Ordering::Acquire) != asked {
                anyhow::ensure!(
                    since.elapsed() < ANSWERS_WITHIN,
                    "the machine's kernel does not see to what is lost ({})",
                    question as u32
                );
                if told.is_none_or(|told| told.elapsed() > TELLS_AGAIN) {
                    told = Some(Instant::now());
                    for cpu in &self.cpus {
                        vm.signal_msi(message(standin::NMI, *cpu))?;
                    }
                }
                std::thread::sleep(Duration::from_micros(20));
            }
            anyhow::ensure!(
                self.words[REFUSED_AT].load(Ordering::Acquire) == 0,
                "the machine's init ran there"
            );
            answers.extend((0..some.len()).map(|word| {
                let [low, high] = at(word).map(|at| self.words[at].load(Ordering::Relaxed));
                u64::from(low) | u64::from(high) << 32
            }));
        }
        Ok(answers)
    }

    /// How many programs were killed and how many pages given up so far.
    fn done(&self) -> (u32, u32) {
        let word = |at: usize| self.words[at].load(Ordering::Acquire);
        (word(KILLED_AT), word(KILLED_AT + 1))
    }
}

/// These pages, as the guest module is told of them: two words for at most 64
/// that lie together, the first of them with how many follow it, and nothing
/// yet of whether others have them.
fn runs(pages: &[u64]) -> Vec<u64> {
    let mut runs: Vec<u64> = Vec::new();
    for page in pages {
        match runs.last_chunk_mut::<2>() {
            Some([run, _]) if (*run >> 12) + (*run & 63) + 1 == *page && *run & 63 != 63 => {
                *run += 1;
            }
            _ => runs.extend([page << 12, 0]),
        }
    }
    runs
}

/// The pages whose bits are set in such words.
fn marked(runs: &[u64]) -> std::collections::HashSet<u64> {
    let (runs, _) = runs.as_chunks::<2>();
    runs.iter()
        .flat_map(|[run, bits]| {
            let first = run >> 12;
            (0..64).filter_map(move |at| (bits >> at & 1 == 1).then_some(first + at))
        })
        .collect()
}

/// What the machine would lose with a half, and nothing else.
struct Loss {
    /// Its processors.
    there: Vec<usize>,
    /// Where the tables begin of each program that has to end.
    tops: Vec<u64>,
    /// The pages that are gone.
    pages: Vec<u64>,
}

impl Half {
    /// On the thread of a processor of the far half, which is held out: says
    /// what it is at, if that is asked.
    pub(super) fn says_what_it_is_at(&self, id: usize, vcpu: &VcpuFd) {
        let Ok(seat) = self.seat(id) else { return };
        if !self.accounts.asked.load(Ordering::Acquire) {
            return;
        }
        let mut said = lock(&seat.said);
        if !self.accounts.asked.load(Ordering::Acquire) || !matches!(&*said, Said::Nothing) {
            return;
        }
        *said = match arch::account_processor(vcpu, &self.host) {
            Ok(Some((mut state, pending))) => {
                self.gives_timer_back(seat, &mut state);
                lock(&seat.written_for).given(&mut state);
                Said::At(Box::new(proto::HalvesLeft {
                    cpu: id as u32,
                    state: Some(state),
                    pending: pending.into_iter().map(u32::from).collect(),
                }))
            }
            Ok(None) => Said::InTheKernel,
            Err(error) => {
                tracing::debug!(id, %error, "it is not known what a processor is at");
                Said::InTheKernel
            }
        };
    }

    /// On the far side, now and then: gives home an account, if something is
    /// new since the last one and no processor is in the kernel.
    pub(super) fn tries_account(&self, tries: &mut Tries, room: &mut Room) -> anyhow::Result<()> {
        let news = self.accounts.news.load(Ordering::Acquire);
        // A half that is the house of some of the memory has more alone than
        // programs' memory, for good.
        if self.is_housed() || !tries.is_due(news, Instant::now()) {
            return Ok(());
        }
        let began = Instant::now();
        let given = self.gives_account(room)?;
        tracing::trace!(given, news, took = ?began.elapsed(), "an account");
        tries.tried(given.then_some(news), Instant::now());
        Ok(())
    }

    fn gives_account(&self, room: &mut Room) -> anyhow::Result<bool> {
        let seats: Vec<&Seat> = self
            .seats
            .iter()
            .flatten()
            .filter(|seat| seat.here.load(Ordering::Acquire))
            .collect();
        if seats.is_empty()
            || self
                .seats
                .iter()
                .flatten()
                .any(|seat| lock(&seat.turn).arriving)
        {
            return Ok(false);
        }
        // Nothing goes home before it is known what each of them is at: one that
        // is in the kernel would ask for all of it again at once, and so would
        // a program that nobody knew to run here.
        for _ in 0..BULKS {
            let held = self.still.hold();
            let Some(left) = self.are_at(&seats)? else {
                return Ok(false);
            };
            let tops = tops_of(&left)?;
            // From here on each interrupt from home is counted after this account.
            let interrupts = lock(&self.accounts.interrupts);
            let (went, is_given) = self.line.step(|talk| {
                let kept = self.of_programs(talk, &tops);
                let went = self.gives_the_rest(talk, &kept, STEP, room)?;
                if went == STEP {
                    return Ok((went, false));
                }
                let account = proto::HalvesAccount {
                    left,
                    given: talk.ways[HOME].heard_given,
                    interrupts: *interrupts,
                };
                talk.ways[HOME].tell(Head::new(Kind::Account), &account.encode_to_vec());
                self.counts.accounts.fetch_add(1, Ordering::Relaxed);
                Ok((went, true))
            })?;
            drop((interrupts, held));
            if is_given {
                return Ok(true);
            }
            // There is a great deal to go: it goes while they compute on.
            let mut more = went;
            while more == STEP {
                more = self.line.step(|talk| {
                    let kept = self.of_programs(talk, &tops);
                    self.gives_the_rest(talk, &kept, STEP, room)
                })?;
            }
        }
        Ok(false)
    }

    /// What each of these processors is at, which are held out: none when one
    /// is in the kernel.
    fn are_at(&self, seats: &[&Seat]) -> anyhow::Result<Option<Vec<proto::HalvesLeft>>> {
        for seat in seats {
            *lock(&seat.said) = Said::Nothing;
        }
        self.accounts.asked.store(true, Ordering::Release);
        seats.iter().for_each(|seat| seat.nudge());
        let since = Instant::now();
        let silent = || {
            seats
                .iter()
                .any(|seat| matches!(&*lock(&seat.said), Said::Nothing))
        };
        // This thread goes before theirs: it has to leave them the worker's
        // processors to say it on.
        while silent() && since.elapsed() < SAID_WITHIN {
            std::thread::sleep(Duration::from_micros(5));
        }
        self.accounts.asked.store(false, Ordering::Release);
        let mut left = Vec::new();
        for seat in seats {
            match std::mem::take(&mut *lock(&seat.said)) {
                Said::At(at) => left.push(*at),
                Said::Nothing => {
                    tracing::trace!("a processor does not say what it is at");
                    return Ok(None);
                }
                Said::InTheKernel => {
                    tracing::trace!("a processor is in the kernel");
                    return Ok(None);
                }
            }
        }
        Ok(Some(left))
    }

    /// The pages that the programs whose tables begin at these tops may write.
    fn of_programs(&self, talk: &Talk, tops: &[u64]) -> Seen {
        let levels = talk.twins.levels().unwrap_or(4);
        programs(&self.map, tops, levels, &|page| talk.is_here(page))
    }

    /// Gives back what this half has alone and is not among `kept`, `most` pages
    /// at the most: how many went.
    fn gives_the_rest(
        &self,
        talk: &mut Talk,
        kept: &Seen,
        most: usize,
        room: &mut Room,
    ) -> anyhow::Result<usize> {
        let (mut went, mut next) = (0, 0);
        while let Some(page) = talk.pages.next_alone(next) {
            next = page + 1;
            if kept.has(page) || talk.twins.is_twin(page) {
                continue;
            }
            tracing::trace!(page, table = ?talk.twins.table(page), "goes home for the account");
            self.put_back(talk, page, &mut room.goes)?;
            went += 1;
            if went == most {
                break;
            }
        }
        Ok(went)
    }

    /// At home: the half at the other end of `way` gave an account.
    pub(super) fn hear_of_account(&self, way: usize, body: &[u8]) -> anyhow::Result<()> {
        anyhow::ensure!(self.side == Side::Home, "home gives no account");
        let account = proto::HalvesAccount::decode(body)?;
        self.line.lock().ways[way].known.hears(account);
        Ok(())
    }

    /// What the machine loses with the half at the other end of `way`, were it
    /// gone now; or why it could not go on.
    fn would_lose(&self, talk: &Talk, way: usize) -> Result<Loss, String> {
        if self.is_housed() {
            return Err("a part of the machine's memory has its place there".into());
        }
        let known = &talk.ways[way].known;
        let there: Vec<usize> = (0..self.seats.len())
            .filter(|id| {
                self.seat(*id)
                    .is_ok_and(|seat| !seat.here.load(Ordering::Acquire) && seat.way() == way)
            })
            .collect();
        let pages = talk.pages.not_here(way);
        if there.is_empty() && pages.is_empty() {
            return Ok(Loss {
                there,
                pages,
                tops: Vec::new(),
            });
        }
        let account = known
            .account
            .as_ref()
            .ok_or("it has given no account yet")?;
        let told = |cpu: usize| account.left.iter().find(|left| left.cpu as usize == cpu);
        if let Some(cpu) = there.iter().find(|cpu| told(**cpu).is_none()) {
            return Err(format!("processor {cpu} went there since its last account"));
        }
        let tops = |left: &mut dyn Iterator<Item = &proto::HalvesLeft>| {
            tops_of(left).map_err(|error| format!("{error:#}"))
        };
        let all = tops(&mut account.left.iter())?;
        let programs = self.of_programs(talk, &all);
        // The tables themselves are written by whoever walks them.
        let is_programs = |page: u64| {
            programs.has(page) || talk.twins.table(page).is_some_and(|table| table.program)
        };
        if let Some((_, page)) = known.given.iter().find(|(_, page)| !is_programs(*page)) {
            return Err(format!(
                "a processor there is in the kernel, or was since its last account {:.0?} ago (page {page:#x}, of {} given since)",
                known.came.map(|came| came.elapsed()).unwrap_or_default(),
                known.given.len()
            ));
        }
        if let Some(page) = pages.iter().find(|page| !programs.has(**page)) {
            return Err(format!("page {page:#x} is there alone and is no program's"));
        }
        // A program whose processor has come home since goes on, unless some of
        // its memory is there still.
        let still_there = |left: &&proto::HalvesLeft| there.contains(&(left.cpu as usize));
        let mut end = tops(&mut account.left.iter().filter(still_there))?;
        for top in all {
            if !end.contains(&top) {
                let own = self.of_programs(talk, &[top]);
                if pages.iter().any(|page| own.has(*page)) {
                    end.push(top);
                }
            }
        }
        Ok(Loss {
            there,
            tops: end,
            pages,
        })
    }

    /// At home, for each of the other halves: how many programs the machine
    /// would lose if it were gone now, or why the machine would end.
    pub fn if_lost(&self) -> Vec<Result<usize, String>> {
        let known = self.asks().is_some_and(|asks| asks.is_known());
        let talk = self.line.lock();
        (0..self.ways)
            .filter(|way| talk.ways[*way].is_there())
            .map(|way| match known {
                true => self.would_lose(&talk, way).map(|loss| loss.tops.len()),
                false => Err("the machine's guest module does not know what to do".into()),
            })
            .collect()
    }

    fn asks(&self) -> Option<Asks<'_>> {
        let words = self
            .map
            .page(arch::COMEBACK)
            .and_then(|page| self.map.halves(page))?;
        let cpus = (0..self.seats.len())
            .filter(|id| {
                self.seat(*id)
                    .is_ok_and(|seat| seat.here.load(Ordering::Acquire))
            })
            .collect();
        Some(Asks { words, cpus })
    }

    /// At home, with [`Half::moving`] held: whether the machine can go on
    /// without the half at the other end of `way`, which is gone and had
    /// processors of it, or the memory of programs. If so nothing of it is
    /// there any more after this.
    pub(super) fn contains(self: &Arc<Self>, way: usize) -> anyhow::Result<bool> {
        let Some(asks) = self.asks().filter(Asks::is_known) else {
            return Ok(false);
        };
        let mut talk = self.line.lock();
        let loss = match self.would_lose(&talk, way) {
            Ok(loss) => loss,
            Err(why) => {
                tracing::warn!(
                    why,
                    "the machine cannot go on without the half that is gone"
                );
                return Ok(false);
            }
        };
        let known = std::mem::take(&mut talk.ways[way].known);
        drop(talk);
        let since = Instant::now();
        let mut left = known.account.map_or_else(Vec::new, |account| account.left);
        left.retain(|left| loss.there.contains(&(left.cpu as usize)));
        for left in &left {
            let seat = self.seat(left.cpu as usize)?;
            let mut turn = lock(&seat.turn);
            turn.arriving = true;
            let later = known.interrupts.iter();
            let later = later.filter(|(_, cpu, _)| *cpu == left.cpu);
            let pending = left.pending.iter().map(|vector| *vector as u8);
            turn.held = pending.chain(later.map(|(_, _, vector)| *vector)).collect();
        }
        let before = asks.done();
        asks.asks(&self.vm, Question::Programs, &loss.tops)?;
        let killed = since.elapsed();
        let mut looked = asks.asks(&self.vm, Question::Look, &runs(&self.frames(&loss.pages)))?;
        let shared = marked(&looked);
        let is_shared = |page: &u64| {
            let at = self.map.at(*page);
            at.is_some_and(|at| shared.contains(&(at >> 12)))
        };
        let (shared, own): (Vec<u64>, Vec<u64>) =
            loss.pages.iter().partition(|page| is_shared(page));
        self.are_empty(way, &own)?;
        for left in left {
            let seat = self.seat(left.cpu as usize)?;
            let state = left.state.context("a processor without its state")?;
            lock(&seat.turn).ask = Some(processors::Ask::Arrive(Box::new(state)));
        }
        self.asked();
        let is_here = |id: &usize| {
            self.seat(*id)
                .is_ok_and(|seat| seat.here.load(Ordering::Acquire))
        };
        while !loss.there.iter().all(is_here) {
            anyhow::ensure!(
                since.elapsed() < HERE_WITHIN,
                "its processors do not come home"
            );
            std::thread::sleep(NUDGE);
        }
        let back = since.elapsed();
        if !shared.is_empty() {
            let (runs, _) = looked.as_chunks_mut::<2>();
            let some: Vec<u64> = runs
                .iter()
                .filter(|[_, bits]| *bits != 0)
                .flatten()
                .copied()
                .collect();
            asks.asks(&self.vm, Question::Pages, &some)?;
            self.are_empty(way, &shared)?;
        }
        let after = asks.done();
        tracing::warn!(
            processors = loss.there.len(),
            lost_pages = loss.pages.len(),
            killed = after.0.wrapping_sub(before.0),
            given_up = after.1.wrapping_sub(before.1),
            killed_after = ?killed,
            back_after = ?back,
            took = ?since.elapsed(),
            "the programs that ran on a half that is gone are killed, and the machine goes on"
        );
        Ok(true)
    }

    /// Nothing is left of these pages, which were with that half alone: they are
    /// home's, and empty.
    fn are_empty(&self, way: usize, pages: &[u64]) -> anyhow::Result<()> {
        for some in pages.chunks(4 * STEP) {
            self.line.step(|talk| {
                for page in some {
                    talk.pages.change(*page, way, |page| *page = Page::home())?;
                    if talk.pages.has(*page)? == Has::Write {
                        self.memory.come(*page, Holds::Sole, &Came::Zeros)?;
                    }
                }
                Ok(())
            })?;
        }
        Ok(())
    }

    /// These pages by the machine's own numbers: past the hole below 4 GiB the
    /// two differ.
    fn frames(&self, pages: &[u64]) -> Vec<u64> {
        pages
            .iter()
            .filter_map(|page| self.map.at(*page))
            .map(|at| at >> 12)
            .collect()
    }
}

/// Where the page tables begin of each program that ran on one of these.
fn tops_of<'a>(left: impl IntoIterator<Item = &'a proto::HalvesLeft>) -> anyhow::Result<Vec<u64>> {
    let mut tops = Vec::new();
    for left in left {
        let state = left
            .state
            .as_ref()
            .context("a processor without its state")?;
        if !arch::slept(state)? {
            tops.push(arch::page_tables(state)?.0);
        }
    }
    tops.sort_unstable();
    tops.dedup();
    Ok(tops)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn account(given: u64, interrupts: u64) -> proto::HalvesAccount {
        proto::HalvesAccount {
            left: Vec::new(),
            given,
            interrupts,
        }
    }

    #[test]
    fn what_was_on_its_way_as_the_account_was_made_counts_after_it() {
        let mut known = Known::default();
        known.gives(7);
        known.gives(8);
        // It had heard of both: nothing is since.
        known.hears(account(2, 0));
        assert!(known.account.is_some() && known.given.is_empty());
        known.gives(9);
        known.gives(10);
        known.sends(3, 0xfd);
        known.sends(3, 0xfb);
        known.hears(account(3, 1));
        assert!(known.account.is_some());
        assert_eq!(known.given, [(4, 10)]);
        assert_eq!(known.interrupts, [(2, 3, 0xfb)]);
    }

    #[test]
    fn an_account_that_misses_a_page_nobody_kept_in_mind_is_none() {
        let mut known = Known::default();
        // There is no account yet, so the pages are only counted.
        known.gives(7);
        known.gives(8);
        known.hears(account(1, 0));
        assert!(known.account.is_none(), "one was on its way: which?");
        known.hears(account(2, 0));
        assert!(known.account.is_some());
    }

    #[test]
    fn pages_that_lie_together_are_told_as_one() {
        assert_eq!(runs(&[5, 6, 7, 9]), [5 << 12 | 2, 0, 9 << 12, 0]);
        let many = runs(&(0..100).collect::<Vec<_>>());
        assert_eq!(many, [63, 0, 64 << 12 | 35, 0]);
        assert!(runs(&[]).is_empty());
        let marked = marked(&[5 << 12 | 2, 0b101, 9 << 12, 0, 64 << 12, 1 << 63]);
        assert_eq!(marked, [5, 7, 127].into());
    }

    #[test]
    fn an_account_is_tried_when_it_is_quiet_and_when_it_never_is() {
        let start = Instant::now();
        let after = |ms| start + Duration::from_millis(ms);
        let mut tries = Tries::new();
        assert!(!tries.is_due(0, after(1)), "nothing is new");
        assert!(!tries.is_due(5, after(2)));
        assert!(!tries.is_due(5, after(3)), "more may come");
        assert!(tries.is_due(5, after(5)));
        tries.tried(Some(5), after(5));
        assert!(!tries.is_due(5, after(500)));
        tries.at_once();
        assert!(!tries.is_due(5, after(500)), "nothing is new");
        tries.at_once();
        assert!(tries.is_due(6, after(500)), "a tick is over");
        tries.tried(Some(6), after(500));
        // Something is new at each look.
        let first = (501..).find(|ms| tries.is_due(*ms, after(*ms)));
        assert_eq!(first, Some(550), "the last one was long ago");
        tries.tried(None, after(550));
        assert!(
            !tries.is_due(600, after(551)),
            "a processor was in the kernel"
        );
        assert!((552..600).any(|ms| tries.is_due(600, after(ms))));
    }
}
