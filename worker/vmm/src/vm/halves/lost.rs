//! A machine goes on without a worker that is lost while some of its processors
//! run there.
//!
//! Home has what it needs for that at any moment ([`super::kept`]): what each of
//! those processors was at when it last said so, and what the pages held that
//! only that worker had. Nobody has seen anything of them since. So:
//!
//! 1. The pages are home's again as they lie there.
//! 2. What those processors had asked of devices is made to its end.
//! 3. They go on at home from what they were at, and get the interrupts that
//!    were sent to them since.
//! 4. Every processor is told to look whether another wants something of it: one
//!    that was lost may just have said so.
//!
//! A program that writes more than the line carries may have pages there whose
//! bytes home has not. It is lost with them, as with memory that breaks in a
//! server, and nothing else is: the machine's guest module kills it before any
//! of its threads comes to another instruction. If others have such a page as
//! well, of a file or of shared memory, the kernel gives it up as memory that
//! broke.
//!
//! The machine ends, and says why, if one of those processors was in the kernel
//! for a program that is lost so; if it could not be read as the half last said
//! something; or if the half was the house of a part of the machine's memory.

use std::sync::atomic::AtomicU32;

use super::along::{Seen, programs};
use super::pages::{Has, Page};
use super::*;

/// How many pages are made home's in one step.
const STEP: usize = 256;
/// How long the machine's guest module is given for each question.
const ANSWERS_WITHIN: Duration = Duration::from_secs(3);
/// How long the processors are given to be at home, and the devices to answer.
const HERE_WITHIN: Duration = Duration::from_secs(2);
/// The vectors by which Linux has another processor look for something new: a
/// function to call, for one or for many, and a program to run. It finds
/// nothing if there is nothing.
const LOOK: [u8; 4] = [0xfb, 0xfc, 0xfd, standin::KICK];

/// What the guest module sees to (guest/kernel/c/lost.c), in words of 32 bits
/// from here on in the page that it shares with this vmm.
struct Asks<'a> {
    words: &'a [AtomicU32; 1024],
    /// The processors that are at home: one of them can take an interrupt.
    cpus: Vec<usize>,
}

const LOST_AT: usize = 640 / 4;
const WORDS_AT: usize = LOST_AT + 4;
const WORDS: usize = 40;
const KILLED_AT: usize = WORDS_AT + 2 * WORDS;
const REFUSED_AT: usize = KILLED_AT + 2;
/// Where the module says what it knows, and that it knows of this.
const KNOWS_AT: usize = 96 / 4;
const KNOWS_LOST: u32 = 4;
/// How soon the processors are told again while nothing is answered.
const TELLS_AGAIN: Duration = Duration::from_millis(1);

#[derive(Clone, Copy)]
enum Question {
    /// Kill the programs whose tables begin there.
    Programs = 1,
    /// Say which of these pages others have too.
    Look = 2,
    /// Give those up.
    Pages = 3,
}

