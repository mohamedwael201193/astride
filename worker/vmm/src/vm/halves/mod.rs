//! One running machine on several workers at once: a live move stopped halfway,
//! as many times as there are workers that lend.
//!
//! Its home is one half, and each worker that lends has another, which speaks
//! to home alone and does not know that there are more. Each half is a vmm
//! with the whole machine: its memory, whose pages the host module keeps so
//! that a page is written on one side or read on several
//! (worker/kernel/zig/Apart.zig), and all its processors, each of which runs
//! the machine on one side and a stand-in on the others ([`standin`]). The
//! devices stay at home. A processor goes over alone, while the others run.
//!
//! - [`pages`]: the rules by which two halves pass a page, alone, and gone
//!   through in every order; [`star`]: the same for home and any number of far
//!   halves; [`memory`]: both with real pages.
//! - [`twins`]: the page tables, which both halves keep.
//! - [`talk`], [`wire`]: what is said, and in which order; [`sealed`]: how it
//!   goes over the line, for nobody else to read; [`hears`]: how it is heard;
//!   [`still`]: how a half's processors are held out of the machine while many
//!   pages leave at once.
//! - [`processors`]: how one goes over, and who gets its interrupts;
//!   [`along`]: the pages it takes with it; [`follows`]: those of a program that
//!   goes there; [`sight`]: how what came is mapped before it is touched.
//! - [`clock`], [`rounds`], [`ahead`]: time, the timers and the ticks of
//!   processors that are away, and what is fetched before it is needed;
//!   [`chains`]: what followed each page the last times.
//! - [`need`], [`usage`]: which processors are away, by what each does.
//! - [`rooms`]: where each part of the memory has its place, and a machine with
//!   more of it than any of its workers; [`disk`]: what home keeps of that on its disk.
//! - [`kept`]: nobody sees anything of a far half that home could not go on from
//!   without it; [`marks`]: which pages are looked at for that and which are
//!   protected; [`parts`]: only what changed in them is said; [`lost`]: how it
//!   goes on once a worker is lost.
//! - [`point`]: how a point is taken of the machine while it is on several workers.
//! - [`home`], [`far`]: how each half begins and ends.
//!
//! Of the locks, whoever takes more than one takes them in this order:
//! [`Half::moving`], [`Half::usage`], the line's. That of a seat's turn is held
//! alone, and nothing is waited for with it. Nor is the line's with that of
//! what a processor is at on the far side (`Seat::own_state`), but the other
//! way round.

mod ahead;
mod along;
mod chains;
mod clock;
mod devices;
mod disk;
pub mod far;
mod faults;
mod follows;
mod hears;
mod home;
mod kept;
#[cfg(test)]
mod kept_model;
mod lost;
mod marks;
mod memory;
pub mod need;
pub mod pages;
mod parts;
pub mod point;
mod processors;
mod rooms;
mod rounds;
mod sealed;
mod sight;
mod standin;
pub mod star;
#[cfg(test)]
mod star_tables;
mod still;
mod talk;
pub mod twins;
#[cfg(test)]
mod two;
mod usage;
mod wire;

use std::net::TcpStream;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use anyhow::Context;
use kvm_bindings::kvm_msi;
use kvm_ioctls::{VcpuFd, VmFd};
use prost::Message;
use virtax_host_module::{Came, Holds, Lent, Memory, PageBuffer};

use crate::proto;
use crate::proto::saved;
use crate::vm::arch;
use crate::vm::bus::lock;
pub use devices::Access;
pub use follows::GOES;
pub use home::{Home, Lender, kernel_of};
pub use lost::LOOK;
pub(super) use processors::message;
pub(super) use standin::{KICK, NMI};
use talk::{Line, Talk, Way};
use wire::{Head, Kind};

