//! Which of a machine's processors run on the other worker: decided some
//! times a second, by what each of them does.
//!
//! A processor goes over only while that helps the machine, and comes back by
//! itself once it does not:
//!
//! - It goes when the machine has more to compute than it finds room for on
//!   its own worker: its processors wait for one of the worker's, and have for
//!   some looks. And it goes only if it computes: one that is in the kernel
//!   for a good part of its time uses what all processors share.
//! - It comes back when it sleeps, for a processor that has nothing to do is
//!   nowhere cheaper than at home; and when the worker has room again for what
//!   those that are away have to do.
//! - And it comes back when its program loses by being away: one that writes
//!   the same memory as the programs at home waits for pages most of its time.
//!   The machine is left whole then for a while, and for longer each time that
//!   happens again, so that a machine whose programs all do so is as fast as
//!   if nothing were lent to it, but for a short try now and then. While most
//!   of those that are away gain, others go soon in the place of the few that
//!   lost.
//! - All of them come back when the machine as a whole gets no more done than
//!   it did before they went: what those that are away gain, those at home may
//!   lose by it. How much it gets done is how long its programs run, all
//!   processors together and without the time in the kernel.
//!
//! A machine that has more processors than its worker is another matter
//! ([`Judge::look_at_larger`]). The worker has none for those that belong to
//! the others, and not even for their sleep: each ticks a thousand times a
//! second at home, and away only when it asked to be woken. So they are away
//! unless they lose by it, and what a program needs of them is there when it
//! begins.

use std::time::Duration;

/// What a processor did since the look before, each as a share of the time.
/// What is left of it, it slept.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Did {
    pub ran: f64,
    /// It had something to do and waited for a processor of its worker.
    pub waited: f64,
    /// It waited for pages of the other half.
    pub paged: f64,
    /// The share of the time that it waited for pages which had been there and
    /// that another half had taken back.
    pub again: f64,
    /// And the share of that in which it was slowed, as it wrote more than the line
    /// takes, or met one protected page after another: known on its own side alone.
    pub slowed: f64,
    /// Of the time it ran, the share in the machine's kernel and not in a
    /// program: 0 where nobody counts it.
    pub kernel: f64,
    /// How often in a second it went from one thread to another: 0 where
    /// nobody counts it.
    pub switches: f64,
}

impl Did {
    /// How much it had to do.
    fn wants(self) -> f64 {
        self.ran + self.waited + self.paged
    }

    /// How long it ran its program.
    fn gets_done(self) -> f64 {
        self.ran * (1.0 - self.kernel)
    }

