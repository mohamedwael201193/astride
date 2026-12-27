//! Some of the machine's processors run on another worker, lent to it: they
//! compute as fast as the others, and wait for the way between two workers
//! each time they need what the others have just written. A program that only
//! computes does so seldom; the kernel does all the time.
//!
//! So while processors are lent, what the kernel does for the whole machine
//! is kept on the others: its own threads, the devices' interrupts, its work
//! queues, and init. Its scheduler looks at every processor's queue to share
//! out the work, each some dozens of times a second; it does so twice a
//! second then. A program that starts or wakes finds an idle processor at
//! once all the same, on either worker. Programs run where the scheduler has them, on every
//! processor, until one shows that it loses by it: a thread that is in the
//! kernel for a good part of its time, or that takes memory and gives it back
//! all along, is kept on the machine's own processors from then on. What it
//! starts begins there as well, as ever. Whatever a program set for itself is
//! left alone, and once no processor is lent all is as it was.

use std::collections::HashMap;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use tokio::sync::watch;

/// How often threads are looked at while processors are lent.
const EVERY: Duration = Duration::from_millis(250);
/// The machine has at most this many processors.
const MOST: usize = 1024;

/// A set of processors, a bit each.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Processors([u64; MOST / 64]);

impl Processors {
    const NONE: Self = Self([0; MOST / 64]);

    fn of(processors: impl IntoIterator<Item = u32>) -> Self {
        let mut set = Self::NONE;
        for processor in processors {
            if let Some(word) = set.0.get_mut(processor as usize / 64) {
                *word |= 1 << (processor % 64);
            }
        }
        set
    }

    fn without(self, others: Self) -> Self {
        Self(std::array::from_fn(|at| self.0[at] & !others.0[at]))
    }

    fn is_empty(self) -> bool {
        self == Self::NONE
    }

    /// As the kernel's files take them: "0-1,4".
    fn list(self) -> String {
        let has = |at: usize| at < MOST && self.0[at / 64] >> (at % 64) & 1 == 1;
        let mut parts = Vec::new();
        let mut at = 0;
        while at < MOST {
            if !has(at) {
                at += 1;
                continue;
            }
            let first = at;
            while has(at) {
                at += 1;
            }
            parts.push(match at - first {
                1 => first.to_string(),
                _ => format!("{first}-{}", at - 1),
            });
        }
        parts.join(",")
    }

    /// As the kernel's masks are written: groups of 32 bits, the highest first.
    fn mask(self) -> String {
        let groups: Vec<u32> = self
            .0
            .iter()
            .flat_map(|word| [*word as u32, (*word >> 32) as u32])
            .collect();
        let last = groups.iter().rposition(|group| *group != 0).unwrap_or(0);
        groups[..=last]
            .iter()
            .rev()
            .map(|group| format!("{group:08x}"))
            .collect::<Vec<_>>()
            .join(",")
    }
}

/// The kernel, as what is done here needs it.
trait Kernel: Send {
    fn online(&self) -> Processors;
    /// Every thread there is.
    fn threads(&self) -> Vec<i32>;
    fn thread(&self, id: i32) -> Option<Seen>;
    fn runs_on(&self, id: i32) -> Option<Processors>;
    fn have_run_on(&self, id: i32, on: Processors) -> bool;
    /// Has the devices' interrupts and the work queues on these from now on.
    fn have_the_rest_on(&self, on: Processors);
    /// Has the scheduler share out the work seldom, or as often as before.
    fn share_out(&mut self, seldom: bool);
}

/// A thread at one look.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct Seen {
    /// Its start, by which another of the same number is told from it.
    started: u64,
    parent: i32,
    /// It is the kernel's own, or init's.
    keeps_house: bool,
    /// How long it ran in all, in clock ticks: its own work, and the kernel's
    /// for it.
    own: u64,
    kernel: u64,
    /// How many pages it was given.
    pages: u64,
}

