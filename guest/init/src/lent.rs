//! Some of the machine's processors run on another worker, lent to it: they
//! compute as fast as the others, and wait for the way between two workers
//! each time they need what the others have just written. A program that only
//! computes does so seldom; the kernel does all the time.
//!
//! So while processors are lent, what the kernel does for the whole machine
//! is kept on the others: its own threads, the devices' interrupts, its work
//! queues, and init, which keeps the machine's house. The guest module is told
//! of them, and spares the machine's programs a scan of all its processors
//! ten times a second. And the kernel's scheduler, which looks at every processor's queue some
//! dozens of times a second to share out the work, does so twice a second: a
//! program that starts or wakes finds an idle processor at once all the same,
//! on either worker.
//!
//! A program makes as many threads as it sees processors, once, as it begins, and
//! has them wait for one another in the way that suits that number. In a machine of
//! eight whose own worker has two, eight threads that share what they write are up to
//! sixteen times slower than two are, wherever they run. So a program that this init
//! starts sees the processors of the machine's own worker, as on that server by itself,
//! and all of them only if it is told to spread, by `VIRTAX_SPREAD=1` among its
//! variables. It is the affinity that every program inherits and may change
//! (`taskset`). One that begins more threads than it sees processors needs no such word:
//! the guest module sends those that compute and have to share, and the vmm judges by what
//! they do there. Once none is lent, all is as it was.

use std::collections::HashSet;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use tokio::sync::watch;

/// The machine has at most this many processors.
const MOST: usize = 1024;

/// A set of processors, a bit each.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Processors([u64; MOST / 64]);

impl Processors {
    const NONE: Self = Self([0; MOST / 64]);
    const EVERY: Self = Self([u64::MAX; MOST / 64]);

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

    fn and(self, others: Self) -> Self {
        Self(std::array::from_fn(|at| self.0[at] | others.0[at]))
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
    /// Its own threads.
    fn threads(&self) -> Vec<i32>;
    /// Those of init.
    fn inits(&self) -> Vec<i32>;
    /// Says whether init's threads are kept off some processors: a program
    /// that one of them starts is to run on all.
    fn keeps_init(&self, kept: bool);
    /// The processors that a program which is not told to spread begins on, and those of them
    /// that there are: the guest module may send its threads elsewhere all the same, once
    /// they compute and have to share.
    fn programs_run_on(&self, own: Processors, there: Processors);
    fn runs_on(&self, id: i32) -> Option<Processors>;
    fn have_run_on(&self, id: i32, on: Processors) -> bool;
    /// Has the devices' interrupts and the work queues on these from now on, or none:
    /// where they were before they were moved.
    fn have_the_rest_on(&mut self, on: Option<Processors>);
    /// Has the scheduler share out the work seldom, or as often as before.
    fn share_out(&mut self, seldom: bool);
    /// Tells the guest module.
    fn say(&self, split: bool, lent: Processors);
}

struct Keeper<K> {
    kernel: K,
    /// The kernel's threads that were moved: each ran anywhere.
    moved: HashSet<i32>,
    /// What the guest module was told last: none by this library, at first. What one before
    /// it said last may not have come to the module.
    told: Option<(bool, Processors)>,
    /// Those that what the kernel does for the machine is kept off.
    off: Processors,
    /// Another library keeps the machine's house by now.
    is_gone: bool,
}

impl<K: Kernel> Keeper<K> {
    fn new(kernel: K) -> Self {
        Self {
            kernel,
            moved: HashSet::new(),
            told: None,
            off: Processors::NONE,
            is_gone: false,
        }
    }

    /// The machine is on two workers now or it is not, these processors are
    /// lent, no others, and these may be.
    fn lent(&mut self, split: bool, lent: Processors, may_go: Processors) {
        if self.is_gone {
            return;
        }
        if self.told.replace((split, lent)) != Some((split, lent)) {
            self.kernel.say(split, lent);
        }
        self.keeps_off(if split {
            may_go.and(lent)
        } else {
            Processors::NONE
        });
    }

    /// The machine is on one worker, for a moment perhaps: a point is taken of it, or one that
    /// lent to it is back. Nothing is lent from now on, and all that was set for it stays as it
    /// is, as it would be set again a second later, and takes the kernel as long. False if
    /// there is nothing to leave so.
    fn rests(&mut self) -> bool {
        if self.is_gone || !self.told.is_some_and(|(split, _)| split) {
            return false;
        }
        if self.told.replace((true, Processors::NONE)) != Some((true, Processors::NONE)) {
            self.kernel.say(true, Processors::NONE);
        }
        true
    }

