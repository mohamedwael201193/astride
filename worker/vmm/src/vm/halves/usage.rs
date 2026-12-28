//! What the machine's processors do, for [`need`] to judge by: how long each
//! one's thread ran and how long it waited for a processor, as the kernel
//! counts it, and how much of the rest it slept.

use std::collections::HashMap;

use super::need::{Did, Judge, Move};
use super::*;

/// What was counted at the look before.
#[derive(Default)]
pub(super) struct Usage {
    /// By processor: its thread's time running and waiting, in nanoseconds, and
    /// how often it halted.
    before: HashMap<usize, (u64, u64, u64)>,
    looked: Option<Instant>,
    /// The worker's idle time, in clock ticks.
    idle: u64,
    /// How often a tick of the machine found each processor in a program, and
    /// how often in the kernel.
    ticks: Vec<(u32, u32)>,
    /// What the other half said of the processors it runs, and when.
    away: Option<(Instant, Vec<(usize, Did)>)>,
}

/// Where the machine's guest module counts its ticks: in the second half of the
/// page it shares with this vmm, two words for each processor (its guest.zig).
const TICKS_AT: usize = 2048;

/// How old what the other half said may be to be judged by.
const HEARD_WITHIN: Duration = Duration::from_millis(500);

/// The first two numbers of a thread's schedstat: how long it ran, and how long
/// it waited to.
fn times(line: &str) -> Option<(u64, u64)> {
    let mut numbers = line.split_ascii_whitespace().map(|number| number.parse().ok());
    Some((numbers.next()??, numbers.next()??))
}

/// The time all of the worker's processors were idle, of `/proc/stat`.
fn idle(stat: &str) -> Option<u64> {
    let first = stat.lines().next()?.strip_prefix("cpu ")?;
    let numbers: Vec<u64> = first
        .split_ascii_whitespace()
        .filter_map(|number| number.parse().ok())
        .collect();
    Some(numbers.get(3)? + numbers.get(4)?)
}

/// What a processor did in `time` nanoseconds: one that never halted and did
/// not run waited for pages.
fn did(ran: u64, waited: u64, halts: u64, time: u64) -> Did {
    let share = |part: u64| (part as f64 / time.max(1) as f64).min(1.0);
    let (ran, waited) = (share(ran), share(waited));
    Did {
        ran,
        waited,
        paged: if halts == 0 { (1.0 - ran - waited).max(0.0) } else { 0.0 },
        kernel: 0.0,
    }
}

/// The share of a processor's ticks that found it in the kernel.
fn kernel(was: (u32, u32), now: (u32, u32)) -> f64 {
    let (program, kernel) = (now.0.wrapping_sub(was.0), now.1.wrapping_sub(was.1));
    match program.wrapping_add(kernel) {
        0 => 0.0,
        all => f64::from(kernel) / f64::from(all),
    }
}

impl Half {
    /// What the processors that are here did since this was asked last, but for
    /// one that was not here then.
    pub(super) fn did(&self) -> Vec<(usize, Did)> {
        let now = Instant::now();
        let mut usage = lock(&self.usage);
        let time = usage.looked.replace(now).map(|looked| now - looked);
        let mut after = HashMap::new();
        for (id, seat) in self.seats.iter().enumerate() {
            let Some(seat) = seat.as_ref().filter(|seat| seat.here.load(Ordering::Acquire)) else {
                continue;
            };
            let thread = seat.task.load(Ordering::Acquire);
            let counted = std::fs::read_to_string(format!("/proc/self/task/{thread}/schedstat"))
                .ok()
                .as_deref()
                .and_then(times);
            if let Some((ran, waited)) = counted {
                after.insert(id, (ran, waited, seat.clock.halts()));
            }
        }
        let mut all: Vec<(usize, Did)> = Vec::new();
        if let Some(time) = time {
            let time = u64::try_from(time.as_nanos()).unwrap_or(u64::MAX);
            for (id, (ran, waited, halts)) in &after {
                if let Some(before) = usage.before.get(id) {
                    let halts = halts.wrapping_sub(before.2)
                        + u64::from(self.seat(*id).is_ok_and(|seat| seat.clock.is_asleep()));
                    all.push((
                        *id,
                        did(ran.wrapping_sub(before.0), waited.wrapping_sub(before.1), halts, time),
                    ));
                }
            }
        }
        usage.before = after;
        all.sort_by_key(|(id, _)| *id);
        all
    }

    /// The far half says what its processors did: that it is there as well.
    pub(super) fn say_did(&self) -> anyhow::Result<()> {
        let thousandths = |share: f64| ((share * 1000.0) as u16).to_le_bytes();
        let body: Vec<u8> = self
            .did()
            .into_iter()
            .flat_map(|(cpu, did)| {
                [
                    (cpu as u16).to_le_bytes(),
                    thousandths(did.ran),
                    thousandths(did.waited),
                    thousandths(did.paged),
                ]
            })
            .flatten()
            .collect();
        self.line.step(|talk| {
            talk.say(Head::new(Kind::Beat), &body);
            Ok(())
        })
    }

    pub(super) fn hear_did(&self, body: &[u8]) {
        let said = body
            .as_chunks::<8>()
            .0
            .iter()
            .map(|bytes| {
                let number = |at: usize| u16::from_le_bytes([bytes[at], bytes[at + 1]]);
                let share = |at: usize| f64::from(number(at)) / 1000.0;
                (
                    usize::from(number(0)),
                    Did {
                        ran: share(2),
                        waited: share(4),
                        paged: share(6),
                        kernel: 0.0,
                    },
                )
            })
            .collect();
        lock(&self.usage).away = Some((Instant::now(), said));
    }

