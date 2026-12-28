//! How a machine with more memory than any one worker has room for is laid on
//! several: how many of its processors each runs, how much of its memory has
//! its place there, and the most of it that each holds.
//!
//! Every node of the cluster works this out for itself and must come to the
//! same, so there is no fraction in it: only whole numbers, and what is left
//! over given out in the order the workers stand in.

/// What a machine's memory is shared out in: every share but the last is a
/// multiple of it.
pub const STEP: u64 = 128 << 20;

/// The most that one worker could take of a machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Could {
    pub cpus: u32,
    pub memory: u64,
}

/// What one worker has of a machine: its processors, the memory that has its
/// place there, and the most of the machine's memory it holds at a time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Part {
    pub cpus: u32,
    pub memory: u64,
    pub room: u64,
}

impl Could {
    /// The most of a machine's `memory` that may have its place here. A worker
    /// with room for all of it may be the place of all. Another needs a
    /// quarter more than it is the place of, for what its processors use that
    /// has its place elsewhere: without that a page would leave as soon as it
    /// has come.
    pub fn place(self, memory: u64) -> u64 {
        match self.memory >= memory {
            true => memory,
            false => self.memory / 5 * 4,
        }
    }

    fn room(self, memory: u64, share: u64) -> u64 {
        match self.memory >= memory {
            true => memory,
            false => share + share / 4,
        }
    }
}

/// `total` shared out by `weights`, each share at least one and at most what
/// `most` says for it: what is left over goes to the first, one to each. None
/// when it does not go.
fn shared(total: u64, weights: &[u64], most: &[u64]) -> Option<Vec<u64>> {
    let all: u128 = weights.iter().map(|weight| u128::from(*weight)).sum();
    let mut shares: Vec<u64> = weights
        .iter()
        .zip(most)
        .map(|(weight, most)| {
            let share = (u128::from(total) * u128::from(*weight)).checked_div(all)?;
            (*most > 0).then(|| u64::try_from(share).unwrap_or(u64::MAX).clamp(1, *most))
        })
        .collect::<Option<_>>()?;
    let mut given: u64 = shares
        .iter()
        .fold(0, |sum, share| sum.saturating_add(*share));
    while given > total {
        let largest = shares.iter_mut().rev().max_by_key(|share| **share)?;
        if *largest == 1 {
            return None;
        }
        *largest -= 1;
        given -= 1;
    }
    while given < total {
        let before = given;
        for (share, most) in shares.iter_mut().zip(most) {
            if given < total && *share < *most {
                *share += 1;
                given += 1;
            }
        }
        if given == before {
            return None;
        }
    }
    Some(shares)
}

