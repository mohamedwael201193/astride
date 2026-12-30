//! What the machine's processors do, for [`need`] to judge by: how long each
//! one's thread ran and how long it waited for a processor, as the kernel
//! counts it, and how much of the rest it slept.

use std::collections::HashMap;

use super::memory::HOME;
use super::need::{Did, Judge, Move};
use super::*;

/// What was counted at the look before.
#[derive(Default)]
pub(super) struct Usage {
    /// By processor: how long its thread ran, waited for a processor of the
    /// worker, and waited for pages, in nanoseconds; and what its ticks found.
    before: HashMap<usize, ([u64; 3], Counted, u64, u64)>,
    looked: Option<Instant>,
    /// The faults that waited for a page, and those whose page had been here.
    faults: [u64; 2],
    /// The worker's idle time, in clock ticks.
    idle: u64,
    /// What the machine's guest module counted of each processor.
    counts: Vec<Counted>,
    /// The page of the processors' next timers and the like, as the far half was
    /// told.
    says: Says,
    /// What each other half said of the processors it runs, and when.
    away: HashMap<usize, (Instant, Vec<(usize, Did)>)>,
}

/// Where the machine's guest module counts its ticks: in the second half of the
/// page it shares with this vmm, two words for each processor. Where it counts
/// how often each goes from one thread to another, a word for each. And where
/// it says which page it keeps the processors' next timers in (its guest.zig).
const TICKS_AT: usize = 2048;
const SWITCHES_AT: usize = 1024;
const TIMERS_AT: usize = 512;
/// Whether the module sees to where the machine's threads run.
const PLACES_AT: usize = 536;
/// Where this vmm asks it to bring home what some lent processors run: how
/// often it did, and a bit for each of them.
const HOME_AT: usize = 544;
/// And where it says which of them have nothing to do: a bit for each.
const FREE_AT: usize = 584;
/// And on which a program that begins may do so: a bit for each.
const BEGINS_AT: usize = 616;
/// How many processors these have a bit for.
const BITS: usize = 256;

/// What the machine's guest module says, and the far halves are told once it
/// changes: the page of the processors' next timers, and whether it sees to where threads run.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Says {
    timers: u64,
    places: bool,
}

/// How often a tick found a processor in a program, and how often in the
/// kernel, and how often it went from one thread to another.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Counted {
    program: u32,
    kernel: u32,
    switches: u32,
}

/// How old what the other half said may be to be judged by.
const HEARD_WITHIN: Duration = Duration::from_millis(500);

