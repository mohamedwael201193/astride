//! The time of processors that are away.
//!
//! A machine's kernel has each processor tick, a thousand times a second, and
//! each tick reads and writes what its processors have in common: the time
//! above all, which home writes at every tick of its own. A processor that is
//! away and ticks as the others do spends its time on waiting for those pages,
//! and has home wait for them in its turn.
//!
//! So this vmm keeps the timers of the processors away. One that sleeps is
//! woken when it asked to be. Those that compute tick together, in rounds, and
//! each as often as that does something for it ([`Pace`]): the pages the ticks are known to use ([`ahead::Habit`])
//! are fetched first, all at once and while the processors still compute, then
//! each is sent its tick, and right after that the pages go back before home
//! has asked for them. What else a processor's timers are for comes in its
//! time all the same: the machine's guest module says when the next one is,
//! and the processor ticks then. A tick that comes late counts for those it stands for:
//! Linux reckons by the time, not by the ticks, as on any machine whose
//! processor was taken away for a while.
//!
//! The two workers' own counts of time drift apart, by some microseconds in a
//! second. The far half goes on asking what time it is at home. While the two
//! differ by less than any word needs from one half to the other, no program
//! can tell. Before they differ by more, the far one is set right: forward at
//! once, and back by as little at a time as is lost in the time it takes, so
//! that no processor ever sees its own go back.

use std::fs::File;
use std::sync::OnceLock;
use std::sync::atomic::AtomicU8;

use super::memory::Room;
use super::pages::{Has, Need};
use super::*;

/// How often the processors away that compute tick: while one of them has more
/// than one program to run, and at least.
const OFTEN: Duration = Duration::from_millis(20);
const SELDOM: Duration = Duration::from_millis(500);
/// How soon after another processor woke something on one that is away it
/// ticks, whatever else it does: the scheduler looks at it then.
const WOKEN: Duration = Duration::from_millis(10);
/// How soon after a tick that may have woken something it ticks once more: what
/// ran before has had its slice by then, and gives way.
const GIVES_WAY: Duration = Duration::from_millis(5);
/// The vectors by which Linux has another processor run something new.
const WAKES: [u8; 2] = [0xfb, 0xfd];
/// How long no processor is here before the pages go home as well; and how
/// many are looked at, and given back at the most, in one step.
const EMPTY_FOR: Duration = Duration::from_millis(300);
const LOOKED_AT: u64 = 16_384;
const GIVEN: u32 = 64;
/// How often it is looked whether a processor has slept since.
const LOOK: Duration = Duration::from_millis(2);
/// How long the pages of a tick are waited for before it is sent anyway.
const FETCHED_WITHIN: Duration = Duration::from_millis(2);
/// How often it is looked whether a tick is over.
const LOOK_AT_TICK: Duration = Duration::from_micros(60);
/// How long after its end, or after a page it waited for came, what a tick
/// leaves to be done after it (softirqs) may ask for a page.
const GOES_ON: Duration = Duration::from_micros(200);
/// How long the ticks of a round may keep home's pages from it.
const HELD_FOR: Duration = Duration::from_millis(3);
/// How long one that has to wait for more pages is waited for: the first
/// ones, whose pages nobody knows yet, wait for each.
const TICKS_WITHIN: Duration = Duration::from_millis(15);

/// How a processor's timer is kept, as its own thread and the one that keeps
/// the time share it.
#[derive(Default)]
pub(super) struct Clock {
    halts: OnceLock<Halts>,
    /// Its thread is to look at its timer.
    look: AtomicBool,
    /// How far this processor is with the round that is under way.
    round: AtomicU8,
    /// When it is to look again, if it sleeps until then.
    next: Mutex<Option<Instant>>,
    /// How far ahead its own count of time was set last.
    offset: AtomicU64,
    /// What it ran as it ticked last: its address space and its thread.
    runs: AtomicU64,
    /// It ran something else than at the tick before.
    changed: AtomicBool,
    /// It slept when it was looked at last: what comes to it wakes it.
    sleeps: AtomicBool,
    /// Another processor woke something on it.
    woken: AtomicBool,
    /// It is to say how far its count of time is ahead once more.
    again: AtomicBool,
}