impl Asks<'_> {
    fn is_known(&self) -> bool {
        self.words[KNOWS_AT].load(Ordering::Acquire) & KNOWS_LOST != 0
    }

    /// Asks this, in as many parts as it takes, and waits until it is done.
    /// What was written over the words by then.
    fn asks(&self, vm: &VmFd, question: Question, of: &[u64]) -> anyhow::Result<Vec<u64>> {
        let mut answers = Vec::with_capacity(of.len());
        let at = |word: usize| [WORDS_AT + 2 * word, WORDS_AT + 2 * word + 1];
        for some in of.chunks(WORDS) {
            for (word, value) in some.iter().enumerate() {
                let [low, high] = at(word);
                self.words[low].store(*value as u32, Ordering::Relaxed);
                self.words[high].store((*value >> 32) as u32, Ordering::Relaxed);
            }
            self.words[LOST_AT + 2].store(question as u32, Ordering::Relaxed);
            self.words[LOST_AT + 3].store(some.len() as u32, Ordering::Relaxed);
            let asked = self.words[LOST_AT].load(Ordering::Relaxed).wrapping_add(1);
            self.words[LOST_AT].store(asked, Ordering::Release);
            let since = Instant::now();
            let mut told: Option<Instant> = None;
            while self.words[LOST_AT + 1].load(Ordering::Acquire) != asked {
                anyhow::ensure!(
                    since.elapsed() < ANSWERS_WITHIN,
                    "the machine's kernel does not see to what is lost ({})",
                    question as u32
                );
                if told.is_none_or(|told| told.elapsed() > TELLS_AGAIN) {
                    told = Some(Instant::now());
                    for cpu in &self.cpus {
                        vm.signal_msi(message(standin::NMI, *cpu))?;
                    }
                }
                std::thread::sleep(Duration::from_micros(20));
            }
            anyhow::ensure!(
                self.words[REFUSED_AT].load(Ordering::Acquire) == 0,
                "the machine's init ran there"
            );
            answers.extend((0..some.len()).map(|word| {
                let [low, high] = at(word).map(|at| self.words[at].load(Ordering::Relaxed));
                u64::from(low) | u64::from(high) << 32
            }));
        }
        Ok(answers)
    }

    /// How many programs were killed and how many pages given up so far.
    fn done(&self) -> (u32, u32) {
        let word = |at: usize| self.words[at].load(Ordering::Acquire);
        (word(KILLED_AT), word(KILLED_AT + 1))
    }
}

/// These pages, as the guest module is told of them: two words for at most 64
/// that lie together, the first of them with how many follow it, and nothing
/// yet of whether others have them.
fn runs(pages: &[u64]) -> Vec<u64> {
    let mut runs: Vec<u64> = Vec::new();
    for page in pages {
        match runs.last_chunk_mut::<2>() {
            Some([run, _]) if (*run >> 12) + (*run & 63) + 1 == *page && *run & 63 != 63 => {
                *run += 1;
            }
            _ => runs.extend([page << 12, 0]),
        }
    }
    runs
}

/// The pages whose bits are set in such words.
fn marked(runs: &[u64]) -> std::collections::HashSet<u64> {
    let (runs, _) = runs.as_chunks::<2>();
    runs.iter()
        .flat_map(|[run, bits]| {
            let first = run >> 12;
            (0..64).filter_map(move |at| (bits >> at & 1 == 1).then_some(first + at))
        })
        .collect()
}

/// What the machine would lose with a half, and nothing else.
struct Loss {
    /// Its processors.
    there: Vec<usize>,
    /// Where the tables begin of each program that has to end.
    tops: Vec<u64>,
    /// The pages that are gone.
    pages: Vec<u64>,
}

impl Half {
    /// The pages that the programs whose tables begin at these tops may write.
    pub(super) fn of_programs(&self, talk: &Talk, tops: &[u64]) -> Seen {
        let levels = talk.twins.levels().unwrap_or(4);
        programs(&self.map, tops, levels, &|page| talk.is_here(page))
    }

    /// What the machine loses with the half at the other end of `way`, were it
    /// gone now; or why it could not go on.
    fn would_lose(&self, talk: &Talk, way: usize) -> Result<Loss, String> {
        if self.is_housed() {
            return Err("a part of the machine's memory has its place there".into());
        }
        let known = &talk.ways[way].known;
        let there: Vec<usize> = (0..self.seats.len())
            .filter(|id| {
                self.seat(*id)
                    .is_ok_and(|seat| !seat.here.load(Ordering::Acquire) && seat.way() == way)
            })
            .collect();
        if let Some(why) = known.cannot(&there) {
            return Err(why);
        }
        let is_there = |page: &&u64| {
            let page = talk.pages.with(**page, way);
            page.is_ok_and(|page| page.has == Has::Nothing)
        };
        let pages: Vec<u64> = known.unkept().iter().filter(is_there).copied().collect();
        let mut end = Vec::new();
        if !pages.is_empty() {
            let failed = |error: anyhow::Error| format!("{error:#}");
            for left in known.left() {
                let Some(top) = tops_of([left]).map_err(failed)?.pop() else {
                    continue;
                };
                let own = self.of_programs(talk, &[top]);
                if !pages.iter().any(|page| own.has(*page)) {
                    continue;
                }
                let state = left.state.as_ref().ok_or("a processor without its state")?;
                if arch::was_in_kernel(state).map_err(failed)? {
                    return Err(format!(
                        "processor {} is in the kernel for a program whose memory is gone in part",
                        left.cpu
                    ));
                }
                end.push(top);
            }
            end.sort_unstable();
            end.dedup();
        }
        Ok(Loss {
            there,
            tops: end,
            pages,
        })
    }

