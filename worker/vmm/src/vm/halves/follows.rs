//! What follows a processor to the other side.
//!
//! What its program used last goes ahead of it ([`super::along`]), as much as
//! holds it up for no longer than a moment. A program that works on a hundred
//! megabytes would ask for the rest page by page, and stand still for a second
//! or more in all. So the rest follows while the program runs there already,
//! as its page tables name it, at the speed of the connection. What is asked
//! for meanwhile goes first: a little is on its way at a time, and no more
//! until that is through.
//!
//! A processor seldom goes, and programs come and go: the machine's kernel puts one
//! on a processor that has been away for long, and no half is told. What each processor
//! there is at stands in every lot, though ([`super::kept`]). So a program that home
//! has not seen there of late is followed by its memory in the same way.
//!
//! None of this is needed for the memory to be right: a page that follows is
//! one that goes along, by the same rules.

use std::collections::{HashMap, VecDeque};

use super::along::{page_at, used_and_tables};
use super::pages::Need;
use super::*;

/// The most that follows one processor, in pages: 256 MiB.
const MOST: usize = 65_536;
/// How many go in one step, and how much may be on its way before the next.
const STEP: usize = 64;
pub(super) const ON_ITS_WAY: usize = 512 << 10;
/// How long is waited for the connection to take what is on its way.
const LOOKS_EVERY: Duration = Duration::from_micros(100);

/// A program that was not seen at a half for this long comes there anew.
const AWAY_FOR: Duration = Duration::from_secs(1);

/// A processor that left or came upon a program, and the memory this runs in.
struct Left {
    id: usize,
    top: u64,
    levels: u8,
    /// Where the kernel keeps what is the thread's that goes, and in how many pages; and
    /// whether others of its program run: known if the machine said so before it went.
    told: Option<(Vec<(u64, u64)>, bool)>,
}

/// The port on which a thread says that it goes to a processor that is away, from
/// `guest/kernel/c/split.c`: which one, and in a bit whether others of its program run.
pub const GOES: u16 = 0xe9;
const GOES_SHARES: u32 = 1 << 16;

#[derive(Default)]
pub(super) struct Follows {
    left: Mutex<VecDeque<Left>>,
    more: Condvar,
    seen: Mutex<Seen>,
    /// On the far side: the pages that came after each program, by the page its tables
    /// begin with, and when it was last seen to run here.
    guests: Mutex<HashMap<u32, (Vec<u64>, Instant)>>,
}

/// A program that has not run for this long on a far half is through there, or sleeps.
/// It is seen with each lot, and those may be half a second apart ([`super::kept`]).
const THROUGH_AFTER: Duration = Duration::from_millis(1500);
/// How often it is looked for those.
const LOOKS_FOR_THEM: Duration = Duration::from_millis(50);
/// Of how many programs it is remembered.
const MOST_SEEN: usize = 4096;

/// Which programs were seen at which half, by where their tables begin, and when.
#[derive(Default)]
struct Seen(HashMap<(usize, u64), Instant>);

impl Seen {
    /// The program is at the half at the end of `way`: whether it has just come there.
    fn comes(&mut self, way: usize, top: u64, now: Instant) -> bool {
        if self.0.len() >= MOST_SEEN {
            self.0.retain(|_, seen| now - *seen < AWAY_FOR);
            if self.0.len() >= MOST_SEEN {
                self.0.clear();
            }
        }
        let was_there = |seen: Instant| now - seen < AWAY_FOR;
        !self.0.insert((way, top), now).is_some_and(was_there)
    }
}

impl Half {
    /// Processor `id` has just left: what its program uses is to follow.
    pub(super) fn is_followed(&self, id: usize, state: &saved::Processor) -> anyhow::Result<()> {
        let (top, levels) = arch::page_tables(state)?;
        let top = top & self.whose;
        lock(&self.follows.seen).comes(self.seat(id)?.way(), top, Instant::now());
        if !self.runs_elsewhere(id, top) {
            self.is_to_follow(Left {
                id,
                top,
                levels,
                told: None,
            });
        }
        Ok(())
    }