    /// Has what the kernel does for the machine be off these from now on. It
    /// is not done as each of them goes: every thread that is moved then takes
    /// the queue of the processor it ran on last, on the other worker perhaps.
    fn keeps_off(&mut self, off: Processors) {
        let all = self.kernel.online();
        let own = all.without(off);
        // Neither the first nor any later one of all there are: what the
        // kernel does has to be somewhere.
        let none = off.is_empty() || own.is_empty();
        let off = if none { Processors::NONE } else { off };
        if self.off == off {
            // The kernel may have made threads of its own since.
            if !none {
                self.moves_threads(all, own);
            }
            return;
        }
        let own = if none { Processors::EVERY } else { own };
        // One that comes to be later is its worker's too.
        self.kernel
            .programs_run_on(Processors::EVERY.without(off), all.without(off));
        if none != self.off.is_empty() {
            self.kernel.share_out(!none);
        }
        self.off = off;
        self.kernel.have_the_rest_on((!none).then_some(own));
        for id in std::mem::take(&mut self.moved) {
            // One that ended meanwhile refuses.
            self.kernel.have_run_on(id, Processors::EVERY);
        }
        if !none {
            self.kernel.keeps_init(true);
        }
        self.has_init_on(own);
        if none {
            self.kernel.keeps_init(false);
        }
        if !none {
            self.moves_threads(all, own);
        }
    }

    /// All is as it was before any was lent. Whoever keeps the machine's house after this
    /// one takes what it finds for what was there, so a word that comes after this is for that
    /// one alone.
    fn lets_go(&mut self) {
        self.keeps_off(Processors::NONE);
        self.is_gone = true;
    }

    fn moves_threads(&mut self, all: Processors, own: Processors) {
        for id in self.kernel.threads() {
            // One that is a processor's own stays there.
            if self.kernel.runs_on(id) == Some(all) && self.kernel.have_run_on(id, own) {
                self.moved.insert(id);
            }
        }
    }

    /// A thread runs where the one that started it did: they are gone through
    /// until none is new.
    fn has_init_on(&self, on: Processors) {
        let mut known = HashSet::new();
        loop {
            let mut new = self.kernel.inits();
            new.retain(|id| known.insert(*id));
            if new.is_empty() {
                return;
            }
            for id in new {
                self.kernel.have_run_on(id, on);
            }
        }
    }
}

/// Init's threads do not run on every processor: a program that one of them
/// starts must be told to.
static KEPT: AtomicBool = AtomicBool::new(false);

pub fn is_kept() -> bool {
    KEPT.load(Ordering::SeqCst)
}

/// Whether the machine is on several workers now, or was made for it: its first program
/// begins before anything is lent. Its kernel's command line says so, in words that the
/// vmm gives to no other.
pub fn is_on_several() -> bool {
    static MADE_FOR_IT: OnceLock<bool> = OnceLock::new();
    is_kept()
        || *MADE_FOR_IT.get_or_init(|| {
            std::fs::read_to_string("/proc/cmdline").is_ok_and(|line| is_made_for_it(&line))
        })
}

fn is_made_for_it(line: &str) -> bool {
    line.split_ascii_whitespace()
        .any(|word| word == "relax_domain_level=2")
}

/// Among the variables of a program: whether it sees every processor of the machine.
pub const SPREADS: &str = "VIRTAX_SPREAD";

/// Whether a program with this among its variables is to spread.
pub fn spreads(said: Option<&[u8]>) -> bool {
    said.is_some_and(|said| !matches!(said, b"" | b"0" | b"no" | b"false"))
}

/// The processors of the machine's own worker, or all while nothing may be lent.
static ITS_WORKERS: [AtomicU64; MOST / 64] = [const { AtomicU64::new(u64::MAX) }; MOST / 64];

fn are_its_own(own: Processors) {
    for (kept, word) in ITS_WORKERS.iter().zip(own.0) {
        kept.store(word, Ordering::SeqCst);
    }
}

/// A machine that is made for several workers is told by its kernel's command line which
/// processors are to be lent, before the vmm says anything and before its first program.
fn made_for(line: &str) -> Option<Processors> {
    let away = is_made_for_it(line)
        .then(|| line.split_ascii_whitespace())?
        .find_map(|word| word.strip_prefix("nohz_full="))?;
    let (first, last) = away.split_once('-').unwrap_or((away, away));
    let (first, last) = (first.parse::<u32>().ok()?, last.parse::<u32>().ok()?);
    (first > 0).then(|| Processors::EVERY.without(Processors::of(first..=last)))
}

/// Said once, as init begins.
fn begins() {
    if let Some(own) = std::fs::read_to_string("/proc/cmdline")
        .ok()
        .and_then(|line| made_for(&line))
    {
        are_its_own(own);
    }
}

/// Has a child of init run on every processor there is, or comes to be, if it is to
/// spread, and else on those of the machine's own worker. It calls nothing that allocates or
/// locks.
pub fn runs(spreads: bool) {
    let mut every = Processors::EVERY;
    if !spreads {
        for (word, own) in every.0.iter_mut().zip(&ITS_WORKERS) {
            *word = own.load(Ordering::SeqCst);
        }
    }
    // SAFETY: the kernel reads the size it is told, of a value that lives until then.
    unsafe {
        libc::syscall(
            libc::SYS_sched_setaffinity,
            0,
            size_of::<Processors>(),
            &raw const every,
        )
    };
}

/// What the vmm says of the machine's processors.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Said {
    /// The machine is on two workers.
    pub split: bool,
    /// The processors that are on the other one.
    pub lent: Vec<u32>,
    /// Those that may go there at any time.
    pub may_go: Vec<u32>,
}

