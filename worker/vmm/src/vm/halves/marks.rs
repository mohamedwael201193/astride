//! Which of the pages that were written are looked at for every lot, and which are
//! protected so that the next write to them is told.
//!
//! A look at a page costs a fraction of a microsecond, for every lot. A write to a
//! protected one costs a fault, once: two microseconds on a server, and fifty on one that
//! is a virtual machine itself. So a page that is written again and again is best left
//! open and looked at, and one that was written once best protected. Which of the two a
//! page is shows only later. The rule is the one by which skis are rented until that has
//! cost as much as they do: a page is looked at in vain for as long as the fault would
//! have cost, and protected then. Whatever a program does, that costs no more than twice
//! what it would have to know.
//!
//! Pages are judged by sixty-four together, as the host module marks them.

use std::collections::HashMap;
use std::time::Duration;

/// How many pages are one word of marks.
pub const WORD: u64 = 64;
/// What a look at a page costs, about: two copies of it are read.
const LOOK: Duration = Duration::from_nanos(400);
/// How often in vain at the least and at the most.
const LEAST: u32 = 4;
const MOST: u32 = 256;
/// How many stretches are protected with one lot at the most: each is a call.
const AT_ONCE: usize = 64;

/// For how many lots each word of marks has been looked at in vain.
#[derive(Default)]
pub struct Marks(HashMap<u64, u32>);

impl Marks {
    /// The marked pages were looked at, in their order, each with whether it differed.
    /// Which stretches of pages are to be protected now, where a `fault` costs that much.
    pub fn looked(
        &mut self,
        pages: impl Iterator<Item = (u64, bool)>,
        fault: Duration,
    ) -> Vec<std::ops::Range<u64>> {
        let patience = (fault.as_nanos() / LOOK.as_nanos()).clamp(LEAST.into(), MOST.into()) as u32;
        let mut now = HashMap::with_capacity(self.0.len());
        let mut cold: Vec<std::ops::Range<u64>> = Vec::new();
        let mut word: Option<(u64, bool)> = None;
        let mut over = |word: Option<(u64, bool)>| {
            let Some((at, differs)) = word else { return };
            let vain = match differs {
                true => 0,
                false => self.0.get(&at).copied().unwrap_or(0) + 1,
            };
            if vain < patience {
                now.insert(at, vain);
                return;
            }
            if let Some(last) = cold.last_mut().filter(|last| last.end == at) {
                last.end = at + 1;
            } else if cold.len() < AT_ONCE {
                cold.push(at..at + 1);
            } else {
                // With the next lot.
                now.insert(at, vain);
            }
        };
        for (page, differs) in pages {
            let at = page / WORD;
            word = match word {
                Some((last, differed)) if last == at => Some((at, differed || differs)),
                other => {
                    over(other);
                    Some((at, differs))
                }
            };
        }
        over(word);
        self.0 = now;
        cold.into_iter()
            .map(|words| words.start * WORD..words.end * WORD)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FAULT: Duration = Duration::from_micros(4);

    #[test]
    fn what_is_written_again_and_again_stays_open_and_the_rest_is_protected_once() {
        let mut marks = Marks::default();
        // Three words side by side, the middle one written all the time; one apart.
        let pages = |differs: bool| {
            (0..192)
                .chain(640..641)
                .map(move |page| (page, differs && page == 100))
        };
        for _ in 0..9 {
            assert!(marks.looked(pages(true), FAULT).is_empty());
        }
        assert_eq!(
            marks.looked(pages(true), FAULT),
            [0..64, 128..192, 640..704]
        );
        // They are not marked any more. The other goes on for as long as it is written.
        let middle = |differs| (64..128).map(move |page| (page, differs && page == 100));
        for _ in 0..1000 {
            assert!(marks.looked(middle(true), FAULT).is_empty());
        }
        let vain = (1..100).find(|_| !marks.looked(middle(false), FAULT).is_empty());
        assert_eq!(vain, Some(10));
        // One that comes back begins anew.
        assert!(marks.looked(pages(false), FAULT).is_empty());
    }

    #[test]
    fn neighbours_are_one_stretch_and_what_is_too_much_for_one_lot_goes_with_the_next() {
        let mut marks = Marks::default();
        let mut looked = |pages: &dyn Fn() -> Vec<(u64, bool)>| {
            (0..9).for_each(|_| assert!(marks.looked(pages().into_iter(), FAULT).is_empty()));
            marks.looked(pages().into_iter(), FAULT)
        };
        let all = 0..192;
        assert_eq!(
            looked(&|| all.clone().map(|page| (page, false)).collect()),
            std::slice::from_ref(&all)
        );
        // Two more than there may be, none beside another.
        let apart = || {
            (0..AT_ONCE as u64 + 2)
                .map(|at| (at * 2 * WORD, false))
                .collect()
        };
        assert_eq!(looked(&apart).len(), AT_ONCE);
        let last = AT_ONCE as u64 * 2 * WORD;
        let left = [(last, false), (last + 2 * WORD, false)];
        let next = marks.looked(left.into_iter(), FAULT);
        assert_eq!(next, [last..last + WORD, last + 2 * WORD..last + 3 * WORD]);
    }

    #[test]
    fn it_never_costs_more_than_twice_what_it_had_to() {
        let mut state = 1u64;
        let mut some = || {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1);
            state >> 40
        };
        let look = LOOK * WORD as u32;
        for every in [1u64, 3, 9, 11, 40, 300] {
            let (mut marks, mut marked) = (Marks::default(), false);
            let (mut cost, mut open, mut protected) =
                (Duration::ZERO, Duration::ZERO, Duration::ZERO);
            for _ in 0..20_000 {
                let writes = some() % every == 0;
                if writes {
                    protected += FAULT * WORD as u32;
                    if !marked {
                        cost += FAULT * WORD as u32;
                    }
                    marked = true;
                }
                open += look;
                if marked {
                    cost += look;
                    let pages = (0..WORD).map(|page| (page, writes));
                    marked = marks.looked(pages, FAULT).is_empty();
                }
            }
            // The best of always looking and always protecting, with a tenth for ends.
            let best = open.min(protected + look * (20_000 / every as u32));
            assert!(
                cost <= best.mul_f64(2.2),
                "every {every}: {cost:?}, {best:?}"
            );
        }
    }
}
