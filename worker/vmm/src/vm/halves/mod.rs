//! One running machine on two workers at once: a live move stopped halfway.
//!
//! Each half is a vmm with the whole machine: its memory, whose pages the
//! host module keeps so that a page is written on one side or read on both
//! (worker/kernel/zig/Apart.zig), and all its processors, each of which runs
//! the machine on one side and a stand-in on the other ([`standin`]). The
//! devices stay at home. A processor goes over alone, while the others run.
//!
//! - [`pages`]: the rules by which a page is passed, alone, and gone through
//!   in every order; [`memory`]: the same with real pages.
//! - [`twins`]: the page tables, which both halves keep.
//! - [`talk`], [`wire`]: what is said, and in which order; [`hears`]: how it is
//!   heard; [`still`]: how a half's processors are held out of the machine
//!   while many pages leave at once.
//! - [`processors`]: how one goes over, and who gets its interrupts;
//!   [`along`]: the pages it takes with it; [`follows`]: those that come after.
//! - [`feeds`]: the pages that home writes and the far side reads all along.
//! - [`clock`], [`rounds`], [`ahead`]: time, the timers and the ticks of
//!   processors that are away, and what is fetched before it is needed.
//! - [`need`], [`usage`]: which processors are away, by what each does.
//! - [`home`], [`far`]: how each half begins and ends.
//!
//! Of the locks, whoever takes more than one takes them in this order:
//! [`Half::moving`], [`Half::usage`], the line's. That of a seat's turn is held
//! alone, and nothing is waited for with it.

mod ahead;
mod along;
mod clock;
mod devices;
pub mod far;
mod feeds;
mod follows;
mod hears;
mod home;
mod memory;
pub mod need;
pub mod pages;
mod processors;
mod rounds;
mod standin;
mod still;
mod talk;
pub mod twins;
#[cfg(test)]
mod two;
mod usage;
mod wire;

use std::net::TcpStream;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU64, Ordering};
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
pub use home::Home;
pub(super) use processors::message;
use talk::{Line, Talk};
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
static LOST: AtomicBool = AtomicBool::new(false);

pub fn is_lost() -> bool {
    LOST.load(Ordering::Acquire)
}

/// A machine starts afresh in this vmm.
pub fn afresh() {
    LOST.store(false, Ordering::Release);
}

/// How long the other half may leave what was sent to it unacknowledged, or
/// the wire silent, before it is taken for gone.
const GONE_AFTER: Duration = Duration::from_secs(5);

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
}

impl Seat {
    fn new(here: bool) -> Self {
        Self {
            here: AtomicBool::new(here),
            turn: Mutex::default(),
            changed: Condvar::new(),
            stays: AtomicBool::new(false),
            task: AtomicI32::new(0),
            top: AtomicU64::new(0),
            own: AtomicU64::new(0),
            says_top: AtomicBool::new(false),
            inside: AtomicBool::new(false),
            breakpoint: AtomicU64::new(0),
            clock: clock::Clock::default(),
            out: AtomicBool::new(false),
            answer: Mutex::new(None),
            answered: Condvar::new(),
        }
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
}

pub struct Half {
    side: Side,
    vm: Arc<VmFd>,
    memory: Arc<Memory>,
    slot: Mutex<Option<standin::Slot>>,
    host: arch::Host,
    seats: Vec<Option<Seat>>,
    line: Arc<Line>,
    /// Where the machine's memory is in this vmm.
    map: twins::Map,
    /// The last page that a tick was waiting for came.
    all_came: Condvar,
    ended: Mutex<Option<String>>,
    over: AtomicBool,
    falling: AtomicBool,
    /// The other half is gone and had nothing of the machine, which goes on.
    alone: AtomicBool,
    /// On the far side: the page in which the machine says when each of its
    /// processors' next timers is due, by its count of time. 0 for none.
    timers: AtomicU64,
    still: still::Still,
    follows: follows::Follows,
    /// Where the memory begins that the machine's kernel has for the lent
    /// processors, when these are a node of their own to it.
    node: Option<u64>,
    /// How far ahead of this host's count of time the machine's is.
    time: clock::Time,
    usage: Mutex<usage::Usage>,
    /// How many pages the machine's kernel keeps for each processor alone: 0
    /// while that is not known.
    own: AtomicU64,
    /// Held while processors go or come, one order of them at a time.
    moving: Mutex<()>,
    /// Some processor is asked for something: for the thread that calls them.
    asks: Mutex<bool>,
    asked: Condvar,
    /// The vmm judges which processors go, and when. Else they are moved by
    /// order alone.
    by_itself: AtomicBool,
    /// How many processors may be away.
    most: std::sync::atomic::AtomicUsize,
    pub counts: Counts,
    /// How many processors this worker has.
    cpus: usize,
    /// Runs the accesses that the other half's processors make of the
    /// devices, which are here.
    accesses: Mutex<Option<std::sync::mpsc::Sender<Access>>>,
    fallen: Box<dyn Fn(&str) + Send + Sync>,
}

/// What a half is begun with.
struct Begun<'a> {
    side: Side,
    vm: Arc<VmFd>,
    memory: Arc<Memory>,
    /// Which of the machine's processors there are, by their numbers.
    present: &'a [bool],
    stream: TcpStream,
    twins: twins::Twins,
    /// How far ahead of this host's count of time the machine's is.
    time_offset: u64,
    node: Option<u64>,
}