/// Which processors are lent, as the vmm says.
pub struct Lent {
    keeper: Arc<Mutex<Keeper<Here>>>,
    /// The last word, and how many came before it.
    said: watch::Sender<(u64, Said)>,
    /// How many are done with: a later one stands for those before it.
    done: watch::Receiver<u64>,
}

impl Lent {
    /// Begins with the processors that were lent as the library before this one
    /// handed over.
    pub fn start(first: Said) -> Arc<Self> {
        begins();
        let (said, mut says) = watch::channel((0, first));
        let (does, done) = watch::channel(0);
        let keeper = Arc::new(Mutex::new(Keeper::new(Here::new())));
        let keeps = Arc::clone(&keeper);
        tokio::spawn(async move {
            loop {
                let (number, word) = says.borrow_and_update().clone();
                // Nothing can be told to a kernel whose files are not there yet, and
                // whoever said this has no answer until it is done.
                while !Here::new().is_there() {
                    tokio::time::sleep(LOOKS_EVERY).await;
                }
                if !word.split {
                    let keeper = Arc::clone(&keeps);
                    let rests = tokio::task::spawn_blocking(move || {
                        keeper
                            .lock()
                            .unwrap_or_else(PoisonError::into_inner)
                            .rests()
                    });
                    if rests.await.unwrap_or(false) {
                        let _ = does.send(number);
                        match tokio::time::timeout(RESTS_FOR, says.changed()).await {
                            Ok(Ok(())) => continue,
                            Ok(Err(_)) => return,
                            Err(_) => {}
                        }
                    }
                }
                let keeper = Arc::clone(&keeps);
                let _ = tokio::task::spawn_blocking(move || {
                    keeper.lock().unwrap_or_else(PoisonError::into_inner).lent(
                        word.split,
                        Processors::of(word.lent),
                        Processors::of(word.may_go),
                    );
                })
                .await;
                let _ = does.send(number);
                if says.changed().await.is_err() {
                    return;
                }
            }
        });
        Arc::new(Self { keeper, said, done })
    }

    /// Another library is about to keep the machine's house: all is as it was before any
    /// processor was lent, and that one does it anew.
    pub fn lets_go(&self) {
        let mut keeper = self.keeper.lock().unwrap_or_else(PoisonError::into_inner);
        keeper.lets_go();
    }

    pub fn now(&self) -> Said {
        self.said.borrow().1.clone()
    }

    /// It is so from now on: returns once what the kernel does for the machine
    /// is off the processors that are lent.
    pub async fn are(&self, word: Said) {
        tracing::debug!(?word, "processors of the machine run on another worker");
        let mut done = self.done.clone();
        let mut mine = 0;
        self.said.send_modify(|(number, said)| {
            *number += 1;
            mine = *number;
            *said = word;
        });
        let _ = done.wait_for(|done| *done >= mine).await;
    }
}