/// The first two numbers of a thread's schedstat: how long it ran, and how long
/// it waited to.
fn times(line: &str) -> Option<(u64, u64)> {
    let mut numbers = line
        .split_ascii_whitespace()
        .map(|number| number.parse().ok());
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

/// What a processor did in `time` nanoseconds, of which its thread did each of
/// the three so long. The host module counts what it waited for pages, so a
/// program that sleeps now and then and waits for pages in between is seen to.
fn did([ran, waited, paged]: [u64; 3], time: u64) -> Did {
    let share = |part: u64| (part as f64 / time.max(1) as f64).min(1.0);
    Did {
        ran: share(ran),
        waited: share(waited),
        paged: share(paged),
        ..Did::default()
    }
}

impl Counted {
    /// The share of a processor's ticks since `was` that found it in the
    /// kernel.
    fn kernel(self, was: Self) -> f64 {
        let kernel = self.kernel.wrapping_sub(was.kernel);
        match self.program.wrapping_sub(was.program).wrapping_add(kernel) {
            0 => 0.0,
            all => f64::from(kernel) / f64::from(all),
        }
    }
}

impl Half {
    /// What the processors that are here did since this was asked last, but for
    /// one that was not here then.
    pub(super) fn did(&self) -> Vec<(usize, Did)> {
        let now = Instant::now();
        let mut usage = lock(&self.usage);
        let time = usage.looked.replace(now).map(|looked| now - looked);
        let paged: HashMap<i32, u64> = match self.memory.waited() {
            Ok(waited) => waited.into_iter().collect(),
            Err(error) => {
                tracing::debug!(%error, "how long processors wait for pages is not known");
                HashMap::new()
            }
        };
        let mut after = HashMap::new();
        for (id, seat) in self.seats.iter().enumerate() {
            let Some(seat) = seat
                .as_ref()
                .filter(|seat| seat.here.load(Ordering::Acquire))
            else {
                continue;
            };
            let thread = seat.task.load(Ordering::Acquire);
            let counted = std::fs::read_to_string(format!("/proc/self/task/{thread}/schedstat"))
                .ok()
                .as_deref()
                .and_then(times);
            if let Some((ran, waited)) = counted {
                let [program, kernel] = &seat.clock.found;
                let found = Counted {
                    program: program.load(Ordering::Relaxed),
                    kernel: kernel.load(Ordering::Relaxed),
                    switches: 0,
                };
                let faults = std::fs::read_to_string(format!("/proc/self/task/{thread}/stat"))
                    .ok()
                    .as_deref()
                    .and_then(faults::of)
                    .unwrap_or(0);
                let slowed = seat.slowed_ns.load(Ordering::Relaxed);
                let paged = paged.get(&thread).copied().unwrap_or(0) + slowed;
                after.insert(id, ([ran, waited, paged], found, slowed, faults));
            }
        }
        let mut all: Vec<(usize, Did)> = Vec::new();
        if let Some(time) = time {
            let time = u64::try_from(time.as_nanos()).unwrap_or(u64::MAX);
            let cost = self.fault_ns.load(Ordering::Relaxed);
            for (id, (spent, found, slowed, faults)) in &after {
                if let Some((before, was, slowed_then, faults_then)) = usage.before.get(id) {
                    let mut spent: [u64; 3] =
                        std::array::from_fn(|at| spent[at].wrapping_sub(before[at]));
                    // The host counts it as time in which the machine ran.
                    let lost = faults.saturating_sub(*faults_then).saturating_mul(cost);
                    let lost = lost.min(spent[0]);
                    (spent[0], spent[2]) = (spent[0] - lost, spent[2].saturating_add(lost));
                    let slowed = slowed.wrapping_sub(*slowed_then).saturating_add(lost);
                    let did = Did {
                        kernel: found.kernel(*was),
                        slowed: (slowed as f64 / time.max(1) as f64).min(1.0),
                        ..did(spent, time)
                    };
                    all.push((*id, did));
                }
            }
        }
        usage.before = after;
        let faults = [&self.counts.waits, &self.counts.again].map(|of| of.load(Ordering::Relaxed));
        let was = std::mem::replace(&mut usage.faults, faults);
        let again = (faults[1] - was[1]) as f64 / (faults[0] - was[0]).max(1) as f64;
        for (_, did) in &mut all {
            did.again = ((did.paged - did.slowed).max(0.0) * again + did.slowed).min(1.0);
        }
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
                    thousandths(did.kernel),
                    thousandths(did.again),
                ]
            })
            .flatten()
            .collect();
        self.step(|talk| {
            let head = Head {
                more: talk.ways[HOME].heard_olds,
                at: talk.ways[HOME].heard_made,
                ..Head::new(Kind::Beat)
            };
            talk.ways[HOME].say(head, &body);
            // An ask that is on its way still may be of one that was heard of since: so
            // this goes behind it.
            let head = Head {
                at: u64::MAX,
                more: talk.ways[HOME].heard_made,
                ..Head::new(Kind::Made)
            };
            talk.ways[HOME].asks(head);
            Ok(())
        })
    }

    pub(super) fn hear_did(&self, way: usize, body: &[u8]) {
        let said = body
            .as_chunks::<12>()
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
                        kernel: share(8),
                        again: share(10),
                        ..Did::default()
                    },
                )
            })
            .collect();
        lock(&self.usage).away.insert(way, (Instant::now(), said));
    }

    /// What the machine's guest module counted and what else it says: none where
    /// its module says none of it.
    fn counted(&self) -> (Vec<Counted>, Says) {
        let mut page = Box::new(PageBuffer([0; wire::PAGE]));
        let looked = self
            .map
            .page(arch::COMEBACK)
            .map(|at| self.memory.look(at, &mut page));
        if !matches!(looked, Some(Ok(_))) {
            return (Vec::new(), Says::default());
        }
        let word = |bytes: &[u8]| {
            bytes
                .iter()
                .rev()
                .fold(0, |word, byte| word << 8 | u64::from(*byte))
        };
        let counts = page.0[TICKS_AT..]
            .as_chunks::<8>()
            .0
            .iter()
            .zip(page.0[SWITCHES_AT..TICKS_AT].as_chunks::<4>().0)
            .map(|(ticks, switches)| Counted {
                program: word(&ticks[..4]) as u32,
                kernel: word(&ticks[4..]) as u32,
                switches: word(switches) as u32,
            })
            .take(self.seats.len())
            .collect();
        let frame = word(&page.0[TIMERS_AT..TIMERS_AT + 8]);
        let says = Says {
            timers: kept_in(&self.map, frame, self.seats.len()),
            places: word(&page.0[PLACES_AT..PLACES_AT + 4]) != 0,
        };
        (counts, says)
    }

    /// Tells the machine's module which of those that are away it may send
    /// something to run, on which a program may begin, and that it is to bring home what
    /// `back` run.
    fn tells_module(&self, free: &[usize], begins: &[usize], back: &[usize]) {
        let page = self.map.page(arch::COMEBACK);
        let Some(words) = page.and_then(|page| self.map.table(page)) else {
            return;
        };
        let bits = |of: &[usize]| {
            let mut bits = [0u64; BITS / 64];
            for cpu in of.iter().filter(|cpu| **cpu < BITS) {
                bits[cpu / 64] |= 1 << (cpu % 64);
            }
            bits
        };
        for (at, which) in [(FREE_AT, free), (BEGINS_AT, begins)] {
            for (word, bits) in words[at / 8..].iter().zip(bits(which)) {
                word.store(bits, Ordering::Release);
            }
        }
        if back.is_empty() {
            return;
        }
        tracing::debug!(?back, "what these run is to come home");
        for (word, bits) in words[HOME_AT / 8 + 1..].iter().zip(bits(back)) {
            word.fetch_or(bits, Ordering::AcqRel);
        }
        words[HOME_AT / 8].fetch_add(1, Ordering::AcqRel);
    }

    /// At home: what to move now, that at most `most` processors are away.
    pub fn judged(self: &Arc<Self>, judge: &mut Judge, most: usize, since: Instant) -> Vec<Move> {
        let looked = lock(&self.usage).looked;
        let took = looked.map_or(1.0, |looked| looked.elapsed().as_secs_f64().max(0.01));
        let mut home = self.did();
        let (counts, says) = self.counted();
        let mut usage = lock(&self.usage);
        if std::mem::replace(&mut usage.says, says) != says {
            let head = Head {
                // Where each has its memory in a place of its own, those that
                // sleep look for themselves.
                cpu: (says.places && !self.is_housed()).into(),
                at: says.timers,
                ..Head::new(Kind::Timers)
            };
            (0..self.ways).for_each(|way| self.say(way, head, &[]));
        }
        for (cpu, did) in &mut home {
            if let (Some(now), Some(was)) = (counts.get(*cpu), usage.counts.get(*cpu)) {
                did.kernel = now.kernel(*was);
                did.switches = f64::from(now.switches.wrapping_sub(was.switches)) / took;
            }
            if self
                .seat(*cpu)
                .is_ok_and(|seat| seat.stays.load(Ordering::Acquire))
            {
                // One that is all the kernel's is not sent.
                did.kernel = 1.0;
            }
        }
        let places = usage.says.places && !self.is_housed();
        usage.counts = counts;
        let now = std::fs::read_to_string("/proc/stat")
            .ok()
            .as_deref()
            .and_then(idle);
        let was = std::mem::replace(&mut usage.idle, now.unwrap_or(0));
        let room = match (now, looked) {
            (Some(now), Some(looked)) if was > 0 => {
                // The kernel counts it in hundredths of a second.
                now.saturating_sub(was) as f64 / 100.0 / looked.elapsed().as_secs_f64().max(0.01)
            }
            _ => 0.0,
        };
        usage
            .away
            .retain(|_, (heard, _)| heard.elapsed() < HEARD_WITHIN);
        let hears: Vec<usize> = usage.away.keys().copied().collect();
        let away: Vec<_> = usage
            .away
            .values()
            .flat_map(|(_, said)| said.iter().copied())
            .collect();
        drop(usage);
        // One that went or came back since it was spoken of is as it is now.
        let gone = self.away();
        let mut away: Vec<_> = away
            .into_iter()
            .filter(|(cpu, _)| gone.contains(&(*cpu as u32)))
            .collect();
        for cpu in gone.into_iter().map(|cpu| cpu as usize) {
            if !away.iter().any(|(known, _)| *known == cpu) {
                away.push((
                    cpu,
                    Did {
                        ran: 1.0,
                        ..Did::default()
                    },
                ));
            }
        }
        let (mut stuck, mut may_go_again) = (Vec::new(), true);
        if places {
            let (now, mut back) = (since.elapsed(), Vec::new());
            let mut free = judge.have_room_for_more(&home, &away);
            let mut begins: Vec<usize> = away.iter().map(|(cpu, _)| *cpu).collect();
            if self.is_larger {
                back = judge.gain_nothing(now, &home, &away);
                let alone = judge.is_better_alone(now, self.cpus, &home, &away);
                stuck = judge.cannot_leave(now, alone.is_some(), &away);
                may_go_again = judge.may_go_again(now);
                if let Some(all) = alone {
                    (free, back) = (Vec::new(), all);
                    begins.clear();
                }
            }
            self.tells_module(&free, &begins, &back);
        }
        // What each did, in hundredths: ran, waited for a processor, waited for
        // pages, and for those that had been there, was in the kernel; and how
        // often it changed threads.
        let said = |all: &[(usize, Did)]| {
            all.iter()
                .map(|(cpu, did)| {
                    let hundredths = |share: f64| (share * 100.0).round();
                    format!(
                        "{cpu}:{}r{}w{}p{}a{}k{:.0}s",
                        hundredths(did.ran),
                        hundredths(did.waited),
                        hundredths(did.paged),
                        hundredths(did.again),
                        hundredths(did.kernel),
                        did.switches
                    )
                })
                .collect::<Vec<_>>()
                .join(" ")
        };
        tracing::debug!(
            room,
            home = said(&home),
            away = said(&away),
            "what the processors did"
        );
        if !self.by_itself.load(Ordering::Acquire) {
            return Vec::new();
        }
        let mut moves = if !stuck.is_empty() {
            tracing::debug!(
                ?stuck,
                "threads that cannot leave: these processors come home"
            );
            stuck.into_iter().map(Move::Fetch).collect()
        } else if self.is_housed() || self.is_larger && places {
            // Each is where its memory is, and stays there. Or the machine's module sees to
            // what runs there: were the processor itself had home, those at home would share
            // the worker with one more, whatever it runs next.
            let is_home = |cpu: &usize| home.iter().any(|(here, _)| here == cpu);
            let may_go = self.may_go().into_iter().map(|cpu| cpu as usize);
            let is_up = self.up.load(Ordering::Acquire);
            may_go
                .filter(|cpu| is_up && may_go_again && is_home(cpu))
                .map(Move::Send)
                .collect()
        } else if self.is_larger {
            match self.up.load(Ordering::Acquire) {
                true => judge.look_at_larger(since.elapsed(), &self.may_go(), &home, &away, room),
                false => Vec::new(),
            }
        } else {
            judge.look(since.elapsed(), most, &self.may_go(), &home, &away, room)
        };
        // None goes to a half that has fallen silent: it may be gone, and what
        // is there then is lost with it.
        moves.retain(|step| match step {
            Move::Send(cpu) => self.goes_to(*cpu).is_some_and(|way| hears.contains(&way)),
            Move::Fetch(_) => true,
        });
        moves
    }
}