impl Half {
    /// `fallen` is told once if the other half is lost, and why.
    fn new(begun: Begun<'_>, fallen: Box<dyn Fn(&str) + Send + Sync>) -> anyhow::Result<Self> {
        let Begun {
            side,
            vm,
            memory,
            present,
            stream,
            twins,
            time_offset,
            node,
        } = begun;
        let slot = standin::Slot::new(&vm)?;
        let each = match side {
            Side::Home => pages::Page::home(),
            Side::Far => pages::Page::far(),
        };
        let pages = pages::Pages::new(memory.size().0 >> 12, each);
        let map = twins.map().clone();
        Ok(Self {
            side,
            vm,
            memory,
            slot: Mutex::new(Some(slot)),
            host: arch::Host::new(&kvm_ioctls::Kvm::new()?)?,
            seats: present
                .iter()
                .map(|present| present.then(|| Seat::new(side == Side::Home)))
                .collect(),
            line: Arc::new(Line::new(Talk::new(stream, pages, twins))),
            map,
            all_came: Condvar::new(),
            ended: Mutex::new(None),
            over: AtomicBool::new(false),
            falling: AtomicBool::new(false),
            alone: AtomicBool::new(false),
            timers: AtomicU64::new(0),
            still: still::Still::default(),
            follows: follows::Follows::default(),
            node,
            time: clock::Time::new(time_offset),
            usage: Mutex::default(),
            own: AtomicU64::new(0),
            moving: Mutex::default(),
            asks: Mutex::default(),
            asked: Condvar::new(),
            by_itself: AtomicBool::new(true),
            most: std::sync::atomic::AtomicUsize::new(0),
            counts: Counts::default(),
            cpus: std::thread::available_parallelism().map_or(1, usize::from),
            accesses: Mutex::new(None),
            fallen,
        })
    }

    fn start(self: &Arc<Self>, stream: TcpStream) -> std::io::Result<()> {
        self.runs("virtax-calls", |half| half.call())?;
        self.runs("virtax-asks", |half| half.ask())?;
        self.runs("virtax-follows", |half| half.follow())?;
        self.runs("virtax-writes", |half| {
            half.line.clone().write(|| half.is_done())
        })?;
        self.runs("virtax-hears", move |half| {
            half.hear(stream).context("the other half is gone")
        })
    }

    /// Has a thread of its own do `what` for as long as the machine is in two
    /// halves: a fault of it is the machine's end.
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
                if let Err(error) = what(&half) {
                    half.fall(&format!("{error:#}"));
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
    /// cannot, on either side, unless all of it is at home. First every
    /// processor here is taken out of the machine, so that none goes on with
    /// what is left of its memory; then the memory is said to be lost, so that
    /// nothing waits any longer for a page that never comes, and nothing read
    /// from it from then on is passed on, to a disk or to anybody; and then
    /// the machine ends, with why.
    fn fall(self: &Arc<Self>, why: &str) {
        if self.goes_on_alone(why) {
            return;
        }
        let mut ended = lock(&self.ended);
        if ended.is_some() || self.is_over() {
            return;
        }
        *ended = Some(why.to_owned());
        drop(ended);
        self.falling.store(true, Ordering::Release);
        self.serves_no_more();
        tracing::error!(side = ?self.side, why, "the machine's halves are parted for good");
        self.wake_all();
        let (half, why) = (self.clone(), why.to_owned());
        let falls = move || {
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
            LOST.store(true, Ordering::Release);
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

    /// This side cannot go on: the other is told why, and the machine ends.
    pub fn stops(self: &Arc<Self>, why: &str) {
        self.say(Head::new(Kind::End), why.as_bytes());
        self.fall(why);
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

    /// Whether the machine is on two workers still, and goes on.
    pub fn is_split(&self) -> bool {
        !self.is_done()
    }

    /// How many processors may be away: [`need`] judges which are.
    pub fn most(&self) -> usize {
        self.most.load(Ordering::Acquire)
    }

    /// From now on `most` processors may be away, as this vmm judges. The
    /// worker says it again and again: what it said before changes nothing.
    pub fn may_lend(&self, most: usize) {
        if self.most.swap(most, Ordering::AcqRel) != most {
            self.by_itself.store(true, Ordering::Release);
        }
    }

    /// From now on processors are moved by order alone.
    pub fn is_ordered(&self) {
        self.by_itself.store(false, Ordering::Release);
    }

    /// The processors that may go to the other worker: the last ones there are,
    /// as many as may be away at once. What the machine's kernel does for all
    /// of them stays on the others, and so do its programs' threads that wake
    /// one another as long as there is room: a kernel looks for an idle
    /// processor near by, among those that are shown to share a cache, and
    /// these lie together.
    pub fn may_go(&self) -> Vec<u32> {
        let there = self
            .seats
            .iter()
            .enumerate()
            .skip(1)
            .filter(|(_, seat)| seat.is_some());
        let last: Vec<u32> = there
            .rev()
            .take(self.most())
            .map(|(id, _)| id as u32)
            .collect();
        last.into_iter().rev().collect()
    }

    /// Whether nothing is left to do for its threads: the machine is whole
    /// again, or ends.
    fn is_done(&self) -> bool {
        self.is_over() || self.falling.load(Ordering::Acquire)
    }

    /// Says one thing, a step of its own.
    fn say(self: &Arc<Self>, head: Head, body: &[u8]) {
        let said = self.line.step(|talk| {
            talk.tell(head, body);
            Ok(())
        });
        if let Err(error) = said {
            self.fall(&format!("{error:#}"));
        }
    }
}
