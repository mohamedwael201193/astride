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
//! With it goes memory that nothing was written to yet, as much as the lent
//! processors' node has ([`arch::Far`]): the machine's kernel gives it to what
//! runs there, and each new page would else be fetched at its first touch. It
//! is empty, so that a page takes no more than the words that say so.
//!
//! And once no processor is on the far side any more, all that it alone has
//! goes home, before it is asked for: a machine that does not use what it is
//! lent has all of its memory on its own worker.
//!
//! None of this is needed for the memory to be right: a page that follows is
//! one that goes along, by the same rules.

use std::collections::VecDeque;

use super::along::{is_here, used};
use super::memory::Room;
use super::pages::{Has, Need};
use super::*;

/// The most that follows one processor, in pages: 256 MiB.
const MOST: usize = 65_536;
/// How many go in one step, and how much may be on its way before the next.
const STEP: usize = 64;
pub(super) const ON_ITS_WAY: usize = 512 << 10;
/// How long is waited for the connection to take what is on its way.
const LOOKS_EVERY: Duration = Duration::from_micros(100);
/// How soon it is looked again whether something is to follow.
const SOON: Duration = Duration::from_millis(20);
/// How many pages are looked at, and how many go at the most, in one step of
/// those that nobody waits for: empty ones, and those that go home.
const LOOKED_AT: u64 = 4096;
const IDLE_STEP: usize = 128;
/// How long no processor is on the far side before the pages go home as well.
const EMPTY_FOR: Duration = Duration::from_millis(300);

/// A processor that left, and the memory its program runs in.
struct Left {
    id: usize,
    top: u64,
    levels: u8,
}

#[derive(Default)]
pub(super) struct Follows {
    left: Mutex<VecDeque<Left>>,
    more: Condvar,
}

impl Half {
    /// Processor `id` has just left: what its program uses is to follow.
    pub(super) fn is_followed(&self, id: usize, state: &saved::Processor) -> anyhow::Result<()> {
        let (top, levels) = arch::page_tables(state)?;
        if !self.runs_elsewhere(id, top) {
            lock(&self.follows.left).push_back(Left { id, top, levels });
            self.follows.more.notify_one();
        }
        Ok(())
    }

    /// A thread of its own: sends what follows the processors that left.
    pub(super) fn follow(&self) -> anyhow::Result<()> {
        let mut room = Room::new();
        // Up to where the memory was gone through, while nothing changed.
        let (mut gone, mut since) = (0, Instant::now());
        while !self.is_done() {
            let far = self.seats.iter().enumerate().any(|(id, seat)| {
                seat.is_some() && self.is_away(id) == (self.side == Side::Home)
            });
            if far != (self.side == Side::Home) {
                (gone, since) = (0, Instant::now());
            }
            let idles = (far == (self.side == Side::Home) && since.elapsed() > EMPTY_FOR)
                .then(|| self.goes_on_idle(&mut gone, &mut room))
                .transpose()?
                .unwrap_or(false);
            let left = lock(&self.follows.left);
            let wait = if idles { LOOKS_EVERY } else { SOON };
            let (mut left, _) = self
                .follows
                .more
                .wait_timeout_while(left, wait, |left| left.is_empty())
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Some(next) = left.pop_front() {
                drop(left);
                self.follows_one(&next)?;
            }
        }
        Ok(())
    }

    /// A step of what nobody waits for, from page `gone` on: at home, empty
    /// memory of the lent processors' node goes over; on the far side, what it
    /// alone has goes home. Whether there is more.
    fn goes_on_idle(&self, gone: &mut u64, room: &mut Room) -> anyhow::Result<bool> {
        let all = self.memory.size().0 >> 12;
        let first = match self.side {
            Side::Home => self.node.map_or(all, |first| first >> 12),
            Side::Far => 0,
        };
        *gone = first.max(*gone);
        if *gone >= all || !self.line.lock().has_room(ON_ITS_WAY) {
            return Ok(*gone < all);
        }
        self.line.step(|talk| {
            let mut went = 0;
            let end = (*gone + LOOKED_AT).min(all);
            while *gone < end && went < IDLE_STEP {
                let page = *gone;
                *gone += 1;
                if talk.pages.get(page)?.has != Has::Write {
                    continue;
                }
                went += match self.side {
                    Side::Home if self.memory.is_empty(page)? => {
                        self.sends(talk, page, Need::Write, &mut room.goes)?;
                        1
                    }
                    Side::Home => 0,
                    Side::Far => usize::from(self.put_back(talk, page, &mut room.goes)?.is_some()),
                };
            }
            Ok(())
        })?;
        Ok(*gone < all)
    }

    fn follows_one(&self, left: &Left) -> anyhow::Result<()> {
        let mut pages = Vec::new();
        self.line.step(|talk| {
            pages = used(talk.twins.map(), left.top, left.levels, MOST, &|page| {
                is_here(talk, page)
            });
            Ok(())
        })?;
        for some in pages.chunks(STEP) {
            // One that is back here uses its memory here.
            while !self.line.lock().has_room(ON_ITS_WAY) {
                if self.is_done() {
                    return Ok(());
                }
                std::thread::sleep(LOOKS_EVERY);
            }
            if self.is_done() || self.seat(left.id)?.here.load(Ordering::Acquire) {
                return Ok(());
            }
            self.send_all(some)?;
        }
        Ok(())
    }
}