/// How long a page that came is left for the faults that wait for it before
/// it is lent again.
const LEFT_FOR: Duration = Duration::from_millis(1);
/// How long a page that came to be written is kept at the least: what a
/// processor writes under a lock is several words, and a reader on the other
/// side that waits for the last of them would else take the page at the first.
const KEPT_FOR: Duration = Duration::from_micros(150);
/// How long the threads that pass pages look for the next before they sleep:
/// pages come in quick succession, and each wait of a processor is a few of
/// these threads' waking up. While they look they keep one of the worker's
/// processors: home has none to spare, that is why it borrows, and the worker
/// that lends has some only until as many as it has are there.
const AWAKE: Duration = Duration::from_micros(50);
const AWAKE_WITH_ROOM: Duration = Duration::from_micros(800);
/// How many of these threads look at once.
const LOOKERS: usize = 2;
/// How often a processor asked to leave is interrupted until it can.
const NUDGE: Duration = Duration::from_micros(200);
/// How long an order of one processor may take.
const PATIENCE: Duration = Duration::from_secs(10);
/// How long a machine that ends waits for its processors' threads to be out
/// of it. One that is held up by then waits for a lock of this vmm's: it is
/// not in the machine either.
const OUT_WITHIN: Duration = Duration::from_millis(500);
/// How often a half that has nothing to say says that it is there.
const BEATS: Duration = Duration::from_millis(250);
/// How often the far half says what its processors do.
const SAYS: Duration = Duration::from_millis(100);

/// The machine of this vmm lost a half: nothing read from its memory since is
/// passed on. A vmm has one machine at a time.
static LOST: AtomicU32 = AtomicU32::new(0);
/// Which machine of this vmm's it is that runs, counted from 1: one that ended is
/// followed by the next in the same process, and a thread of the one before may say only
/// then that that one was lost.
static MACHINES: AtomicU32 = AtomicU32::new(1);

pub fn is_lost() -> bool {
    LOST.load(Ordering::Acquire) == MACHINES.load(Ordering::Acquire)
}

/// A machine starts afresh in this vmm.
pub fn afresh() {
    MACHINES.fetch_add(1, Ordering::AcqRel);
}

/// How long the other half may leave what was sent to it unacknowledged, or
/// the wire silent, before it is taken for gone, where that ends something: the machine,
/// or at a lender what it has of one. A server whose disk is slow may stand still for long
/// as memory is put away there, and is none the worse for it.
const GONE_AFTER: Duration = Duration::from_secs(30);
/// The same at home for a half without which the machine goes on and loses
/// nothing, as it is said ten times a second that each is there: a server without
/// power says nothing, and whoever needs one of its pages stands still until then.
/// One that was only held up for so long has done nothing that anybody saw since: to
/// take it for gone costs the way home and back, and no more. One packet that is
/// lost comes again within half of it.
const SILENT_AFTER: Duration = Duration::from_millis(400);
/// And for one of a machine that home has no room for all of: it gets no other in its place
/// for as long as it runs, so to take one for gone that was only held up costs much more than
/// the wait.
const SILENT_AFTER_WITH_DISK: Duration = Duration::from_secs(3);
/// How often it is looked for that.
const LOOKS_FOR_IT: Duration = Duration::from_millis(50);

/// Has the kernel find out that the other side of a connection is gone.
fn watch(stream: &TcpStream) -> std::io::Result<()> {
    use std::os::fd::AsRawFd;
    let gone = i32::try_from(GONE_AFTER.as_millis()).unwrap_or(i32::MAX);
    for (level, option, value) in [
        (libc::IPPROTO_TCP, libc::TCP_USER_TIMEOUT, gone),
        (libc::SOL_SOCKET, libc::SO_KEEPALIVE, 1),
        (libc::IPPROTO_TCP, libc::TCP_KEEPIDLE, 1),
        (libc::IPPROTO_TCP, libc::TCP_KEEPINTVL, 1),
        (libc::IPPROTO_TCP, libc::TCP_KEEPCNT, 3),
    ] {
        // SAFETY: each option takes an int, which lives through the call.
        let set = unsafe {
            libc::setsockopt(
                stream.as_raw_fd(),
                level,
                option,
                (&raw const value).cast(),
                size_of::<i32>() as libc::socklen_t,
            )
        };
        if set != 0 {
            return Err(std::io::Error::last_os_error());
        }
    }
    stream.set_nodelay(true)
}

/// How long the threads that pass pages want to run at a time.
const TURN: Duration = Duration::from_micros(100);

