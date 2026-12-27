//! Which of a machine's processors run on the other worker: decided some
//! times a second, by what each of them does.
//!
//! A processor goes over only while that helps the machine, and comes back by
//! itself once it does not:
//!
//! - It goes when the machine has more to compute than it finds room for on
//!   its own worker: its processors wait for one of the worker's.
//! - It comes back when it sleeps, for a processor that has nothing to do is
//!   nowhere cheaper than at home; and when the worker has room for it again.
//! - And it comes back when its program loses by being away: one that writes
//!   the same memory as the programs at home waits for pages most of its time.
//!   The machine is left whole then for a while, and for longer each time that
//!   happens again, so that a machine whose programs all do so is as fast as
//!   if nothing were lent to it, but for a short try now and then.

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
}

impl Did {
    /// How much it had to do.
    fn wants(self) -> f64 {
        self.ran + self.waited + self.paged
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Move {
    Send(usize),
    Fetch(usize),
}

/// How long a processor that sleeps, or loses, is looked at before it is
/// fetched: some looks one after another, so that no short pause of a program
/// that computes has it go to and fro.
const LOOKS: u32 = 3;
/// How long one that went over is given before it is said to lose: what its
/// program uses goes over page by page, at first.
const WARMS: Duration = Duration::from_millis(1500);
/// How long the machine is left whole once a program lost by being away, at
/// first and at the most.
const REST: Duration = Duration::from_secs(2);
const LONGEST_REST: Duration = Duration::from_secs(120);
/// A processor that was away for this long and lost nothing shows that the
/// machine gains by it: the next rest is a short one again.
const GAINS_AFTER: Duration = Duration::from_secs(20);

#[derive(Debug, Clone, Copy, Default)]
struct Away {
    cpu: usize,
    since: Duration,
    slept: u32,
    lost: u32,
}

pub struct Judge {
    away: Vec<Away>,
    /// Looks one after another at which the worker had room for one more.
    roomy: u32,
    rest: Duration,
    /// None is sent before then.
    until: Duration,
}

impl Default for Judge {
    fn default() -> Self {
        Self {
            away: Vec::new(),
            roomy: 0,
            rest: REST,
            until: Duration::ZERO,
        }
    }
}

impl Judge {
    /// What to move `now` (any clock that only goes on), for a machine that
    /// may have `most` of its processors away: `home` and `away` are what its
    /// processors did on either side, and `room` how many processors of its
    /// own worker did nothing at all.
    pub fn look(
        &mut self,
        now: Duration,
        most: usize,
        home: &[(usize, Did)],
        away: &[(usize, Did)],
        room: f64,
    ) -> Vec<Move> {
        self.away
            .retain(|kept| away.iter().any(|(cpu, _)| *cpu == kept.cpu));
        let mut back = Vec::new();
        let mut lose = false;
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
            kept.slept = if did.wants() < 0.1 { kept.slept + 1 } else { 0 };
            let warm = now.saturating_sub(kept.since) >= WARMS;
            kept.lost = if warm && did.paged > 0.4 { kept.lost + 1 } else { 0 };
            if kept.lost >= LOOKS {
                back.push(*cpu);
                lose = true;
            } else if kept.slept >= LOOKS {
                back.push(*cpu);
            } else if now.saturating_sub(kept.since) >= GAINS_AFTER && kept.lost == 0 {
                self.rest = REST;
            }
        }
        if lose {
            // Once for all that came back at this look.
            self.until = now + self.rest;
            self.rest = (self.rest * 2).min(LONGEST_REST);
        }
        // More are away than may be: the last that went come back.
        let over = (away.len() - back.len()).saturating_sub(most);
        let last = away.iter().rev().map(|(cpu, _)| *cpu);
        let last: Vec<usize> = last.filter(|cpu| !back.contains(cpu)).take(over).collect();
        back.extend(last);
        let waits: f64 = home.iter().map(|(_, did)| did.waited).sum();
        self.roomy = if room >= 1.5 && waits < 0.2 { self.roomy + 1 } else { 0 };
        if back.is_empty() && self.roomy >= LOOKS {
            // The one that waits for pages most gains the most at home.
            back.extend(
                away.iter()
                    .max_by(|(_, one), (_, other)| one.paged.total_cmp(&other.paged))
                    .map(|(cpu, _)| *cpu),
            );
            self.roomy = 0;
        }
        if !back.is_empty() {
            return back.into_iter().map(Move::Fetch).collect();
        }
        if now < self.until {
            return Vec::new();
        }
        self.sent(most.saturating_sub(away.len()), home, waits)
            .into_iter()
            .map(Move::Send)
            .collect()
    }

    /// The processors to send, `most` of them: as many as wait for one all the
    /// time, those first that compute and wait for no pages of their own.
    /// Never the first, which keeps the machine's time.
    fn sent(&self, most: usize, home: &[(usize, Did)], waits: f64) -> Vec<usize> {
        if waits < 0.5 {
            return Vec::new();
        }
        let mut busy: Vec<(usize, Did)> = home
            .iter()
            .filter(|(cpu, did)| *cpu != 0 && did.ran + did.waited > 0.7)
            .copied()
            .collect();
        busy.sort_by(|(a, one), (b, other)| {
            let wants = |did: &Did| did.ran + did.waited - did.paged;
            wants(other).total_cmp(&wants(one)).then(b.cmp(a))
        });
        // As the kernel shares the worker out, all wait a little: together
        // they wait for this many.
        let short = waits.round().max(1.0) as usize;
        busy.into_iter()
            .take(short.min(most))
            .map(|(cpu, _)| cpu)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const COMPUTES: Did = Did { ran: 1.0, waited: 0.0, paged: 0.0 };
    const SLEEPS: Did = Did { ran: 0.01, waited: 0.0, paged: 0.0 };
    const LOSES: Did = Did { ran: 0.2, waited: 0.0, paged: 0.8 };
    const TICK: Duration = Duration::from_millis(250);

    /// A worker of `cpus` processors and a machine that may have `most` of its
    /// own away. Each of the machine's processors does as its program does, and
    /// those at home share the worker's.
    struct World {
        judge: Judge,
        now: Duration,
        cpus: f64,
        most: usize,
        programs: Vec<Did>,
        away: Vec<usize>,
        moves: usize,
    }

    impl World {
        fn new(cpus: usize, most: usize, programs: Vec<Did>) -> Self {
            Self {
                judge: Judge::default(),
                now: Duration::ZERO,
                cpus: cpus as f64,
                most,
                programs,
                away: Vec::new(),
                moves: 0,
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
                .map(|cpu| if self.programs[*cpu] == SLEEPS { 0.0 } else { 1.0 })
                .sum();
            let share = (self.cpus / wants.max(1.0)).min(1.0);
            let home: Vec<(usize, Did)> = at_home
                .iter()
                .map(|cpu| {
                    (*cpu, match self.programs[*cpu] == SLEEPS {
                        true => SLEEPS,
                        false => Did { ran: share, waited: 1.0 - share, paged: 0.0 },
                    })
                })
                .collect();
            let away: Vec<(usize, Did)> =
                self.away.iter().map(|cpu| (*cpu, self.programs[*cpu])).collect();
            let room = (self.cpus - wants).max(0.0);
            let moves = self.judge.look(self.now, self.most, &home, &away, room);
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
            let looks = seconds * 4;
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
    fn a_machine_with_little_to_do_stays_whole() {
        let mut programs = vec![SLEEPS; 24];
        programs[..16].fill(COMPUTES);
        let mut world = World::new(16, 8, programs);
        world.looks(60);
        assert_eq!((world.away.len(), world.moves), (0, 0));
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
        assert!(a_minute * 4 < first_minute, "{a_minute} after {first_minute}");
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
    fn one_that_loses_a_little_stays() {
        let little = Did { ran: 0.8, waited: 0.0, paged: 0.2 };
        let mut programs = vec![COMPUTES; 4];
        programs[2] = little;
        programs[3] = little;
        let mut world = World::new(2, 2, programs);
        world.looks(60);
        assert_eq!((world.away.len(), world.moves), (2, 2));
    }
}
