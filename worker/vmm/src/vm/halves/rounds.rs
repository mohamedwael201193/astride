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
//! each as often as that does something for it ([`Pace`]): the pages the ticks
//! are known to use ([`ahead::Habit`]) are fetched first, all at once and while
//! the processors still compute, then each is sent its tick, and right after
//! that the pages go back before home has asked for them. What else a
//! processor's timers are for comes in its time all the same: the machine's
//! guest module says when the next one is, and the processor ticks then. A tick
//! that comes late counts for those it stands for: Linux reckons by the time,
//! not by the ticks, as on any machine whose processor was taken away for a
//! while.
//!
//! The two workers' own counts of time drift apart, by some microseconds in a
//! second. The far half goes on asking what time it is at home. While the two
//! differ by less than any word needs from one half to the other, no program
//! can tell. Before they differ by more, the far one is set right: forward at
//! once, and back by as little at a time as is lost in the time it takes, so
//! that no processor ever sees its own go back.

use super::clock::{DONE, Halts, TICK};
use super::memory::Room;
use super::pages::{Has, Need};
use super::*;

/// How much before the time that the machine says for it one ticks along with
/// another: each of its ticks costs it several milliseconds.
const TOGETHER: Duration = Duration::from_millis(5);
/// How often the processors away that compute tick: while one of them has more
/// than one program to run, and at least.
const OFTEN: Duration = Duration::from_millis(20);
const SELDOM: Duration = Duration::from_secs(1);
/// The same where the machine says when each program's turn ends: what it says
/// may be too old, as of a processor that left before the module knew.
const ANYWAY: Duration = Duration::from_millis(200);
/// How soon after another processor woke something on one that is away it
/// ticks, whatever else it does: the scheduler looks at it then.
const WOKEN: Duration = Duration::from_millis(10);
/// How soon after a tick that may have woken something it ticks once more: what
/// ran before has had its slice by then, and gives way.
const GIVES_WAY: Duration = Duration::from_millis(5);
/// The vectors by which Linux has another processor run something new.
const WAKES: [u8; 2] = [0xfb, 0xfd];
/// How long no processor is here, or none that is has anything to do, before the pages go
/// home as well; and how many are looked at, and given back at the most, in one step.
const EMPTY_FOR: Duration = Duration::from_millis(300);
/// How long until what both have to read goes as well: home has to ask before it writes
/// such a page, and a program that is back there writes most of its own.
const EMPTY_FOR_LONG: Duration = Duration::from_secs(1);
const LOOKED_AT: u64 = 16_384;
const GIVEN: u32 = 256;
/// And of how many it is read whether there is anything in them.
const READ: u32 = 1024;
/// How often a processor that sleeps here ticks: a kernel has one with nothing
/// to do take over what waits for another, and it looks for that as it ticks.
/// At first, and at the most while none of them falls asleep or wakes. Not in a
/// machine whose module sends them what they are to run.
const LOOKS_ROUND: Duration = Duration::from_millis(100);
const LOOKS_SELDOM: Duration = Duration::from_millis(800);
/// How often it is looked whether a processor has slept since.
const LOOK: Duration = Duration::from_millis(2);
/// How often it is seen whether one that runs is in a program or in the kernel.
/// Its ticks are too few to tell.
const SEEN_EVERY: Duration = Duration::from_millis(20);
/// How long the pages of a tick are waited for before it is sent anyway.
const FETCHED_WITHIN: Duration = Duration::from_millis(2);
/// How often it is looked whether a tick is over.
const LOOK_AT_TICK: Duration = Duration::from_micros(60);
/// How long after its end, or after a page it waited for came, what a tick
/// leaves to be done after it (softirqs) may ask for a page.
const GOES_ON: Duration = Duration::from_micros(200);
/// How long the ticks of a round may keep home's pages from it.
const HELD_FOR: Duration = Duration::from_micros(500);
/// How long one that has to wait for more pages is waited for: the first
/// ones, whose pages nobody knows yet, wait for each.
const TICKS_WITHIN: Duration = Duration::from_millis(15);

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
    /// How much before its time it ticks along with others.
    early: Duration,
    ticked: Instant,
}