/// Has this thread run as soon as it has something to do, before any
/// processor's: the threads that pass pages do a few microseconds' work at a
/// time, and a processor on the other side waits for it. On a worker with no
/// processor to spare, the case halves are for, it would else wait for the
/// slice of one that computes to end. (A real-time class would do so too, but
/// the kernel has none to give in a service's control group.)
fn goes_first() {
    // A sleep of it ends when it should, and not 50 us later.
    // SAFETY: the call takes numbers alone.
    unsafe { libc::prctl(libc::PR_SET_TIMERSLACK, 1000) };
    if let Err(error) = has_turns(-20, TURN) {
        tracing::warn!(%error, "the threads that pass pages wait their turn");
    }
}

/// This thread runs a processor of the machine again, as long at a time as any
/// thread of the worker.
fn takes_turns() {
    if let Err(error) = has_turns(0, Duration::ZERO) {
        tracing::warn!(%error, "a processor goes before the worker's other threads");
    }
}

/// How this thread shares the worker with the others: how much before them,
/// and how long at a time, zero for as the kernel has it.
fn has_turns(nice: i32, turn: Duration) -> std::io::Result<()> {
    let how = libc::sched_attr {
        size: size_of::<libc::sched_attr>() as u32,
        sched_policy: libc::SCHED_OTHER as u32,
        sched_flags: 0,
        sched_nice: nice,
        sched_priority: 0,
        sched_runtime: u64::try_from(turn.as_nanos()).unwrap_or(0),
        sched_deadline: 0,
        sched_period: 0,
    };
    // SAFETY: the call reads the struct, whose size it is told and which lives through it, and sets this thread alone.
    match unsafe { libc::syscall(libc::SYS_sched_setattr, 0, &raw const how, 0) } {
        0 => Ok(()),
        _ => Err(std::io::Error::last_os_error()),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Home,
    Far,
}

/// One processor of the machine, as this half has it.
struct Seat {
    /// Whether the processor itself is on this side, and not its stand-in.
    here: AtomicBool,
    /// At home, which of the other halves it is with while it is not here.
    with: std::sync::atomic::AtomicUsize,
    turn: Mutex<processors::Turn>,
    changed: Condvar,
    /// It could not leave when it was asked to, and is not asked again.
    stays: AtomicBool,
    /// Its thread, by the number the kernel knows it by: 0 when none runs it.
    task: AtomicI32,
    /// Where the page tables begin of the memory it ran in when that was last
    /// looked at, and whether it is to say so: 0 when it ran in none.
    top: AtomicU64,
    /// Where the kernel keeps what is this processor's alone.
    own: AtomicU64,
    says_top: AtomicBool,
    /// The processor is in the machine, or as good as.
    inside: AtomicBool,
    /// Where the breakpoint is that the machine's kernel is about to be told
    /// of, in the machine's memory: 0 for none.
    breakpoint: AtomicU64,
    /// On the far side: how its timer is kept.
    clock: clock::Clock,
    /// Its thread is out of the machine for good: the machine ends.
    out: AtomicBool,
    answer: Mutex<Option<Vec<u8>>>,
    answered: Condvar,
    /// On the far side: what KVM writes for it at home, and not there.
    written_for: Mutex<arch::WrittenFor>,
    /// Held while its thread changes what the processor is at, outside of the
    /// machine.
    own_state: Mutex<kept::Own>,
    /// On the far side: how many accesses of devices it made, and which of them
    /// it is reading in the middle of an instruction: 0 for none.
    accesses: AtomicU64,
    reads: AtomicU64,
    /// And what it wrote to one that home has not been told of.
    writes: Mutex<std::collections::VecDeque<proto::HalvesWrite>>,
    /// At home: the read that it was in the middle of where it was lost, with
    /// what home had read for it.
    reads_again: Mutex<Option<Option<kept::Made>>>,
    /// It has read it, and takes interrupts again before it next runs.
    unblocks: AtomicBool,
    /// On the far side: it wrote more than the line has taken by now, and stays out
    /// of the machine until it has; and how long it did so far, in nanoseconds.
    slowed: AtomicBool,
    /// Something was sent to it since it last went in for that while it was slowed.
    is_called: AtomicBool,
    slowed_ns: AtomicU64,
}

impl Seat {
    /// `time_offset`: what its count of time was set ahead by before it runs.
    fn new(here: bool, time_offset: u64) -> Self {
        Self {
            here: AtomicBool::new(here),
            with: std::sync::atomic::AtomicUsize::new(memory::HOME),
            turn: Mutex::default(),
            changed: Condvar::new(),
            stays: AtomicBool::new(false),
            task: AtomicI32::new(0),
            top: AtomicU64::new(0),
            own: AtomicU64::new(0),
            says_top: AtomicBool::new(false),
            inside: AtomicBool::new(false),
            breakpoint: AtomicU64::new(0),
            clock: clock::Clock::new(time_offset),
            out: AtomicBool::new(false),
            answer: Mutex::new(None),
            answered: Condvar::new(),
            written_for: Mutex::default(),
            own_state: Mutex::default(),
            accesses: AtomicU64::new(0),
            reads: AtomicU64::new(0),
            writes: Mutex::default(),
            reads_again: Mutex::default(),
            unblocks: AtomicBool::new(false),
            slowed: AtomicBool::new(false),
            is_called: AtomicBool::new(false),
            slowed_ns: AtomicU64::new(0),
        }
    }

    /// Where what is said of it goes.
    fn way(&self) -> usize {
        self.with.load(Ordering::Acquire)
    }

    /// Interrupts the processor's thread out of the machine.
    fn nudge(&self) {
        let task = self.task.load(Ordering::Acquire);
        if task != 0 {
            super::vcpu::kick_task(task);
        }
    }
}

#[derive(Debug, Default)]
pub struct Counts {
    pub asked: AtomicU64,
    /// The pages home wrote without asking, that far had read.
    pub old: AtomicU64,
    pub lent: AtomicU64,
    /// The pages that went along with a processor, unasked.
    pub along: AtomicU64,
    pub interrupts: AtomicU64,
    pub accesses: AtomicU64,
    pub twins: AtomicU64,
    /// The pages that came, and how long they took in all, in microseconds.
    pub came: AtomicU64,
    pub came_us: AtomicU64,
    /// The ticks that were sent to processors away, together, and the pages
    /// they had to wait for after all.
    pub rounds: AtomicU64,
    pub missed: AtomicU64,
    /// How often the far half told home what the machine needs without it, how
    /// long that took in all, in microseconds, and how many pages went with it;
    /// and how often a processor could not be called out for it.
    pub lots: AtomicU64,
    pub lots_us: AtomicU64,
    pub kept: AtomicU64,
    pub bad_lots: AtomicU64,
    /// Lots put off to the next, as a processor did not come out for them.
    pub late_lots: AtomicU64,
    /// The pages it gave that home knew all of already.
    pub known: AtomicU64,
    /// The pages asked for as they followed the last times, and those of them
    /// that went again unused.
    pub chained: AtomicU64,
    /// The faults that waited for a page, and those of them whose page had been
    /// here before: another half took it back.
    pub waits: AtomicU64,
    pub again: AtomicU64,
    pub in_vain: AtomicU64,
    /// How long home took nothing in for its disk, in microseconds.
    pub disk_us: AtomicU64,
}

pub struct Half {
    side: Side,
    vm: Arc<VmFd>,
    memory: Arc<Memory>,
    slot: Mutex<Option<standin::Slot>>,
    host: arch::Host,
    seats: Vec<Option<Seat>>,
    line: Arc<Line>,
    /// How many other halves this one speaks to: the far one to home alone.
    ways: usize,
    /// Where the machine's memory is in this vmm, and what keeps it there: the
    /// half's threads read it until the last of them has ended.
    map: twins::Map,
    /// Of where a processor's tables begin, what says whose they are.
    whose: u64,
    _mapped: Mapped,
    /// The last page that a tick was waiting for came.
    all_came: Condvar,
    /// Where each part of the memory has its house, when no half has room for
    /// all of it; and there are nearly too many pages of the others here.
    rooms: Option<rooms::Rooms>,
    crowded: Condvar,
    /// At home: where that goes of the memory for which there is no room.
    disk: Option<disk::Disk>,
    /// The machine has more processors than its own worker.
    is_larger: bool,
    ended: Mutex<Option<String>>,
    over: AtomicBool,
    falling: AtomicBool,
    /// Which of this vmm's machines it is a half of ([`MACHINES`]).
    machine: u32,
    /// Every other half is gone and none had anything of the machine, which goes
    /// on here.
    alone: AtomicBool,
    /// On the far side: the page in which the machine says when each of its
    /// processors' next timers is due, by its count of time. 0 for none.
    timers: AtomicU64,
    /// Whether the machine's module sends the processors here what they are to
    /// run: then none looks for it by itself.
    is_sent_threads: AtomicBool,
    still: still::Still,
    accounts: kept::Accounts,
    /// On the far side of a machine whose memory all has room at home: what it
    /// needs to tell home at any time how to go on without it.
    keeper: std::sync::OnceLock<kept::Keeper>,
    follows: follows::Follows,
    sight: sight::Sight,
    /// How far ahead of this host's count of time the machine's is.
    time: clock::Time,
    usage: Mutex<usage::Usage>,
    /// How many pages the machine's kernel keeps for each processor alone: 0
    /// while that is not known.
    own: AtomicU64,
    /// Held while processors go or come, one order of them at a time.
    moving: Mutex<()>,
    /// Whoever holds that sees to a loss: another loss waits for as long as it takes.
    sees_to_a_loss: AtomicBool,
    /// Shut while a point is taken of what home has.
    gate: point::Gate,
    /// Home's own processors are held still, or about to be: nothing that one of their threads
    /// is asked for is done meanwhile, nor is a device sure to answer.
    held: AtomicBool,
    /// Some processor is asked for something: for the thread that calls them.
    asks: Mutex<bool>,
    asked: Condvar,
    /// The vmm judges which processors go, and when. Else they are moved by
    /// order alone.
    by_itself: AtomicBool,
    /// What a fault of a processor costs here, in nanoseconds: 0 where that is of no
    /// account, as at home.
    fault_ns: AtomicU64,
    /// The machine's init is up: its kernel has started, and what it does as it
    /// starts, on all processors at once, was done at home.
    up: AtomicBool,
    /// How many processors may be with each of the others.
    most: Vec<std::sync::atomic::AtomicUsize>,
    pub counts: Counts,
    /// How many processors this worker has.
    cpus: usize,
    /// Runs the accesses that the other half's processors make of the
    /// devices, which are here.
    accesses: Mutex<Option<std::sync::mpsc::Sender<devices::Turn>>>,
    fallen: Box<dyn Fn(&str) + Send + Sync>,
}

/// Whatever has the machine's memory mapped.
type Mapped = Box<dyn std::any::Any + Send + Sync>;

/// What a half is begun with.
struct Begun<'a> {
    side: Side,
    vm: Arc<VmFd>,
    memory: Arc<Memory>,
    /// Which of the machine's processors there are, by their numbers.
    present: &'a [bool],
    /// The connection to each other half.
    ways: Vec<Way>,
    twins: twins::Twins,
    map: twins::Map,
    mapped: Mapped,
    /// How far ahead of this host's count of time the machine's is.
    time_offset: u64,
    rooms: Option<rooms::Rooms>,
    disk: Option<disk::Disk>,
    is_larger: bool,
}

