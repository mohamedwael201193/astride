//! What is needed after a page, as it was the last times.
//!
//! A processor in the kernel goes from one page to the next: from a queue to the
//! thread at its head, from that to its memory, to the lock of a file. Each
//! that another half had last is a way there and back, one after another, and a
//! word through a pipe from one half to another takes some dozens of them. But
//! the kernel does the same thing in the same places each time. So it is
//! remembered which pages were asked for right after each, and the next time all
//! of them are asked for at once, with what followed those: the chain comes as
//! fast as its first page.
//!
//! What came so and was taken away again before anything used it is asked for
//! less, and soon no more. A guess here is only ever a page asked for in vain.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use super::pages::Need;

/// How soon after a page another has to be asked for to have followed it.
const WITHIN: Duration = Duration::from_millis(2);
/// With how many of the last ones a page is brought together: the processors of
/// a half ask in between one another.
const LAST: usize = 3;
/// How sure it is that one follows: up with each time, by more down when it was
/// asked for in vain. From `SURE` on it is asked for.
const TIME: i8 = 2;
const IN_VAIN: i8 = 3;
const SURE: i8 = 4;
const MOST: i8 = 10;
/// How many follow one page at the most, and how many are asked for at once.
const EACH: usize = 8;
const AT_ONCE: usize = 32;
/// Of how many pages it is known.
const PAGES: usize = 16_384;

#[derive(Debug, Clone, Copy)]
struct Next {
    page: u64,
    sure: i8,
    /// More often than not it was to be written.
    writes: i8,
}

impl Next {
    fn need(self) -> Need {
        match self.writes > 0 {
            true => Need::Write,
            false => Need::Read,
        }
    }
}

#[derive(Default)]
pub struct Chains {
    after: HashMap<u64, Vec<Next>>,
    /// The last pages that something waited for, the latest first.
    last: std::collections::VecDeque<(u64, Instant)>,
    /// The pages that were asked for ahead, each with which one it follows.
    ahead: HashMap<u64, u64>,
}

impl Chains {
    /// Something waits for the page. For what to ask for it, and for what else.
    pub fn after(&mut self, page: u64, need: Need, now: Instant) -> (Need, Vec<(u64, Need)>) {
        self.last.retain(|(_, since)| now - *since < WITHIN);
        for at in 0..self.last.len() {
            let (before, _) = self.last[at];
            self.follows(before, page, need);
        }
        self.last.push_front((page, now));
        self.last.truncate(LAST);
        let mut found: Vec<(u64, Need)> = vec![(page, need)];
        let mut at = 0;
        while at < found.len() && found.len() <= AT_ONCE {
            let (of, _) = found[at];
            at += 1;
            for next in self.after.get(&of).into_iter().flatten() {
                if next.sure < SURE {
                    continue;
                }
                match found.iter_mut().find(|(known, _)| *known == next.page) {
                    // It is read first and written then: once is enough.
                    Some((_, need)) if of == next.page => *need = (*need).max(next.need()),
                    Some(_) => {}
                    None => {
                        found.push((next.page, next.need()));
                        self.ahead.insert(next.page, of);
                    }
                }
            }
        }
        if self.ahead.len() > PAGES {
            self.ahead.clear();
        }
        self.ahead.remove(&page);
        let (_, need) = found.remove(0);
        (need, found)
    }

    fn follows(&mut self, before: u64, page: u64, need: Need) {
        if self.after.len() >= PAGES && !self.after.contains_key(&before) {
            self.after.clear();
        }
        let after = self.after.entry(before).or_default();
        let writes = if need == Need::Write { 1 } else { -1 };
        if let Some(next) = after.iter_mut().find(|next| next.page == page) {
            next.sure = (next.sure + TIME).min(MOST);
            next.writes = (next.writes + writes).clamp(-2, 2);
            return;
        }
        if after.len() == EACH {
            let least = (0..EACH).min_by_key(|at| after[*at].sure).unwrap_or(0);
            after[least].sure -= TIME;
            if after[least].sure > 0 {
                return;
            }
            after.swap_remove(least);
        }
        after.push(Next {
            page,
            sure: TIME,
            writes,
        });
    }