    fn is_to_follow(&self, next: Left) {
        let mut left = lock(&self.follows.left);
        // The machine says so as often as it likes: what went to a processor before this
        // one is no more to follow it.
        left.retain(|before| before.id != next.id);
        left.push_back(next);
        drop(left);
        self.follows.more.notify_one();
    }

    /// At home, which has just heard what the processors at the end of `way` run: what
    /// a program uses that came there since is to follow it.
    pub(super) fn follow_programs(&self, way: usize, runs: &[kept::Runs]) {
        let now = Instant::now();
        let mut seen = lock(&self.follows.seen);
        for one in runs.iter().filter(|one| one.in_program) {
            if seen.comes(way, one.top, now) {
                self.is_to_follow(Left {
                    id: one.cpu,
                    top: one.top,
                    levels: one.levels,
                    told: None,
                });
            }
        }
    }

    /// At home, on the thread of a processor whose program is about to go to another that
    /// is away, as it `says`: its memory is to go now, and what names it.
    pub fn goes(&self, vcpu: &VcpuFd, says: u32) -> anyhow::Result<()> {
        let id = (says & !GOES_SHARES) as usize;
        let seat = self.seat(id)?;
        if seat.here.load(Ordering::Acquire) {
            return Ok(());
        }
        let arch::Goes { top, levels, own } = arch::goes(vcpu)?;
        let top = top & self.whose;
        lock(&self.follows.seen).comes(seat.way(), top, Instant::now());
        self.is_to_follow(Left {
            id,
            top,
            levels,
            told: Some((own, says & GOES_SHARES != 0)),
        });
        Ok(())
    }

    /// On the far side, on the thread of a processor whose program is about to go home, as
    /// it `says`: its memory is to go now. Else it asked for that at home a page at a
    /// time, each a way there and back, and stood still for longer than it had computed here.
    pub(super) fn goes_home_with(&self, vcpu: &VcpuFd, says: u32) -> anyhow::Result<()> {
        if says & GOES_SHARES != 0 {
            // Others of its threads use the memory on.
            return Ok(());
        }
        let arch::Goes { top, levels, .. } = arch::goes(vcpu)?;
        let top = top & self.whose;
        // It is no guest here any more.
        lock(&self.follows.guests).remove(&u32::try_from(top >> 12).unwrap_or(0));
        self.is_to_follow(Left {
            id: says as usize,
            top,
            levels,
            told: Some((Vec::new(), false)),
        });
        Ok(())
    }

    /// Whether a processor other than `id` was last seen in the memory whose tables
    /// begin at `top`, wherever it is.
    fn is_shared(&self, id: usize, top: u64) -> bool {
        self.learns_tops(false);
        let elsewhere = self.line.lock().ways.iter().any(|way| {
            let runs = way.known.runs(self.whose);
            runs.iter().any(|one| one.cpu != id && one.top == top)
        });
        elsewhere || self.runs_elsewhere(id, top)
    }

    /// On the far side: this page came after the program whose tables begin with `of`.
    pub(super) fn came_after(&self, of: u32, page: u64) {
        let mut guests = lock(&self.follows.guests);
        let guest = guests
            .entry(of)
            .or_insert_with(|| (Vec::new(), Instant::now()));
        guest.0.push(page);
        guest.1 = Instant::now();
    }

    /// On the far side: a processor here was in the memory whose tables begin at `top`.
    pub(super) fn is_run(&self, top: u64) {
        let of = u32::try_from(top >> 12).unwrap_or(0);
        if let Some(guest) = lock(&self.follows.guests).get_mut(&of) {
            guest.1 = Instant::now();
        }
    }