impl Half {
    /// `fallen` is told once if the machine is lost with another half, and why.
    fn new(begun: Begun<'_>, fallen: Box<dyn Fn(&str) + Send + Sync>) -> anyhow::Result<Self> {
        let Begun {
            side,
            vm,
            memory,
            present,
            ways,
            twins,
            map,
            mapped,
            time_offset,
            rooms,
            disk,
            is_larger,
        } = begun;
        let slot = standin::Slot::new(&vm)?;
        let each = match side {
            Side::Home => pages::Page::home(),
            Side::Far => pages::Page::far(),
        };
        let many = ways.len();
        let whose = twins.whose();
        let pages = pages::Pages::new(memory.size().0 >> 12, many, each);
        Ok(Self {
            side,
            vm,
            memory,
            slot: Mutex::new(Some(slot)),
            host: arch::Host::new(&kvm_ioctls::Kvm::new()?)?,
            seats: present
                .iter()
                .map(|present| present.then(|| Seat::new(side == Side::Home, time_offset)))
                .collect(),
            line: Arc::new(Line::new(Talk::new(pages, twins, ways))),
            ways: many,
            map,
            whose,
            _mapped: mapped,
            all_came: Condvar::new(),
            rooms,
            crowded: Condvar::new(),
            disk,
            is_larger,
            ended: Mutex::new(None),
            over: AtomicBool::new(false),
            falling: AtomicBool::new(false),
            machine: MACHINES.load(Ordering::Acquire),
            alone: AtomicBool::new(false),
            timers: AtomicU64::new(0),
            is_sent_threads: AtomicBool::new(false),
            still: still::Still::default(),
            accounts: kept::Accounts::default(),
            keeper: std::sync::OnceLock::new(),
            follows: follows::Follows::default(),
            sight: sight::Sight::default(),
            time: clock::Time::new(time_offset),
            usage: Mutex::default(),
            own: AtomicU64::new(0),
            moving: Mutex::default(),
            sees_to_a_loss: AtomicBool::new(false),
            gate: point::Gate::default(),
            held: AtomicBool::new(false),
            asks: Mutex::default(),
            asked: Condvar::new(),
            by_itself: AtomicBool::new(true),
            fault_ns: AtomicU64::new(0),
            up: AtomicBool::new(false),
            most: std::iter::repeat_with(Default::default)
                .take(many)
                .collect(),
            counts: Counts::default(),
            cpus: std::thread::available_parallelism().map_or(1, usize::from),
            accesses: Mutex::new(None),
            fallen,
        })
    }