impl Pace {
    fn new(now: Instant) -> Self {
        Self {
            every: OFTEN,
            next: now + OFTEN,
            wakes: false,
            early: OFTEN / 4,
            ticked: now,
        }
    }

    /// Whether it ticks in a round `now`: also a little before its time, for
    /// what one tick needs serves all that tick with it.
    fn is_due(&self, now: Instant) -> bool {
        self.next <= now + self.early
    }

    /// It was too early for a tick that was due.
    fn waits(&mut self, now: Instant) {
        self.next = now + GIVES_WAY;
    }

    /// `is_said`: the machine says itself when each program's turn ends.
    fn ticked(&mut self, now: Instant, changed: bool, is_said: bool) {
        self.every = match (changed, is_said) {
            // As the machine says, and if it should not know.
            (true, true) => ANYWAY,
            (false, true) => (self.every * 2).clamp(ANYWAY, SELDOM),
            (true, false) => OFTEN,
            (false, false) => (self.every * 2).min(SELDOM),
        };
        self.early = match is_said {
            true => TOGETHER,
            false => self.every / 4,
        };
        self.next = now + self.every;
        self.ticked = now;
        if std::mem::take(&mut self.wakes) {
            self.next = self.next.min(now + GIVES_WAY);
        }
    }

    /// The machine says that a tick is due then, for a timer or for one that
    /// waits for its turn. If that wakes another, it says so again. One that `computes`
    /// ticks no more often than that is worth: threads that sleep for ten milliseconds at
    /// a time beside it had it tick a hundred and fifty times a second, and wait for the
    /// pages of a tick for half of its time.
    fn said(&mut self, at: Instant, computes: bool) {
        let at = match computes {
            true => at.max(self.ticked + OFTEN),
            false => at,
        };
        self.next = self.next.min(at);
    }

    /// Something was woken on it.
    fn woken(&mut self, now: Instant) {
        self.next = self.next.min(now + WOKEN);
        self.wakes = true;
    }
}

impl Half {
    /// A processor that is here is sent `vector` by one at home. One that
    /// sleeps is woken by it, and needs no tick to see what is new.
    pub(super) fn hears_vector(&self, seat: &Seat, vector: u8) {
        // Another processor may wait for it to answer this, though it is slowed.
        seat.is_called.store(true, Ordering::Release);
        if self.side == Side::Far
            && WAKES.contains(&vector)
            && !seat.clock.sleeps.load(Ordering::Acquire)
        {
            seat.clock.woken.store(true, Ordering::Release);
        }
    }