/// A machine of so many processors and so much memory on these workers, each
/// of which has some of both. None when they have not enough between them.
///
/// The processors are shared out by how many each worker has, and the memory
/// by the processors, so that each has as much of it near by; or, where one has
/// no room for that, by the room each has.
pub fn parts(cpus: u32, memory: u64, could: &[Could]) -> Option<Vec<Part>> {
    let has: Vec<u64> = could.iter().map(|one| u64::from(one.cpus)).collect();
    let cpus = shared(u64::from(cpus), &has, &has)?;
    let (steps, rest) = (memory / STEP, memory % STEP);
    let last = could.len().checked_sub(1)?;
    let most: Vec<u64> = could
        .iter()
        .enumerate()
        .map(|(at, one)| {
            let beside = if at == last { rest } else { 0 };
            one.place(memory).saturating_sub(beside) / STEP
        })
        .collect();
    let free = vec![u64::MAX; could.len()];
    let steps = shared(steps, &cpus, &free)
        .filter(|steps| steps.iter().zip(&most).all(|(share, most)| share <= most))
        .or_else(|| shared(steps, &most, &most))?;
    let parts = could.iter().zip(cpus).zip(steps).enumerate();
    parts
        .map(|(at, ((one, cpus), steps))| {
            let share = steps * STEP + if at == last { rest } else { 0 };
            Some(Part {
                cpus: u32::try_from(cpus).ok()?,
                memory: share,
                room: one.room(memory, share),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const GIB: u64 = 1 << 30;

    fn could(each: &[(u32, u64)]) -> Vec<Could> {
        each.iter()
            .map(|(cpus, memory)| Could {
                cpus: *cpus,
                memory: *memory,
            })
            .collect()
    }

    /// The processors, the memory and the room of each part, in GiB.
    fn laid(cpus: u32, memory: u64, each: &[(u32, u64)]) -> Option<Vec<(u32, u64, u64)>> {
        let gib: Vec<(u32, u64)> = each.iter().map(|(cpus, gib)| (*cpus, gib * GIB)).collect();
        let parts = parts(cpus, memory * GIB, &could(&gib))?;
        let said = parts
            .iter()
            .map(|part| (part.cpus, part.memory / GIB, part.room / GIB));
        Some(said.collect())
    }

    #[test]
    fn memory_goes_with_the_processors_and_each_has_room_for_a_quarter_more() {
        assert_eq!(
            laid(16, 96, &[(8, 64), (8, 64)]),
            Some(vec![(8, 48, 60), (8, 48, 60)])
        );
        assert_eq!(
            laid(12, 96, &[(8, 100), (4, 64), (4, 64)]),
            Some(vec![(6, 48, 96), (3, 24, 30), (3, 24, 30)]),
            "one with room for all of it holds all"
        );
    }

    #[test]
    fn where_one_has_no_room_for_that_it_goes_by_the_room() {
        // By the processors the second would be the place of 40 GiB.
        assert_eq!(
            laid(16, 80, &[(8, 75), (8, 45)]),
            Some(vec![(8, 50, 62), (8, 30, 37)])
        );
    }

    #[test]
    fn what_does_not_go_is_not_laid() {
        assert_eq!(laid(17, 8, &[(8, 64), (8, 64)]), None, "processors");
        assert_eq!(laid(16, 104, &[(8, 64), (8, 64)]), None, "memory");
        assert_eq!(laid(1, 96, &[(8, 64), (8, 64)]), None, "one of each");
        assert_eq!(laid(16, 96, &[(8, 128), (8, 0)]), None, "no room at all");
        assert_eq!(parts(1, GIB, &[]), None);
    }

    #[test]
    fn the_last_has_what_is_no_whole_step() {
        let laid = parts(4, 3 * GIB + 5, &could(&[(2, 2 * GIB), (2, 2 * GIB)])).unwrap();
        assert_eq!(laid[0].memory, 3 * GIB / 2);
        assert_eq!(laid[1].memory, 3 * GIB / 2 + 5);
    }

    #[test]
    fn whatever_the_workers_have_the_parts_are_the_machine_and_fit() {
        let mut dice = 0x9e37_79b9_7f4a_7c15_u64;
        let mut roll = move |most: u64| {
            dice ^= dice << 13;
            dice ^= dice >> 7;
            dice ^= dice << 17;
            dice % most
        };
        let mut laid = 0;
        for _ in 0..100_000 {
            let each: Vec<Could> = (0..1 + roll(6))
                .map(|_| Could {
                    cpus: 1 + u32::try_from(roll(64)).unwrap(),
                    memory: roll(64 * GIB),
                })
                .collect();
            let cpus = 1 + u32::try_from(roll(160)).unwrap();
            let memory = STEP * (1 + roll(1200)) + [0, roll(STEP)][usize::from(roll(4) == 0)];
            let Some(parts) = parts(cpus, memory, &each) else {
                let steps: u64 = each.iter().map(|one| one.place(memory) / STEP).sum();
                let has: u32 = each.iter().map(|one| one.cpus).sum();
                let few = each.len() as u64 > u64::from(cpus).min(memory / STEP);
                let none = each.iter().any(|one| one.place(memory) < 2 * STEP);
                assert!(
                    has < cpus || steps <= memory / STEP || few || none,
                    "{cpus} and {memory} go on {each:?}"
                );
                continue;
            };
            laid += 1;
            let of = format!("{cpus} and {memory} on {each:?}: {parts:?}");
            assert_eq!(
                parts.iter().map(|part| part.cpus).sum::<u32>(),
                cpus,
                "{of}"
            );
            assert_eq!(
                parts.iter().map(|part| part.memory).sum::<u64>(),
                memory,
                "{of}"
            );
            for (at, (part, one)) in parts.iter().zip(&each).enumerate() {
                assert!((1..=one.cpus).contains(&part.cpus), "{of}");
                assert!(part.memory > 0 && part.memory <= part.room, "{of}");
                assert!(part.room <= one.memory.min(memory), "{of}");
                assert!(
                    part.room == memory || part.room >= part.memory / 4 * 5,
                    "{of}"
                );
                assert!(part.memory % STEP == 0 || at + 1 == parts.len(), "{of}");
            }
        }
        assert!(laid > 10_000, "{laid}");
    }
}