    /// The ticks that the machine's guest module counted: none where it has
    /// one that does not count.
    fn ticks(&self) -> Vec<(u32, u32)> {
        let mut page = Box::new(PageBuffer([0; wire::PAGE]));
        if self.memory.look(arch::COMEBACK >> 12, &mut page).is_err() {
            return Vec::new();
        }
        let word = |bytes: &[u8]| bytes.iter().rev().fold(0, |word, byte| word << 8 | u32::from(*byte));
        page.0[TICKS_AT..]
            .chunks_exact(8)
            .map(|ticks| (word(&ticks[..4]), word(&ticks[4..])))
            .take(self.seats.len())
            .collect()
    }

    /// At home: what to move now, that at most `most` processors are away.
    pub fn judged(&self, judge: &mut Judge, most: usize, since: Instant) -> Vec<Move> {
        let looked = lock(&self.usage).looked;
        let mut home = self.did();
        let ticks = self.ticks();
        let mut usage = lock(&self.usage);
        for (cpu, did) in &mut home {
            if let (Some(now), Some(was)) = (ticks.get(*cpu), usage.ticks.get(*cpu)) {
                did.kernel = kernel(*was, *now);
            }
        }
        usage.ticks = ticks;
        let now = std::fs::read_to_string("/proc/stat").ok().as_deref().and_then(idle);
        let was = std::mem::replace(&mut usage.idle, now.unwrap_or(0));
        let room = match (now, looked) {
            (Some(now), Some(looked)) if was > 0 => {
                // The kernel counts it in hundredths of a second.
                now.saturating_sub(was) as f64 / 100.0 / looked.elapsed().as_secs_f64().max(0.01)
            }
            _ => 0.0,
        };
        let hears = usage
            .away
            .as_ref()
            .is_some_and(|(heard, _)| heard.elapsed() < HEARD_WITHIN);
        let away = usage
            .away
            .as_ref()
            .filter(|(heard, _)| heard.elapsed() < HEARD_WITHIN)
            .map(|(_, said)| said.clone())
            .unwrap_or_default();
        drop(usage);
        // One that went or came back since it was spoken of is as it is now.
        let gone = self.away();
        let mut away: Vec<_> = away
            .into_iter()
            .filter(|(cpu, _)| gone.contains(&(*cpu as u32)))
            .collect();
        for cpu in gone.into_iter().map(|cpu| cpu as usize) {
            if !away.iter().any(|(known, _)| *known == cpu) {
                away.push((cpu, Did { ran: 1.0, ..Did::default() }));
            }
        }
        let said = |all: &[(usize, Did)]| {
            all.iter()
                .map(|(cpu, did)| format!("{cpu}:{:.0}r{:.0}w{:.0}p{:.0}k", did.ran * 100.0, did.waited * 100.0, did.paged * 100.0, did.kernel * 100.0))
                .collect::<Vec<_>>()
                .join(" ")
        };
        tracing::info!(room, "LOOK home {} | away {}", said(&home), said(&away));
        if flag("out") { let n = most.saturating_sub(away.len()); return home.iter().filter(|(cpu, _)| *cpu != 0).take(n).map(|(cpu, _)| Move::Send(*cpu)).collect(); } // DEBUG
        if flag("shake") { // DEBUG
            let mut x = since.elapsed().as_nanos() as u64 | 1; let mut next = |n: usize| { x ^= x << 13; x ^= x >> 7; x ^= x << 17; (x >> 11) as usize % n.max(1) };
            let mut moves = Vec::new();
            for _ in 0..1 + next(3) { let (h, a): (Vec<usize>, Vec<usize>) = (home.iter().map(|(cpu, _)| *cpu).filter(|cpu| *cpu != 0).collect(), away.iter().map(|(cpu, _)| *cpu).collect());
                let step = if !a.is_empty() && (a.len() >= most || next(2) == 0) { Move::Fetch(a[next(a.len())]) } else if !h.is_empty() && a.len() < most { Move::Send(h[next(h.len())]) } else { continue }; if !moves.contains(&step) { moves.push(step); } }
            return moves;
        }
        let mut moves = judge.look(since.elapsed(), most, &home, &away, room);
        // None goes to a half that has fallen silent: it may be gone, and what
        // is there then is lost with it.
        moves.retain(|step| hears || matches!(step, Move::Fetch(_)));
        moves
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_thread_that_never_halts_and_does_not_run_waits_for_pages() {
        assert_eq!(times("900 50 7\n"), Some((900, 50)));
        assert_eq!(times("900"), None);
        let half = did(500, 100, 0, 1000);
        assert!((half.paged - 0.4).abs() < 1e-9);
        assert_eq!(did(500, 100, 3, 1000).paged, 0.0, "it may have slept");
        assert_eq!(did(1100, 0, 0, 1000).ran, 1.0);
    }

    #[test]
    fn a_processor_is_as_much_in_the_kernel_as_its_ticks_find_it() {
        assert_eq!(kernel((100, 7), (175, 32)), 0.25);
        assert_eq!(kernel((u32::MAX, 0), (1, 0)), 0.0, "the count goes round");
        assert_eq!(kernel((5, 5), (5, 5)), 0.0, "it did not tick, or nobody counts");
    }

    #[test]
    fn the_worker_is_idle_as_its_kernel_counts_it() {
        assert_eq!(idle("cpu  10 0 5 700 20 0 1 0 0 0\ncpu0 1 1\n"), Some(720));
        assert_eq!(idle("intr 5"), None);
    }
}