struct Known {
    seen: Seen,
    /// What it ran on before it was kept on the machine's own processors.
    was: Option<Processors>,
    /// It is to be left alone: it cannot be moved, or chose for itself.
    left: bool,
}

/// Whether what a thread did between two looks says that it loses on a lent
/// processor. One that hardly ran says nothing.
fn loses(before: &Seen, now: &Seen) -> bool {
    let own = now.own.saturating_sub(before.own);
    let kernel = now.kernel.saturating_sub(before.kernel);
    let pages = now.pages.saturating_sub(before.pages);
    pages > 200 || (own + kernel >= 3 && kernel * 5 >= own + kernel)
}

struct Keeper<K> {
    kernel: K,
    known: HashMap<i32, Known>,
    all: Processors,
    lent: Processors,
}

impl<K: Kernel> Keeper<K> {
    fn new(kernel: K) -> Self {
        Self {
            kernel,
            known: HashMap::new(),
            all: Processors::NONE,
            lent: Processors::NONE,
        }
    }

    /// These processors are lent now, and no others.
    fn lent(&mut self, lent: Processors) {
        if self.lent != lent {
            self.back();
        }
        self.lent = lent;
        self.all = self.kernel.online();
        let own = self.all.without(lent);
        if lent.is_empty() || own.is_empty() {
            self.lent = Processors::NONE;
            return;
        }
        self.kernel.have_the_rest_on(own);
        self.kernel.share_out(true);
        self.look();
    }

    /// Everything runs where it did before.
    fn back(&mut self) {
        if self.lent.is_empty() {
            return;
        }
        let own = self.all.without(self.lent);
        let all = self.kernel.online();
        self.kernel.share_out(false);
        self.kernel.have_the_rest_on(all);
        for id in self.kernel.threads() {
            // What a thread that was kept started since runs where it does.
            if self.kernel.runs_on(id) == Some(own) {
                let was = self.known.get(&id).and_then(|known| known.was);
                self.kernel.have_run_on(id, was.unwrap_or(all));
            }
        }
        self.known.clear();
    }

    /// Looks at every thread, and keeps those that lose by it off the lent
    /// processors.
    fn look(&mut self) {
        if self.lent.is_empty() {
            return;
        }
        let own = self.all.without(self.lent);
        let mut known = std::mem::take(&mut self.known);
        let mut lost: HashMap<i32, u32> = HashMap::new();
        for id in self.kernel.threads() {
            let Some(seen) = self.kernel.thread(id) else {
                continue;
            };
            let before = known.remove(&id).filter(|known| known.seen.started == seen.started);
            let mut now = Known {
                seen,
                was: before.as_ref().and_then(|before| before.was),
                left: before.as_ref().is_some_and(|before| before.left),
            };
            let keep = seen.keeps_house || before.as_ref().is_some_and(|before| loses(&before.seen, &seen));
            if keep && now.was.is_none() && !now.left {
                if self.keep(id, own, &mut now) && !seen.keeps_house {
                    *lost.entry(seen.parent).or_default() += 1;
                }
            }
            self.known.insert(id, now);
        }
        // What starts one program after another that loses has the next begin
        // on the machine's own processors.
        for (parent, _) in lost.into_iter().filter(|(_, many)| *many > 0) {
            if let Some(mut known) = self.known.remove(&parent) {
                if known.was.is_none() && !known.left {
                    self.keep(parent, own, &mut known);
                }
                self.known.insert(parent, known);
            }
        }
    }

    fn keep(&self, id: i32, own: Processors, known: &mut Known) -> bool {
        match self.kernel.runs_on(id) {
            Some(on) if on == self.all => {
                known.left = !self.kernel.have_run_on(id, own);
                known.was = (!known.left).then_some(on);
            }
            _ => known.left = true,
        }
        known.was.is_some()
    }
}