/// When a processor ticks next. A tick has the kernel see whether another
/// program waits for the processor. While it goes on with what it ran before,
/// there is none, and the next tick is twice as far; once it does not, they
/// are frequent, as each program's turn ends with one.
#[derive(Debug, Clone, Copy)]
struct Pace {
    every: Duration,
    next: Instant,
    /// The next tick may wake something: another follows it.
    wakes: bool,
}

impl Pace {
    fn new(now: Instant) -> Self {
        Self {
            every: OFTEN,
            next: now + OFTEN,
            wakes: false,
        }
    }

    /// Whether it ticks in a round `now`: also a little before its time, for
    /// what one tick needs serves all that tick with it.
    fn is_due(&self, now: Instant) -> bool {
        self.next <= now + self.every / 4
    }

    fn ticked(&mut self, now: Instant, changed: bool) {
        self.every = match changed {
            true => OFTEN,
            false => (self.every * 2).min(if flag("slow4") { SELDOM * 8 } else if flag("slow") { SELDOM * 2 } else { SELDOM }),
        };
        self.next = now + self.every;
        if std::mem::take(&mut self.wakes) {
            self.next = self.next.min(now + GIVES_WAY);
        }
    }

    /// It has a timer that is due then.
    fn timer(&mut self, at: Instant, now: Instant) {
        self.next = self.next.min(at);
        self.wakes |= at <= now;
    }

    /// Something was woken on it.
    fn woken(&mut self, now: Instant) {
        self.next = self.next.min(now + WOKEN);
        self.wakes = true;
    }
}

impl Clock {
    pub fn halts(&self) -> u64 {
        self.halts.get().map_or(0, Halts::count)
    }

    /// Whether it is halted at this moment, and so not in the machine.
    pub fn is_halted(&self) -> bool {
        self.halts.get().is_some_and(Halts::now)
    }

    pub fn is_asleep(&self) -> bool {
        self.sleeps.load(Ordering::Acquire)
    }
}

pub(super) static BYTIMER: AtomicU64 = AtomicU64::new(0); // DEBUG
pub(super) static WHY: AtomicU64 = AtomicU64::new(0); // DEBUG
/// How far KVM is with keeping one clock for all the processors here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Clocks {
    /// They are not all right, or were not all set since.
    Apart,
    /// Each is set once more to the same.
    Same,
    /// And one that runs was the last.
    One,
}

/// It has no part in a round, or is through with its own.
const DONE: u8 = 0;
/// A tick that is due is to be sent.
const TICK: u8 = 1;
/// It was, and the machine's kernel is at it.
const AT_IT: u8 = 2;

/// The timer of one processor here, on its own thread. KVM lets a machine set
/// its timer without this vmm hearing of it, so the timer is left to KVM but
/// kept from interrupting (its entry in the local APIC is masked): what the
/// machine set is read when the processor is stopped for a moment, and the
/// interrupt sent once it is due.
pub(super) struct Timer {
    halted: u64,
    per_ms: u64,
}

/// What is done about a timer set to go off at `at`.
#[derive(Debug, PartialEq, Eq)]
enum Due {
    Now,
    /// The processor sleeps until then, or until something else wakes it.
    In(Duration),
    /// With the next round, or once the processor sleeps.
    WithTheRest,
}

/// `sleeps`: the processor does, or did since the last look.
fn due(at: u64, now: u64, sleeps: bool, round: bool, per_ms: u64) -> Due {
    match at.checked_sub(now) {
        _ if at == 0 => Due::WithTheRest,
        None | Some(0) if sleeps || round => Due::Now,
        Some(ahead) if sleeps => Due::In(Duration::from_micros(ahead.saturating_mul(1000) / per_ms.max(1))),
        _ => Due::WithTheRest,
    }
}

impl Timer {
    pub fn new(vcpu: &VcpuFd) -> anyhow::Result<Self> {
        Ok(Self {
            halted: 0,
            per_ms: u64::from(vcpu.get_tsc_khz()?),
        })
    }

