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
//! None of this is needed for the memory to be right: a page that follows is
//! one that goes along, by the same rules.

use std::collections::VecDeque;

use super::along::used;
use super::*;

/// The most that follows one processor, in pages: 256 MiB.
const MOST: usize = 65_536;
/// How many go in one step, and how much may be on its way before the next.
const STEP: usize = 64;
pub(super) const ON_ITS_WAY: usize = 512 << 10;
/// How long is waited for the connection to take what is on its way.
const LOOKS_EVERY: Duration = Duration::from_micros(100);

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
        while !self.is_done() {
            let left = lock(&self.follows.left);
            let (mut left, _) = self
                .follows
                .more
                .wait_timeout_while(left, BEATS, |left| left.is_empty())
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let Some(next) = left.pop_front() else {
                continue;
            };
            drop(left);
            self.follows_one(&next)?;
        }
        Ok(())
    }

    fn follows_one(&self, left: &Left) -> anyhow::Result<()> {
        let mut pages = Vec::new();
        self.line.step(|talk| {
            pages = used(&self.map, left.top, left.levels, MOST, &|page| {
                talk.is_here(page)
            });
            Ok(())
        })?;
        let way = self.seat(left.id)?.way();
        for some in pages.chunks(STEP) {
            // One that is back here uses its memory here.
            while !self.line.lock().ways[way].has_room(ON_ITS_WAY) {
                if self.is_done() {
                    return Ok(());
                }
                std::thread::sleep(LOOKS_EVERY);
            }
            if self.is_done() || self.seat(left.id)?.here.load(Ordering::Acquire) {
                return Ok(());
            }
            self.send_all(way, some)?;
        }
        Ok(())
    }
}