    /// On the far side: what came after a program that is through goes back. Its memory
    /// is free then, and the kernel at home gives it to the next one, which would ask for
    /// each page and wait. Nothing here allocates of it: each worker's processors take
    /// memory of their own node first.
    fn guests_leave(&self) -> anyhow::Result<()> {
        let through: Vec<u64> = {
            let mut guests = lock(&self.follows.guests);
            let mut through = Vec::new();
            guests.retain(|_, (pages, seen)| {
                let stays = seen.elapsed() < THROUGH_AFTER;
                if !stays {
                    through.append(pages);
                }
                stays
            });
            through
        };
        let mut room = memory::Room::new();
        let mut went = 0;
        for some in through.chunks(STEP) {
            while !self.line.lock().ways[memory::HOME].has_room(ON_ITS_WAY) {
                if self.is_done() {
                    return Ok(());
                }
                std::thread::sleep(LOOKS_EVERY);
            }
            self.step(|talk| {
                for page in some {
                    if talk.pages.has(*page)? != pages::Has::Nothing {
                        went += u32::from(self.put_back(talk, *page, &mut room.goes)?.is_some());
                    }
                }
                Ok(())
            })?;
        }
        if !through.is_empty() {
            tracing::debug!(
                pages = through.len(),
                went,
                "what came after a program goes back"
            );
        }
        Ok(())
    }

    /// A thread of its own: sends what follows the processors that left.
    pub(super) fn follow(&self) -> anyhow::Result<()> {
        while !self.is_done() {
            let left = lock(&self.follows.left);
            let (mut left, _) = self
                .follows
                .more
                .wait_timeout_while(left, LOOKS_FOR_THEM, |left| left.is_empty())
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let next = left.pop_front();
            drop(left);
            if self.side == Side::Far {
                self.guests_leave()?;
            }
            let Some(next) = next else {
                continue;
            };
            self.follows_one(&next)?;
        }
        Ok(())
    }

    fn follows_one(&self, left: &Left) -> anyhow::Result<()> {
        let since = Instant::now();
        let shares = match &left.told {
            Some((_, shares)) => *shares,
            None => self.is_shared(left.id, left.top),
        };
        let mut pages = Vec::new();
        self.step(|talk| {
            let here = |page| talk.is_here(page);
            let (found, tables) = used_and_tables(&self.map, left.top, left.levels, MOST, &here);
            // What it needs before it can run at all goes first.
            if let Some((own, _)) = &left.told {
                let own = own
                    .iter()
                    .flat_map(|(at, many)| (0..*many).map(move |page| at + (page << 12)));
                pages.extend(
                    own.filter_map(|at| page_at(&self.map, left.top, left.levels, at, &here))
                        .chain(tables.into_iter().filter(|_| !shares))
                        .map(|page| (page, Need::Write)),
                );
            }
            // Those of its threads that are elsewhere use them on.
            pages.extend(found.into_iter().map(|(page, need)| match shares {
                true => (page, Need::Read),
                false => (page, need),
            }));
            Ok(())
        })?;
        let (way, goes_home) = match self.side {
            Side::Home => (self.seat(left.id)?.way(), false),
            Side::Far => (memory::HOME, true),
        };
        let before = self.counts.along.load(Ordering::Relaxed);
        let found = since.elapsed();
        for some in pages.chunks(STEP) {
            // One that is back here uses its memory here.
            while !self.line.lock().ways[way].has_room(ON_ITS_WAY) {
                if self.is_done() {
                    return Ok(());
                }
                std::thread::sleep(LOOKS_EVERY);
            }
            if self.is_done() || !goes_home && self.seat(left.id)?.here.load(Ordering::Acquire) {
                return Ok(());
            }
            self.send_all(way, some, u32::try_from(left.top >> 12).unwrap_or(0))?;
        }
        tracing::debug!(
            processor = left.id,
            told = left.told.is_some(),
            shares,
            pages = pages.len(),
            sent = self.counts.along.load(Ordering::Relaxed) - before,
            ?found,
            took = ?since.elapsed(),
            "a program's memory followed it"
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_comes_once_to_each_half_and_anew_after_it_was_away() {
        let (mut seen, now) = (Seen::default(), Instant::now());
        assert!(seen.comes(0, 7, now) && seen.comes(1, 7, now) && seen.comes(0, 8, now));
        let mut at = now;
        for _ in 0..30 {
            at += AWAY_FOR / 10;
            assert!(!seen.comes(0, 7, at), "it was there all along");
        }
        assert!(seen.comes(1, 7, at), "it was away from there");
        for top in 0..3 * MOST_SEEN as u64 {
            seen.comes(0, top << 12, at);
        }
        assert!(seen.0.len() <= MOST_SEEN, "a machine may have any number");
    }
}
