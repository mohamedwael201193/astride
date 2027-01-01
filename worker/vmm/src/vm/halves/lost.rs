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
//! The machine ends, and says why, if one of those processors could not be read
//! as the half last said something, or if the half was the house of a part of the
//! machine's memory and home did not keep what that held ([`super::rooms::Rooms::kept`]).

use super::along::{Seen, program};
use super::pages::{Has, Page};
use super::*;

/// How long the processors are given to be at home, and the devices to answer: the machine
/// ends if they are not, and a page that they wait for may come from a slow disk.
const HERE_WITHIN: Duration = Duration::from_secs(20);
/// The vectors by which Linux has another processor look for something new: a
/// function to call, for one or for many, and a program to run. It finds
/// nothing if there is nothing.
pub const LOOK: [u8; 4] = [0xfb, 0xfc, 0xfd, standin::KICK];

impl Half {
    /// The pages that the program may write whose tables begin at `top`, by those of
    /// these that are here.
    pub(super) fn of_program(&self, talk: &Talk, top: u64) -> Seen {
        let levels = talk.twins.levels().unwrap_or(4);
        program(&self.map, top, levels, &|page| talk.is_here(page))
    }

    /// The machine's processors that are with the half at the other end of `way`; or
    /// why it could not go on, were that half gone now.
    fn there(&self, talk: &Talk, way: usize) -> Result<Vec<usize>, String> {
        if !self.is_kept() {
            return Err("a part of the machine's memory has its place there".into());
        }
        let there: Vec<usize> = (0..self.seats.len())
            .filter(|id| {
                self.seat(*id)
                    .is_ok_and(|seat| !seat.here.load(Ordering::Acquire) && seat.way() == way)
                    && !talk.ways[way].known.has_come(*id)
            })
            .collect();
        match talk.ways[way].known.cannot(&there) {
            Some(why) => Err(why),
            None => Ok(there),
        }
    }

    /// At home, for each of the other halves: why the machine would end if it were
    /// gone now. None if nothing would be lost.
    pub fn if_lost(&self) -> Vec<Option<String>> {
        let talk = self.line.lock();
        (0..self.ways)
            .filter(|way| talk.ways[*way].is_there())
            .map(|way| self.there(&talk, way).err())
            .collect()
    }

    /// At home, with [`Half::moving`] held: whether the machine can go on
    /// without the half at the other end of `way`, which is gone and had
    /// processors of it, or pages. If so nothing of it is there any more after
    /// this.
    pub(super) fn contains(self: &Arc<Self>, way: usize) -> anyhow::Result<bool> {
        let since = Instant::now();
        let talk = self.line.lock();
        let there = match self.there(&talk, way) {
            Ok(there) => there,
            Err(why) => {
                tracing::warn!(
                    why,
                    "the machine cannot go on without the half that is gone"
                );
                return Ok(false);
            }
        };
        // Their threads here have what they are, and are about to go on with that.
        let come: Vec<usize> = (0..self.seats.len())
            .filter(|id| {
                self.seat(*id)
                    .is_ok_and(|seat| !seat.here.load(Ordering::Acquire) && seat.way() == way)
                    && talk.ways[way].known.has_come(*id)
            })
            .collect();
        let kept = talk.pages.not_here(way);
        drop(talk);
        for id in &there {
            lock(&self.seat(*id)?.turn).arriving = true;
        }
        // From here on no lock is held: whatever is asked of the machine or its
        // devices may need a page, one that another half has perhaps.
        self.are_home(way, &kept)?;
        self.all_made_as_it_runs(HERE_WITHIN)?;
        self.go_on(way, &there)?;
        self.are_here(&there)?;
        // One of them may have needed a page that was there to be set.
        self.are_here(&come)?;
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
            processors = there.len(),
            pages = kept.len(),
            took = ?since.elapsed(),
            "the processors of a half that is gone go on here"
        );
        Ok(true)
    }

    /// Has these processors of the half go on here.
    fn go_on(self: &Arc<Self>, way: usize, processors: &[usize]) -> anyhow::Result<()> {
        let mut asked = false;
        for id in processors {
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
                asked = true;
            }
            let mut turn = lock(&self.seat(*id)?.turn);
            turn.held.extend(LOOK);
            turn.ask = Some(processors::Ask::GoOn(Box::new(on)));
        }
        if asked {
            // Seen by nobody else yet: whoever asked goes on after it.
            self.all_made_as_it_runs(HERE_WITHIN)?;
        }
        self.asked();
        Ok(())
    }

    /// Waits until these processors are here.
    fn are_here(&self, processors: &[usize]) -> anyhow::Result<()> {
        let mut runs = point::Runs::since(Instant::now());
        let is_here = |id: &usize| {
            self.seat(*id)
                .is_ok_and(|seat| seat.here.load(Ordering::Acquire))
        };
        while !processors.iter().all(is_here) {
            anyhow::ensure!(
                !runs.is_over(
                    Instant::now(),
                    self.held.load(Ordering::Acquire),
                    HERE_WITHIN
                ),
                "its processors do not come home"
            );
            std::thread::sleep(NUDGE);
        }
        Ok(())
    }

    /// These pages, which were with that half alone, are home's as they lie here: many
    /// at once, as a whole part of the memory may have been there. What home has no room
    /// for stays on its disk until it is touched: none of it is mapped before.
    fn are_home(&self, way: usize, pages: &[u64]) -> anyhow::Result<()> {
        use virtax_host_module::Untouched;
        let has_room = !self.is_housed();
        for some in pages.chunk_by(|one, next| one / Untouched::MANY == next / Untouched::MANY) {
            let from = some[0] - some[0] % Untouched::MANY;
            self.step(|talk| {
                let mut all = Untouched::none();
                for page in some {
                    talk.pages.change(*page, way, |page| *page = Page::home())?;
                    if talk.pages.has(*page)? == Has::Write {
                        if has_room {
                            self.sight.came(*page);
                        }
                        all.put(page - from);
                    }
                }
                Ok(self.memory.pass_untouched(from, &mut all, false)?)
            })?;
        }
        Ok(())
    }
}