    fn is_busy(self) -> bool {
        self.wants() > 0.7
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Move {
    Send(usize),
    Fetch(usize),
}

/// For how long it has to be so before a processor is fetched that sleeps, one
/// that loses, or those the worker has room for: no short pause of a program
/// that computes has it go to and fro.
const SLEPT_FOR: Duration = Duration::from_millis(500);
const LOST_FOR: Duration = Duration::from_millis(300);
const ROOMY_FOR: Duration = Duration::from_millis(300);
/// For how long the machine has to be short of processors before some are
/// sent. What they use goes over after them, and that takes a second or so: a
/// program that ends within one is done sooner at home.
const SHORT_FOR: Duration = Duration::from_millis(800);
/// How many processors have to wait in all, for some to be sent: one, and for
/// a large machine a twelfth of those that are busy, as all lose a little by
/// each one that is away.
const SHORT_BY: f64 = 1.0;
const SHORT_OF: f64 = 1.0 / 12.0;
/// One that is in the kernel for more of its time than this is not sent.
const KERNEL: f64 = 0.15;
/// Nor one whose threads take turns more often than this, in a second: each
/// turn is the kernel's work.
const SWITCHES: f64 = 60.0;
/// How long one that lost is not sent again: another may do better.
const AVOIDED_FOR: Duration = Duration::from_secs(30);
/// How long one that went over is given before it is said to lose: what its
/// program uses goes over page by page, at first.
const WARMS: Duration = Duration::from_millis(1500);
/// The same for a machine larger than its worker: its processors have nowhere
/// to be instead, so one that waits for pages is at home for less long, and
/// only once it is clear that they are not those of a beginning.
const LARGER_WARMS: Duration = Duration::from_secs(4);
const LARGER_LOST_FOR: Duration = Duration::from_secs(1);
const LARGER_AVOIDED_FOR: Duration = Duration::from_secs(10);
/// What such a machine's processor runs is brought home once the machine gains
/// less than this by it, in processors, for so long: what it gets done in its
/// program, without the time that those at home wait for pages on its account.
/// Only if it waits for this much of its time for pages that go to and fro: what
/// a program needs that has just gone there comes once.
const GAINS: f64 = 0.1;
const GAINS_NOT_FOR: Duration = Duration::from_secs(1);
const TO_AND_FRO: f64 = 0.05;
/// And all of it is brought home while such a machine does not get this much more done than
/// its worker's processors would alone, for so long. By itself
/// each thread may seem to gain, and what they lose together is seen in none of them:
/// so nothing that is sent can have a machine do less than its own worker would, but for
/// a try of this length now and then.
const ALL_GAIN: f64 = 1.1;
const ALL_GAIN_NOT_FOR: Duration = Duration::from_secs(3);
const MOST_OF_IT: f64 = 0.7;
/// With less than this to do away, in processors, what home gets done says nothing of it.
const HARDLY_ANYTHING: f64 = 0.5;
/// How much of their time those at home spend on programs with nothing away, where that was
/// not seen at so many looks at least: what most programs that compute have.
const ALONE_SHARE: f64 = 0.85;
const ALONE_KNOWN: u32 = 3;
const ALONE_AFTER: Duration = Duration::from_secs(1);
/// How long it is left alone then: twice as long each time, and at the most.
const ALONE_FOR: Duration = Duration::from_secs(8);
const ALONE_AT_MOST: Duration = Duration::from_secs(120);
/// How long what was asked to come home may take for that. What is there still cannot leave: a
/// program may have bound its threads to processors, by itself, as it was shown nodes.
const LEAVES_IN: Duration = Duration::from_millis(1500);
/// How long what has come to a processor is left there whatever it waits for.
const SETTLES: Duration = Duration::from_millis(2500);
/// How much of what is known of it by then a look is.
const EACH_LOOK: f64 = 0.25;
/// None is sent anything more to run while those at home wait for pages for this
/// much of their time: what is away already has them wait, and one more would
/// gain less than it costs all of them.
const HOME_WAITS: f64 = 0.2;
/// One that waits this much of its time for what it had before, or is slowed, does
/// not get it over with: where the worker has a processor for it, it is home sooner.
const NOT_ONCE: f64 = 0.2;
/// One that gets less done than this is better off waiting at home.
const NEXT_TO_NOTHING: f64 = 0.1;
/// How long the machine is left whole once a program lost by being away, at
/// first and at the most.
const REST: Duration = Duration::from_secs(2);
const LONGEST_REST: Duration = Duration::from_secs(60);
/// One that computed for this long before it began to lose was worth sending:
/// its program is done with computing, and may begin again.
const WORTH: Duration = Duration::from_secs(1);
/// A machine that had room for all it did for this long is through with what
/// lost: what it does next is something else.
const OVER_AFTER: Duration = Duration::from_millis(900);
/// A processor that was away for this long and lost nothing shows that the
/// machine gains by it: the next rest is a short one again.
const GAINS_AFTER: Duration = Duration::from_secs(20);

/// The machine has to get this much more done with some away than whole.
const GAIN: f64 = 1.05;
/// How long after the last one went that is measured: while what they use goes
/// over, those at home are held up by it.
const ALL_WARM: Duration = Duration::from_millis(2500);
/// Over how many looks.
const LOOKS: u32 = 10;

/// What is measured at some looks one after the other.
#[derive(Debug, Clone, Copy, Default)]
struct Mean {
    sum: f64,
    looks: u32,
}

impl Mean {
    /// The mean of about the last [`LOOKS`], once there are as many.
    fn with(&mut self, value: f64) -> Option<f64> {
        if self.looks == LOOKS {
            self.sum -= self.sum / f64::from(LOOKS);
            self.looks -= 1;
        }
        self.sum += value;
        self.looks += 1;
        (self.looks == LOOKS).then(|| self.sum / f64::from(LOOKS))
    }

    fn mean(self) -> f64 {
        self.sum / f64::from(self.looks.max(1))
    }
}

/// Since when something is so, at every look.
#[derive(Debug, Clone, Copy, Default)]
struct So(Option<Duration>);

impl So {
    /// For how long it has been so, now that it `is` or is not.
    fn for_how_long(&mut self, now: Duration, is: bool) -> Duration {
        match is {
            true => now.saturating_sub(*self.0.get_or_insert(now)),
            false => {
                self.0 = None;
                Duration::ZERO
            }
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
struct Away {
    cpu: usize,
    since: Duration,
    sleeps: So,
    loses: So,
    /// Since when it has something to run.
    runs: So,
    /// What the machine gains by what it runs, and since when that is nothing.
    gains: Option<f64>,
    shares: So,
    /// Since when it runs something that was asked to come home.
    stuck: So,
    /// For how long, in all, it computed and waited for hardly any page.
    gained: Duration,
    looked: Duration,
}

/// What a machine larger than its worker gets done with what it has sent, against what
/// it would without.
#[derive(Debug, Default)]
struct Together {
    /// How much more all processors get done together than those at home would alone.
    more: Mean,
    /// How much those away have to do.
    there: Mean,
    /// How much of the time that those at home ran went to programs while nothing ran away.
    alone: Mean,
    loses: So,
    gains: So,
    idle: So,
    /// For how long nothing has run away.
    quiet: So,
    /// Nothing is sent before then; and for how long the next time.
    until: Duration,
    rest: Duration,
}

impl Together {
    /// Whether anything may run away `now`, of a machine whose worker has so many `cpus`.
    fn may(
        &mut self,
        now: Duration,
        cpus: usize,
        home: &[(usize, Did)],
        away: &[(usize, Did)],
    ) -> bool {
        let all = |of: fn(Did) -> f64, side: &[(usize, Did)]| -> f64 {
            side.iter().map(|(_, did)| of(*did)).sum()
        };
        let wants = all(Did::wants, home) + all(Did::wants, away);
        let runs = away.iter().any(|(_, did)| did.wants() >= 0.1);
        let cpus = cpus.min(home.len()) as f64;
        if self.idle.for_how_long(now, wants < 0.9 * cpus && !runs) > OVER_AFTER {
            // What comes next is another program.
            let idle = self.idle;
            *self = Self {
                idle,
                ..Self::default()
            };
            return true;
        }
        let done = all(Did::gets_done, home);
        let ran = all(|did| did.ran, home);
        if !runs && ran >= 0.5 * cpus {
            self.alone.with(done / ran);
        }
        if now < self.until || self.quiet.for_how_long(now, !runs) >= ALONE_AFTER {
            (self.more, self.there) = (Mean::default(), Mean::default());
            (self.loses, self.gains) = (So::default(), So::default());
            return now >= self.until;
        }
        // At home as much of their time would go to programs as goes to those there now, or
        // as went while nothing was away, if that was more: what is shared with another
        // worker keeps the kernel at home busy as well. And none to waiting for pages. With
        // less to do than there are processors it is much if most of it is not done.
        let share = if ran < 0.1 * cpus { 1.0 } else { done / ran };
        let share = share.max(match self.alone.looks {
            ..ALONE_KNOWN => ALONE_SHARE,
            _ => self.alone.mean(),
        });
        let could = (cpus * share * ALL_GAIN).min(wants * MOST_OF_IT);
        let there = self.there.with(all(Did::wants, away));
        let Some(more) = self.more.with(done + all(Did::gets_done, away) - could) else {
            return true;
        };
        if there.is_some_and(|there| there < HARDLY_ANYTHING) {
            // Home alone never gets more done than home alone: no fault of what is away.
            self.loses = So::default();
            return true;
        }
        if self.gains.for_how_long(now, more >= 0.0) >= GAINS_AFTER {
            self.rest = Duration::ZERO;
        }
        if self.loses.for_how_long(now, more < 0.0) < ALL_GAIN_NOT_FOR {
            return true;
        }
        self.rest = (self.rest * 2).clamp(ALONE_FOR, ALONE_AT_MOST);
        self.until = now + self.rest;
        tracing::debug!(more, could, rest = ?self.rest, "it gets no more done with some away");
        false
    }
}

pub struct Judge {
    together: Together,
    away: Vec<Away>,
    /// Those that lost, and until when they are not sent again.
    avoided: Vec<(usize, Duration)>,
    /// The worker has room for one more, and the machine is short of
    /// processors.
    roomy: So,
    short: So,
    at_ease: So,
    /// How much the machine got done while it was whole and short of
    /// processors, and by how many busy ones; and how much it does now.
    whole: Mean,
    busy: usize,
    split: Mean,
    /// The share of their time that those at home wait for pages, lately.
    home_waits: f64,
    rest: Duration,
    /// None is sent before then.
    until: Duration,
}

impl Default for Judge {
    fn default() -> Self {
        Self {
            together: Together::default(),
            away: Vec::new(),
            avoided: Vec::new(),
            roomy: So::default(),
            short: So::default(),
            at_ease: So::default(),
            whole: Mean::default(),
            busy: 0,
            split: Mean::default(),
            home_waits: 0.0,
            rest: REST,
            until: Duration::ZERO,
        }
    }
}

impl Judge {
    /// What to move `now` (any clock that only goes on), for a machine that
    /// may have `most` of its processors away, any of those that `may_go`:
    /// `home` and `away` are what its processors did on either side, and `room`
    /// how many processors of its own worker did nothing at all.
    pub fn look(
        &mut self,
        now: Duration,
        most: usize,
        may_go: &[u32],
        home: &[(usize, Did)],
        away: &[(usize, Did)],
        room: f64,
    ) -> Vec<Move> {
        self.away
            .retain(|kept| away.iter().any(|(cpu, _)| *cpu == kept.cpu));
        let mut back = Vec::new();
        let (mut warm, mut lose) = (0, 0);
        for (cpu, did) in away {
            let at = match self.away.iter().position(|kept| kept.cpu == *cpu) {
                Some(at) => at,
                None => {
                    self.away.push(Away {
                        cpu: *cpu,
                        since: now,
                        ..Away::default()
                    });
                    self.away.len() - 1
                }
            };
            let kept = &mut self.away[at];
            let here = now.saturating_sub(kept.since);
            let slept = kept.sleeps.for_how_long(now, did.wants() < 0.1);
            let lost = kept
                .loses
                .for_how_long(now, here >= WARMS && did.paged > 0.4);
            if did.ran > 0.7 {
                kept.gained += now.saturating_sub(kept.looked.max(kept.since));
            }
            kept.looked = now;
            warm += usize::from(here >= WARMS);
            if lost >= LOST_FOR {
                back.push(*cpu);
                if kept.gained < WORTH {
                    lose += 1;
                    self.avoided.push((*cpu, now + AVOIDED_FOR));
                }
            } else if slept >= SLEPT_FOR {
                back.push(*cpu);
            } else if here >= GAINS_AFTER && lost.is_zero() {
                self.rest = REST;
            }
        }
        if back.is_empty() && self.gains_nothing(now, home, away) {
            back = away.iter().map(|(cpu, _)| *cpu).collect();
            lose = back.len();
        }
        self.rests_after(now, lose, warm);
        // More are away than may be: the last that went come back.
        let over = (away.len() - back.len()).saturating_sub(most);
        let last = away.iter().rev().map(|(cpu, _)| *cpu);
        let last: Vec<usize> = last.filter(|cpu| !back.contains(cpu)).take(over).collect();
        back.extend(last);
        if back.is_empty() {
            back = self.have_room(now, home, away, room);
        }
        if !back.is_empty() {
            self.short = So::default();
            return back.into_iter().map(Move::Fetch).collect();
        }
        let sent = self.sent(now, most.saturating_sub(away.len()), may_go, home);
        if now < self.until {
            return Vec::new();
        }
        sent.into_iter().map(Move::Send).collect()
    }

    /// As [`Judge::look`], for a machine with more processors than its worker,
    /// of which those that `may_go` belong to other workers.
    ///
    /// One that is away and waits for pages most of the time gets more done
    /// than at home all the same, while those at home keep the worker busy: it
    /// would only take from them there. So it loses if the worker has more
    /// room for it than it gets away, or if it gets next to nothing done.
    pub fn look_at_larger(
        &mut self,
        now: Duration,
        may_go: &[u32],
        home: &[(usize, Did)],
        away: &[(usize, Did)],
        room: f64,
    ) -> Vec<Move> {
        let (back, lose, warm) = self.losers(now, away, room);
        self.rests_after(now, lose, warm);
        if !back.is_empty() {
            return back.into_iter().map(Move::Fetch).collect();
        }
        self.avoided.retain(|(_, until)| *until > now);
        if now < self.until {
            return Vec::new();
        }
        let is_avoided = |cpu: usize| self.avoided.iter().any(|(avoided, _)| *avoided == cpu);
        // One that keeps the kernel busy goes once it is through with that.
        let may = |cpu: usize, did: &Did| {
            may_go.contains(&(cpu as u32))
                && !is_avoided(cpu)
                && (did.wants() < 0.1 || did.kernel <= KERNEL && did.switches <= SWITCHES)
        };
        home.iter()
            .filter(|(cpu, did)| may(*cpu, did))
            .map(|(cpu, _)| Move::Send(*cpu))
            .collect()
    }

    /// Which of those that are away may be sent something to run: those that have
    /// nothing to do, and none while those at home have to wait for pages a lot.
    pub fn have_room_for_more(
        &mut self,
        home: &[(usize, Did)],
        away: &[(usize, Did)],
    ) -> Vec<usize> {
        let waits: f64 = home.iter().map(|(_, did)| did.paged).sum();
        let waits = waits / home.len().max(1) as f64;
        self.home_waits += (waits - self.home_waits) * EACH_LOOK;
        if self.home_waits > HOME_WAITS {
            return Vec::new();
        }
        let sleeps = |(_, did): &&(usize, Did)| did.wants() < 0.1;
        away.iter().filter(sleeps).map(|(cpu, _)| *cpu).collect()
    }

    /// Which of those that are away run something that uses what others change
    /// all along, so much that the machine gains nothing by having it there. Each
    /// is told once, and again after as long.
    pub fn gain_nothing(
        &mut self,
        now: Duration,
        home: &[(usize, Did)],
        away: &[(usize, Did)],
    ) -> Vec<usize> {
        let home_waits: f64 = home.iter().map(|(_, did)| did.paged).sum();
        let all: f64 = away.iter().map(|(_, did)| did.again).sum();
        let mut found = Vec::new();
        self.knows(now, away);
        for (cpu, did) in away {
            let Some(kept) = self.away.iter_mut().find(|kept| kept.cpu == *cpu) else {
                continue;
            };
            // What came a moment ago has its memory come after it, and its other threads.
            if kept.runs.for_how_long(now, did.wants() >= 0.1) < SETTLES {
                (kept.gains, kept.shares) = (None, So::default());
                continue;
            }
            let on_its_account = home_waits * did.again / all.max(f64::EPSILON);
            let gains = did.gets_done() - on_its_account;
            let gains = match kept.gains {
                Some(known) => known + (gains - known) * EACH_LOOK,
                None => gains,
            };
            kept.gains = Some(gains);
            let is_so = gains < GAINS && did.again > TO_AND_FRO;
            if kept.shares.for_how_long(now, is_so) >= GAINS_NOT_FOR {
                (kept.gains, kept.shares) = (None, So::default());
                found.push(*cpu);
            }
        }
        found
    }

    /// Whether the machine gains by what it sends away, all of it together: where it does
    /// not, those that are to come home now, and nothing is to be sent.
    pub fn is_better_alone(
        &mut self,
        now: Duration,
        cpus: usize,
        home: &[(usize, Did)],
        away: &[(usize, Did)],
    ) -> Option<Vec<usize>> {
        let runs = |(_, did): &&(usize, Did)| did.wants() >= 0.1;
        let back = || away.iter().filter(runs).map(|(cpu, _)| *cpu).collect();
        (!self.together.may(now, cpus, home, away)).then(back)
    }

    /// Those that still run something away for a while after all of it was asked home, as the
    /// machine `is_better_alone`: their threads cannot leave them, so they come home themselves
    /// and take turns there with the others.
    pub fn cannot_leave(
        &mut self,
        now: Duration,
        is_better_alone: bool,
        away: &[(usize, Did)],
    ) -> Vec<usize> {
        self.knows(now, away);
        let is_stuck = |(cpu, did): &&(usize, Did)| {
            // Each by itself: one that runs something for a moment is not held by it.
            let is_so = is_better_alone && did.wants() >= 0.1;
            let mut kept = self.away.iter_mut();
            kept.find(|kept| kept.cpu == *cpu)
                .is_some_and(|kept| kept.stuck.for_how_long(now, is_so) >= LEAVES_IN)
        };
        let stuck = away.iter().filter(is_stuck);
        stuck.map(|(cpu, _)| *cpu).collect()
    }

    /// Those that are away are known, each from when it went, and no other: one that was at
    /// home meanwhile begins anew.
    fn knows(&mut self, now: Duration, away: &[(usize, Did)]) {
        self.away
            .retain(|kept| away.iter().any(|(cpu, _)| *cpu == kept.cpu));
        for (cpu, _) in away {
            if !self.away.iter().any(|kept| kept.cpu == *cpu) {
                self.away.push(Away {
                    cpu: *cpu,
                    since: now,
                    ..Away::default()
                });
            }
        }
    }

    /// Whether a processor that came home so may go again.
    pub fn may_go_again(&self, now: Duration) -> bool {
        now >= self.together.until
    }

    /// Those of the ones away that lose by it, how many of them were not worth
    /// sending, and how many are there for long enough to tell.
    fn losers(
        &mut self,
        now: Duration,
        away: &[(usize, Did)],
        room: f64,
    ) -> (Vec<usize>, usize, usize) {
        self.away
            .retain(|kept| away.iter().any(|(cpu, _)| *cpu == kept.cpu));
        let mut back = Vec::new();
        let (mut warm, mut lose) = (0, 0);
        // As many as the worker has processors for: more would only take turns there.
        let mut has_room = room.round().max(1.0) as usize;
        for (cpu, did) in away {
            let at = match self.away.iter().position(|kept| kept.cpu == *cpu) {
                Some(at) => at,
                None => {
                    self.away.push(Away {
                        cpu: *cpu,
                        since: now,
                        ..Away::default()
                    });
                    self.away.len() - 1
                }
            };
            let kept = &mut self.away[at];
            let here = now.saturating_sub(kept.since);
            let slept = kept.sleeps.for_how_long(now, did.wants() < 0.1);
            if slept >= SLEPT_FOR {
                // What it runs next is another program, and begins anew there.
                kept.since = now;
                kept.gained = Duration::ZERO;
            }
            let waits = did.paged > 0.4 || did.again > NOT_ONCE;
            let loses = waits && did.ran < room.max(NEXT_TO_NOTHING);
            let lost = kept.loses.for_how_long(now, here >= LARGER_WARMS && loses);
            if did.ran > 0.7 {
                kept.gained += now.saturating_sub(kept.looked.max(kept.since));
            }
            kept.looked = now;
            warm += usize::from(here >= LARGER_WARMS);
            if lost >= LARGER_LOST_FOR && (has_room > 0 || did.ran < NEXT_TO_NOTHING) {
                has_room = has_room.saturating_sub(1);
                back.push(*cpu);
                if kept.gained < WORTH {
                    lose += 1;
                    self.avoided.push((*cpu, now + LARGER_AVOIDED_FOR));
                }
            } else if here >= GAINS_AFTER && lost.is_zero() {
                self.rest = REST;
            }
        }
        (back, lose, warm)
    }

    /// `lose` of the `warm` ones came back at this look, as they lost.
    fn rests_after(&mut self, now: Duration, lose: usize, warm: usize) {
        if lose == 0 {
            return;
        }
        // Once for all that came back at this look.
        let most_lose = lose * 2 > warm;
        self.until = now + if most_lose { self.rest } else { REST };
        if most_lose {
            self.rest = (self.rest * 2).min(LONGEST_REST);
        }
    }

    /// Whether the machine gets no more done than it did while it was whole,
    /// with as many processors busy.
    fn gains_nothing(
        &mut self,
        now: Duration,
        home: &[(usize, Did)],
        away: &[(usize, Did)],
    ) -> bool {
        let all = || home.iter().chain(away).map(|(_, did)| *did);
        let done: f64 = all().map(Did::gets_done).sum();
        let busy = all().filter(|did| did.is_busy()).count();
        if away.is_empty() {
            self.split = Mean::default();
            if self.short.0.is_none() {
                self.whole = Mean::default();
            }
            self.whole.with(done);
            self.busy = busy;
            return false;
        }
        let warm = |kept: &Away| now.saturating_sub(kept.since) >= ALL_WARM;
        if busy < self.busy || !self.away.iter().all(warm) {
            self.split = Mean::default();
            return false;
        }
        self.split
            .with(done)
            .is_some_and(|split| split < self.whole.mean() * GAIN)
    }

    /// Those of the ones away that the worker has room for: the ones that wait
    /// for pages most first, as they gain the most at home. A processor at
    /// home that waits for a page leaves room for nobody: it goes on as soon
    /// as the page is there.
    fn have_room(
        &mut self,
        now: Duration,
        home: &[(usize, Did)],
        away: &[(usize, Did)],
        room: f64,
    ) -> Vec<usize> {
        let mut room = room - home.iter().map(|(_, did)| did.paged).sum::<f64>() - 0.5;
        let mut all = away.to_vec();
        all.sort_by(|(_, one), (_, other)| other.paged.total_cmp(&one.paged));
        let fit: Vec<usize> = all
            .into_iter()
            .take_while(|(_, did)| {
                room -= did.wants();
                room >= 0.0
            })
            .map(|(cpu, _)| cpu)
            .collect();
        match self.roomy.for_how_long(now, !fit.is_empty()) >= ROOMY_FOR {
            true => {
                self.roomy = So::default();
                fit
            }
            false => Vec::new(),
        }
    }

    /// The processors to send, `most` of them: as many as wait for one all the
    /// time, those first that compute the most.
    fn sent(
        &mut self,
        now: Duration,
        most: usize,
        may_go: &[u32],
        home: &[(usize, Did)],
    ) -> Vec<usize> {
        self.avoided.retain(|(_, until)| *until > now);
        let mut busy: Vec<(usize, Did)> = home
            .iter()
            .filter(|(_, did)| did.ran + did.waited > 0.7)
            .copied()
            .collect();
        // As the kernel shares the worker out, all wait a little: together
        // they wait for this many.
        let waits: f64 = busy.iter().map(|(_, did)| did.waited).sum();
        let enough = SHORT_BY.max(busy.len() as f64 * SHORT_OF);
        let at_ease = waits < enough && self.away.is_empty();
        if self.at_ease.for_how_long(now, at_ease) >= OVER_AFTER {
            (self.until, self.rest) = (now, REST);
            self.avoided.clear();
        }
        if self.short.for_how_long(now, waits >= enough) < SHORT_FOR {
            return Vec::new();
        }
        let avoided = |cpu: usize| self.avoided.iter().any(|(avoided, _)| *avoided == cpu);
        busy.retain(|(cpu, did)| {
            may_go.iter().any(|may| *may as usize == *cpu)
                && did.kernel <= KERNEL
                && did.switches <= SWITCHES
                && !avoided(*cpu)
        });
        busy.sort_by(|(a, one), (b, other)| {
            let wants =
                |did: &Did| did.ran + did.waited - did.paged - did.kernel - did.switches / SWITCHES;
            wants(other).total_cmp(&wants(one)).then(b.cmp(a))
        });
        busy.into_iter()
            .take((waits.round() as usize).min(most))
            .map(|(cpu, _)| cpu)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const COMPUTES: Did = Did {
        ran: 1.0,
        waited: 0.0,
        paged: 0.0,
        again: 0.0,
        slowed: 0.0,
        kernel: 0.02,
        switches: 2.0,
    };
    const SLEEPS: Did = Did {
        ran: 0.01,
        waited: 0.0,
        paged: 0.0,
        again: 0.0,
        slowed: 0.0,
        kernel: 0.5,
        switches: 5.0,
    };
    const LOSES: Did = Did {
        ran: 0.2,
        waited: 0.0,
        paged: 0.8,
        again: 0.7,
        slowed: 0.0,
        kernel: 0.02,
        switches: 2.0,
    };
    /// It starts programs, or reads and writes files.
    const IN_THE_KERNEL: Did = Did {
        ran: 1.0,
        waited: 0.0,
        paged: 0.0,
        again: 0.0,
        slowed: 0.0,
        kernel: 0.6,
        switches: 40.0,
    };
    /// Several programs take turns on it, or one sleeps and wakes all along.
    const TAKES_TURNS: Did = Did {
        ran: 1.0,
        waited: 0.0,
        paged: 0.0,
        again: 0.0,
        slowed: 0.0,
        kernel: 0.05,
        switches: 300.0,
    };
    const TICK: Duration = Duration::from_millis(100);

    /// A worker of `cpus` processors and a machine that may have `most` of its
    /// own away. Each of the machine's processors does as its program does, and
    /// those at home share the worker's.
    struct World {
        judge: Judge,
        now: Duration,
        cpus: f64,
        most: usize,
        may_go: Vec<u32>,
        programs: Vec<Did>,
        away: Vec<usize>,
        moves: usize,
        is_larger: bool,
    }

    impl World {
        fn new(cpus: usize, most: usize, programs: Vec<Did>) -> Self {
            Self {
                judge: Judge::default(),
                now: Duration::ZERO,
                cpus: cpus as f64,
                most,
                may_go: (1..programs.len() as u32).collect(),
                programs,
                away: Vec::new(),
                moves: 0,
                is_larger: false,
            }
        }

        /// A machine that has more processors than its worker: the last `most`
        /// belong to others.
        fn larger(cpus: usize, programs: Vec<Did>) -> Self {
            let all = programs.len();
            Self {
                may_go: (cpus as u32..all as u32).collect(),
                is_larger: true,
                ..Self::new(cpus, all - cpus, programs)
            }
        }

        /// How much of the time the machine's programs run, in processors: one
        /// that shares memory with the others runs as well as they do while all
        /// are at home.
        fn look(&mut self) -> f64 {
            let at_home: Vec<usize> = (0..self.programs.len())
                .filter(|cpu| !self.away.contains(cpu))
                .collect();
            let wants: f64 = at_home
                .iter()
                .map(|cpu| {
                    if self.programs[*cpu] == SLEEPS {
                        0.0
                    } else {
                        1.0
                    }
                })
                .sum();
            let share = (self.cpus / wants.max(1.0)).min(1.0);
            let home: Vec<(usize, Did)> = at_home
                .iter()
                .map(|cpu| {
                    (
                        *cpu,
                        match self.programs[*cpu] {
                            SLEEPS => SLEEPS,
                            // It waits for those that are away in its turn.
                            LOSES if self.is_larger && !self.away.is_empty() => LOSES,
                            _ => Did {
                                ran: share,
                                waited: 1.0 - share,
                                paged: 0.0,
                                ..self.programs[*cpu]
                            },
                        },
                    )
                })
                .collect();
            let away: Vec<(usize, Did)> = self
                .away
                .iter()
                .map(|cpu| (*cpu, self.programs[*cpu]))
                .collect();
            let room = match self.is_larger {
                true => self.cpus - home.iter().map(|(_, did)| did.ran).sum::<f64>(),
                false => self.cpus - wants,
            };
            let room = room.max(0.0);
            let moves = match self.is_larger {
                true => self
                    .judge
                    .look_at_larger(self.now, &self.may_go, &home, &away, room),
                false => self
                    .judge
                    .look(self.now, self.most, &self.may_go, &home, &away, room),
            };
            for step in moves {
                self.moves += 1;
                match step {
                    Move::Send(cpu) => self.away.push(cpu),
                    Move::Fetch(cpu) => self.away.retain(|away| *away != cpu),
                }
            }
            self.now += TICK;
            home.iter().chain(&away).map(|(_, did)| did.ran).sum()
        }

        fn looks(&mut self, seconds: u64) -> f64 {
            let looks = seconds * 10;
            (0..looks).map(|_| self.look()).sum::<f64>() / looks as f64
        }
    }

    #[test]
    fn what_a_worker_has_no_room_for_goes_over_and_the_first_never() {
        let mut world = World::new(16, 8, vec![COMPUTES; 24]);
        world.looks(5);
        assert_eq!(world.away.len(), 8);
        assert!(!world.away.contains(&0));
        assert!(world.looks(60) > 23.9);
        assert_eq!(world.moves, 8, "and they stay");
    }

    #[test]
    fn processors_that_belong_to_other_workers_are_there_asleep_and_awake() {
        let mut world = World::larger(2, vec![SLEEPS; 8]);
        world.looks(5);
        assert_eq!((world.away.len(), world.moves), (6, 6));
        for work in [COMPUTES, SLEEPS, COMPUTES] {
            world.programs.fill(work);
            world.looks(20);
        }
        assert_eq!((world.away.len(), world.moves), (6, 6), "they stay");
        assert!(world.looks(10) > 7.9, "and none is waited for");
    }

    #[test]
    fn those_of_a_larger_machine_that_lose_are_home_most_of_the_time() {
        let mut world = World::larger(2, vec![LOSES; 8]);
        world.looks(600);
        assert!(world.moves < 200, "{}", world.moves);
        let away = |world: &mut World| {
            let looks = (0..1200).filter(|_| {
                world.look();
                !world.away.is_empty()
            });
            looks.count()
        };
        let many = away(&mut world);
        assert!(many < 120, "away at {many} of 1200 looks");
        // What comes after them computes, and has all of its processors soon.
        world.programs.fill(COMPUTES);
        world.looks(90);
        assert!(world.looks(10) > 7.9);
    }

    #[test]
    fn one_that_waits_for_pages_stays_away_while_there_is_no_room_for_it_at_home() {
        const WAITS: Did = Did {
            ran: 0.35,
            paged: 0.65,
            ..COMPUTES
        };
        let mut programs = vec![COMPUTES; 2];
        programs.extend([WAITS; 6]);
        let mut world = World::larger(2, programs);
        world.looks(60);
        assert_eq!((world.away.len(), world.moves), (6, 6), "it gains there");
        // The two at home are through with their work.
        world.programs[..2].fill(SLEEPS);
        world.looks(8);
        assert!(world.away.len() < 6, "there is room for it now");
        // One that gets next to nothing done is better off waiting at home.
        let mut programs = vec![COMPUTES; 7];
        programs.push(Did {
            ran: 0.05,
            paged: 0.95,
            ..COMPUTES
        });
        let mut world = World::larger(2, programs);
        world.looks(8);
        assert_eq!(world.away.len(), 5);
        assert!(!world.away.contains(&7));
    }

    #[test]
    fn only_those_go_that_may() {
        let mut world = World::new(16, 8, vec![COMPUTES; 24]);
        world.may_go = (16..24).collect();
        world.looks(5);
        world.away.sort_unstable();
        assert_eq!(world.away, (16..24).collect::<Vec<_>>());
    }

    #[test]
    fn a_machine_with_little_to_do_stays_whole() {
        let mut programs = vec![SLEEPS; 24];
        programs[..16].fill(COMPUTES);
        let mut world = World::new(16, 8, programs);
        world.looks(60);
        assert_eq!((world.away.len(), world.moves), (0, 0));
    }

    #[test]
    fn programs_that_keep_the_kernel_busy_stay_home() {
        let mut world = World::new(16, 16, vec![IN_THE_KERNEL; 32]);
        world.looks(60);
        assert_eq!(world.moves, 0);
        world.programs[4..].fill(COMPUTES);
        world.looks(5);
        assert_eq!(world.away.len(), 16);
        assert!(world.away.iter().all(|cpu| *cpu >= 4));
    }

    #[test]
    fn those_go_that_run_one_program_steadily() {
        let mut programs = vec![COMPUTES; 24];
        programs[8..].fill(TAKES_TURNS);
        let mut world = World::new(16, 8, programs);
        world.looks(60);
        let mut away = world.away.clone();
        away.sort_unstable();
        assert_eq!((away, world.moves), ((1..8).collect(), 7));
    }

    /// Between two stretches of computing the machine reads its files, say:
    /// all are home within a second.
    #[test]
    fn all_come_back_together_once_the_worker_has_room_for_what_they_do() {
        let mut world = World::new(16, 16, vec![COMPUTES; 32]);
        world.looks(5);
        assert_eq!(world.away.len(), 16);
        world.programs = vec![SLEEPS; 32];
        world.programs[..6].fill(IN_THE_KERNEL);
        world.looks(1);
        assert!(world.away.is_empty(), "{:?}", world.away);
    }

    #[test]
    fn a_machine_that_waits_for_a_moment_alone_stays_whole() {
        let mut world = World::new(4, 4, vec![SLEEPS; 8]);
        for _ in 0..20 {
            world.programs.fill(COMPUTES);
            (0..7).for_each(|_| _ = world.look());
            world.programs.fill(SLEEPS);
            (0..3).for_each(|_| _ = world.look());
        }
        assert_eq!(world.moves, 0);
    }

    #[test]
    fn it_comes_back_once_it_sleeps_and_goes_again_for_more() {
        let mut world = World::new(2, 2, vec![COMPUTES; 4]);
        world.looks(3);
        assert_eq!(world.away.len(), 2);
        let gone = world.away.clone();
        for cpu in &gone {
            world.programs[*cpu] = SLEEPS;
        }
        world.looks(3);
        assert!(world.away.is_empty());
        for cpu in gone {
            world.programs[cpu] = COMPUTES;
        }
        world.looks(3);
        assert_eq!(world.away.len(), 2);
    }

    #[test]
    fn it_comes_back_once_its_worker_has_room() {
        let mut world = World::new(2, 2, vec![COMPUTES; 4]);
        world.looks(3);
        world.cpus = 16.0;
        world.looks(5);
        assert!(world.away.is_empty());
        world.looks(20);
        assert!(world.away.is_empty());
    }

    /// The worst case: every program loses. The machine is as fast as with
    /// nothing lent but for a hundredth or so, however long it runs.
    #[test]
    fn programs_that_lose_are_brought_home_and_tried_ever_more_seldom() {
        let mut world = World::new(2, 2, vec![LOSES; 4]);
        world.looks(60);
        let first_minute = world.moves;
        world.moves = 0;
        let ran = world.looks(600);
        assert!(ran > 0.985 * 2.0, "{ran}");
        let a_minute = world.moves / 10;
        assert!(
            a_minute * 2 <= first_minute,
            "{a_minute} after {first_minute}"
        );
    }

    /// None of those that are away waits for many pages, but those at home
    /// are held up by it: the machine gets less done than whole.
    #[test]
    fn a_machine_that_gains_nothing_is_whole_again() {
        let mut judge = Judge::default();
        let (mut away, mut whole) = (Vec::new(), 0);
        for look in 0..6000 {
            let share = if away.is_empty() { 0.5 } else { 0.35 };
            let does = |cpu: &usize| {
                let ran = if away.contains(cpu) { 0.7 } else { share };
                let did = Did {
                    ran,
                    waited: if away.contains(cpu) { 0.0 } else { 1.0 - ran },
                    paged: if away.contains(cpu) { 0.3 } else { 0.0 },
                    again: 0.0,
                    slowed: 0.0,
                    kernel: if away.is_empty() { 0.05 } else { 0.4 },
                    switches: 4.0,
                };
                (*cpu, did)
            };
            let home: Vec<_> = (0..8)
                .filter(|cpu| !away.contains(cpu))
                .map(|cpu| does(&cpu))
                .collect();
            let gone: Vec<_> = away.iter().map(does).collect();
            let moves = judge.look(TICK * look, 4, &[1, 2, 3, 4, 5, 6, 7], &home, &gone, 0.0);
            whole += usize::from(away.is_empty());
            for step in moves {
                match step {
                    Move::Send(cpu) => away.push(cpu),
                    Move::Fetch(cpu) => away.retain(|gone| *gone != cpu),
                }
            }
        }
        assert!((5300..5990).contains(&whole), "{whole}");
    }

    /// What lost is no reason to leave what comes after it at home.
    #[test]
    fn a_program_that_begins_after_one_that_lost_is_sent_at_once() {
        let mut world = World::new(2, 2, vec![LOSES; 4]);
        world.looks(120);
        assert!(world.judge.rest > REST);
        world.programs.fill(SLEEPS);
        world.looks(1);
        world.programs.fill(COMPUTES);
        world.looks(1);
        assert_eq!(world.away.len(), 2);
    }

    /// Each stretch of computing ends in the kernel: files are closed, memory
    /// is freed. That is no reason to leave the next one at home.
    #[test]
    fn a_program_that_computes_again_and_again_is_sent_each_time() {
        let mut world = World::new(16, 16, vec![SLEEPS; 32]);
        for _ in 0..12 {
            world.programs.fill(COMPUTES);
            world.looks(10);
            assert_eq!(world.away.len(), 16);
            world.programs.fill(LOSES);
            world.looks(2);
            world.programs.fill(SLEEPS);
            world.looks(1);
        }
        assert_eq!(world.judge.rest, REST);
    }

    /// Some of the programs write what those at home do, the others compute
    /// alone: the room is theirs within seconds, and stays.
    #[test]
    fn others_go_soon_in_the_place_of_a_few_that_lose() {
        let mut programs = vec![COMPUTES; 32];
        programs[27..].fill(LOSES);
        let mut world = World::new(16, 16, programs);
        world.looks(2);
        assert!(world.away.iter().any(|cpu| *cpu >= 27), "{:?}", world.away);
        world.looks(7);
        assert_eq!(world.away.len(), 16);
        assert!(world.away.iter().all(|cpu| *cpu < 27), "{:?}", world.away);
        assert_eq!(world.judge.rest, REST);
    }

    #[test]
    fn a_machine_that_gains_again_is_tried_soon_again() {
        let mut world = World::new(2, 2, vec![LOSES; 4]);
        world.looks(300);
        assert!(world.judge.rest > REST);
        world.programs = vec![COMPUTES; 4];
        world.looks(180);
        assert_eq!(world.away.len(), 2);
        assert_eq!(world.judge.rest, REST);
    }

    #[test]
    fn fewer_may_be_away_from_now_on() {
        let mut world = World::new(2, 2, vec![COMPUTES; 4]);
        world.looks(3);
        world.most = 1;
        world.looks(1);
        assert_eq!(world.away.len(), 1);
        world.most = 0;
        world.looks(1);
        assert!(world.away.is_empty());
    }

    /// A program that waits for a page now and then, as any does, stays.
    #[test]
    fn what_the_machine_gains_nothing_by_is_found_after_a_while_and_what_has_just_gone_is_not() {
        let paged = |paged, again, kernel| Did {
            ran: 1.0 - paged,
            paged,
            again,
            kernel,
            ..COMPUTES
        };
        // At which look it is found, at home so and away so.
        let found = |home: Did, away: Did| {
            let mut judge = Judge::default();
            let (home, away) = ([(0, home), (1, home)], [(2, away), (3, COMPUTES)]);
            (1..100u32).find(|look| {
                let now = *look * TICK;
                judge.look_at_larger(now, &[2, 3], &home, &away, 0.0);
                match judge.gain_nothing(now, &home, &away).as_slice() {
                    [] => false,
                    found => {
                        assert_eq!(found, [2]);
                        true
                    }
                }
            })
        };
        let chatty = paged(0.4, 0.4, 0.95);
        assert_eq!(found(COMPUTES, chatty), Some(36), "it is in the kernel");
        assert_eq!(
            found(COMPUTES, paged(0.95, 0.0, 0.0)),
            None,
            "its memory comes"
        );
        let writes = paged(0.3, 0.3, 0.2);
        assert_eq!(found(COMPUTES, writes), None, "it gains all the same");
        let waits = paged(0.2, 0.0, 0.5);
        assert_eq!(found(waits, writes), None, "more than those at home lose");
        let waits = paged(0.5, 0.0, 0.5);
        assert_eq!(found(waits, writes), Some(36), "they lose more");
        assert_eq!(found(waits, COMPUTES), None, "not on its account");
    }

    #[test]
    fn one_that_is_slowed_all_along_comes_home_once_there_is_a_processor_for_it() {
        // It runs half of the time, and meets protected pages for a third of it.
        let slowed = Did {
            ran: 0.5,
            paged: 0.37,
            again: 0.37,
            ..COMPUTES
        };
        let away: Vec<_> = (2..8).map(|cpu| (cpu, slowed)).collect();
        let mut judge = Judge::default();
        let mut now = Duration::ZERO;
        let mut looks = |room: f64, seconds: u32| {
            for _ in 0..seconds * 10 {
                now += Duration::from_millis(100);
                let moves = judge.look_at_larger(now, &[], &[(0, SLEEPS)], &away, room);
                if !moves.is_empty() {
                    return moves.len();
                }
            }
            0
        };
        assert_eq!(looks(0.1, 20), 0, "those at home have it busy");
        assert_eq!(looks(1.7, 5), 2, "as many as there is room for");
    }

    /// Looks ten times a second for so many seconds: at how many of them the machine was
    /// left alone, and after how many that was so first.
    fn alone(judge: &mut Judge, from: u64, seconds: u64, home: Did, away: Did) -> (u64, u64) {
        let (mut first, mut many) = (None, 0);
        for at in 0..seconds * 10 {
            let now = Duration::from_millis((from * 10 + at) * 100);
            // What was told to come home is there at the next look.
            let away = if first.is_some() { SLEEPS } else { away };
            let (home, away) = ([(0, home), (1, home)], [(2, away), (3, away)]);
            if judge.is_better_alone(now, 2, &home, &away).is_some() {
                many += 1;
                first.get_or_insert(at);
            }
        }
        (many, first.unwrap_or(u64::MAX))
    }

    #[test]
    fn a_machine_that_gets_less_done_with_some_away_is_left_alone_for_longer_each_time() {
        // At home each waits for pages a third of the time, and those away most of it.
        let held_up = Did {
            ran: 0.6,
            paged: 0.4,
            ..COMPUTES
        };
        let waits = Did {
            ran: 0.2,
            paged: 0.8,
            ..COMPUTES
        };
        let mut judge = Judge::default();
        let (many, first) = alone(&mut judge, 0, 10, held_up, waits);
        assert!(
            (38..=40).contains(&first),
            "a second to tell and three to be sure: {first}"
        );
        assert_eq!(many, 100 - first, "it has its rest until then");
        // It is given another try.
        let (many, first) = alone(&mut judge, 12, 20, held_up, waits);
        assert!(
            (38..=40).contains(&first) && many >= 160,
            "twice as long: {many}"
        );
        // Another program begins anew.
        assert_eq!(alone(&mut judge, 60, 2, SLEEPS, SLEEPS).0, 0);
        assert!((79..=82).contains(&alone(&mut judge, 62, 20, held_up, waits).0));
    }

    /// A program that bound its threads to processors that are away, and whose threads write
    /// the same memory: nothing can bring the threads home, so the processors come, stay for
    /// as long as the machine is left alone, and then it is tried again.
    #[test]
    fn threads_that_cannot_leave_a_processor_bring_it_home() {
        let mut judge = Judge::default();
        let waits = Did {
            ran: 0.1,
            paged: 0.9,
            ..Did::default()
        };
        let runs = Did {
            ran: 0.25,
            waited: 0.75,
            ..Did::default()
        };
        let (mut is_home, mut came, mut went, mut at_home) = (false, Vec::new(), Vec::new(), 0);
        for look in 0..3000 {
            let now = Duration::from_millis(100 * look);
            let all: Vec<_> = (0..4)
                .map(|cpu| (cpu, if is_home { runs } else { waits }))
                .collect();
            let (home, away) = all.split_at(if is_home { 4 } else { 2 });
            let alone = judge.is_better_alone(now, 2, home, away).is_some();
            let stuck = judge.cannot_leave(now, alone, away);
            at_home += u32::from(is_home);
            if !stuck.is_empty() {
                assert_eq!(stuck, [2, 3]);
                is_home = true;
                came.push(now);
            } else if is_home && judge.may_go_again(now) {
                is_home = false;
                went.push(now);
            }
        }
        assert!(came[0] < Duration::from_secs(7), "{came:?}");
        let rests: Vec<_> = came
            .iter()
            .zip(&went)
            .map(|(came, went)| *went - *came)
            .collect();
        assert!(rests.is_sorted() && rests.len() >= 3, "{rests:?}");
        assert!(at_home > 2500, "at home for {at_home} of 3000 looks");
        // Threads that do leave take a moment, and no processor comes for them.
        let mut judge = Judge::default();
        let nothing = Did::default();
        for look in 0..200 {
            let now = Duration::from_millis(100 * look);
            let left = judge.together.until > Duration::ZERO;
            let there = if left { nothing } else { waits };
            let home = [(0, waits), (1, waits)];
            let away = [(2, there), (3, there)];
            let alone = judge.is_better_alone(now, 2, &home, &away).is_some();
            assert!(judge.cannot_leave(now, alone, &away).is_empty());
        }
    }

    /// What it had been waiting for before it came home is not held against what it runs as
    /// it goes again: that has its memory come after it first.
    #[test]
    fn one_that_was_at_home_settles_again_as_it_goes() {
        let mut judge = Judge::default();
        let at = |look: u64| Duration::from_millis(100 * look);
        let waits = Did {
            ran: 0.05,
            paged: 0.95,
            again: 0.8,
            ..Did::default()
        };
        let home = [(0, COMPUTES), (1, COMPUTES)];
        for look in 0..60 {
            judge.gain_nothing(at(look), &home, &[(2, waits)]);
        }
        for look in 60..200 {
            judge.gain_nothing(at(look), &home, &[]);
        }
        let first = (200..260).find(|look| {
            let found = judge.gain_nothing(at(*look), &home, &[(2, waits)]);
            !found.is_empty()
        });
        assert!(first.is_some_and(|look| look >= 225), "{first:?}");
    }

    /// Something that runs for a moment on each of them in turn holds none of them.
    #[test]
    fn a_moment_on_each_does_not_bring_them_home() {
        let mut judge = Judge::default();
        for look in 0..60_u64 {
            let runs = |cpu: usize| look % 6 == cpu as u64 - 2;
            let did = |cpu| if runs(cpu) { COMPUTES } else { Did::default() };
            let away: Vec<_> = (2..8).map(|cpu| (cpu, did(cpu))).collect();
            let now = Duration::from_millis(100 * look);
            assert!(judge.cannot_leave(now, true, &away).is_empty());
        }
    }

    #[test]
    fn a_machine_that_gains_or_has_little_to_do_is_not_left_alone() {
        let is_left = |home, away| alone(&mut Judge::default(), 0, 30, home, away).0 > 0;
        // It gains little by each, and something by all.
        let some = Did {
            ran: 0.5,
            paged: 0.5,
            ..COMPUTES
        };
        assert!(!is_left(COMPUTES, some));
        // One thread is all there is, and it is away.
        let half = Did {
            ran: 0.5,
            kernel: 0.02,
            ..SLEEPS
        };
        assert!(!is_left(SLEEPS, half));
        // Those at home are the kernel's for half of the time, as they would be alone.
        let serves = Did {
            kernel: 0.5,
            ..COMPUTES
        };
        assert!(!is_left(serves, some));
        assert!(is_left(COMPUTES, Did { ran: 0.05, ..some }));
    }

    #[test]
    fn a_program_that_is_there_for_a_moment_is_not_why_home_gets_no_more_done() {
        // One look in five something small runs away, as programs begin and end there.
        let mut judge = Judge::default();
        for at in 0..600u64 {
            let away = if at % 5 == 0 { COMPUTES } else { SLEEPS };
            let now = Duration::from_millis(at * 100);
            let home = [(0, COMPUTES), (1, COMPUTES)];
            let back = judge.is_better_alone(now, 2, &home, &[(2, away)]);
            assert!(back.is_none(), "after {at} looks");
        }
    }

    #[test]
    fn no_more_is_sent_away_while_those_at_home_wait_for_pages() {
        let waits = |paged| Did { paged, ..COMPUTES };
        let away = [(2, COMPUTES), (3, SLEEPS), (4, SLEEPS)];
        let mut judge = Judge::default();
        let mut free = |paged| judge.have_room_for_more(&[(0, waits(paged)), (1, COMPUTES)], &away);
        assert_eq!(free(0.1), [3, 4], "those that sleep");
        assert_eq!(free(0.9), [3, 4], "one look is little");
        assert!((0..9).any(|_| free(0.9).is_empty()));
        assert!((0..9).any(|_| free(0.0) == [3, 4]), "and goes by");
    }

    #[test]
    fn one_that_loses_a_little_stays() {
        let little = Did {
            ran: 0.8,
            waited: 0.0,
            paged: 0.2,
            again: 0.0,
            slowed: 0.0,
            kernel: 0.02,
            switches: 2.0,
        };
        let mut programs = vec![COMPUTES; 4];
        programs[2] = little;
        programs[3] = little;
        let mut world = World::new(2, 2, programs);
        world.looks(60);
        assert_eq!((world.away.len(), world.moves), (2, 2));
    }
}