    /// `heard`: what comes by each way; `asks`: at home, what each asks for.
    fn start(
        self: &Arc<Self>,
        heard: Vec<sealed::Heard>,
        asks: Vec<sealed::Heard>,
    ) -> std::io::Result<()> {
        for (way, asks) in asks.into_iter().enumerate() {
            self.runs("virtax-is-asked", move |half| {
                if let Err(error) = half.hear_asks(way, asks) {
                    // Whoever hears the rest is in the middle of a lot perhaps, and goes on
                    // without that half once it is through with it.
                    half.line.lock().ways[way].is_lost(&format!("{error:#}"));
                }
                Ok(())
            })?;
        }
        self.runs("virtax-calls", |half| half.call())?;
        self.runs("virtax-asks", |half| half.ask())?;
        self.runs("virtax-follows", |half| half.follow())?;
        self.runs("virtax-sight", |half| half.puts_in_sight())?;
        for (way, heard) in heard.into_iter().enumerate() {
            self.runs("virtax-writes", move |half| {
                half.line.clone().write(way, || half.is_done());
                Ok(())
            })?;
            self.runs("virtax-hears", move |half| {
                if let Err(error) = half.hear(way, heard) {
                    half.loses(way, &error);
                }
                Ok(())
            })?;
        }
        // The last, as it gives the first pages away.
        if self.rooms.is_some() {
            self.runs("virtax-rooms", |half| half.keeps_room())?;
        }
        Ok(())
    }