    fn look(&mut self, id: usize, vcpu: &VcpuFd, half: &Half) -> anyhow::Result<()> {
        let clock = &half.seat(id)?.clock;
        let round = clock.round.load(Ordering::Acquire);
        if round == AT_IT {
            // At the end of a tick the kernel says when the next one is.
            if arch::deadline(vcpu)? != 0 {
                clock.round.store(DONE, Ordering::Release);
            }
            return Ok(());
        }
        let halted = clock.halts.get().map_or(0, Halts::count);
        // One that was looked at as it fell asleep sleeps on: its time comes
        // with no other halt.
        let asleep = vcpu.get_mp_state()?.mp_state == kvm_bindings::KVM_MP_STATE_HALTED;
        clock.sleeps.store(asleep, Ordering::Release);
        let sleeps = asleep || halted != self.halted;
        self.halted = halted;
        let vector = arch::hush_timer(vcpu)?;
        let now = arch::time_here().wrapping_add(clock.offset.load(Ordering::Acquire));
        let due = due(arch::deadline(vcpu)?, now, sleeps, round == TICK, self.per_ms);
        *lock(&clock.next) = match due {
            Due::Now => {
                if round == TICK {
                    let sregs = vcpu.get_sregs()?;
                    half.seat(id)?.top.store(sregs.cr3, Ordering::Release);
                    // A thread of the kernel's own, which has no memory of
                    // its own to find by fs, does its little and is gone: no
                    // other program.
                    let runs = match sregs.fs.base {
                        0 => clock.runs.load(Ordering::Acquire),
                        fs => sregs.cr3 ^ fs.rotate_left(20),
                    };
                    let was = clock.runs.swap(runs, Ordering::AcqRel); let changed = was != runs;
                    if changed { WHY.fetch_add(1 << 40, Ordering::Relaxed); if WHY.load(Ordering::Relaxed) >> 40 < 12 { eprintln!("CHANGED {id} {was:x} {runs:x} cr3 {:x} fs {:x} rip {:x}", sregs.cr3, sregs.fs.base, vcpu.get_regs()?.rip); } } // DEBUG
                    clock.changed.store(changed, Ordering::Release);
                }
                arch::set_deadline(vcpu, 0)?;
                let took = half.vm.signal_msi(processors::message(vector, id))?; half.seat(id)?.notes(if round == TICK { "TICK" } else { "tock" }, u32::from(vector) << 8 | took as u32 & 255); // DEBUG
                None
            }
            Due::In(ahead) => Some(Instant::now() + ahead),
            Due::WithTheRest => None,
        };
        if round == TICK {
            let at = if due == Due::Now { AT_IT } else { DONE };
            clock.round.store(at, Ordering::Release);
        }
        Ok(())
    }
}


impl Half {
    /// On the far side, on the thread of a processor and before it runs: its
    /// count of time and its timer.
    pub(super) fn keep_clock(
        self: &Arc<Self>,
        id: usize,
        vcpu: &VcpuFd,
        timer: &mut Timer,
    ) -> anyhow::Result<()> {
        let seat = self.seat(id)?;
        let page = seat.asked_where.swap(0, Ordering::AcqRel); // DEBUG
        if page != 0 && seat.here.load(Ordering::Acquire) { let r = vcpu.get_regs()?; let cpl = vcpu.get_sregs()?.cs.dpl; let lapic = vcpu.get_lapic()?; let isr: Vec<usize> = (0..256).filter(|v| lapic.regs[0x100 + v / 32 * 16 + v % 32 / 8] as u8 >> (v % 8) & 1 == 1).collect(); eprintln!("WHERE {id} page {page:x} rip {:x} cpl {cpl} isr {isr:x?}", r.rip); } // DEBUG
        let to = self.time.offset.load(Ordering::Acquire);
        let mine = seat.clock.offset.load(Ordering::Acquire);
        if mine != to {
            // A stand-in runs no program that could tell.
            let next = match seat.here.load(Ordering::Acquire) {
                true => moved(mine, to),
                false => to,
            };
            seat.clock.offset.store(next, Ordering::Release);
            arch::set_time_offset(vcpu, next)?;
        } else if seat.clock.again.swap(false, Ordering::AcqRel) {
            arch::set_time_offset(vcpu, mine)?;
        }
        { static LAST: Mutex<Option<(Instant, std::collections::HashMap<usize, u64>)>> = Mutex::new(None); let mut last = lock(&LAST); let (at, all) = last.get_or_insert_with(|| (Instant::now(), std::collections::HashMap::new())); all.insert(id, arch::time_offset(vcpu).unwrap_or(1)); if at.elapsed() > Duration::from_secs(2) { let mut by: std::collections::HashMap<u64, Vec<usize>> = std::collections::HashMap::new(); for (id, o) in all.iter() { by.entry(*o).or_default().push(*id); } eprintln!("OFFSETS to {to} khz {:?}: {by:?}", vcpu.get_tsc_khz()); *at = Instant::now(); } } // DEBUG
        if !seat.here.load(Ordering::Acquire) || !seat.clock.look.swap(false, Ordering::AcqRel) {
            return Ok(());
        }
        timer.look(id, vcpu, self)?;
        // One that the machine turned off halts for good, deaf to all but
        // being started again: that finds it at home.
        if vcpu.get_mp_state()?.mp_state == kvm_bindings::KVM_MP_STATE_HALTED
            && vcpu.get_regs()?.rflags & 1 << 9 == 0
        {
            self.goes_home(id)?;
        }
        Ok(())
    }