    /// On the far side, a thread of its own: sends the ticks.
    /// `per_us`: how many counts of time a microsecond has.
    pub(super) fn keep_time(self: &Arc<Self>, per_us: u64) -> anyhow::Result<()> {
        let mut paces: Vec<Option<Pace>> = vec![None; self.seats.len()];
        let mut halted = vec![0; self.seats.len()];
        let mut room = Room::new();
        let (mut empty, mut next, mut all): (Option<Instant>, _, _) = (None, 0, false);
        let mut told = vec![0; self.seats.len()];
        let (mut looked_round, mut looks_every) = (Instant::now(), LOOKS_ROUND);
        let mut slept_then = Vec::new();
        let mut seen = Instant::now();
        while !self.is_done() {
            self.keeps_up()?;
            let looks_round = !self.is_sent_threads.load(Ordering::Acquire)
                && looked_round.elapsed() > looks_every;
            if looks_round {
                looked_round = Instant::now();
                let sleep: Vec<bool> = (self.seats.iter().flatten())
                    .map(|seat| seat.here.load(Ordering::Acquire) && seat.clock.is_asleep())
                    .collect();
                looks_every = match sleep == slept_then {
                    true => (looks_every * 2).min(LOOKS_SELDOM),
                    false => LOOKS_ROUND,
                };
                slept_then = sleep;
            }
            self.keeps_time_together();
            let now = Instant::now();
            let is_seen = now - seen >= SEEN_EVERY;
            if is_seen {
                seen = now;
            }
            let mut wake = now + LOOK;
            let mut due = false;
            let count = self.time.count();
            for (id, ((seat, halted), pace)) in self
                .seats
                .iter()
                .zip(&mut halted)
                .zip(&mut paces)
                .enumerate()
            {
                let Some(seat) = seat
                    .as_ref()
                    .filter(|seat| seat.here.load(Ordering::Acquire))
                else {
                    *pace = None;
                    continue;
                };
                let pace = pace.get_or_insert_with(|| Pace::new(now));
                if seat.clock.woken.swap(false, Ordering::AcqRel) {
                    pace.woken(now);
                }
                // It may have changed while the processor sleeps.
                let said = self.next_timer(id, &mut room)?;
                let was = std::mem::replace(&mut *lock(&seat.clock.said), said);
                let changed = was != said && seat.clock.is_asleep();
                // A timer of the machine's own, said by its count of time. One
                // that is said still after the tick it was due with is not
                // waited for again.
                if let Some(at) = said.filter(|at| *at != 0 && *at != told[id]) {
                    let ahead = at.saturating_sub(count) / per_us.max(1);
                    pace.said(now + Duration::from_micros(ahead), !seat.clock.is_asleep());
                    if ahead == 0 {
                        told[id] = at;
                    }
                }
                due |= pace.next <= now;
                wake = wake.min(pace.next);
                let count = seat.clock.halts.get().map_or(0, Halts::count);
                let slept = std::mem::replace(halted, count) != count;
                let next = *lock(&seat.clock.next);
                let looks_round = looks_round && seat.clock.is_asleep();
                if looks_round {
                    seat.clock.looks_round.store(true, Ordering::Release);
                }
                let is_seen = is_seen && !seat.clock.is_asleep();
                if is_seen {
                    seat.clock.is_seen.store(true, Ordering::Release);
                }
                if slept
                    || changed
                    || looks_round
                    || is_seen
                    || next.is_some_and(|next| next <= now)
                {
                    seat.clock.look.store(true, Ordering::Release);
                    seat.nudge();
                } else if let Some(next) = next {
                    wake = wake.min(next);
                }
            }
            // Of a machine larger than its worker all are here all the time. What a program
            // leaves behind that ran on them is what home gives to the next one: that
            // would fetch it a page at a time.
            let runs = |seat: &Seat| seat.here.load(Ordering::Acquire) && !seat.clock.is_asleep();
            match self.seats.iter().flatten().any(runs) {
                true => (empty, next, all) = (None, 0, false),
                // Whoever wakes meanwhile asks behind what is on its way.
                false
                    if empty.get_or_insert(now).elapsed() > EMPTY_FOR
                        && self.line.lock().ways[memory::HOME].has_room(follows::ON_ITS_WAY) =>
                {
                    let long = empty.is_some_and(|since| since.elapsed() > EMPTY_FOR_LONG);
                    if long && !std::mem::replace(&mut all, true) {
                        next = 0;
                    }
                    let was = next;
                    next = self.give_all_back(was, all, &mut room)?;
                    if was != next && !due {
                        continue;
                    }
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
                    let changed = seat.clock.changed.swap(false, Ordering::AcqRel);
                    match seat.clock.early.swap(false, Ordering::AcqRel) {
                        true => pace.waits(now),
                        false => pace.ticked(now, changed, lock(&seat.clock.said).is_some()),
                    }
                    tracing::trace!(changed, every = ?pace.every, "a processor ticked");
                }
                continue;
            }
            std::thread::sleep(wake.saturating_duration_since(Instant::now()));
        }
        Ok(())
    }

    /// When the next timer of this processor is due or the turn of what it runs
    /// ends, as the machine says: by its count of time, 0 for never. The machine
    /// has a page for each.
    fn next_timer(&self, id: usize, room: &mut Room) -> anyhow::Result<Option<u64>> {
        let page = match self.timers.load(Ordering::Acquire) {
            0 => return Ok(None),
            first => first + id as u64,
        };
        if self.memory.look(page, &mut room.goes)? & 1 == 0 {
            // A processor at home set a timer of one that is here.
            self.step(|talk| self.need(talk, page, Need::Read))?;
            return Ok(None);
        }
        let said = room.goes.0.as_chunks::<8>().0.iter().take(2);
        let said = said.map(|at| u64::from_le_bytes(*at));
        Ok(Some(said.filter(|at| *at != 0).min().unwrap_or(0)))
    }