    /// Has a thread of its own do `what` for as long as the machine is in two
    /// halves: a fault of it is this half's end, and so is a panic, or whoever waits
    /// for that thread would wait without end.
    fn runs(
        self: &Arc<Self>,
        name: &str,
        what: impl FnOnce(&Arc<Self>) -> anyhow::Result<()> + Send + 'static,
    ) -> std::io::Result<()> {
        let half = self.clone();
        std::thread::Builder::new()
            .name(name.into())
            .spawn(move || {
                goes_first();
                let done = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| what(&half)));
                match done {
                    Ok(Ok(())) => {}
                    Ok(Err(error)) => half.fall(&format!("{error:#}")),
                    Err(_) => half.fall("a thread of the vmm's own panicked"),
                }
            })?;
        Ok(())
    }

    fn awake_for(&self) -> Duration {
        let computes = |seat: &&Seat| seat.here.load(Ordering::Acquire) && !seat.clock.is_asleep();
        let taken = || self.seats.iter().flatten().filter(computes).count();
        match self.side {
            Side::Far if taken() + LOOKERS <= self.cpus => AWAKE_WITH_ROOM,
            _ => AWAKE,
        }
    }

    fn seat(&self, id: usize) -> anyhow::Result<&Seat> {
        self.seats
            .get(id)
            .and_then(Option::as_ref)
            .with_context(|| format!("the machine has no processor {id}"))
    }

    pub fn is_over(&self) -> bool {
        self.over.load(Ordering::Acquire)
    }

    /// Whether processor `id` runs its stand-in here.
    pub fn is_away(&self, id: usize) -> bool {
        !self.is_over()
            && self
                .seats
                .get(id)
                .and_then(Option::as_ref)
                .is_some_and(|seat| !seat.here.load(Ordering::Acquire))
    }

    pub fn away(&self) -> Vec<u32> {
        (0..self.seats.len())
            .filter(|id| self.is_away(*id))
            .filter_map(|id| u32::try_from(id).ok())
            .collect()
    }

    /// The connection is gone or a processor cannot go on: the machine
    /// cannot, on any side. First every
    /// processor here is taken out of the machine, so that none goes on with
    /// what is left of its memory; then the memory is said to be lost, so that
    /// nothing waits any longer for a page that never comes, and nothing read
    /// from it from then on is passed on, to a disk or to anybody; and then
    /// the machine ends, with why.
    fn fall(self: &Arc<Self>, why: &str) {
        let mut ended = lock(&self.ended);
        if ended.is_some() || self.is_over() {
            return;
        }
        *ended = Some(why.to_owned());
        drop(ended);
        // No lot is made from here on ([`Half::makes_lot`]).
        self.falling.store(true, Ordering::Release);
        self.serves_no_more();
        tracing::error!(side = ?self.side, why, "the machine's halves are parted for good");
        self.wake_all();
        let (half, why) = (self.clone(), why.to_owned());
        let falls = move || {
            if half.is_done_without() {
                // Home hears nobody any more, and goes on.
                let mut talk = half.line.lock();
                talk.ways.iter_mut().for_each(Way::leave);
            }
            let began = Instant::now();
            while !half.all_out() && began.elapsed() < OUT_WITHIN {
                for seat in half.seats.iter().flatten() {
                    seat.nudge();
                }
                std::thread::sleep(NUDGE);
            }
            if !half.all_out() {
                tracing::warn!("a processor's thread is held up outside the machine");
            }
            LOST.store(half.machine, Ordering::Release);
            let _ = half.memory.lose();
            tracing::info!(took = ?began.elapsed(), "the machine's processors are out, and its memory is said to be lost");
            (half.fallen)(&why);
        };
        if let Err(error) = std::thread::Builder::new()
            .name("virtax-falls".into())
            .spawn(falls)
        {
            tracing::error!(%error, "no thread to end the machine on");
        }
    }

    /// Whether no processor here runs the machine or its stand-in.
    fn all_out(&self) -> bool {
        self.seats
            .iter()
            .flatten()
            .all(|seat| seat.out.load(Ordering::Acquire))
    }

    /// Whether the machine is ending for want of its other half: a
    /// processor's thread that asks is out of the machine from then on.
    pub fn is_out(&self, id: usize) -> bool {
        if !self.falling.load(Ordering::Acquire) {
            return false;
        }
        if let Ok(seat) = self.seat(id) {
            seat.out.store(true, Ordering::Release);
        }
        true
    }

    /// This side cannot go on. The others are told why, and the machine ends:
    /// but for a far half that home can go on without ([`kept`]), such as one whose
    /// KVM failed a processor. That says nothing and is gone, so that home loses no
    /// more by it than by one that is killed. A machine that itself did what ended
    /// the processor does it once more at home, as if it had been there all along.
    pub fn stops(self: &Arc<Self>, why: &str) {
        if !self.is_done_without() {
            (0..self.ways).for_each(|way| self.say(way, Head::new(Kind::End), why.as_bytes()));
        }
        self.fall(why);
    }

    /// Whether home goes on without this half once nobody is there.
    fn is_done_without(&self) -> bool {
        self.side == Side::Far && (self.keeper.get()).is_some_and(|keeper| !keeper.is_broken())
    }

    fn wake_all(&self) {
        for seat in self.seats.iter().flatten() {
            seat.changed.notify_all();
            seat.answered.notify_all();
        }
        self.all_came.notify_all();
    }

    fn fallen(&self) -> Option<String> {
        lock(&self.ended).clone()
    }

    /// Whether the machine is on more than one worker still, and goes on.
    pub fn is_split(&self) -> bool {
        !self.is_done()
    }

    /// How many of the workers that lend are there.
    pub fn lenders(&self) -> usize {
        let talk = self.line.lock();
        talk.ways.iter().filter(|way| way.is_there()).count()
    }

    /// Which of them are not any more, by their places.
    pub fn lost(&self) -> Vec<u32> {
        let talk = self.line.lock();
        (0..)
            .zip(&talk.ways)
            .filter(|(_, way)| !way.is_there())
            .map(|(at, _)| at)
            .collect()
    }

    /// How many processors may be away: [`need`] judges which are.
    pub fn most(&self) -> usize {
        self.may_go().len()
    }

    /// From now on so many processors may be with each of the others, as this
    /// vmm judges. The worker says it again and again: what it said before
    /// changes nothing.
    pub fn may_lend(&self, each: &[usize]) {
        for (way, most) in self.most.iter().enumerate() {
            let now = each.get(way).copied().unwrap_or(0);
            if most.swap(now, Ordering::AcqRel) != now {
                self.by_itself.store(true, Ordering::Release);
            }
        }
    }

    /// The machine's init has answered.
    pub fn is_up(&self) {
        self.up.store(true, Ordering::Release);
    }

    /// From now on processors are moved by order alone.
    pub fn is_ordered(&self) {
        self.by_itself.store(false, Ordering::Release);
    }

    /// The processors that may go to other workers: the last ones there are, as
    /// many as may be away at once. What the machine's kernel does for all of
    /// them stays on the others, and so do its programs' threads that wake one
    /// another as long as there is room: a kernel looks for an idle processor
    /// near by, among those that are shown to share a cache, and these lie
    /// together.
    pub fn may_go(&self) -> Vec<u32> {
        (1..self.seats.len())
            .filter(|cpu| self.goes_to(*cpu).is_some())
            .map(|cpu| cpu as u32)
            .collect()
    }

    /// Which of the other halves a processor goes to if it goes: those that go
    /// to the first of them come before those that go to the second, up to the
    /// last one there is. So each always goes to the same, where its part of
    /// the machine's memory is.
    fn goes_to(&self, cpu: usize) -> Option<usize> {
        let there = |cpu: usize| matches!(self.seats.get(cpu), Some(Some(_)));
        if cpu == 0 || !there(cpu) {
            return None;
        }
        let mut after = (cpu + 1..self.seats.len())
            .filter(|cpu| there(*cpu))
            .count();
        for (way, most) in self.most.iter().enumerate().rev() {
            let most = most.load(Ordering::Acquire);
            if after < most {
                return self.line.lock().ways[way].is_there().then_some(way);
            }
            after -= most;
        }
        None
    }

    /// Whether nothing is left to do for its threads: the machine is whole
    /// again, or ends.
    fn is_done(&self) -> bool {
        self.is_over() || self.falling.load(Ordering::Acquire)
    }

    /// Says one thing to one of the others, a step of its own.
    fn say(&self, way: usize, head: Head, body: &[u8]) {
        let mut talk = self.line.lock();
        talk.ways[way].tell(head, body);
        self.ends(talk);
    }
}

#[cfg(test)]
mod machines {
    use super::*;

    /// The thread that says it of the machine before may run only once the next is there.
    #[test]
    fn a_machine_is_not_lost_as_the_one_before_it_was() {
        let first = MACHINES.load(Ordering::Acquire);
        LOST.store(first, Ordering::Release);
        assert!(is_lost());
        afresh();
        assert!(!is_lost());
        LOST.store(first, Ordering::Release);
        assert!(!is_lost(), "said late, of the one before");
    }
}
