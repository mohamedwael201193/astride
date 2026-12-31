//! What is asked for before anything waits for it. A guess here is only ever
//! a page asked for in vain: who has a page is for [`super::pages`] to say.

use std::collections::HashMap;

use super::pages::Need;

/// A program that goes through its memory in order, up or down, asks for one
/// page after another, each a way there and back. After a few, the pages that
/// come next are asked for with it, more each time.
#[derive(Default)]
pub struct Runs {
    known: [Run; Runs::MANY],
    oldest: usize,
}

#[derive(Debug, Clone, Copy, Default)]
struct Run {
    /// The page the next fault is expected at.
    next: u64,
    down: bool,
    /// How many were asked for ahead the last time.
    ahead: u64,
    /// How many came one after another before any was asked for ahead.
    in_a_row: u32,
}

impl Runs {
    const MANY: usize = 16;
    const FIRST: u64 = 8;
    /// A kernel's own data lies side by side as well: three pages in a row
    /// after the first are a run, and fewer are not.
    const SURE: u32 = 3;
    /// Ahead of a program that reads, and of one that writes: a page to write
    /// is taken from the other half, one to read stays there too.
    const READ: u64 = 128;
    const WRITE: u64 = 32;

    /// A fault needs `page`: the pages to ask for with it, of the `many` there
    /// are, nearest first.
    pub fn after(&mut self, page: u64, need: Need, many: u64) -> Vec<u64> {
        let found = self
            .known
            .iter()
            .position(|run| run.ahead > 0 && run.next == page)
            .map(|at| (at, self.known[at]))
            .or_else(|| {
                // One page so far, or two, and this one next to it.
                self.known
                    .iter()
                    .position(|run| run.ahead == 0 && run.next != 0 && run.next.abs_diff(page) == 1)
                    .map(|at| {
                        let run = self.known[at];
                        let down = page < run.next;
                        let in_a_row = if run.in_a_row > 0 && run.down == down {
                            run.in_a_row + 1
                        } else {
                            1
                        };
                        (
                            at,
                            Run {
                                next: page,
                                down,
                                ahead: 0,
                                in_a_row,
                            },
                        )
                    })
            });
        let Some((at, run)) = found else {
            self.known[self.oldest] = Run {
                next: page,
                ..Run::default()
            };
            self.oldest = (self.oldest + 1) % Self::MANY;
            return Vec::new();
        };
        if run.ahead == 0 && run.in_a_row < Self::SURE {
            self.known[at] = run;
            return Vec::new();
        }
        let most = match need {
            Need::Read => Self::READ,
            Need::Write => Self::WRITE,
        };
        let ahead = (run.ahead * 2).clamp(Self::FIRST, most);
        let pages: Vec<u64> = (1..=ahead)
            .map_while(|step| match run.down {
                true => page.checked_sub(step),
                false => page.checked_add(step).filter(|page| *page < many),
            })
            .collect();
        self.known[at] = Run {
            next: match run.down {
                true => page.saturating_sub(ahead + 1),
                false => page + ahead + 1,
            },
            down: run.down,
            ahead,
            in_a_row: run.in_a_row,
        };
        pages
    }
}

/// What a processor uses that has just come here goes over one page at a time,
/// each a way there and back, and it stands still meanwhile: the kernel's code
/// above all, a page of this function and a page of that. So with the first
/// look at a page the pages beside it are asked for, those that nothing here
/// asked for yet. Each page only once: from then on it is known what is used.
#[derive(Default)]
pub struct Around {
    /// A bit for each page that was asked for once.
    seen: Vec<u64>,
}

impl Around {
    /// How many pages lie together, where the first begins at a multiple.
    const TOGETHER: u64 = 16;

    /// Whether this is the first time.
    fn sees(&mut self, page: u64) -> bool {
        let (word, bit) = ((page / 64) as usize, 1 << (page % 64));
        if self.seen.len() <= word {
            self.seen.resize(word + 1, 0);
        }
        let first = self.seen[word] & bit == 0;
        self.seen[word] |= bit;
        first
    }

    /// Whether it was asked for before.
    pub fn has_seen(&self, page: u64) -> bool {
        let (word, bit) = ((page / 64) as usize, 1 << (page % 64));
        self.seen.get(word).is_some_and(|seen| seen & bit != 0)
    }