    /// Whether the page is here for a guess, and it is not known yet whether that
    /// was right.
    pub fn is_guess(&self, page: u64) -> bool {
        self.ahead.contains_key(&page)
    }

    /// The page goes, and was used here since it came or was not.
    pub fn was(&mut self, page: u64, used: bool) {
        let Some(before) = self.ahead.remove(&page) else {
            return;
        };
        let Some(after) = self.after.get_mut(&before) else {
            return;
        };
        if let Some(next) = after.iter_mut().find(|next| next.page == page) {
            next.sure = match used {
                true => (next.sure + 1).min(MOST),
                false => next.sure - IN_VAIN,
            };
        }
        after.retain(|next| next.sure > 0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Asks for these one after another, as whatever waits for each does.
    fn goes(chains: &mut Chains, pages: &[(u64, Need)], start: Instant) -> usize {
        let mut here = std::collections::HashMap::new();
        let mut waits = 0;
        for (page, need) in pages {
            if here.get(page).is_some_and(|had| had >= need) {
                continue;
            }
            let now = start + Duration::from_micros(200 * waits as u64);
            let (need, ahead) = chains.after(*page, *need, now);
            waits += 1;
            here.insert(*page, need);
            for (page, need) in ahead {
                let had = here.entry(page).or_insert(need);
                *had = (*had).max(need);
            }
        }
        for page in here.keys() {
            chains.was(*page, true);
        }
        waits
    }

    #[test]
    fn a_chain_comes_at_once_after_some_times() {
        let mut chains = Chains::default();
        let start = Instant::now();
        let pages: Vec<(u64, Need)> = (0..20)
            .map(|at| {
                (
                    at * 37 % 1000,
                    if at % 3 == 0 { Need::Write } else { Need::Read },
                )
            })
            .collect();
        let after = |times: u64| start + Duration::from_secs(times);
        assert_eq!(goes(&mut chains, &pages, after(0)), 20);
        goes(&mut chains, &pages, after(1));
        assert!(goes(&mut chains, &pages, after(2)) <= 2);
        assert_eq!(goes(&mut chains, &pages, after(3)), 1);
    }

    #[test]
    fn one_that_is_read_and_then_written_is_asked_for_once() {
        let mut chains = Chains::default();
        let start = Instant::now();
        for times in 0..2 {
            let now = start + Duration::from_secs(times);
            assert_eq!(chains.after(5, Need::Read, now).0, Need::Read);
            chains.after(5, Need::Write, now + Duration::from_micros(300));
        }
        let now = start + Duration::from_secs(3);
        assert_eq!(chains.after(5, Need::Read, now), (Need::Write, Vec::new()));
    }

    #[test]
    fn what_is_asked_for_in_vain_is_soon_not_asked_for() {
        let mut chains = Chains::default();
        let start = Instant::now();
        for times in 0..4 {
            let now = start + Duration::from_secs(times);
            chains.after(1, Need::Read, now);
            chains.after(2, Need::Read, now + Duration::from_micros(200));
        }
        let mut in_vain = 0;
        for times in 10..30 {
            let now = start + Duration::from_secs(times);
            if chains.after(1, Need::Read, now).1.is_empty() {
                break;
            }
            assert!(chains.is_guess(2));
            chains.was(2, false);
            in_vain += 1;
        }
        assert!(in_vain <= 3, "{in_vain}");
    }

    #[test]
    fn pages_far_apart_in_time_are_no_chain() {
        let mut chains = Chains::default();
        let start = Instant::now();
        for times in 0..50 {
            let now = start + Duration::from_millis(5 * times);
            assert!(chains.after(times % 5, Need::Write, now).1.is_empty());
        }
    }

    #[test]
    fn a_long_chain_comes_a_part_at_a_time() {
        let mut chains = Chains::default();
        let start = Instant::now();
        for round in 0..6 {
            let now = start + 3 * WITHIN * round;
            for page in 0..200 {
                chains.after(page, Need::Read, now);
            }
        }
        let (_, ahead) = chains.after(0, Need::Read, start + 30 * WITHIN);
        assert!(ahead.len() >= AT_ONCE, "{} came", ahead.len());
        assert!(ahead.len() < AT_ONCE + EACH, "{} came at once", ahead.len());
    }
}