/// The first of the `many` pages of the memory from the machine's page frame `frame` on, 0
/// for none: past the hole below 4 GiB that every machine's memory has, the two differ. It
/// is the machine that says it, so all of them have to be there: a far half that is told
/// of a page past the end is lost by it.
fn kept_in(map: &twins::Map, frame: u64, many: usize) -> u64 {
    let page = |at: u64| {
        let at = frame.checked_add(at)?.checked_mul(wire::PAGE as u64)?;
        map.page(at)
    };
    let last = many.saturating_sub(1) as u64;
    match page(0).filter(|_| frame != 0) {
        Some(first) if page(last) == Some(first + last) => first,
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_the_machine_keeps_above_its_hole_is_found_in_its_memory() {
        let stretch = |at, size, offset| twins::Stretch {
            at,
            size,
            offset,
            here: 0,
        };
        let map = twins::Map(vec![
            stretch(0, 3 << 30, 0),
            stretch(4 << 30, 1 << 30, 3 << 30),
        ]);
        assert_eq!(kept_in(&map, 77, 1), 77);
        assert_eq!(kept_in(&map, (4 << 18) + 77, 1), (3 << 18) + 77);
        assert_eq!(
            kept_in(&map, (3 << 18) + 77, 1),
            0,
            "nothing is in the hole"
        );
        assert_eq!(kept_in(&map, u64::MAX, 1), 0);
        assert_eq!(kept_in(&map, 0, 1), 0, "it keeps none");
        // Eight pages, one for each processor: all of them are in the memory, or none counts.
        assert_eq!(kept_in(&map, (5 << 18) - 8, 8), (4 << 18) - 8);
        assert_eq!(
            kept_in(&map, (5 << 18) - 7, 8),
            0,
            "the last is past the end"
        );
        assert_eq!(
            kept_in(&map, (3 << 18) - 1, 8),
            0,
            "the others are in the hole"
        );
    }

    #[test]
    fn what_a_processor_did_is_its_threads_time() {
        assert_eq!(times("900 50 7\n"), Some((900, 50)));
        assert_eq!(times("900"), None);
        let half = did([500, 100, 400], 1000);
        assert_eq!((half.ran, half.waited, half.paged), (0.5, 0.1, 0.4));
        assert_eq!(did([1100, 0, 0], 1000).ran, 1.0);
    }

    #[test]
    fn a_processor_is_as_much_in_the_kernel_as_its_ticks_find_it() {
        let counted = |program, kernel| Counted {
            program,
            kernel,
            switches: 0,
        };
        assert_eq!(counted(175, 32).kernel(counted(100, 7)), 0.25);
        assert_eq!(
            counted(1, 0).kernel(counted(u32::MAX, 0)),
            0.0,
            "the count goes round"
        );
        assert_eq!(
            counted(5, 5).kernel(counted(5, 5)),
            0.0,
            "it did not tick, or nobody counts"
        );
    }

    #[test]
    fn the_worker_is_idle_as_its_kernel_counts_it() {
        assert_eq!(idle("cpu  10 0 5 700 20 0 1 0 0 0\ncpu0 1 1\n"), Some(720));
        assert_eq!(idle("intr 5"), None);
    }
}