    /// At home, for each of the other halves: how many programs the machine
    /// would lose if it were gone now, or why the machine would end.
    pub fn if_lost(&self) -> Vec<Result<usize, String>> {
        let known = self.asks().is_some_and(|asks| asks.is_known());
        let talk = self.line.lock();
        (0..self.ways)
            .filter(|way| talk.ways[*way].is_there())
            .map(|way| match known {
                true => self.would_lose(&talk, way).map(|loss| loss.tops.len()),
                false => Err("the machine's guest module does not know what to do".into()),
            })
            .collect()
    }

    fn asks(&self) -> Option<Asks<'_>> {
        let words = self
            .map
            .page(arch::COMEBACK)
            .and_then(|page| self.map.halves(page))?;
        let cpus = (0..self.seats.len())
            .filter(|id| {
                self.seat(*id)
                    .is_ok_and(|seat| seat.here.load(Ordering::Acquire))
            })
            .collect();
        Some(Asks { words, cpus })
    }

    /// At home, with [`Half::moving`] held: whether the machine can go on
    /// without the half at the other end of `way`, which is gone and had
    /// processors of it, or pages. If so nothing of it is there any more after
    /// this.
    pub(super) fn contains(self: &Arc<Self>, way: usize) -> anyhow::Result<bool> {
        let since = Instant::now();
        let talk = self.line.lock();
        let loss = self.would_lose(&talk, way);
        let asks = self.asks().filter(Asks::is_known);
        let loss = match loss {
            Ok(loss) if !loss.pages.is_empty() && asks.is_none() => {
                Err("a program is lost, and the machine's guest module does not see to it".into())
            }
            loss => loss,
        };
        let loss = match loss {
            Ok(loss) => loss,
            Err(why) => {
                tracing::warn!(
                    why,
                    "the machine cannot go on without the half that is gone"
                );
                return Ok(false);
            }
        };
        let lost: std::collections::HashSet<u64> = loss.pages.iter().copied().collect();
        let mut kept = talk.pages.not_here(way);
        kept.retain(|page| !lost.contains(page));
        drop(talk);
        for id in &loss.there {
            lock(&self.seat(*id)?.turn).arriving = true;
        }
        let done = asks.as_ref().map(Asks::done);
        // The machine's kernel may need one of them to see to the rest.
        self.are_home(way, &kept, &Came::AsItIs)?;
        if let Some(asks) = &asks
            && !loss.tops.is_empty()
        {
            asks.asks(&self.vm, Question::Programs, &loss.tops)?;
        }
        let (mut shared, mut broken) = (Vec::new(), Vec::new());
        if let Some(asks) = asks.as_ref().filter(|_| !loss.pages.is_empty()) {
            let looked = asks.asks(&self.vm, Question::Look, &runs(&self.frames(&loss.pages)))?;
            let others = marked(&looked);
            let is_shared = |page: &u64| {
                let at = self.map.at(*page);
                at.is_some_and(|at| others.contains(&(at >> 12)))
            };
            let (theirs, own): (Vec<u64>, Vec<u64>) =
                loss.pages.iter().partition(|page| is_shared(page));
            self.are_home(way, &own, &Came::Zeros)?;
            shared = theirs;
            let (runs, _) = looked.as_chunks::<2>();
            let some = runs.iter().filter(|[_, bits]| *bits != 0);
            broken = some.flatten().copied().collect();
        }
        // A device may have needed one of the pages to answer.
        self.all_made(HERE_WITHIN)?;
        let mut late = false;
        for id in &loss.there {
            let seat = self.seat(*id)?;
            let on = self.line.lock().ways[way].known.goes_on(*id as u32);
            let mut on = on.context("a processor that nothing is known of")?;
            for proto::HalvesWrite { port, at, what } in std::mem::take(&mut on.writes) {
                let access = Access {
                    cpu: *id as u32,
                    port,
                    at,
                    what: Ok(what),
                };
                self.makes(way, access);
                late = true;
            }
            let mut turn = lock(&seat.turn);
            // A thread of a program that is killed comes to none of its
            // instructions.
            turn.held.extend(LOOK);
            turn.ask = Some(processors::Ask::GoOn(Box::new(on)));
        }
        if late {
            self.all_made(HERE_WITHIN)?;
        }
        self.asked();
        let is_here = |id: &usize| {
            self.seat(*id)
                .is_ok_and(|seat| seat.here.load(Ordering::Acquire))
        };
        while !loss.there.iter().all(is_here) {
            anyhow::ensure!(
                since.elapsed() < 2 * HERE_WITHIN,
                "its processors do not come home"
            );
            std::thread::sleep(NUDGE);
        }
        let missed = self.line.lock().ways[way].known.interrupts();
        for (cpu, vector) in missed {
            self.interrupt(cpu as usize, vector)?;
        }
        for (id, seat) in self.seats.iter().enumerate() {
            if seat.is_some() {
                LOOK.iter()
                    .try_for_each(|vector| self.interrupt(id, *vector))?;
            }
        }
        let back = since.elapsed();
        if let Some(asks) = asks.as_ref().filter(|_| !shared.is_empty()) {
            asks.asks(&self.vm, Question::Pages, &broken)?;
            self.are_home(way, &shared, &Came::Zeros)?;
        }
        let after = asks.as_ref().map(Asks::done);
        let (killed, given_up) = match done.zip(after) {
            Some((before, after)) => (
                after.0.wrapping_sub(before.0),
                after.1.wrapping_sub(before.1),
            ),
            None => (0, 0),
        };
        tracing::warn!(
            processors = loss.there.len(),
            pages = kept.len(),
            lost_pages = loss.pages.len(),
            killed,
            given_up,
            back_after = ?back,
            took = ?since.elapsed(),
            "the processors of a half that is gone go on here"
        );
        Ok(true)
    }

    /// These pages, which were with that half alone, are home's: as they lie
    /// here, or empty.
    fn are_home(&self, way: usize, pages: &[u64], holds: &Came<'_>) -> anyhow::Result<()> {
        for some in pages.chunks(STEP) {
            self.step(|talk| {
                for page in some {
                    talk.pages.change(*page, way, |page| *page = Page::home())?;
                    if talk.pages.has(*page)? == Has::Write {
                        self.memory.come(*page, Holds::Sole, holds)?;
                    }
                }
                Ok(())
            })?;
        }
        Ok(())
    }

    /// These pages by the machine's own numbers: past the hole below 4 GiB the
    /// two differ.
    fn frames(&self, pages: &[u64]) -> Vec<u64> {
        pages
            .iter()
            .filter_map(|page| self.map.at(*page))
            .map(|at| at >> 12)
            .collect()
    }
}

/// Where the page tables begin of each program that ran on one of these.
pub(super) fn tops_of<'a>(
    left: impl IntoIterator<Item = &'a proto::HalvesLeft>,
) -> anyhow::Result<Vec<u64>> {
    let mut tops = Vec::new();
    for left in left {
        let state = left
            .state
            .as_ref()
            .context("a processor without its state")?;
        if !arch::slept(state)? {
            tops.push(arch::page_tables(state)?.0);
        }
    }
    tops.sort_unstable();
    tops.dedup();
    Ok(tops)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages_that_lie_together_are_told_as_one() {
        assert_eq!(runs(&[5, 6, 7, 9]), [5 << 12 | 2, 0, 9 << 12, 0]);
        let many = runs(&(0..100).collect::<Vec<_>>());
        assert_eq!(many, [63, 0, 64 << 12 | 35, 0]);
        assert!(runs(&[]).is_empty());
        let marked = marked(&[5 << 12 | 2, 0b101, 9 << 12, 0, 64 << 12, 1 << 63]);
        assert_eq!(marked, [5, 7, 127].into());
    }
}
