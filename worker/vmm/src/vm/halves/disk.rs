//! What home has no room for, of a machine with more memory than any of its workers.
//!
//! Home can go on without a half that is lost as it has what each page held that was there
//! ([`super::kept`]). For that it had to have room for all of the memory. It need not,
//! where its host module puts memory away (`put_away` in the configuration,
//! worker/kernel/zig/Away.zig): beyond what the module is to keep in memory, whatever
//! nothing has used for longest goes to a file on this worker's disk, and is brought back
//! in the fault that touches it. Nothing can touch what is kept of a page that is
//! elsewhere. So that goes first, and home's memory is for what the machine uses here.
//!
//! - Which page is in memory and which in the file the module alone knows, and nothing
//!   else asks: what is kept is laid, and is home's after a loss, as where there is room.
//! - A disk takes less than a line brings. So home takes in what a lender says only once
//!   the module is not behind with what it has to put away ([`Half::waits_for_disk`]), with no
//!   lock held: that is as if the line to that lender were slow, for what runs there and for
//!   whoever waits for one of its pages.
//! - A page that somebody waits for comes with its bytes, though home was told them before: it may
//!   have them on the disk alone.
//! - Nobody waits for the module for as long as it likes: it may sleep until a page comes, or its
//!   file may be full. Home then goes on a page at a time, and the slower the more there is too much.
//! - After a loss the pages that were there are home's, most of them in the file. They
//!   come back as they are touched, and others go there for them. That is slow, and it is right.
//! - It is for the loss of the others alone. Nothing waits until the file is on the disk
//!   for good, and a worker that starts again makes nothing of it.

use virtax_host_module::Control;

use super::*;

/// How long a lender waits for it at the most, at a time: a lender that can say nothing for [`GONE_AFTER`]
/// takes home for gone, and a disk may be as slow as it likes.
const WAITS: Duration = Duration::from_secs(5);
const LOOKS_AGAIN: Duration = Duration::from_millis(1);
/// And how long while the module puts nothing away. Its thread sleeps once it has gone
/// through all pages and found none to put away, as all were used a moment ago, and only
/// a page that comes wakes it: who waits here for it then waits for himself. It writes some
/// megabytes at a time, and a slow disk takes them in less than this. It is as long again for
/// each [`MUCH`] that there is too much by: one whose file is full, or whose disk is slower
/// still, is not to be filled as fast as the line brings it.
const STILL: Duration = Duration::from_millis(200);
const MUCH: u64 = 64 << 20;
/// Once it was waited for in vain, so much is taken in before it is waited for again: what comes
/// wakes the module.
const IN_VAIN: u64 = 1 << 20;

/// Whether what the module has too much of gets less.
struct Falls {
    least: u64,
    at: Instant,
}

impl Falls {
    fn since(at: Instant) -> Self {
        let least = u64::MAX;
        Self { least, at }
    }

    fn goes_on(&mut self, more: u64, now: Instant) -> bool {
        if more < self.least {
            (self.least, self.at) = (more, now);
        }
        let times = u32::try_from(1 + more / MUCH).unwrap_or(u32::MAX);
        now.saturating_duration_since(self.at) < STILL.saturating_mul(times)
    }
}

pub(super) struct Disk {
    control: Control,
    /// What the host module has of machines' memory at the most before it puts some away.
    keep: u64,
    /// What there was too much of when it was last waited for in vain: 0 once that gets less.
    in_vain: AtomicU64,
}

impl Disk {
    pub fn new(keep: u64) -> anyhow::Result<Self> {
        let control = Control::open().context("this worker has no host module")?;
        // Without it nobody would be slowed to what the disk takes.
        (control.held()).context("the host module does not say what it holds")?;
        Ok(Self {
            control,
            keep,
            in_vain: AtomicU64::new(0),
        })
    }

    /// How much the module has in memory beyond what it is to, if that is anything: `None`
    /// also where it does not say, as it did before.
    fn is_behind_by(&self) -> Option<u64> {
        let held = self.control.held().ok()?;
        held.in_memory
            .0
            .checked_sub(self.keep)
            .filter(|more| *more > 0)
    }
}

