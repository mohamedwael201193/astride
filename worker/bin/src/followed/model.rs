//! Every order in which a home's death, a false alarm, a broken line and a failed point can happen,
//! decided by the functions that the worker itself runs ([`super::rules`]).
//!
//! `worker/try/halves/tla/Kept.tla` says the same of the protocol, in words of its own. This asks
//! the code, so that the two cannot part. What the machine is at is a number that grows, and what it
//! sends has the number of that moment. Then: who heard something hears of nothing that is before it.

use std::collections::{BTreeMap, HashSet, VecDeque};

use super::rules::{self, Counts, Next, Place, Point, Takes};

/// How far it goes.
#[derive(Debug, Clone, Copy)]
struct Most {
    at: u8,
    seq: u64,
    points: usize,
    breaks: u8,
}

/// As few as every mistake is found with still: other tests beside this one go by the clock.
const FEW: Most = Most {
    at: 1,
    seq: 4,
    points: 4,
    breaks: 1,
};
const MANY: Most = Most {
    at: 3,
    seq: 5,
    points: 4,
    breaks: 1,
};
/// A row's number: the journal begins anew with each line, so one is enough.
const ROW: u64 = 1;

/// One that the worker could have, and has not.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mistake {
    None,
    /// What is heard goes before the follower said that it is on its disk.
    GoesUnsaid,
    /// A save is taken though the machine went on there.
    NeverClosed,
    /// A point lets go by its home's own word, and the cluster has not agreed.
    PointUnagreed,
    /// A point counts as a save before one of its row is ready.
    SavedBeforeReady,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Line {
    None,
    Begun,
    Base,
    Live,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct Taken {
    place: Option<Place>,
    at: u8,
    ready: bool,
    failed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct World {
    up: bool,
    at: u8,
    /// What it sent and nobody has heard.
    queue: Vec<u8>,
    seq: u64,
    line: Line,
    is_whole: bool,
    /// The points of this row.
    row: Vec<usize>,
    /// How much of the queue goes with the save under way, and its number once it was taken.
    save: Option<(usize, Option<u64>)>,
    /// The point under way, and how much goes with it.
    point: Option<(usize, usize)>,
    to_there: VecDeque<(u64, u8, bool)>,
    to_home: VecDeque<u64>,
    last: Place,
    disk: BTreeMap<u64, u8>,
    closed: bool,
    points: Vec<Taken>,
    exists: bool,
    went: Option<u8>,
    refused: bool,
    heard: u8,
    breaks: u8,
}

const fn at(seq: u64) -> Place {
    Place { epoch: ROW, seq }
}

impl World {
    fn new() -> Self {
        let first = Taken {
            place: None,
            at: 0,
            ready: true,
            failed: false,
        };
        Self {
            up: true,
            at: 0,
            queue: Vec::new(),
            seq: 0,
            line: Line::None,
            is_whole: true,
            row: Vec::new(),
            save: None,
            point: None,
            to_there: VecDeque::new(),
            to_home: VecDeque::new(),
            last: Place::default(),
            disk: BTreeMap::new(),
            closed: false,
            points: vec![first],
            exists: true,
            went: None,
            refused: false,
            heard: 0,
            breaks: 0,
        }
    }

    fn hears(&mut self, many: usize) {
        for one in self.queue.drain(..many) {
            self.heard = self.heard.max(one);
        }
    }

    /// The cluster has one of this row, ready.
    fn has_ready(&self) -> bool {
        self.row.iter().any(|one| self.points[*one].ready)
    }

    fn sends(&mut self) {
        self.seq += 1;
        let is_whole = std::mem::take(&mut self.is_whole);
        self.to_there.push_back((self.seq, self.at, is_whole));
    }

    /// What its home may do next.
    fn at_home(&self, most: Most, mistake: Mistake, all: &mut Vec<Self>) {
        let mut can = |does: &dyn Fn(&mut Self)| {
            let mut next = self.clone();
            does(&mut next);
            all.push(next);
        };
        if self.at < most.at {
            can(&|next| next.at += 1);
        }
        if self.queue.len() < 2 && self.at > self.queue.last().copied().unwrap_or(self.heard) {
            can(&|next| next.queue.push(next.at));
        }
        match self.save {
            None if self.line == Line::Live && !self.queue.is_empty() => {
                can(&|next| next.save = Some((next.queue.len(), None)));
            }
            Some((mark, None)) if self.seq < most.seq => can(&|next| {
                next.sends();
                next.save = Some((mark, Some(next.seq)));
            }),
            Some((mark, Some(seq))) => {
                let said = self.to_home.front().map(|said| at(*said));
                if rules::is_there(said, at(seq)) || mistake == Mistake::GoesUnsaid {
                    can(&|next| {
                        next.to_home.pop_front();
                        next.hears(mark);
                        next.save = None;
                        if let Some((_, waits)) = &mut next.point {
                            *waits = waits.saturating_sub(mark);
                        }
                    });
                } else if said.is_some() {
                    can(&|next| {
                        next.to_home.pop_front();
                    });
                }
            }
            None | Some(_) => {}
        }
        if self.save.is_none() && !self.to_home.is_empty() {
            can(&|next| {
                next.to_home.pop_front();
            });
        }
        if self.line == Line::None && !self.closed {
            can(&|next| (next.line, next.last) = (Line::Begun, Place::default()));
        }
        if self.line != Line::None && self.breaks < most.breaks {
            can(&|next| {
                next.breaks += 1;
                (next.line, next.is_whole, next.save) = (Line::None, true, None);
                next.row.clear();
                next.to_there.clear();
                next.to_home.clear();
            });
        }
        if self.line == Line::Base && self.has_ready() {
            can(&|next| next.line = Line::Live);
        }
        if self.point.is_none()
            && self.save.is_none()
            && self.exists
            && self.points.len() < most.points
            && self.seq < most.seq
        {
            can(&|next| next.takes_point(mistake));
        }
        if let Some((point, mark)) = self.point {
            let known = self.points[point];
            let known = Point {
                ready: known.ready || mistake == Mistake::PointUnagreed,
                failed: known.failed,
            };
            let does = rules::next(self.exists, true, Some(Some(known)), Default::default());
            match does {
                Next::Goes => can(&|next| {
                    next.hears(mark);
                    next.point = None;
                    if let Some((waits, _)) = &mut next.save {
                        *waits = waits.saturating_sub(mark);
                    }
                }),
                Next::NoPoint => can(&|next| next.point = None),
                Next::Leaves | Next::Opens | Next::NobodyKeepsIt | Next::Waits => {}
            }
        }
    }

    fn takes_point(&mut self, mistake: Mistake) {
        let number = self.points.len();
        let has_base = matches!(self.line, Line::Base | Line::Live);
        let has_ready = has_base && (self.has_ready() || mistake == Mistake::SavedBeforeReady);
        if self.line != Line::None {
            match rules::counts(has_ready) {
                Counts::AsASave => self.sends(),
                Counts::AsTheFirst => {
                    self.row.clear();
                    self.seq += 1;
                    (self.line, self.is_whole) = (Line::Base, true);
                }
            }
            self.row.push(number);
        }
        self.points.push(Taken {
            place: (self.line != Line::None).then_some(at(self.seq)),
            at: self.at,
            ready: false,
            failed: false,
        });
        // With a live row what is sent waits for its saves.
        let mark = if self.line == Line::Live {
            0
        } else {
            self.queue.len()
        };
        self.point = Some((number, mark));
    }

    /// What anybody else may do next.
    fn elsewhere(&self, mistake: Mistake, all: &mut Vec<Self>) {
        let mut can = |does: &dyn Fn(&mut Self)| {
            let mut next = self.clone();
            does(&mut next);
            all.push(next);
        };
        if let Some((seq, state, is_whole)) = self.to_there.front().copied() {
            let closed = self.closed && mistake != Mistake::NeverClosed;
            let takes = rules::takes(self.last, closed, at(seq), is_whole);
            // A row that begins may be written over the one before, or beside it.
            for writes_over in [false, true] {
                can(&|next| {
                    next.to_there.pop_front();
                    let Ok(takes) = takes else { return };
                    if takes == Takes::Begins && writes_over {
                        next.disk.clear();
                    }
                    next.disk.insert(seq, state);
                    next.last = at(seq);
                    next.to_home.push_back(seq);
                });
            }
        }
        for (number, point) in self.points.iter().enumerate() {
            if self.exists && !point.ready && !point.failed {
                can(&|next| next.points[number].ready = true);
                can(&|next| next.points[number].failed = true);
            }
        }
        if self.up {
            can(&|next| {
                next.up = false;
                next.to_home.clear();
            });
            can(&|next| {
                next.up = false;
                next.to_home.clear();
                next.to_there.clear();
            });
        }
        // Its home may be dead, or alive and silent: nobody can tell.
        if self.exists {
            can(&|next| next.exists = false);
        } else if self.went.is_none() && !self.refused {
            can(&|next| next.goes_on());
        }
    }

    fn goes_on(&mut self) {
        self.closed = true;
        let Some(point) = self.points.iter().rev().find(|point| point.ready) else {
            return;
        };
        let there: Vec<Place> = self.disk.keys().map(|seq| at(*seq)).collect();
        match rules::after(point.place, &there) {
            Ok(first) => {
                let last = self.disk.values().skip(first).last();
                self.went = Some(last.copied().unwrap_or(point.at));
            }
            Err(_) => self.refused = true,
        }
    }

    /// What a dead home had in its memory makes no difference any more.
    fn forgets(&mut self) {
        let Self {
            to_there,
            last,
            disk,
            closed,
            points,
            exists,
            ..
        } = self.clone();
        *self = Self {
            up: false,
            to_there,
            last,
            disk,
            closed,
            points,
            exists,
            went: self.went,
            refused: self.refused,
            heard: self.heard,
            ..Self::new()
        };
    }

    fn is_wrong(&self) -> Option<&'static str> {
        if self.went.is_some_and(|went| self.heard > went) {
            return Some("somebody heard what the machine that went on does not know");
        }
        self.refused.then_some("it did not go on")
    }
}

/// Goes through all that can come of the beginning: how many, or the first that is wrong.
fn all(most: Most, mistake: Mistake) -> Result<usize, (&'static str, Box<World>)> {
    let mut seen = HashSet::from([World::new()]);
    let mut open = VecDeque::from([World::new()]);
    let mut after = Vec::new();
    while let Some(world) = open.pop_front() {
        if let Some(why) = world.is_wrong() {
            return Err((why, Box::new(world)));
        }
        if world.up {
            world.at_home(most, mistake, &mut after);
        }
        world.elsewhere(mistake, &mut after);
        for mut next in after.drain(..) {
            if !next.up {
                next.forgets();
            }
            if seen.insert(next.clone()) {
                open.push_back(next);
            }
        }
    }
    Ok(seen.len())
}

fn holds(most: Most) {
    match all(most, Mistake::None) {
        Ok(many) => {
            println!("{many} states");
            assert!(many > 10_000, "only {many} states were reached");
        }
        Err((why, world)) => panic!("{why}: {world:#?}"),
    }
}

#[test]
fn whatever_dies_and_whenever_nothing_that_was_heard_is_undone() {
    holds(FEW);
}

#[test]
#[ignore = "it takes minutes: cargo test --release -p virtax-worker followed::model -- --ignored"]
fn nor_with_more_of_everything() {
    holds(MANY);
}

#[test]
fn each_planted_mistake_is_found() {
    for mistake in [
        Mistake::GoesUnsaid,
        Mistake::NeverClosed,
        Mistake::PointUnagreed,
        Mistake::SavedBeforeReady,
    ] {
        let found = all(FEW, mistake).expect_err("it is found");
        println!("{mistake:?}: {}", found.0);
    }
}