/// Which processors are lent, as the worker says.
pub struct Lent {
    /// The last word, and how many came before it.
    said: watch::Sender<(u64, Vec<u32>)>,
    /// How many are done with: a later one stands for those before it.
    done: watch::Receiver<u64>,
}

impl Lent {
    /// Begins with the processors that were lent as the library before this one
    /// handed over.
    pub fn start(lent: Vec<u32>) -> Arc<Self> {
        let (said, mut says) = watch::channel((0, lent));
        let (does, done) = watch::channel(0);
        tokio::spawn(async move {
            let keeper = Arc::new(Mutex::new(Keeper::new(Here::new())));
            loop {
                let (number, lent) = says.borrow_and_update().clone();
                let (keeper_now, now) = (Arc::clone(&keeper), lent.clone());
                let _ = tokio::task::spawn_blocking(move || {
                    let mut keeper = keeper_now.lock().unwrap_or_else(PoisonError::into_inner);
                    let lent = Processors::of(now);
                    if keeper.lent == lent {
                        keeper.look();
                    } else {
                        keeper.lent(lent);
                    }
                })
                .await;
                let idle = lent.is_empty();
                let _ = does.send(number);
                let changed = async {
                    match idle {
                        true => says.changed().await,
                        false => tokio::time::timeout(EVERY, says.changed()).await.unwrap_or(Ok(())),
                    }
                };
                if changed.await.is_err() {
                    return;
                }
            }
        });
        Arc::new(Self { said, done })
    }

    pub fn now(&self) -> Vec<u32> {
        self.said.borrow().1.clone()
    }

    /// These processors are lent from now on, and no others: once what the
    /// kernel does for the machine is off them.
    pub async fn are(&self, processors: Vec<u32>) {
        tracing::info!(?processors, "processors of the machine are lent by another worker");
        let mut done = self.done.clone();
        let mut mine = 0;
        self.said.send_modify(|(number, lent)| {
            *number += 1;
            mine = *number;
            *lent = processors;
        });
        let _ = done.wait_for(|done| *done >= mine).await;
    }
}

/// The kernel init runs on.
struct Here {
    proc: PathBuf,
    queues: PathBuf,
    online: PathBuf,
    /// The scheduler's settings that were changed, with what they were.
    were: Vec<(PathBuf, String)>,
    /// Where the kernel shows its scheduler's settings: mounted for init
    /// alone, at no place anything else in the machine sees.
    settings: Option<OwnedFd>,
}

/// The kernel's flag of a thread of its own (PF_KTHREAD).
const OWN: u64 = 0x0020_0000;

impl Here {
    fn new() -> Self {
        Self {
            proc: "/proc".into(),
            queues: "/sys/devices/virtual/workqueue/cpumask".into(),
            online: "/sys/devices/system/cpu/online".into(),
            were: Vec::new(),
            settings: None,
        }
    }
}

/// How often the scheduler shares out the work while processors are lent, in
/// milliseconds.
const SELDOM: &str = "500";

/// The kernel's debugging file system, mounted nowhere: reached by the
/// descriptor alone.
fn settings() -> std::io::Result<OwnedFd> {
    const FSCONFIG_CMD_CREATE: libc::c_long = 6;
    let made = |fd: libc::c_long| {
        i32::try_from(fd)
            .ok()
            .filter(|fd| *fd >= 0)
            // SAFETY: the kernel has just made the descriptor for this call, and nothing else has it.
            .map(|fd| unsafe { OwnedFd::from_raw_fd(fd) })
            .ok_or_else(std::io::Error::last_os_error)
    };
    // SAFETY: the name is a string that lives through the call.
    let opened = made(unsafe { libc::syscall(libc::SYS_fsopen, c"debugfs".as_ptr(), 1) })?;
    // SAFETY: the call takes numbers, and nothing for what this order does not use.
    let ready = unsafe {
        libc::syscall(
            libc::SYS_fsconfig,
            opened.as_raw_fd(),
            FSCONFIG_CMD_CREATE,
            std::ptr::null::<u8>(),
            std::ptr::null::<u8>(),
            0,
        )
    };
    if ready != 0 {
        return Err(std::io::Error::last_os_error());
    }
    // SAFETY: the call takes numbers alone.
    made(unsafe { libc::syscall(libc::SYS_fsmount, opened.as_raw_fd(), 1, 0) })
}