    /// A fault needs `page`: the pages to ask for with it, of the `many` there
    /// are.
    pub fn after(&mut self, page: u64, need: Need, many: u64) -> Vec<u64> {
        if !self.sees(page) || need == Need::Write {
            return Vec::new();
        }
        let from = page - page % Self::TOGETHER;
        (from..(from + Self::TOGETHER).min(many))
            .filter(|page| self.sees(*page))
            .collect()
    }
}

/// The pages that the ticks of the processors which are away read and write:
/// the time, and what the machine's kernel counts for each processor. They
/// are home's, whose processors write them at every tick of their own. Which
/// they are shows from the ticks before, and from what home asks for: a page
/// that home wants back only now and then stays, whatever uses it here.
#[derive(Default)]
pub struct Habit {
    known: HashMap<u64, Use>,
    /// The pages home asked for soon after they came, with the round it did.
    wanted: HashMap<u64, u64>,
    /// The pages that stayed after a tick used them, with the round it was.
    stayed: HashMap<u64, u64>,
    round: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Use {
    need: Need,
    /// Up with each tick that used it, down with each that did not: a page
    /// that fewer than two ticks in five use is not worth its way.
    sure: i32,
    /// How many ticks have used it since one wrote it.
    unwritten: u8,
}

/// What a tick did with a page that was here for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Used {
    Not,
    Read,
    Wrote,
}

impl Habit {
    /// After so many ticks that only read a page it is asked for to be read. To have it to
    /// write is to take it from all of home's processors, which read it at each of theirs.
    const READS: u8 = 4;
    const MOST: i32 = 12;
    const USED: i32 = 3;
    const UNUSED: i32 = 2;
    const MANY: usize = 256;
    /// For how many rounds a page home asked for once is taken for one that
    /// it will ask for again.
    const RECENT: u64 = 200;
    /// How many rounds a page is left alone by home that is not given back
    /// after each.
    const SOON: u64 = 4;

    /// Home asks for the page.
    pub fn wanted(&mut self, page: u64) {
        match self.stayed.remove(&page) {
            Some(round) if self.round - round > Self::SOON => {}
            _ => {
                self.wanted.insert(page, self.round);
            }
        }
    }

    fn is_wanted(&self, page: u64) -> bool {
        self.wanted
            .get(&page)
            .is_some_and(|round| self.round - round < Self::RECENT)
    }

    /// A round begins.
    pub fn next(&mut self) {
        self.round += 1;
        if self.round.is_multiple_of(Self::RECENT) {
            let round = self.round;
            self.wanted
                .retain(|_, wanted| round - *wanted < Self::RECENT);
            self.known.retain(|page, _| self.wanted.contains_key(page));
            if self.stayed.len() > 16 * Self::MANY {
                self.stayed.clear();
            }
        }
    }

    /// The pages to have here before the next tick.
    pub fn pages(&self) -> Vec<(u64, Need)> {
        let mut pages: Vec<_> = self
            .known
            .iter()
            .filter(|(_, known)| known.sure > 0)
            .map(|(page, known)| (*page, known.need))
            .collect();
        pages.sort_unstable();
        pages
    }

    /// A tick asked for the page itself, a way there and back late. Whether
    /// it is one to give back.
    pub fn missed(&mut self, page: u64, need: Need) -> bool {
        if !self.is_wanted(page) {
            self.stayed.entry(page).or_insert(self.round);
            return false;
        }
        if self.known.len() >= Self::MANY && !self.known.contains_key(&page) {
            self.known.retain(|_, known| known.sure > Self::USED);
        }
        let known = self.known.entry(page).or_insert(Use {
            need,
            sure: 0,
            unwritten: 0,
        });
        known.need = known.need.max(need);
        known.unwritten = 0;
        known.sure = (known.sure + Self::USED + 1).min(Self::MOST);
        true
    }

    /// The page was here for a tick, which used it or did not.
    pub fn was(&mut self, page: u64, used: Used) {
        if let Some(known) = self.known.get_mut(&page) {
            known.sure = (known.sure
                + match used {
                    Used::Not => -Self::UNUSED,
                    Used::Read | Used::Wrote => Self::USED,
                })
            .min(Self::MOST);
            match used {
                Used::Not => {}
                Used::Read => known.unwritten = known.unwritten.saturating_add(1),
                Used::Wrote => known.unwritten = 0,
            }
            if known.unwritten >= Self::READS {
                known.need = Need::Read;
            }
            if known.sure <= 0 {
                self.known.remove(&page);
            }
        }
    }

