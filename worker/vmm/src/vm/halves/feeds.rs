//! Pages that home writes all along and the far side reads: the time above
//! all, which home's kernel writes a thousand times a second in four pages,
//! and which every wake and every tick over there reads.
//!
//! Each writing makes the far side's copy an old one, and the next read there
//! is one more way there and back. For such a page home sends the new one
//! along by itself, a moment after it was written. The page is as it is by the
//! rules, no more and no less: only who speaks first is another.
//!
//! Home learns which pages these are by how they are asked for, and the far
//! side says when it has not used the last ones that came.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use super::pages::Need;

/// So many times one after another a page is asked for to be read, soon after
/// it was written, before it is sent by itself.
const READS: u32 = 6;
/// How soon that is.
const SOON: Duration = Duration::from_millis(20);
/// How long after the first word of a writing the page goes: the rest is
/// written within it.
pub const AFTER: Duration = Duration::from_micros(60);
/// The far side says so after this many that it did not use.
const UNUSED: u32 = 8;
/// More pages than this at once are none of these.
const MOST: usize = 4096;

struct Feed {
    wrote: Instant,
    reads: u32,
}

/// At home: which pages are sent by themselves, and those that are to go now.
#[derive(Default)]
pub struct Feeds {
    each: HashMap<u64, Feed>,
    due: Vec<(Instant, u64)>,
}

impl Feeds {
    /// Home writes what both read.
    pub fn wrote(&mut self, page: u64, now: Instant) {
        if self.each.len() >= MOST {
            self.each.retain(|_, feed| feed.reads >= READS);
        }
        let feed = self.each.entry(page).or_insert(Feed { wrote: now, reads: 0 });
        feed.wrote = now;
        if feed.reads >= READS && self.due.iter().all(|(_, due)| *due != page) {
            self.due.push((now + AFTER, page));
        }
    }

    /// The far side asked for the page.
    pub fn asked(&mut self, page: u64, need: Need, now: Instant) {
        match need {
            Need::Read => {
                if let Some(feed) = self.each.get_mut(&page) {
                    feed.reads = match now - feed.wrote < SOON {
                        true => feed.reads + 1,
                        false => 0,
                    };
                }
            }
            // It writes it as well.
            Need::Write => self.unused(page),
        }
    }

    pub fn unused(&mut self, page: u64) {
        self.each.remove(&page);
    }

    pub fn is_waiting(&self) -> bool {
        !self.due.is_empty()
    }

    /// Those to be sent now.
    pub fn take(&mut self, now: Instant) -> Vec<u64> {
        let (now, later) = self.due.iter().partition(|(at, _)| *at <= now);
        self.due = later;
        now.into_iter().map(|(_, page)| page).collect()
    }
}

/// On the far side: how many one after another came of each page and were not
/// used before the next was written.
#[derive(Default)]
pub struct Fed(HashMap<u64, u32>);

impl Fed {
    /// A copy went old. Whether home is to send no more by itself.
    pub fn went(&mut self, page: u64, used: bool) -> bool {
        if used {
            self.0.remove(&page);
            return false;
        }
        if self.0.len() >= MOST {
            self.0.clear();
        }
        let unused = self.0.entry(page).or_default();
        *unused += 1;
        *unused % UNUSED == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_that_is_read_after_each_writing_is_sent_by_itself_until_it_is_not() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let mut feeds = Feeds::default();
        for ms in 0..u64::from(READS) {
            feeds.wrote(7, at(ms));
            assert!(!feeds.is_waiting(), "not known yet");
            feeds.asked(7, Need::Read, at(ms));
        }
        feeds.wrote(7, at(100));
        feeds.wrote(7, at(100));
        assert!(feeds.take(at(100)).is_empty(), "it is being written still");
        assert_eq!(feeds.take(at(101)), [7], "once for both");
        assert!(!feeds.is_waiting());
        feeds.unused(7);
        feeds.wrote(7, at(102));
        assert!(!feeds.is_waiting());
    }

    #[test]
    fn one_that_both_write_or_that_is_read_seldom_is_none() {
        let start = Instant::now();
        let mut feeds = Feeds::default();
        for turn in 0..40 {
            let now = start + Duration::from_millis(turn);
            feeds.wrote(7, now);
            feeds.asked(7, if turn % 4 == 0 { Need::Write } else { Need::Read }, now);
            feeds.wrote(8, now);
            feeds.asked(8, Need::Read, now + SOON);
        }
        feeds.wrote(7, start);
        feeds.wrote(8, start);
        assert!(!feeds.is_waiting());
    }

    #[test]
    fn home_hears_once_in_a_while_that_what_it_sends_is_not_used() {
        let mut fed = Fed::default();
        let told = (0..UNUSED * 2).filter(|_| fed.went(7, false)).count();
        assert_eq!(told, 2);
        assert!((0..UNUSED * 2).all(|turn| !fed.went(7, turn % 2 == 0)));
    }
}