    /// A processor that is here is sent `vector` by one at home. One that
    /// sleeps is woken by it, and needs no tick to see what is new.
    pub(super) fn hears_vector(&self, seat: &Seat, vector: u8) {
        if self.side == Side::Far
            && WAKES.contains(&vector)
            && !seat.clock.sleeps.load(Ordering::Acquire)
        {
            seat.clock.woken.store(true, Ordering::Release);
            WHY.fetch_add(if vector == 0xfb { 1 } else { 1 << 20 }, Ordering::Relaxed); // DEBUG
        }
    }

    /// Has KVM keep one clock for all the processors, and see to it that it
    /// does whenever their counts were moved.
    ///
    /// KVM does so once it has set all counts to the same, one after another
    /// with none set to anything else in between; and it does it as the last
    /// that was set runs next. While it does not, it writes each processor's
    /// time anew ten times a second, on a page that all of them read. So once
    /// all are right each is set once more, and then those that run: a
    /// stand-in sleeps, and must not be the last.
    fn to_one_clock(&self, clocks: Clocks) -> Clocks {
        let to = self.time.offset.load(Ordering::Acquire);
        let seats = || self.seats.iter().flatten();
        let (mut moves, mut waits) = (false, false);
        for seat in seats() {
            let (off, again) = (
                seat.clock.offset.load(Ordering::Acquire) != to,
                seat.clock.again.load(Ordering::Acquire),
            );
            if off || again {
                seat.nudge();
            }
            moves |= off;
            waits |= again;
        }
        let again = |all: bool| {
            for seat in seats().filter(|seat| all || seat.here.load(Ordering::Acquire)) {
                seat.clock.again.store(true, Ordering::Release);
            }
        };
        match clocks {
            _ if moves => Clocks::Apart,
            _ if waits => clocks,
            Clocks::Apart => {
                again(true);
                Clocks::Same
            }
            Clocks::Same if seats().any(|seat| seat.here.load(Ordering::Acquire)) => {
                again(false);
                Clocks::One
            }
            other => other,
        }
    }

    pub(super) fn has_halts(&self, id: usize, vcpu: &VcpuFd) -> anyhow::Result<()> {
        let clock = &self.seat(id)?.clock;
        if clock.halts.get().is_none() {
            let _ = clock.halts.set(Halts::of(vcpu)?);
        }
        Ok(())
    }