impl Disk {
    /// Whether it was waited for in vain, and no more than a little has come since.
    fn is_known_to_be_in_vain(&self, more: u64) -> bool {
        let before = self.in_vain.load(Ordering::Relaxed);
        if more < before {
            self.in_vain.store(0, Ordering::Relaxed);
            return false;
        }
        before > 0 && more < before + IN_VAIN
    }
}

impl Half {
    /// At home, before anything that a lender said is acted on and with no lock held: waits
    /// until the host module has put away what it has too much of.
    pub(super) fn waits_for_disk(&self) {
        let Some(disk) = &self.disk else {
            return;
        };
        let since = Instant::now();
        let mut puts_away = Falls::since(since);
        while let Some(more) = disk.is_behind_by()
            && !disk.is_known_to_be_in_vain(more)
            && since.elapsed() < WAITS
            && !self.is_done()
        {
            if !puts_away.goes_on(more, Instant::now()) {
                disk.in_vain.store(more, Ordering::Relaxed);
                break;
            }
            std::thread::sleep(LOOKS_AGAIN);
        }
        let waited = u64::try_from(since.elapsed().as_micros()).unwrap_or(u64::MAX);
        self.counts.disk_us.fetch_add(waited, Ordering::Relaxed);
    }
}

/// The host module puts memory away for a test, into a file of its own.
#[cfg(test)]
pub(super) mod putting {
    use std::io::Read;

    use virtax_machine::{Bytes, HostFile};

    use super::*;

    /// The same path each time: the module keeps the file for as long as anything of any
    /// machine on this server is in it, and takes one of the same name for the same.
    const FILE: &str = "/var/tmp/virtax-halves-away";
    const SIZE: u64 = 2 << 30;
    const PAGE: u64 = wire::PAGE as u64;
    /// The module begins to put away a little before it has to, by this at the least.
    const BEFORE: u64 = 2048;

    /// What a home of a test that is made now has its module keep.
    pub static KEEP: AtomicU64 = AtomicU64::new(0);

    pub struct PutsAway(Control);

    impl PutsAway {
        pub fn new() -> Self {
            let is_there = std::fs::metadata(FILE).is_ok_and(|file| file.len() == SIZE);
            let puts = Self(Control::open().expect("the host module"));
            // One in which another machine has something is taken as it is, and never made anew.
            if !is_there && matches!(puts.0.put_away(None, None), Ok(Ok(_))) {
                let mut file = std::fs::File::create(FILE).expect("a file");
                std::io::copy(&mut std::io::repeat(0).take(SIZE), &mut file)
                    .expect("room on the disk");
                // The module lets go of what the kernel has of it, which is to be on the disk by then.
                let file = std::fs::File::open(FILE).expect("it is there");
                file.sync_all().expect("it is written");
            }
            puts.keeps(None);
            puts
        }

        /// From now on so many pages stay in memory beside what other machines have there.
        fn keeps(&self, keep: Option<u64>) {
            let file = HostFile::from(std::path::PathBuf::from(FILE));
            let done = self.0.put_away(Some(&file), keep.map(Bytes));
            done.expect("the module answers").expect("it puts away");
        }

        pub fn keeps_beside(&self, pages: u64) {
            let keep = self.0.held().expect("counted").in_memory.0 + pages * PAGE;
            KEEP.store(keep, Ordering::Release);
            self.keeps(Some(keep));
        }

        /// How many pages are in the file.
        pub fn away(&self) -> u64 {
            self.0.held().expect("counted").put_away.0 / PAGE
        }

        /// Has all that `held` says this memory has in memory go to the file, and nothing
        /// after that. What was made last goes first.
        pub fn all_goes(&self, held: impl Fn() -> u64) {
            let since = Instant::now();
            loop {
                let mine = held();
                if mine == 0 {
                    break;
                }
                let others = self.0.held().expect("counted").in_memory.0 / PAGE;
                let others = others.saturating_sub(mine);
                let keep = others + BEFORE.max(others / 64);
                self.keeps(Some(keep * PAGE));
                assert!(since.elapsed() < PATIENCE, "{mine} pages stay");
                std::thread::sleep(LOOKS_AGAIN);
            }
            self.keeps(None);
        }
    }

