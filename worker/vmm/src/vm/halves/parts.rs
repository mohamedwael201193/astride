//! What a page that stays on a far half holds by now, said by what changed in it.
//!
//! A program writes the same pages again and again, and a few words of most: a count of
//! who uses a thing, the head of a list. Were each said whole in every lot, a program
//! with ten megabytes of its own would fill the line, and whatever another processor
//! waits for would stand behind it. Both sides know what the page held as it was said
//! last, so only the words that are others are said, once it was said whole.
//!
//! The far half says which copies home is to have at hand, and when home is to forget all
//! of them: home decides nothing, and so the two cannot differ. A page that goes to
//! another half is forgotten on both sides by that.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};

use super::wire::PAGE;
use virtax_host_module::PageBuffer;

pub const WORDS: usize = PAGE / 8;
pub type Words = [u64; WORDS];
/// The same as others may be writing them.
pub type Shared = [AtomicU64; WORDS];

/// What a page that is said whole is to be to home ([`super::wire::Head::how`]): at hand
/// for the next time, and that too with all copies before it forgotten.
pub const AT_HAND: u32 = 1;
pub const AT_HAND_ALONE: u32 = 2;

/// What is longer than this is said whole.
const LONGEST: usize = PAGE * 3 / 4;

/// Puts what the page holds `now` in the place of what it `was`, and behind `to` the runs
/// of words in which they differ: where each begins, how many there are, and the words.
/// False if they are too many: then `to` is as it was, and `was` as the page is all the
/// same.
pub fn differ(was: &mut Words, now: &[AtomicU64; WORDS], to: &mut Vec<u8>) -> bool {
    let from = to.len();
    let mut few = true;
    // Where the count of the run is that goes on, and how many it has.
    let mut run: Option<(usize, u16)> = None;
    for (at, (was, now)) in was.iter_mut().zip(now).enumerate() {
        let now = now.load(Ordering::Relaxed);
        if *was == now {
            run = None;
            continue;
        }
        *was = now;
        if !few {
            continue;
        }
        if to.len() - from + 12 > LONGEST {
            few = false;
            continue;
        }
        let (count, many) = run.unwrap_or_else(|| {
            to.extend_from_slice(&(at as u16).to_le_bytes());
            to.extend_from_slice(&[0; 2]);
            (to.len() - 2, 0)
        });
        to.extend_from_slice(&now.to_le_bytes());
        to[count..count + 2].copy_from_slice(&(many + 1).to_le_bytes());
        run = Some((count, many + 1));
    }
    if !few {
        to.truncate(from);
    }
    few
}

/// Lays such runs into the page.
fn lay(mut runs: &[u8], into: &mut PageBuffer) -> anyhow::Result<()> {
    while let Some((head, rest)) = runs.split_first_chunk::<4>() {
        let from = usize::from(u16::from_le_bytes([head[0], head[1]])) * 8;
        let bytes = usize::from(u16::from_le_bytes([head[2], head[3]])) * 8;
        anyhow::ensure!(
            bytes > 0 && from + bytes <= PAGE && bytes <= rest.len(),
            "{bytes} bytes at {from} of a page"
        );
        let (words, more) = rest.split_at(bytes);
        into.0[from..from + bytes].copy_from_slice(words);
        runs = more;
    }
    anyhow::ensure!(runs.is_empty(), "{} bytes that say no run", runs.len());
    Ok(())
}

/// At home: the pages of a far half that it has at hand as they were said last.
#[derive(Default)]
pub struct AtHand(HashMap<u64, Box<PageBuffer>>);

impl AtHand {
    /// The page was said whole.
    pub fn is_whole(&mut self, page: u64, how: u32, holds: &PageBuffer) {
        if how == AT_HAND_ALONE {
            self.0.clear();
        }
        if how != 0 {
            let copy = self
                .0
                .entry(page)
                .or_insert_with(|| Box::new(PageBuffer([0; PAGE])));
            copy.0.copy_from_slice(&holds.0);
        }
    }