    /// On the far side, a thread of its own: sends the ticks.
    /// `per_us`: how many counts of time a microsecond has.
    pub(super) fn keep_time(self: &Arc<Self>, per_us: u64) -> anyhow::Result<()> {
        // SAFETY: the call takes numbers alone. A sleep of this thread ends when it should, not 50 us later.
        unsafe { libc::prctl(libc::PR_SET_TIMERSLACK, 1000) };
        let mut paces: Vec<Option<Pace>> = vec![None; self.seats.len()];
        let mut halted = vec![0; self.seats.len()];
        let mut room = Room::new();
        let mut clocks = Clocks::Apart;
        let (mut empty, mut next) = (None, 0);
        let mut told = vec![0; self.seats.len()];
        while !self.is_done() {
            clocks = self.to_one_clock(clocks);
            let now = Instant::now();
            let mut wake = now + LOOK;
            let mut due = false;
            let timers = self.next_timers(&mut room)?;
            let count = arch::time_here().wrapping_add(self.time.offset.load(Ordering::Acquire));
            for (id, ((seat, halted), pace)) in self.seats.iter().zip(&mut halted).zip(&mut paces).enumerate() {
                let Some(seat) = seat.as_ref().filter(|seat| seat.here.load(Ordering::Acquire)) else {
                    *pace = None;
                    continue;
                };
                let pace = pace.get_or_insert_with(|| Pace::new(now));
                if seat.clock.woken.swap(false, Ordering::AcqRel) {
                    pace.woken(now);
                }
                // A timer of the machine's own, said by its count of time. One
                // that is said still after the tick it was due with is not
                // waited for again.
                if let Some(at) = timers.get(id).copied().filter(|at| *at != 0 && *at != told[id]) {
                    let ahead = at.saturating_sub(count) / per_us.max(1);
                    pace.timer(now + Duration::from_micros(ahead), now);
                    if ahead == 0 {
                        BYTIMER.fetch_add(1, Ordering::Relaxed); // DEBUG
                        told[id] = at;
                    }
                }
                due |= pace.next <= now;
                wake = wake.min(pace.next);
                let count = seat.clock.halts.get().map_or(0, Halts::count);
                let slept = std::mem::replace(halted, count) != count;
                let next = *lock(&seat.clock.next);
                if slept || next.is_some_and(|next| next <= now) {
                    seat.clock.look.store(true, Ordering::Release);
                    seat.nudge();
                } else if let Some(next) = next {
                    wake = wake.min(next);
                }
            }
            match paces.iter().any(Option::is_some) {
                true => (empty, next) = (None, 0),
                false if empty.get_or_insert(now).elapsed() > EMPTY_FOR && !flag("nogiveall") => {
                    next = self.give_all_back(next, &mut room)?;
                }
                false => {}
            }
            if due {
                let ticks: Vec<(&Seat, &mut Pace)> = self
                    .seats
                    .iter()
                    .zip(&mut paces)
                    .filter_map(|(seat, pace)| seat.as_ref().zip(pace.as_mut()))
                    .filter(|(_, pace)| pace.is_due(now))
                    .collect();
                let seats: Vec<&Seat> = ticks.iter().map(|(seat, _)| *seat).collect();
                self.round(&seats, &mut room)?;
                let now = Instant::now();
                for (seat, pace) in ticks {
                    pace.ticked(now, seat.clock.changed.swap(false, Ordering::AcqRel));
                }
                continue;
            }
            std::thread::sleep(wake.saturating_duration_since(Instant::now()));
        }
        Ok(())
    }

    /// When the next timer of each processor is due, as the machine says: by
    /// its count of time, 0 for one that has none.
    fn next_timers(&self, room: &mut Room) -> anyhow::Result<Vec<u64>> {
        let page = self.timers.load(Ordering::Acquire);
        if page == 0 {
            return Ok(Vec::new());
        }
        if self.memory.look(page, &mut room.goes)? & 1 == 0 {
            // A processor at home set a timer of one that is here.
            self.line.step(|talk| self.need(talk, page, Need::Read))?;
            return Ok(Vec::new());
        }
        Ok(room.goes.0.as_chunks().0.iter().map(|at| u64::from_le_bytes(*at)).collect())
    }

    /// No processor is here: what this half alone has of the memory goes home
    /// before it is asked for, some of it at a time. What both have to read
    /// stays, for the next processor that comes. From page `next` on; returns
    /// where to go on, and stays at the end.
    fn give_all_back(&self, next: u64, room: &mut Room) -> anyhow::Result<u64> {
        let many = self.memory.size().0 >> 12;
        if next >= many {
            return Ok(next);
        }
        self.line.step(|talk| {
            let mut given = 0;
            for page in next..(next + LOOKED_AT).min(many) {
                if talk.pages.get(page)?.has != Has::Write {
                    continue;
                }
                if self.put_back(talk, page, &mut room.goes)?.is_some() {
                    given += 1;
                }
                if given == GIVEN {
                    return Ok(page + 1);
                }
            }
            Ok((next + LOOKED_AT).min(many))
        })
    }

    /// These processors tick once, those that compute, with what the ticks use
    /// brought before and given back after.
    fn round(self: &Arc<Self>, here: &[&Seat], room: &mut Room) -> anyhow::Result<()> {
        if !self.any_computes(here) {
            return Ok(());
        }
        self.counts.rounds.fetch_add(1, Ordering::Relaxed);
        let fetched = self.fetch_for_ticks()?;
        self.line.lock().during = Some(Vec::new());
        self.tick(here);
        self.give_back(&fetched, room)
    }