    /// No processor here has anything to do: what this half alone has of the memory goes home
    /// before it is asked for, some of it at a time; and what both have to read
    /// with `all`. From page `next` on; returns where to go on, and stays at the end.
    fn give_all_back(&self, next: u64, all: bool, room: &mut Room) -> anyhow::Result<u64> {
        let many = self.memory.size().0 >> 12;
        if next >= many {
            return Ok(next);
        }
        self.step(|talk| {
            let (mut given, mut read) = (0, 0);
            for page in next..(next + LOOKED_AT).min(many) {
                let has = talk.pages.has(page)?;
                if !(has == Has::Write || all && has == Has::Read) {
                    continue;
                }
                // What has its house here stays where home has no room for it, and where it
                // has what nothing was written to: the next program here takes that.
                match self
                    .rooms
                    .as_ref()
                    .filter(|rooms| rooms.own.contains(&page))
                {
                    Some(rooms) if !rooms.whole => continue,
                    Some(_) => {
                        read += 1;
                        self.memory.look(page, &mut room.goes)?;
                        let is_empty = room.goes.0.iter().all(|byte| *byte == 0);
                        if read == READ {
                            return Ok(page + u64::from(is_empty));
                        }
                        if is_empty {
                            continue;
                        }
                    }
                    None => {}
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
        let fetched = self.step(|talk| {
            talk.habit.next();
            talk.held = Some(Instant::now() + HELD_FOR);
            let pages = talk.habit.pages();
            for (page, need) in &pages {
                if !talk.twins.is_twin(*page) && !talk.pages.has(*page)?.allows(*need) {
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
            waits = during.iter().any(|(page, _)| talk.pages.is_asked(*page));
            if at_it || waits || during.len() != asked {
                asked = during.len();
                quiet = Instant::now();
            } else if quiet.elapsed() > GOES_ON {
                break;
            }
        }
        for seat in here {
            seat.clock.round.store(DONE, Ordering::Release);
        }
    }

    /// Gives home its pages back before it asks for them, and learns from what
    /// the ticks used and what they still had to wait for.
    fn give_back(&self, fetched: &[(u64, Need)], room: &mut Room) -> anyhow::Result<()> {
        self.step(|talk| {
            let many = fetched.len() + talk.during.as_ref().map_or(0, Vec::len) >= still::MANY;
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rounds_are_frequent_while_programs_take_turns_and_seldom_else() {
        let now = Instant::now();
        let mut pace = Pace::new(now);
        let mut ticks = |changed| {
            pace.ticked(now, changed, false);
            (pace.next - now).as_millis()
        };
        assert_eq!(
            [false; 9].map(&mut ticks),
            [40, 80, 160, 320, 640, 1000, 1000, 1000, 1000]
        );
        assert_eq!([true; 2].map(ticks), [20, 20]);
        pace.ticked(now, true, true);
        assert_eq!(pace.next, now + ANYWAY, "it says when");
        pace.said(now + 3 * TOGETHER, false);
        assert!(!pace.is_due(now) && pace.is_due(now + 2 * TOGETHER));
    }

    #[test]
    fn each_ticks_at_its_own_pace_and_with_the_others_when_it_is_nearly_due() {
        let now = Instant::now();
        let after = |ms| now + Duration::from_millis(ms);
        let mut pace = Pace::new(now);
        (0..5).for_each(|_| pace.ticked(now, false, false));
        assert!(!pace.is_due(after(400)) && pace.is_due(after(500)));
        pace.woken(after(300));
        assert_eq!(pace.next, after(310));
        pace.woken(after(305));
        assert_eq!(pace.next, after(310), "the first time it is woken counts");
        pace.ticked(after(310), false, false);
        assert_eq!(pace.next, after(315), "what was woken has its turn");
        pace.ticked(after(315), false, false);
        assert_eq!(pace.next, after(315) + SELDOM);
        pace.said(after(320), true);
        assert_eq!(pace.next, after(315) + OFTEN, "it computes");
        pace.ticked(after(335), false, false);
        pace.said(after(400), true);
        assert_eq!(pace.next, after(400));
        pace.ticked(after(400), false, false);
        assert_eq!(
            pace.next,
            after(400) + SELDOM,
            "the machine says when another is due"
        );
    }
}
