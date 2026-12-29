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
//! The machine ends, and says why, if one of those processors could not be read
//! as the half last said something, or home had not been told all that was
//! another's by then; if a device at home is reading a page that is gone; if the
//! processors have no protection keys, and a program is lost; or if the half was
//! the house of a part of the machine's memory.

use std::sync::atomic::AtomicU32;

use super::along::{Own, program};
use super::pages::{Has, Page};
use super::*;

/// How many pages are made home's in one step.
const STEP: usize = 256;
/// How long the machine's guest module is given for each question.
const ANSWERS_WITHIN: Duration = Duration::from_secs(3);
/// How often it is looked whether the programs that are killed are gone.
const GONE_YET: Duration = Duration::from_millis(5);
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
    /// How many threads of the programs that were killed are there still? Their
    /// memory is held until there is none.
    Over = 4,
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
            let refused = self.words[REFUSED_AT].load(Ordering::Acquire);
            anyhow::ensure!(refused == 0, "{}", why_refused(refused));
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

/// Why the guest module does not do it (its lost.c).
fn why_refused(refused: u32) -> &'static str {
    match refused {
        1 => "the machine's init ran there",
        2 => "the processors have no protection keys to cut a program from its memory with",
        3 => "more programs ran there than can be seen to",
        _ => "a device is to read memory that is gone with the half",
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
    /// What the program has whose tables begin at `top`, by those of them that are
    /// here.
    pub(super) fn of_program(&self, talk: &Talk, top: u64) -> Own {
        let levels = talk.twins.levels().unwrap_or(4);
        program(&self.map, top, levels, &|page| talk.is_here(page))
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
        let pages: Vec<u64> = known.unkept().keys().filter(is_there).copied().collect();
        let failed = |error: anyhow::Error| format!("{error:#}");
        let mut end: Vec<u64> = pages.iter().map(|page| known.unkept()[page]).collect();
        end.sort_unstable();
        end.dedup();
        for left in known.left() {
            let state = left.state.as_ref().ok_or("a processor without its state")?;
            let top = tops_of([left]).map_err(failed)?;
            if top.iter().any(|top| end.contains(top)) {
                arch::cut_from_memory(&mut state.clone()).map_err(failed)?;
            }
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
        let mut loss = match self.would_lose(&talk, way) {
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
        // From here on no lock is held: whatever is asked of the machine or its
        // devices may need a page, one that another half has perhaps.
        self.are_home(way, &kept, &Came::AsItIs)?;
        self.all_made(HERE_WITHIN)?;
        // The tables are here by now. A page may be nobody's any more, or
        // another's than it was left out for, and nobody misses it then.
        if !loss.tops.is_empty() {
            let talk = self.line.lock();
            let left_out = talk.ways[way].known.unkept();
            let misses = |top: &u64| {
                let own = self.of_program(&talk, *top);
                let theirs = |page: &&u64| left_out.get(*page) == Some(top);
                loss.pages.iter().filter(theirs).any(|page| own.has(*page))
            };
            loss.tops = loss
                .tops
                .iter()
                .filter(|top| misses(top))
                .copied()
                .collect();
        }
        // One that was between two instructions of a program which has to end
        // stays there until that is done. Any other goes on at once: it may hold
        // a lock that the kernel needs for the rest.
        let waits = |id: &usize| {
            let talk = self.line.lock();
            let left = talk.ways[way].known.left();
            let mut own = left.filter(|left| left.cpu as usize == *id);
            own.any(|left| {
                let in_program = |state| arch::was_in_kernel(state).is_ok_and(|kernel| !kernel);
                left.state.as_ref().is_some_and(in_program)
                    && tops_of([left])
                        .is_ok_and(|tops| tops.iter().any(|top| loss.tops.contains(top)))
            })
        };
        let (last, first): (Vec<usize>, Vec<usize>) = loss.there.iter().partition(|id| waits(id));
        self.go_on(way, &first, &loss.tops)?;
        let (killed, given_up) = match loss.pages.is_empty() {
            true => (0, 0),
            false => self.ends_programs(way, &loss, &last)?,
        };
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
        tracing::warn!(
            processors = loss.there.len(),
            pages = kept.len(),
            lost_pages = loss.pages.len(),
            killed,
            given_up,
            took = ?since.elapsed(),
            "the processors of a half that is gone go on here"
        );
        Ok(true)
    }

    /// Ends the programs that lose memory with the half, whose processors `last`
    /// are held still, and has the kernel do without the pages: how many
    /// programs were killed and pages given up.
    fn ends_programs(
        self: &Arc<Self>,
        way: usize,
        loss: &Loss,
        last: &[usize],
    ) -> anyhow::Result<(u32, u32)> {
        let asks = self.asks().filter(Asks::is_known);
        let asks =
            asks.context("a program is lost, and the machine's guest module does not see to it")?;
        let before = asks.done();
        if !loss.tops.is_empty() {
            asks.asks(&self.vm, Question::Programs, &loss.tops)?;
            self.all_look(way)?;
        }
        let looked = asks.asks(&self.vm, Question::Look, &runs(&self.frames(&loss.pages)))?;
        let others = marked(&looked);
        let is_shared = |page: &u64| {
            let at = self.map.at(*page);
            at.is_some_and(|at| others.contains(&(at >> 12)))
        };
        let (shared, own): (Vec<u64>, Vec<u64>) =
            loss.pages.iter().partition(|page| is_shared(page));
        self.are_home(way, &own, &Came::Zeros)?;
        self.go_on(way, last, &loss.tops)?;
        if !shared.is_empty() {
            let (runs, _) = looked.as_chunks::<2>();
            let broken = runs.iter().filter(|[_, bits]| *bits != 0);
            let broken: Vec<u64> = broken.flatten().copied().collect();
            asks.asks(&self.vm, Question::Pages, &broken)?;
            self.are_home(way, &shared, &Came::Zeros)?;
        }
        self.sees_them_gone()?;
        let after = asks.done();
        Ok((
            after.0.wrapping_sub(before.0),
            after.1.wrapping_sub(before.1),
        ))
    }

    /// A thread of its own sees when the programs that were killed are gone: it
    /// waits for none of the rest, as they may need it to end.
    fn sees_them_gone(self: &Arc<Self>) -> std::io::Result<()> {
        let half = self.clone();
        let sees = move || {
            while !half.is_done() {
                // One at a time asks the machine something.
                let moving = lock(&half.moving);
                let asks = half.asks().filter(Asks::is_known);
                match asks.map(|asks| asks.asks(&half.vm, Question::Over, &[0])) {
                    Some(Ok(there)) if there != [0] => {}
                    Some(Err(error)) => return tracing::warn!("{error:#}"),
                    _ => return,
                }
                drop(moving);
                std::thread::sleep(GONE_YET);
            }
        };
        let thread = std::thread::Builder::new().name("virtax-over".into());
        thread.spawn(sees).map(drop)
    }

    /// Has every processor of the machine that runs look at what it runs, by an
    /// NMI: one that runs a program which lost memory cuts it from it, in the
    /// middle of whatever the kernel does for it. It takes the NMI before any of
    /// that memory comes to it.
    fn all_look(&self, way: usize) -> anyhow::Result<()> {
        for (id, seat) in self.seats.iter().enumerate() {
            let Some(seat) = seat else { continue };
            if seat.here.load(Ordering::Acquire) || seat.way() != way {
                self.interrupt(id, standin::NMI)?;
            }
        }
        Ok(())
    }

    /// Has these processors of the half go on here, and waits until they do. Those
    /// that run a program which has to end, by its top, are cut from its memory.
    fn go_on(
        self: &Arc<Self>,
        way: usize,
        processors: &[usize],
        ends: &[u64],
    ) -> anyhow::Result<()> {
        let mut asked = false;
        for id in processors {
            let on = self.line.lock().ways[way].known.goes_on(*id as u32);
            let mut on = on.context("a processor that nothing is known of")?;
            if ends.contains(&arch::page_tables(&on.state)?.0) {
                arch::cut_from_memory(&mut on.state)?;
            }
            for proto::HalvesWrite { port, at, what } in std::mem::take(&mut on.writes) {
                let access = Access {
                    cpu: *id as u32,
                    port,
                    at,
                    what: Ok(what),
                };
                self.makes(way, access);
                asked = true;
            }
            let mut turn = lock(&self.seat(*id)?.turn);
            // A thread of a program that is killed comes to none of its
            // instructions.
            turn.held.extend(LOOK);
            turn.ask = Some(processors::Ask::GoOn(Box::new(on)));
        }
        if asked {
            // Seen by nobody else yet: whoever asked goes on after it.
            self.all_made(HERE_WITHIN)?;
        }
        self.asked();
        let since = Instant::now();
        let is_here = |id: &usize| {
            self.seat(*id)
                .is_ok_and(|seat| seat.here.load(Ordering::Acquire))
        };
        while !processors.iter().all(is_here) {
            anyhow::ensure!(
                since.elapsed() < HERE_WITHIN,
                "its processors do not come home"
            );
            std::thread::sleep(NUDGE);
        }
        Ok(())
    }

    /// These pages, which were with that half alone, are home's: as they lie
    /// here, or empty.
    fn are_home(&self, way: usize, pages: &[u64], holds: &Came<'_>) -> anyhow::Result<()> {
        if matches!(holds, Came::AsItIs) {
            return self.are_home_as_they_lie(way, pages);
        }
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

    /// As [`Half::are_home`]: many at once, as a whole part of the memory may
    /// have been there.
    fn are_home_as_they_lie(&self, way: usize, pages: &[u64]) -> anyhow::Result<()> {
        use virtax_host_module::Untouched;
        for some in pages.chunk_by(|one, next| one / Untouched::MANY == next / Untouched::MANY) {
            let from = some[0] - some[0] % Untouched::MANY;
            self.step(|talk| {
                let mut all = Untouched::none();
                for page in some {
                    talk.pages.change(*page, way, |page| *page = Page::home())?;
                    if talk.pages.has(*page)? == Has::Write {
                        all.put(page - from);
                    }
                }
                Ok(self.memory.pass_untouched(from, &mut all, false)?)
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

/// Tables by which the kernel's part of the memory can be read: those of a program
/// that runs here, or that a processor which sleeps here ran last.
pub(super) fn any_top(left: &[proto::HalvesLeft]) -> anyhow::Result<Option<u64>> {
    if let Some(top) = tops_of(left)?.first() {
        return Ok(Some(*top));
    }
    let state = left.iter().find_map(|left| left.state.as_ref());
    state
        .map(|state| arch::page_tables(state).map(|(top, _)| top))
        .transpose()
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