    /// Whether one of these processors does: those that slept are looked at
    /// again first. A round is for those that compute alone.
    fn any_computes(&self, here: &[&Seat]) -> bool {
        let computes = |seat: &&Seat| !seat.clock.sleeps.load(Ordering::Acquire);
        if here.iter().any(computes) {
            return true;
        }
        for seat in here {
            seat.clock.look.store(true, Ordering::Release);
            seat.nudge();
        }
        std::thread::sleep(LOOK_AT_TICK);
        here.iter().any(computes)
    }

    /// Asks for the pages that ticks are known to use, all at once, and waits
    /// for them: for as long as is worth it, the processors go on computing.
    fn fetch_for_ticks(&self) -> anyhow::Result<Vec<(u64, Need)>> {
        let fetched = self.line.step(|talk| {
            talk.habit.next();
            talk.held = Some(Instant::now() + HELD_FOR);
            let pages = if flag("nohabit") { Vec::new() } else { talk.habit.pages() };
            for (page, need) in &pages {
                if !talk.twins.is_twin(*page) && !talk.pages.get(*page)?.has.allows(*need) {
                    self.need(talk, *page, *need)?;
                    talk.awaited.insert(*page);
                }
            }
            Ok(pages)
        })?;
        let until = Instant::now() + FETCHED_WITHIN;
        let mut talk = self.line.lock();
        while !talk.awaited.is_empty() && !self.is_done() {
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                talk.awaited.clear();
                break;
            }
            talk = self
                .all_came
                .wait_timeout(talk, left)
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .0;
        }
        Ok(fetched)
    }

    /// Sends the ticks that are due, and waits until each processor is through
    /// with its own, and what the ticks left to be done asks for no more
    /// pages.
    fn tick(&self, here: &[&Seat]) {
        for seat in here {
            seat.clock.round.store(TICK, Ordering::Release);
        }
        let until = Instant::now() + TICKS_WITHIN;
        let mut asked = 0;
        let mut quiet = Instant::now();
        let mut waits = false;
        while !self.is_done() && Instant::now() < until {
            let mut at_it = false;
            for seat in here {
                if seat.clock.round.load(Ordering::Acquire) == DONE {
                    continue;
                }
                at_it = true;
                // One that waits for a page is not through: it is left alone.
                if !waits {
                    seat.clock.look.store(true, Ordering::Release);
                    seat.nudge();
                }
            }
            std::thread::sleep(LOOK_AT_TICK);
            let talk = self.line.lock();
            let during = talk.during.as_deref().unwrap_or(&[]);
            waits = during
                .iter()
                .any(|(page, _)| talk.pages.get(*page).is_ok_and(|page| page.asked.is_some()));
            if at_it || waits || during.len() != asked {
                asked = during.len();
                quiet = Instant::now();
            } else if quiet.elapsed() > GOES_ON {
                break;
            }
        }
        for seat in here {
            if seat.clock.round.swap(DONE, Ordering::AcqRel) == AT_IT { seat.notes("TICK UNDONE", 0); seat.dump.store(true, Ordering::Release); seat.nudge(); } // DEBUG
        }
    }

    /// Gives home its pages back before it asks for them, and learns from what
    /// the ticks used and what they still had to wait for.
    fn give_back(&self, fetched: &[(u64, Need)], room: &mut Room) -> anyhow::Result<()> {
        self.line.step(|talk| {
            let many = fetched.len() + talk.during.as_ref().map_or(0, Vec::len) >= still::MANY && !flag("nostill");
            let _held = many.then(|| self.hold_still());
            let during = talk.during.take().unwrap_or_default();
            talk.held = None;
            for (page, _) in fetched {
                if let Some(used) = self.put_back(talk, *page, &mut room.goes)? {
                    talk.habit.was(*page, used);
                }
            }
            for (page, need) in during {
                if talk.twins.is_twin(page) {
                    continue;
                }
                self.counts.missed.fetch_add(1, Ordering::Relaxed);
                if talk.habit.missed(page, need) {
                    self.put_back(talk, page, &mut room.goes)?;
                }
            }
            Ok(())
        })
    }
}

/// How far ahead of this host's count of time the machine's is, by what home
/// answers. It is known exactly but for the way: the quickest answer is the
/// one that says the most.
pub(super) struct Time {
    offset: AtomicU64,
    asks: Mutex<Asks>,
}

#[derive(Default)]
struct Asks {
    left: u32,
    /// The quickest answer's way there and back, and what it said.
    best: Option<(u64, u64)>,
}