impl Here {
    /// Sets how often each processor's queue is compared with the others',
    /// keeping what was set before.
    fn seldom(&mut self) -> std::io::Result<()> {
        if self.settings.is_none() {
            self.settings = Some(settings()?);
        }
        let Some(settings) = &self.settings else {
            return Ok(());
        };
        let sched = PathBuf::from(format!("/proc/self/fd/{}/sched", settings.as_raw_fd()));
        // The settings of each processor are shown only once this is set.
        std::fs::write(sched.join("verbose"), "Y")?;
        for processor in std::fs::read_dir(sched.join("domains"))?.flatten() {
            for domain in std::fs::read_dir(processor.path())?.flatten() {
                // The longest first: it is never below the shortest.
                for name in ["max_interval", "min_interval"] {
                    let file = domain.path().join(name);
                    let was = std::fs::read_to_string(&file)?;
                    std::fs::write(&file, SELDOM)?;
                    self.were.push((file, was));
                }
            }
        }
        Ok(())
    }
}

fn numbers(directory: &Path) -> Vec<i32> {
    std::fs::read_dir(directory)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| entry.file_name().to_str()?.parse().ok())
        .collect()
}

/// A thread's line of its counts (proc(5), stat), for thread `id` of process
/// `process`.
fn counts(line: &str, process: i32) -> Option<Seen> {
    // Its name is in brackets, and may hold any byte.
    let fields: Vec<&str> = line.rsplit_once(')')?.1.split_ascii_whitespace().collect();
    let number = |at: usize| fields.get(at - 3).and_then(|field| field.parse::<u64>().ok());
    Some(Seen {
        parent: fields.get(1)?.parse().ok()?,
        keeps_house: number(9)? & OWN != 0 || process == 1,
        pages: number(10)?,
        own: number(14)?,
        kernel: number(15)?,
        started: number(22)?,
    })
}

fn listed(list: &str) -> Processors {
    Processors::of(list.trim().split(',').flat_map(|part| {
        let (first, last) = part.split_once('-').unwrap_or((part, part));
        match (first.parse::<u32>(), last.parse::<u32>()) {
            (Ok(first), Ok(last)) => first..last + 1,
            _ => 0..0,
        }
    }))
}

impl Kernel for Here {
    fn online(&self) -> Processors {
        std::fs::read_to_string(&self.online)
            .map(|list| listed(&list))
            .unwrap_or(Processors::NONE)
    }

    fn threads(&self) -> Vec<i32> {
        numbers(&self.proc)
            .into_iter()
            .flat_map(|process| numbers(&self.proc.join(format!("{process}/task"))))
            .collect()
    }

    fn thread(&self, id: i32) -> Option<Seen> {
        // Every thread has a directory of its own in /proc, though none lists it.
        let own = self.proc.join(id.to_string());
        let status = std::fs::read_to_string(own.join("status")).ok()?;
        let process = status
            .lines()
            .find_map(|line| line.strip_prefix("Tgid:"))?
            .trim()
            .parse()
            .ok()?;
        counts(&std::fs::read_to_string(own.join("stat")).ok()?, process)
    }

    fn runs_on(&self, id: i32) -> Option<Processors> {
        let mut on = Processors::NONE;
        // SAFETY: the set is as large as the call is told, and lives through it.
        let read = unsafe { libc::sched_getaffinity(id, size_of::<Processors>(), (&raw mut on).cast()) };
        (read == 0).then_some(on)
    }

    fn have_run_on(&self, id: i32, on: Processors) -> bool {
        // SAFETY: the set is as large as the call is told, and lives through it.
        unsafe { libc::sched_setaffinity(id, size_of::<Processors>(), (&raw const on).cast()) == 0 }
    }