    /// Some of it was said: the whole page as it is now.
    pub fn changes(&mut self, page: u64, runs: &[u8]) -> anyhow::Result<&PageBuffer> {
        let copy = self.0.get_mut(&page);
        let copy = copy.ok_or_else(|| anyhow::anyhow!("page {page:#x} was not said whole"))?;
        lay(runs, copy)?;
        Ok(copy)
    }

    #[cfg(test)]
    pub fn many(&self) -> usize {
        self.0.len()
    }

    /// It is the far half's alone no more.
    pub fn leaves(&mut self, page: u64) {
        self.0.remove(&page);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(holds: &Words) -> [AtomicU64; WORDS] {
        holds.map(AtomicU64::new)
    }

    fn bytes(holds: &Words) -> PageBuffer {
        let mut bytes = PageBuffer([0; PAGE]);
        for (at, word) in holds.iter().enumerate() {
            bytes.0[at * 8..at * 8 + 8].copy_from_slice(&word.to_ne_bytes());
        }
        bytes
    }

    #[test]
    fn what_differs_is_said_and_laid_whatever_it_is() {
        let mut state = 7u64;
        let mut some = || {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1);
            state >> 33
        };
        let mut was: Words = std::array::from_fn(|_| some());
        let mut hand = AtHand::default();
        hand.is_whole(9, AT_HAND, &bytes(&was));
        let (mut parts, mut wholes) = (0, 0);
        for round in 0..3000 {
            let mut now = was;
            // None, a few here and there, a run up to an end, nearly all.
            for _ in 0..[0, 1, 3, 40, 900][round % 5] {
                now[some() as usize % WORDS] = some();
            }
            if round % 7 == 0 {
                let from = some() as usize % WORDS;
                now[from..].fill(some());
            }
            let mut said = vec![1, 2, 3];
            let few = differ(&mut was, &page(&now), &mut said);
            assert_eq!(was, now, "it is known what was said");
            assert_eq!(said[..3], [1, 2, 3]);
            match few {
                true => {
                    parts += 1;
                    assert!(said.len() <= 3 + LONGEST);
                    let laid = hand.changes(9, &said[3..]).expect("runs of the page");
                    assert!(laid.0 == bytes(&now).0, "round {round}");
                }
                false => {
                    wholes += 1;
                    assert_eq!(said.len(), 3, "nothing of it is left behind");
                    hand.is_whole(9, AT_HAND, &bytes(&now));
                }
            }
        }
        assert!(parts > 1000 && wholes > 300, "{parts} and {wholes}");
    }

    #[test]
    fn what_was_not_said_whole_or_is_no_run_is_refused() {
        let mut hand = AtHand::default();
        assert!(hand.changes(1, &[]).is_err(), "never said");
        hand.is_whole(1, 0, &bytes(&[1; WORDS]));
        assert!(hand.changes(1, &[]).is_err(), "not to be at hand");
        hand.is_whole(1, AT_HAND, &bytes(&[1; WORDS]));
        assert!(hand.changes(1, &[]).is_ok());
        let run = |from: u16, many: u16, words: usize| {
            let mut run = [from.to_le_bytes(), many.to_le_bytes()].concat();
            run.resize(4 + 8 * words, 5);
            run
        };
        assert!(hand.changes(1, &run(511, 1, 1)).is_ok());
        for wrong in [
            run(511, 2, 2),
            run(512, 1, 1),
            run(0, 0, 0),
            run(0, 2, 1),
            vec![0; 3],
        ] {
            assert!(hand.changes(1, &wrong).is_err(), "{:?}", &wrong[..3]);
        }
        hand.is_whole(2, AT_HAND_ALONE, &bytes(&[2; WORDS]));
        assert!(hand.changes(1, &[]).is_err(), "forgotten with all others");
        assert!(hand.changes(2, &[]).is_ok());
        hand.leaves(2);
        assert!(hand.changes(2, &[]).is_err(), "home's again");
    }
}