/// How often it is asked at a time.
const ASKS: u32 = 24;
/// The most a processor's count is moved back at once: about a microsecond,
/// and it was out of the machine for longer.
const STEP: i64 = 2500;

/// What the count is to be ahead by, once home's was `found` by a question
/// that was `way` there and back: as it is, while nothing can tell.
fn followed(offset: u64, found: u64, way: u64) -> u64 {
    let off = found.wrapping_sub(offset).cast_signed();
    match off.unsigned_abs() > way / 4 {
        true => found,
        false => offset,
    }
}

/// A processor's next offset, from its own towards what it is to be.
fn moved(offset: u64, to: u64) -> u64 {
    let off = to.wrapping_sub(offset).cast_signed();
    offset.wrapping_add_signed(off.max(-STEP))
}

impl Time {
    pub fn new(offset: u64) -> Self {
        Self {
            offset: AtomicU64::new(offset),
            asks: Mutex::default(),
        }
    }
}

impl Half {
    /// Says that this half is there. The far one asks for the time.
    pub(super) fn beat(&self) -> anyhow::Result<()> {
        if self.side == Side::Home {
            return self.line.step(|talk| {
                talk.say(Head::new(Kind::Beat), &[]);
                Ok(())
            });
        }
        *lock(&self.time.asks) = Asks {
            left: ASKS,
            best: None,
        };
        self.ask_time()
    }

    fn ask_time(&self) -> anyhow::Result<()> {
        self.line.step(|talk| {
            let head = Head {
                more: arch::time_here(),
                ..Head::new(Kind::Time)
            };
            talk.say(head, &[]);
            Ok(())
        })
    }

    pub(super) fn hear_of_time(&self, head: &Head) -> anyhow::Result<()> {
        if self.side == Side::Home {
            let offset = self.time.offset.load(Ordering::Acquire);
            return self.line.step(|talk| {
                let answer = Head {
                    at: arch::time_here().wrapping_add(offset),
                    ..*head
                };
                talk.say(answer, &[]);
                Ok(())
            });
        }
        let now = arch::time_here();
        let way = now.wrapping_sub(head.more);
        let found = head.at.wrapping_sub(head.more.wrapping_add(way / 2));
        let mut asks = lock(&self.time.asks);
        if asks.best.is_none_or(|(best, _)| way < best) {
            asks.best = Some((way, found));
        }
        asks.left = asks.left.saturating_sub(1);
        if asks.left > 0 {
            drop(asks);
            return self.ask_time();
        }
        if let Some((way, found)) = asks.best.take() {
            let offset = self.time.offset.load(Ordering::Acquire);
            eprintln!("TIME way {way} off {}", found.wrapping_sub(offset).cast_signed()); // DEBUG
            self.time.offset.store(followed(offset, found, way), Ordering::Release);
        }
        Ok(())
    }
}

/// How often a processor halted, and whether it is halted now, as KVM counts
/// it.
pub(super) struct Halts {
    counts: File,
    at: u64,
    now: u64,
}

impl Halts {
    fn of(vcpu: &VcpuFd) -> anyhow::Result<Self> {
        use std::os::fd::{AsRawFd, FromRawFd};
        use std::os::unix::fs::FileExt;
        const GET_STATS: libc::c_ulong = 0xaece;
        // SAFETY: the order takes no argument and answers with a new descriptor.
        let fd = unsafe { libc::ioctl(vcpu.as_raw_fd(), GET_STATS, 0) };
        anyhow::ensure!(fd >= 0, "KVM gives no counts: {}", std::io::Error::last_os_error());
        // SAFETY: the descriptor is new and nothing else owns it.
        let counts = unsafe { File::from_raw_fd(fd) };
        // The head: flags, length of a name, how many, and where the names,
        // their descriptions and the counts are (struct kvm_stats_header).
        let mut head = [0; 24];
        counts.read_exact_at(&mut head, 0)?;
        let word = |at: usize| u32::from_le_bytes([head[at], head[at + 1], head[at + 2], head[at + 3]]);
        let (named, many, described, counted) = (word(4), word(8), word(16), word(20));
        let each = 16 + named as usize;
        let (mut at, mut now) = (None, None);
        for one in 0..many as usize {
            let mut description = vec![0; each];
            counts.read_exact_at(&mut description, u64::from(described) + (one * each) as u64)?;
            let name = description[16..].split(|byte| *byte == 0).next().unwrap_or(&[]);
            let offset = u32::from_le_bytes([description[8], description[9], description[10], description[11]]);
            let offset = u64::from(counted) + u64::from(offset);
            match name {
                b"halt_exits" => at = Some(offset),
                b"blocking" => now = Some(offset),
                _ => {}
            }
        }
        match (at, now) {
            (Some(at), Some(now)) => Ok(Self { counts, at, now }),
            _ => anyhow::bail!("KVM does not count a processor's halts"),
        }
    }