/// The kernel init runs on.
struct Here {
    proc: PathBuf,
    queues: PathBuf,
    online: PathBuf,
    /// Where the guest module is told: one from before it knew has it not.
    module: PathBuf,
    /// The kernel's settings that were changed, with what they were.
    were: Vec<(PathBuf, String)>,
    /// And where interrupts and work queues were.
    rest: Vec<(PathBuf, String)>,
    /// What is set for as long as processors are lent.
    sets: Vec<(PathBuf, &'static str)>,
    /// Where the kernel shows its scheduler's settings: mounted for init
    /// alone, at no place anything else in the machine sees.
    settings: Option<OwnedFd>,
}

/// For how long what was set for lent processors stays once none is: a machine that is brought
/// together for a point of it is lent some again within seconds.
const RESTS_FOR: std::time::Duration = std::time::Duration::from_secs(10);

/// How often it is looked whether the kernel's files are there.
const LOOKS_EVERY: std::time::Duration = std::time::Duration::from_millis(20);

/// The kernel's flag of a thread of its own (PF_KTHREAD).
const OWN: u64 = 0x0020_0000;

impl Here {
    /// Whether the kernel can be told: its files are there once the machine's disk is
    /// mounted, a while after init first answers.
    fn is_there(&self) -> bool {
        self.proc.join("irq").exists() && self.module.parent().is_some_and(Path::exists)
    }

    fn new() -> Self {
        Self {
            proc: "/proc".into(),
            queues: "/sys/devices/virtual/workqueue/cpumask".into(),
            online: "/sys/devices/system/cpu/online".into(),
            module: "/sys/kernel/virtax".into(),
            were: Vec::new(),
            rest: Vec::new(),
            sets: SETS.map(|(file, what)| (file.into(), what)).to_vec(),
            settings: None,
        }
    }
}

/// How often the scheduler shares out the work while processors are lent, in
/// milliseconds: among all of them, or between the two nodes of a machine
/// whose lent processors are one, where the rest of its looks cross nothing.
const SELDOM: &str = "500";
const BETWEEN: &str = "100";
/// What the scheduler believes a look for work in the other node costs, in
/// nanoseconds: a processor with nothing to do makes that look each time it is
/// about to sleep, unless it sleeps for less. The kernel lowers it by a
/// hundredth a second.
const DEAR: &str = "10000000000";
/// What the kernel is told besides. How long it leaves its processors to say by themselves
/// that they are through with what it is about to free, before it looks at each, in its
/// ticks: it looks at what each keeps for itself, and an away one says so at its next tick.
///
/// And what a machine that is made for several workers boots with, for one that is lent
/// processors while it runs: huge pages, whose tables are fewer to pass, and no work on
/// all processors' counts and pages now and then. That its kernel leaves lent processors
/// alone while they compute (`nohz_full`) is for the next boot.
const SETS: [(&str, &str); 5] = [
    ("/sys/kernel/mm/transparent_hugepage/enabled", "always"),
    ("/proc/sys/vm/compaction_proactiveness", "0"),
    ("/proc/sys/vm/stat_interval", "120"),
    (
        "/sys/module/rcutree/parameters/jiffies_till_first_fqs",
        "50",
    ),
    ("/sys/module/rcutree/parameters/jiffies_till_next_fqs", "50"),
];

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
            let domains: Vec<(PathBuf, bool)> = std::fs::read_dir(processor.path())?
                .flatten()
                .map(|domain| {
                    let name = std::fs::read_to_string(domain.path().join("name"))?;
                    Ok((domain.path(), name.trim() == "NUMA"))
                })
                .collect::<std::io::Result<_>>()?;
            let nodes = domains.iter().any(|(_, between)| *between);
            for (domain, between) in domains.iter().filter(|(_, between)| *between || !nodes) {
                let every = if *between { BETWEEN } else { SELDOM };
                let dear = between.then_some(("max_newidle_lb_cost", DEAR));
                // The longest first: it is never below the shortest.
                for (name, now) in [("max_interval", every), ("min_interval", every)]
                    .into_iter()
                    .chain(dear)
                {
                    let file = domain.join(name);
                    let was = std::fs::read_to_string(&file)?;
                    std::fs::write(&file, now)?;
                    self.were.push((file, was));
                }
            }
        }
        Ok(())
    }
}

/// What is set, of a file that says all there is to choose from: "always [madvise] never".
fn chosen(said: &str) -> &str {
    let within = said
        .split_once('[')
        .and_then(|(_, rest)| rest.split_once(']'));
    within.map_or(said, |(one, _)| one)
}

fn numbers(directory: &Path) -> Vec<i32> {
    std::fs::read_dir(directory)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| entry.file_name().to_str()?.parse().ok())
        .collect()
}