    /// The page was asked for outside of a tick: something else here uses it
    /// too, and if it goes on so, it is not given back after each.
    pub fn stays(&mut self, page: u64) {
        if let Some(known) = self.known.get_mut(&page) {
            known.sure -= Self::USED;
            if known.sure <= 0 {
                self.known.remove(&page);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_run_is_asked_for_ahead_once_it_is_one_and_each_page_once() {
        let mut runs = Runs::default();
        let mut have = std::collections::HashSet::new();
        let mut faults = 0;
        for page in 1000..5000 {
            if have.insert(page) {
                faults += 1;
                for ahead in runs.after(page, Need::Read, 1 << 20) {
                    assert!(have.insert(ahead), "{ahead} twice");
                }
            }
        }
        assert!(faults < 40, "{faults} faults for 4,000 pages");
    }

    #[test]
    fn a_run_goes_down_as_well_and_ends_at_the_memorys_ends() {
        let mut runs = Runs::default();
        for page in [5, 4, 3] {
            assert!(runs.after(page, Need::Write, 100).is_empty());
        }
        assert_eq!(runs.after(2, Need::Write, 100), [1, 0]);
        for page in [95, 96, 97] {
            assert!(runs.after(page, Need::Read, 100).is_empty());
        }
        assert_eq!(runs.after(98, Need::Read, 100), [99]);
    }

    #[test]
    fn pages_here_and_there_are_no_run() {
        let mut runs = Runs::default();
        for page in [7u64, 900, 33, 901, 5000, 41, 902, 901, 12_345, 600] {
            assert!(runs.after(page, Need::Read, 1 << 20).is_empty());
        }
    }

    #[test]
    fn what_lies_beside_a_page_comes_with_its_first_look_and_each_once() {
        let mut around = Around::default();
        assert!(
            around.after(35, Need::Write, 100).is_empty(),
            "one writes its own"
        );
        let beside: Vec<u64> = (32..48).filter(|page| ![33, 35].contains(page)).collect();
        assert_eq!(around.after(33, Need::Read, 100), beside);
        assert!(around.after(33, Need::Read, 100).is_empty());
        assert!(
            around.after(40, Need::Read, 100).is_empty(),
            "it came with 33"
        );
        assert_eq!(around.after(98, Need::Read, 100), [96, 97, 99]);
    }

    #[test]
    fn a_page_the_ticks_use_is_known_after_one_and_forgotten_once_they_do_not() {
        let mut habit = Habit::default();
        assert!(!habit.missed(5, Need::Read), "home never wanted it");
        habit.wanted(5);
        assert!(habit.missed(5, Need::Read) && habit.missed(5, Need::Write));
        assert_eq!(habit.pages(), [(5, Need::Write)]);
        for _ in 0..20 {
            habit.was(5, Used::Wrote);
        }
        let unused = (1..60).find(|_| {
            habit.was(5, Used::Not);
            habit.pages().is_empty()
        });
        assert_eq!(unused, Some(6));
        habit.wanted(6);
        habit.missed(6, Need::Read);
        habit.stays(6);
        habit.stays(6);
        assert!(habit.pages().is_empty());
        (0..Habit::RECENT).for_each(|_| habit.next());
        assert!(!habit.missed(6, Need::Read), "home wanted it long ago");
        (0..9).for_each(|_| habit.next());
        habit.wanted(6);
        assert!(!habit.missed(6, Need::Read), "home wants it now and then");
        habit.next();
        habit.wanted(6);
        assert!(habit.missed(6, Need::Read), "home wants it each time");
    }

    #[test]
    fn a_page_that_ticks_wrote_once_and_only_read_since_is_not_taken_from_home() {
        let mut habit = Habit::default();
        habit.wanted(5);
        habit.missed(5, Need::Write);
        for _ in 0..3 * Habit::READS {
            habit.was(5, Used::Wrote);
            habit.was(5, Used::Read);
        }
        assert_eq!(
            habit.pages(),
            [(5, Need::Write)],
            "every other one writes it"
        );
        (1..Habit::READS).for_each(|_| habit.was(5, Used::Read));
        assert_eq!(habit.pages(), [(5, Need::Read)]);
        habit.missed(5, Need::Write);
        habit.was(5, Used::Read);
        assert_eq!(habit.pages(), [(5, Need::Write)], "it is written again");
    }
}