    fn read(&self, at: u64) -> u64 {
        use std::os::unix::fs::FileExt;
        let mut count = [0; 8];
        match self.counts.read_exact_at(&mut count, at) {
            Ok(()) => u64::from_le_bytes(count),
            Err(_) => 0,
        }
    }

    fn count(&self) -> u64 {
        self.read(self.at)
    }

    fn now(&self) -> bool {
        self.read(self.now) != 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_that_sleeps_is_woken_in_time_and_one_that_computes_ticks_with_the_rest() {
        let (now, ms) = (5_000_000_000, 1_000_000);
        let due = |at, sleeps, round| due(at, now, sleeps, round, ms);
        assert_eq!(due(now - 1, true, false), Due::Now);
        assert_eq!(due(now - 1, false, true), Due::Now);
        assert_eq!(due(now - 1, false, false), Due::WithTheRest);
        assert_eq!(due(now + 2 * ms, true, false), Due::In(Duration::from_millis(2)));
        assert_eq!(due(now + 2 * ms, false, true), Due::WithTheRest);
        assert_eq!(due(0, true, true), Due::WithTheRest, "the timer is stopped");
    }

    #[test]
    fn rounds_are_frequent_while_programs_take_turns_and_seldom_else() {
        let now = Instant::now();
        let mut pace = Pace::new(now);
        let mut ticks = |changed| {
            pace.ticked(now, changed);
            (pace.next - now).as_millis()
        };
        assert_eq!([false; 7].map(&mut ticks), [40, 80, 160, 320, 500, 500, 500]);
        assert_eq!([true; 2].map(ticks), [20, 20]);
    }

    #[test]
    fn each_ticks_at_its_own_pace_and_with_the_others_when_it_is_nearly_due() {
        let now = Instant::now();
        let after = |ms| now + Duration::from_millis(ms);
        let mut pace = Pace::new(now);
        (0..6).for_each(|_| pace.ticked(now, false));
        assert!(!pace.is_due(after(300)) && pace.is_due(after(400)));
        pace.woken(after(300));
        assert_eq!(pace.next, after(310));
        pace.woken(after(305));
        assert_eq!(pace.next, after(310), "the first time it is woken counts");
        pace.ticked(after(310), false);
        assert_eq!(pace.next, after(315), "what was woken has its turn");
        pace.ticked(after(315), false);
        assert_eq!(pace.next, after(815));
        pace.timer(after(400), after(350));
        assert_eq!(pace.next, after(400));
        pace.timer(after(400), after(400));
        pace.ticked(after(400), false);
        assert_eq!(pace.next, after(405));
    }

    /// Fifty parts in a million either way, at 2.5 GHz and with a way of
    /// 160 microseconds, looked at four times a second.
    #[test]
    fn a_count_that_drifts_is_followed_and_never_seen_to_go_back() {
        const WAY: u64 = 400_000;
        for drift in [31_250i64, -31_250] {
            let (mut to, mut mine) = (1 << 40, 1 << 40);
            let mut changes = 0;
            for look in 1..4000 {
                let found = (1u64 << 40).wrapping_add_signed(look * drift);
                let next = followed(to, found, WAY);
                changes += u32::from(next != to);
                to = next;
                // It is moved every two milliseconds until it is right.
                for _ in 0..125 {
                    let next = moved(mine, to);
                    assert!(next.wrapping_sub(mine).cast_signed() >= -STEP);
                    mine = next;
                }
                let off = found.wrapping_sub(mine).cast_signed().unsigned_abs();
                assert!(off < WAY / 2, "{off} apart");
            }
            assert!(changes < 2200, "{changes}");
        }
        assert_eq!(followed(100, 90, WAY), 100, "two that do not drift are left alone");
        assert_eq!(moved(5, u64::MAX - 4), 5u64.wrapping_sub(10), "past nothing");
    }
}