/// Whether a process's line of its counts (proc(5), stat) is that of a thread
/// of the kernel's own.
fn is_the_kernels(line: &str) -> bool {
    // Its name is in brackets, and may hold any byte.
    line.rsplit_once(')')
        .and_then(|(_, fields)| fields.split_ascii_whitespace().nth(6))
        .and_then(|flags| flags.parse::<u64>().ok())
        .is_some_and(|flags| flags & OWN != 0)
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
    fn programs_run_on(&self, own: Processors, there: Processors) {
        are_its_own(own);
        if let Err(error) = std::fs::write(self.module.join("own"), format!("{}\n", there.list())) {
            tracing::debug!(%error, "the guest module is not told where programs begin");
        }
    }

    fn keeps_init(&self, kept: bool) {
        KEPT.store(kept, Ordering::SeqCst);
    }

    fn inits(&self) -> Vec<i32> {
        numbers(&self.proc.join("self/task"))
    }

    fn online(&self) -> Processors {
        std::fs::read_to_string(&self.online)
            .map(|list| listed(&list))
            .unwrap_or(Processors::NONE)
    }

    fn threads(&self) -> Vec<i32> {
        // Each of the kernel's threads is a process of its own here.
        numbers(&self.proc)
            .into_iter()
            .filter(|id| {
                std::fs::read_to_string(self.proc.join(format!("{id}/stat")))
                    .is_ok_and(|line| is_the_kernels(&line))
            })
            .collect()
    }

    fn runs_on(&self, id: i32) -> Option<Processors> {
        let mut on = Processors::NONE;
        // SAFETY: the set is as large as the call is told, and lives through it.
        let read =
            unsafe { libc::sched_getaffinity(id, size_of::<Processors>(), (&raw mut on).cast()) };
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
        for (file, what) in self.sets.iter().filter(|_| seldom) {
            if let Ok(was) = std::fs::read_to_string(file)
                && std::fs::write(file, what).is_ok()
            {
                self.were.push((file.clone(), chosen(&was).to_owned()));
            }
        }
        if seldom && let Err(error) = self.seldom() {
            tracing::warn!(%error, "the kernel's scheduler goes on comparing the lent processors with the others as often as before");
        }
    }

    fn say(&self, split: bool, lent: Processors) {
        for (file, what) in [
            ("lent", format!("{}\n", lent.list())),
            ("split", format!("{}\n", u8::from(split))),
        ] {
            if let Err(error) = std::fs::write(self.module.join(file), what) {
                tracing::debug!(%error, file, "the guest module is not told of the lent processors");
            }
        }
    }

    fn have_the_rest_on(&mut self, on: Option<Processors>) {
        let interrupts = self.proc.join("irq");
        let each = || {
            let of = |number| interrupts.join(format!("{number}/smp_affinity_list"));
            numbers(&interrupts).into_iter().map(of)
        };
        let Some(on) = on else {
            let rest = std::mem::take(&mut self.rest);
            // One that was made meanwhile went where the others were then.
            let all = self.online().list();
            for file in each().filter(|file| rest.iter().all(|(known, _)| known != file)) {
                let _ = std::fs::write(file, &all);
            }
            for (file, was) in rest {
                let _ = std::fs::write(file, was.trim());
            }
            return;
        };
        let masks = [interrupts.join("default_smp_affinity"), self.queues.clone()];
        let all = each()
            .map(|file| (file, on.list(), true))
            .chain(masks.map(|file| (file, on.mask(), false)));
        for (file, what, may_stay) in all {
            let was = std::fs::read_to_string(&file);
            match std::fs::write(&file, what) {
                Ok(()) => {
                    let is_known = self.rest.iter().any(|(known, _)| *known == file);
                    self.rest
                        .extend(was.ok().filter(|_| !is_known).map(|was| (file, was)));
                }
                // One that is a processor's own refuses, and stays.
                Err(_) if may_stay => {}
                Err(error) => {
                    tracing::warn!(file = %file.display(), %error, "what the kernel does for the machine stays on every processor");
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_machine_made_for_several_workers_is_told_by_its_command_line() {
        let several =
            "console=hvc0 nohz=off transparent_hugepage=always relax_domain_level=2 quiet";
        assert!(super::is_made_for_it(several));
        assert!(!super::is_made_for_it(
            "console=hvc0 relax_domain_level=20\n"
        ));
    }

    use std::cell::{Cell, RefCell};
    use std::collections::HashMap;

    use super::*;

    #[derive(Default)]
    struct Made {
        threads: RefCell<HashMap<i32, Processors>>,
        rest: RefCell<Option<Processors>>,
        fixed: Vec<i32>,
        /// Each time the scheduler was told: whether seldom.
        shared: Vec<bool>,
        said: RefCell<String>,
        kept: Cell<bool>,
        /// Those that a program begins on, once anything was said of it.
        programs: Cell<Option<Processors>>,
    }

    #[test]
    fn a_program_sees_its_own_workers_processors_from_the_first_one_on() {
        let line = "console=hvc0 relax_domain_level=2 nohz_full=2-7 rcutree.rcu_nocb_gp_stride=1";
        let own = made_for(line).expect("made for several");
        assert_eq!(set(0..8).without(own), set(2..8));
        // One that is its worker's too, though it came later.
        assert_eq!(set([8]).without(own), Processors::NONE);
        let one = made_for("relax_domain_level=2 nohz_full=3-3").expect("made for several");
        assert_eq!(set(0..4).without(one), set([3]));
        for other in [
            "console=hvc0",
            "relax_domain_level=2",
            "nohz_full=2-7",
            "relax_domain_level=2 nohz_full=0-7",
            "relax_domain_level=2 nohz_full=x",
        ] {
            assert_eq!(made_for(other), None, "{other}");
        }
    }

    #[test]
    fn a_program_is_told_to_spread_by_a_word_that_says_so() {
        for yes in ["1", "yes", "all"] {
            assert!(spreads(Some(yes.as_bytes())), "{yes}");
        }
        for no in ["", "0", "no", "false"] {
            assert!(!spreads(Some(no.as_bytes())), "{no}");
        }
        assert!(!spreads(None));
    }

    #[test]
    fn programs_begin_on_what_is_not_lent_and_on_all_once_nothing_is() {
        let mut keeper = keeper();
        keeper.lent(true, set([2]), set([3]));
        let own = keeper.kernel.programs.get().expect("said");
        assert_eq!(set(0..4).without(own), set([2, 3]));
        keeper.lent(false, Processors::NONE, Processors::NONE);
        assert_eq!(keeper.kernel.programs.get(), Some(Processors::EVERY));
    }

    #[test]
    fn a_kernel_is_there_once_both_of_its_file_systems_are() {
        let root = tempfile::tempdir().unwrap();
        let here = Here {
            proc: root.path().join("proc"),
            module: root.path().join("sys/kernel/virtax"),
            ..Here::new()
        };
        assert!(!here.is_there());
        std::fs::create_dir_all(root.path().join("proc/irq")).unwrap();
        assert!(!here.is_there(), "no /sys");
        // One without the guest module is told what there is to tell it.
        std::fs::create_dir_all(root.path().join("sys/kernel")).unwrap();
        assert!(here.is_there());
    }

    fn set(processors: impl IntoIterator<Item = u32>) -> Processors {
        Processors::of(processors)
    }

    impl Kernel for Made {
        fn online(&self) -> Processors {
            set(0..4)
        }
        fn threads(&self) -> Vec<i32> {
            self.threads.borrow().keys().copied().collect()
        }
        fn inits(&self) -> Vec<i32> {
            vec![7]
        }
        fn keeps_init(&self, kept: bool) {
            self.kept.set(kept);
        }
        fn programs_run_on(&self, own: Processors, _: Processors) {
            self.programs.set(Some(own));
        }
        fn runs_on(&self, id: i32) -> Option<Processors> {
            self.threads.borrow().get(&id).copied()
        }
        fn have_run_on(&self, id: i32, on: Processors) -> bool {
            let online = self.online();
            let on = Processors(std::array::from_fn(|at| on.0[at] & online.0[at]));
            !self.fixed.contains(&id)
                && self
                    .threads
                    .borrow_mut()
                    .get_mut(&id)
                    .map(|runs| *runs = on)
                    .is_some()
        }
        fn have_the_rest_on(&mut self, on: Option<Processors>) {
            *self.rest.borrow_mut() = on;
        }
        fn share_out(&mut self, seldom: bool) {
            self.shared.push(seldom);
        }
        fn say(&self, split: bool, lent: Processors) {
            *self.said.borrow_mut() = format!("{split} {}", lent.list());
        }
    }

    fn keeper() -> Keeper<Made> {
        let made = Made {
            fixed: vec![3],
            ..Made::default()
        };
        // Two that run anywhere, one that cannot be moved, one of processor 2;
        // and init.
        made.threads.borrow_mut().extend([
            (1, set(0..4)),
            (2, set(0..4)),
            (3, set(0..4)),
            (4, set([2])),
            (7, set(0..4)),
        ]);
        Keeper::new(made)
    }

    fn runs(keeper: &Keeper<Made>) -> Vec<String> {
        [1, 2, 3, 4, 7]
            .map(|id| keeper.kernel.runs_on(id).unwrap().list())
            .to_vec()
    }

    #[test]
    fn what_the_kernel_does_leaves_the_lent_processors_and_comes_back() {
        let mut keeper = keeper();
        keeper.lent(true, set([2, 3]), Processors::NONE);
        assert_eq!(runs(&keeper), ["0-1", "0-1", "0-3", "2", "0-1"]);
        assert!(keeper.kernel.kept.get());
        assert_eq!(*keeper.kernel.said.borrow(), "true 2-3");
        assert_eq!(*keeper.kernel.rest.borrow(), Some(set([0, 1])));
        keeper.lent(true, set([1]), Processors::NONE);
        assert_eq!(runs(&keeper), ["0,2-3", "0,2-3", "0-3", "2", "0,2-3"]);
        assert_eq!(*keeper.kernel.rest.borrow(), Some(set([0, 2, 3])));
        keeper.lent(true, Processors::NONE, Processors::NONE);
        assert_eq!(runs(&keeper), ["0-3", "0-3", "0-3", "2", "0-3"]);
        assert!(!keeper.kernel.kept.get());
        assert_eq!(*keeper.kernel.said.borrow(), "true ");
        keeper.lent(false, Processors::NONE, Processors::NONE);
        assert_eq!(*keeper.kernel.said.borrow(), "false ");
        assert_eq!(*keeper.kernel.rest.borrow(), None, "where they were");
        assert_eq!(keeper.kernel.shared, [true, false], "once each way");
    }

    #[test]
    fn what_is_set_stays_while_the_machine_is_whole_for_a_moment() {
        let mut keeper = keeper();
        assert!(!keeper.rests(), "nothing is set yet");
        let may_go = set([2, 3]);
        keeper.lent(true, set([3]), may_go);
        for _ in 0..2 {
            assert!(keeper.rests());
            assert_eq!(*keeper.kernel.said.borrow(), "true ", "none is lent");
            assert_eq!(runs(&keeper), ["0-1", "0-1", "0-3", "2", "0-1"]);
        }
        keeper.lent(true, set([2]), may_go);
        assert_eq!(*keeper.kernel.said.borrow(), "true 2");
        assert_eq!(keeper.kernel.shared, [true], "the scheduler heard it once");
        assert!(keeper.rests());
        // It stays whole: all is as it was before any was lent.
        keeper.lent(false, Processors::NONE, Processors::NONE);
        assert_eq!(runs(&keeper), ["0-3", "0-3", "0-3", "2", "0-3"]);
        assert!(!keeper.rests());
        keeper.lets_go();
        assert!(!keeper.rests(), "another library keeps the house");
    }

    /// Every move is a word to the module and nothing more.
    #[test]
    fn nothing_moves_as_one_goes_that_might() {
        let mut keeper = keeper();
        let may_go = set([2, 3]);
        keeper.lent(true, Processors::NONE, may_go);
        assert_eq!(runs(&keeper), ["0-1", "0-1", "0-3", "2", "0-1"]);
        keeper.kernel.threads.borrow_mut().insert(1, set([1]));
        for lent in [set([3]), may_go, Processors::NONE] {
            keeper.lent(true, lent, may_go);
            assert_eq!(
                *keeper.kernel.said.borrow(),
                format!("true {}", lent.list())
            );
            assert_eq!(runs(&keeper), ["1", "0-1", "0-3", "2", "0-1"]);
        }
        keeper.lent(false, Processors::NONE, may_go);
        assert_eq!(runs(&keeper), ["0-3", "0-3", "0-3", "2", "0-3"]);
        assert_eq!(keeper.kernel.shared, [true, false], "once each way");
    }

    /// A new library keeps the house while processors are lent: it takes what it finds for
    /// what was there before, so the one before it leaves all as it was.
    #[test]
    fn a_keeper_that_hands_over_leaves_all_as_it_was() {
        let mut first = keeper();
        first.lent(true, set([2, 3]), Processors::NONE);
        assert_eq!(runs(&first), ["0-1", "0-1", "0-3", "2", "0-1"]);
        first.lets_go();
        assert_eq!(runs(&first), ["0-3", "0-3", "0-3", "2", "0-3"]);
        assert_eq!(first.kernel.shared, [true, false]);
        let mut next = Keeper::new(first.kernel);
        next.lent(true, set([2, 3]), Processors::NONE);
        assert_eq!(runs(&next), ["0-1", "0-1", "0-3", "2", "0-1"]);
        next.lent(false, Processors::NONE, Processors::NONE);
        assert_eq!(runs(&next), ["0-3", "0-3", "0-3", "2", "0-3"]);
    }

    /// A word that was on its way as one library handed over comes to the one that let go: it
    /// changes nothing, or the next one would take that for what was there before.
    #[test]
    fn a_word_that_comes_after_a_keeper_let_go_changes_nothing() {
        let mut first = keeper();
        first.lent(true, set([2, 3]), Processors::NONE);
        first.lets_go();
        first.lent(true, set([1]), Processors::NONE);
        assert_eq!(runs(&first), ["0-3", "0-3", "0-3", "2", "0-3"]);
        assert_eq!(*first.kernel.said.borrow(), "true 2-3");
    }

    /// The last word may have reached the library before this one and not the module: this
    /// one tells the module how it stands, whatever that is.
    #[test]
    fn a_new_keeper_tells_the_module_that_nothing_is_lent_any_more() {
        let mut first = keeper();
        first.lent(true, set([2, 3]), Processors::NONE);
        first.lets_go();
        let mut next = Keeper::new(first.kernel);
        assert_eq!(*next.kernel.said.borrow(), "true 2-3");
        next.lent(false, Processors::NONE, Processors::NONE);
        assert_eq!(*next.kernel.said.borrow(), "false ");
    }

    #[test]
    fn a_thread_the_kernel_makes_later_leaves_the_lent_processors_too() {
        let mut keeper = keeper();
        keeper.lent(true, set([2, 3]), Processors::NONE);
        keeper.kernel.threads.borrow_mut().insert(1, set(0..4));
        keeper.lent(true, set([2, 3]), Processors::NONE);
        assert_eq!(runs(&keeper)[0], "0-1");
        keeper.lent(false, Processors::NONE, Processors::NONE);
        assert_eq!(runs(&keeper)[0], "0-3");
    }

    #[test]
    fn what_was_set_before_is_set_again() {
        let root = tempfile::tempdir().unwrap();
        let at = |name: &str| root.path().join(name);
        let write = |name: &str, what: &str| {
            std::fs::create_dir_all(at(name).parent().unwrap()).unwrap();
            std::fs::write(at(name), what).unwrap();
        };
        let read = |name: &str| std::fs::read_to_string(at(name)).unwrap();
        write("online", "0-3\n");
        // Somebody has one interrupt on processor 1, and the queues on the first two.
        write("proc/irq/5/smp_affinity_list", "1\n");
        write("proc/irq/6/smp_affinity_list", "0-3\n");
        write("proc/irq/default_smp_affinity", "f\n");
        write("queues", "3\n");
        write("huge", "always [madvise] never\n");
        let mut here = Here {
            proc: at("proc"),
            queues: at("queues"),
            online: at("online"),
            sets: vec![(at("huge"), "always")],
            ..Here::new()
        };
        here.have_the_rest_on(Some(set([0])));
        here.have_the_rest_on(Some(set([0, 1])));
        assert_eq!(read("proc/irq/5/smp_affinity_list"), "0-1");
        // One more, made while processors are lent.
        write("proc/irq/7/smp_affinity_list", "0-1\n");
        here.have_the_rest_on(None);
        assert_eq!(read("proc/irq/5/smp_affinity_list"), "1");
        assert_eq!(read("proc/irq/6/smp_affinity_list"), "0-3");
        assert_eq!(read("proc/irq/7/smp_affinity_list"), "0-3");
        assert_eq!(
            (read("proc/irq/default_smp_affinity"), read("queues")),
            ("f".into(), "3".into())
        );
        here.share_out(true);
        assert_eq!(read("huge"), "always");
        here.share_out(false);
        assert_eq!(read("huge"), "madvise");
    }

    #[test]
    fn a_thread_that_ended_is_forgotten() {
        let mut keeper = keeper();
        keeper.lent(true, set([3]), Processors::NONE);
        keeper.kernel.threads.borrow_mut().remove(&2);
        keeper.lent(true, Processors::NONE, Processors::NONE);
        assert!(keeper.moved.is_empty());
    }

    #[test]
    fn a_machine_with_no_processor_of_its_own_left_keeps_nothing() {
        let mut keeper = keeper();
        keeper.lent(true, set(0..4), Processors::NONE);
        assert_eq!(runs(&keeper), ["0-3", "0-3", "0-3", "2", "0-3"]);
        assert!(keeper.kernel.shared.is_empty());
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
    fn the_kernels_threads_are_told_from_programs_of_any_name() {
        assert!(is_the_kernels(
            "16 (rcu_preempt) I 2 0 0 0 -1 2129984 0 0 0"
        ));
        assert!(!is_the_kernels("77 (a b) c) S 5 77 77 0 -1 4194560 321 0"));
        assert!(!is_the_kernels("nothing of the kind"));
    }
}