    impl Drop for PutsAway {
        fn drop(&mut self) {
            KEEP.store(0, Ordering::Release);
            self.keeps(None);
            // Not while another machine of this server has something there.
            if matches!(self.0.put_away(None, None), Ok(Ok(_))) {
                let _ = std::fs::remove_file(FILE);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use virtax_host_module::Untouched;
    use vm_memory::mmap::MmapRegion;

    use super::far::Held;
    use super::putting::PutsAway;
    use super::*;

    /// It waited for the module's thread, which slept until a page would come: five seconds for
    /// each step of a lender.
    #[test]
    fn nobody_waits_for_a_module_that_puts_nothing_away() {
        let (began, ms) = (Instant::now(), Duration::from_millis);
        let mut falls = Falls::since(began);
        assert!(falls.goes_on(80, began));
        assert!(falls.goes_on(80, began + ms(199)));
        assert!(falls.goes_on(70, began + ms(199)), "it got less");
        assert!(falls.goes_on(75, began + ms(398)), "what came meanwhile");
        assert!(!falls.goes_on(70, began + ms(399)), "no less for long");
        let mut falls = Falls::since(began);
        assert!(falls.goes_on(MUCH * 3, began));
        assert!(falls.goes_on(MUCH * 3, began + ms(799)), "much too much");
        assert!(!falls.goes_on(MUCH * 3, began + ms(800)));
    }

    /// What may happen to a page at home, as far as its memory has to do with it.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum Does {
        /// The half that has it says what it holds by now.
        Kept,
        /// The same, and that is nothing but zeros.
        KeptZeros,
        /// It goes there as it is here, or comes back as home has kept it.
        Crosses,
        /// It comes back with other bytes, or a program here writes it.
        Written,
        /// The half that has it is lost, or a program here reads it.
        Lost,
    }

    const ALL: [Does; 5] = [
        Does::Kept,
        Does::KeptZeros,
        Does::Crosses,
        Does::Written,
        Does::Lost,
    ];

    /// Each word says which page it is of and when it was written.
    fn filled(page: usize, step: u32) -> PageBuffer {
        let word = (page as u64) << 32 | u64::from(step);
        let mut holds = PageBuffer([0; wire::PAGE]);
        for bytes in holds.0.as_chunks_mut::<8>().0 {
            *bytes = word.to_le_bytes();
        }
        holds
    }

    /// Whether the page is here alone, and when what it holds was written: 0 for zeros.
    #[derive(Clone, Copy)]
    struct Is {
        here: bool,
        since: u32,
    }

    struct Seen {
        memory: Arc<Memory>,
        region: MmapRegion,
    }

    impl Seen {
        fn is_right(&self, page: usize, since: u32, what: &str) {
            let wants = match since {
                0 => 0,
                since => (page as u64) << 32 | u64::from(since),
            };
            // SAFETY: the page is inside the mapping, which lives as long as this.
            let words = unsafe {
                &*self
                    .region
                    .as_ptr()
                    .add(page * wire::PAGE)
                    .cast::<[AtomicU64; 512]>()
            };
            for at in [0, 255, 511] {
                let found = words[at].load(Ordering::SeqCst);
                assert_eq!(found, wants, "word {at} of page {page:#x}, {what}");
            }
        }

        fn does(&self, page: usize, is: &mut Is, does: Does, step: u32, room: &mut PageBuffer) {
            let (memory, at) = (&self.memory, page as u64);
            let new = filled(page, step);
            match (does, is.here) {
                (Does::Kept, false) => {
                    memory.keep(at, &Came::Bytes(&new)).expect("kept");
                    is.since = step;
                }
                (Does::KeptZeros, false) => {
                    memory.keep(at, &Came::Zeros).expect("kept");
                    is.since = 0;
                }
                // Nothing is said of a page that is here.
                (Does::Kept | Does::KeptZeros, true) => {}
                (Does::Crosses, true) => {
                    room.0.fill(0);
                    let lent = memory.lend(at, Holds::Sole, false, room).expect("lent");
                    let holds = match is.since {
                        0 => PageBuffer([0; wire::PAGE]),
                        since => filled(page, since),
                    };
                    assert!(lent == Lent::Bytes || is.since == 0, "{lent:?}");
                    assert!(room.0 == holds.0, "page {page:#x} goes as it is not");
                    is.here = false;
                }
                (Does::Crosses, false) => {
                    memory
                        .come(at, Holds::Sole, &Came::AsItIs)
                        .expect("it comes");
                    is.here = true;
                }
                (Does::Written, false) => {
                    memory
                        .come(at, Holds::Sole, &Came::Bytes(&new))
                        .expect("it comes");
                    (is.here, is.since) = (true, step);
                }
                (Does::Written, true) => {
                    // SAFETY: the page is inside the mapping, and nobody else writes it.
                    unsafe {
                        let to = self.region.as_ptr().add(page * wire::PAGE);
                        to.copy_from_nonoverlapping(new.0.as_ptr(), wire::PAGE);
                    }
                    is.since = step;
                }
                (Does::Lost, false) => {
                    let mut one = Untouched::none();
                    one.put(at % Untouched::MANY);
                    let from = at - at % Untouched::MANY;
                    memory
                        .pass_untouched(from, &mut one, false)
                        .expect("it is home's");
                    is.here = true;
                }
                (Does::Lost, true) => self.is_right(page, is.since, "read"),
            }
        }
    }

    /// Every order of five things that can happen to a page, each on a page of its own, and
    /// each with the disk in between or not after every one of them: what home reads of a page is
    /// what it was last told of it, or wrote itself, wherever that was meanwhile. Four of them
    /// after one another, or as many as HALVES_STEPS says.
    #[test]
    #[ignore = "needs /dev/kvm and the host module"]
    fn what_is_kept_is_read_back_in_every_order() {
        let steps = std::env::var("HALVES_STEPS");
        let steps: u32 = steps.map_or(4, |steps| steps.parse().expect("a number"));
        let puts = PutsAway::new();
        let pages = ALL.len().pow(steps);
        let (mut went, since) = (0, Instant::now());
        for disk in 0..1u32 << steps {
            let held = Held::make((pages * wire::PAGE) as u64).expect("a memory");
            let memory = held.memory.clone().expect("a memory");
            let file = Arc::new(memory.file().try_clone().expect("its file"));
            let file = vm_memory::FileOffset::from_arc(file, 0);
            let region = MmapRegion::from_file(file, pages * wire::PAGE).expect("mapped");
            memory.part_and_keep().expect("parted");
            let seen = Seen { memory, region };
            let mut all = vec![
                Is {
                    here: true,
                    since: 0
                };
                pages
            ];
            let mut room = PageBuffer([0; wire::PAGE]);
            for step in 0..steps {
                for (page, is) in all.iter_mut().enumerate() {
                    let does = ALL[page / ALL.len().pow(step) % ALL.len()];
                    seen.does(page, is, does, step + 1, &mut room);
                }
                if disk >> step & 1 == 1 {
                    let before = puts.away();
                    puts.all_goes(|| held.pages().expect("counted"));
                    went += puts.away().saturating_sub(before);
                }
            }
            for (page, is) in all.iter_mut().enumerate() {
                if !is.here {
                    seen.does(page, is, Does::Lost, steps + 1, &mut room);
                }
                seen.is_right(page, is.since, "at the end");
            }
        }
        println!(
            "{pages} orders, each with {} ways to the disk and back: {went} pages went there, in {:?}",
            1 << steps,
            since.elapsed()
        );
        assert!(went > pages as u64, "nothing was on the disk");
    }
}