    fn share_out(&mut self, seldom: bool) {
        for (file, was) in std::mem::take(&mut self.were).into_iter().rev() {
            // Of a processor that went meanwhile there is none.
            let _ = std::fs::write(file, was.trim());
        }
        if seldom && let Err(error) = self.seldom() {
            tracing::warn!(%error, "the kernel's scheduler goes on comparing the lent processors with the others as often as before");
        }
    }

    fn have_the_rest_on(&self, on: Processors) {
        let interrupts = self.proc.join("irq");
        for number in numbers(&interrupts) {
            // One that is a processor's own refuses, and stays.
            let _ = std::fs::write(interrupts.join(format!("{number}/smp_affinity_list")), on.list());
        }
        for (file, what) in [
            (interrupts.join("default_smp_affinity"), on.mask()),
            (self.queues.clone(), on.mask()),
        ] {
            if let Err(error) = std::fs::write(&file, what) {
                tracing::warn!(file = %file.display(), %error, "what the kernel does for the machine stays on every processor");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;

    #[derive(Default)]
    struct Made {
        threads: RefCell<HashMap<i32, (Seen, Processors)>>,
        rest: RefCell<Option<Processors>>,
        fixed: Vec<i32>,
        seldom: bool,
    }

    fn set(processors: impl IntoIterator<Item = u32>) -> Processors {
        Processors::of(processors)
    }

    impl Made {
        fn thread(&self, id: i32, parent: i32, keeps_house: bool, on: Processors) {
            let seen = Seen { started: 7, parent, keeps_house, ..Seen::default() };
            self.threads.borrow_mut().insert(id, (seen, on));
        }

        fn runs(&self, id: i32, own: u64, kernel: u64, pages: u64) {
            let mut threads = self.threads.borrow_mut();
            let seen = &mut threads.get_mut(&id).expect("a thread").0;
            seen.own += own;
            seen.kernel += kernel;
            seen.pages += pages;
        }

        fn on(&self, id: i32) -> Processors {
            self.threads.borrow()[&id].1
        }
    }

    impl Kernel for Made {
        fn online(&self) -> Processors {
            set(0..4)
        }
        fn threads(&self) -> Vec<i32> {
            self.threads.borrow().keys().copied().collect()
        }
        fn thread(&self, id: i32) -> Option<Seen> {
            self.threads.borrow().get(&id).map(|(seen, _)| *seen)
        }
        fn runs_on(&self, id: i32) -> Option<Processors> {
            self.threads.borrow().get(&id).map(|(_, on)| *on)
        }
        fn have_run_on(&self, id: i32, on: Processors) -> bool {
            if self.fixed.contains(&id) {
                return false;
            }
            self.threads.borrow_mut().get_mut(&id).expect("a thread").1 = on;
            true
        }
        fn have_the_rest_on(&self, on: Processors) {
            *self.rest.borrow_mut() = Some(on);
        }
        fn share_out(&mut self, seldom: bool) {
            self.seldom = seldom;
        }
    }

    #[test]
    fn the_kernels_own_goes_home_at_once_and_programs_only_once_they_lose() {
        let made = Made { fixed: vec![3], ..Made::default() };
        made.thread(1, 0, true, set(0..4));
        made.thread(2, 0, true, set(0..4));
        made.thread(3, 0, true, set(0..4));
        for id in [10, 11, 12, 13] {
            made.thread(id, 9, false, set(0..4));
        }
        made.thread(14, 9, false, set([3]));
        let mut keeper = Keeper::new(made);
        keeper.lent(set([2, 3]));
        let at = |keeper: &Keeper<Made>, id| keeper.kernel.on(id);
        assert_eq!(*keeper.kernel.rest.borrow(), Some(set([0, 1])));
        assert!(keeper.kernel.seldom);
        assert_eq!((at(&keeper, 1), at(&keeper, 2)), (set([0, 1]), set([0, 1])));
        assert_eq!(at(&keeper, 3), set(0..4), "it cannot be moved");
        // One computes, one is in the kernel, one churns memory, one hardly runs.
        keeper.kernel.runs(10, 25, 0, 3);
        keeper.kernel.runs(11, 12, 12, 3);
        keeper.kernel.runs(12, 24, 1, 5000);
        keeper.kernel.runs(13, 0, 1, 2);
        keeper.kernel.runs(14, 5, 20, 9000);
        keeper.look();
        assert_eq!(at(&keeper, 10), set(0..4));
        assert_eq!((at(&keeper, 11), at(&keeper, 12)), (set([0, 1]), set([0, 1])));
        assert_eq!(at(&keeper, 13), set(0..4));
        assert_eq!(at(&keeper, 14), set([3]), "it chose for itself");
        // Started by one that is kept: it begins there, and goes free with it.
        keeper.kernel.thread(20, 11, false, set([0, 1]));
        keeper.look();
        keeper.lent(Processors::NONE);
        for id in [1, 2, 3, 10, 11, 12, 13, 20] {
            assert_eq!(at(&keeper, id), set(0..4), "thread {id}");
        }
        assert_eq!(at(&keeper, 14), set([3]));
        assert_eq!(*keeper.kernel.rest.borrow(), Some(set(0..4)));
        assert!(!keeper.kernel.seldom);
    }

    #[test]
    fn what_starts_one_that_loses_is_kept_as_well() {
        let made = Made::default();
        made.thread(9, 5, false, set(0..4));
        made.thread(30, 9, false, set(0..4));
        let mut keeper = Keeper::new(made);
        keeper.lent(set([1]));
        keeper.kernel.runs(30, 1, 9, 0);
        keeper.look();
        assert_eq!(keeper.kernel.on(9), set([0, 2, 3]));
    }

    #[test]
    fn a_number_given_to_another_thread_starts_anew() {
        let made = Made::default();
        made.thread(40, 9, false, set(0..4));
        let mut keeper = Keeper::new(made);
        keeper.lent(set([1]));
        keeper.kernel.threads.borrow_mut().get_mut(&40).expect("a thread").0 = Seen {
            started: 8,
            kernel: 900,
            pages: 90_000,
            ..Seen::default()
        };
        keeper.look();
        assert_eq!(keeper.kernel.on(40), set(0..4));
    }

    #[test]
    fn a_machine_with_no_processor_of_its_own_left_keeps_nothing() {
        let made = Made::default();
        made.thread(2, 0, true, set(0..4));
        let mut keeper = Keeper::new(made);
        keeper.lent(set(0..4));
        assert_eq!(keeper.kernel.on(2), set(0..4));
        assert_eq!(*keeper.kernel.rest.borrow(), None);
    }

    #[test]
    fn processors_are_written_as_the_kernel_reads_them() {
        assert_eq!(set([0, 1, 4]).list(), "0-1,4");
        assert_eq!(set([0, 1, 4]).mask(), "00000013");
        assert_eq!(set([33]).mask(), "00000002,00000000");
        assert_eq!(listed("0-1,4\n"), set([0, 1, 4]));
        assert_eq!(set(60..70).list(), "60-69");
    }

    #[test]
    fn a_threads_counts_are_read_past_any_name() {
        let line = "77 (a b) c) S 5 77 77 0 -1 2097216 321 0 0 0 40 7 0 0 20 0 1 0 9000 0 0";
        let seen = counts(line, 77).expect("a line");
        assert_eq!(
            seen,
            Seen { started: 9000, parent: 5, keeps_house: true, own: 40, kernel: 7, pages: 321 }
        );
        assert!(!counts("7 (x) R 5 7 7 0 -1 0 1 0 0 0 1 1 0 0 20 0 1 0 9 0", 7).expect("a line").keeps_house);
    }
}
