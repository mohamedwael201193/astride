//! One running machine on two workers at once: a live move stopped halfway.
//!
//! Each half is a vmm with the whole machine: its memory, whose pages the
//! host module keeps so that a page is written on one side or read on both
//! (worker/kernel/zig/Apart.zig), and all its processors, each of which runs
//! the machine on one side and a stand-in on the other ([`standin`]). The
//! devices stay at home. A processor goes over alone, while the others run.

pub mod far;
pub mod pages;
mod standin;
pub mod twins;
mod wire;

use std::collections::HashMap;
use std::io::BufReader;
use std::net::TcpStream;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use anyhow::Context;
use kvm_bindings::{kvm_mp_state, kvm_msi};
use kvm_ioctls::{VcpuFd, VmFd};
use prost::Message;
use virtax_host_module::{Came, Holds, Lent, Memory, PageBuffer};

use crate::proto;
use crate::proto::saved;
use crate::vm::arch;
use crate::vm::bus::lock;
use wire::{Head, Kind};

/// How long a page that came is left for the faults that wait for it before
/// it is lent again.
const LEFT_FOR: Duration = Duration::from_millis(1);
/// How long a page that came to be written is kept at the least: what a
/// processor writes under a lock is several words, and a reader on the other
/// side that waits for the last of them would else take the page at the first.
const KEPT_FOR: Duration = Duration::from_micros(150);
/// How long the thread that hears the other half looks for more after a
/// message before it sleeps: pages come in quick succession, and each wait of
/// a processor is a few of these threads' waking up.
const AWAKE_FOR: Duration = Duration::from_micros(200);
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Home,
    Far,
}

/// What a processor's thread is asked to do before it next runs.
enum Ask {
    Leave,
    Arrive(Box<saved::Processor>),
}

#[derive(Default)]
struct Turn {
    ask: Option<Ask>,
    /// The processor is on its way here: from its state's coming until it is
    /// set.
    arriving: bool,
    /// The interrupts passed on to a processor that is on its way here: sent
    /// to it once it has arrived.
    held: Vec<u8>,
}

struct Seat {
    /// Whether the processor itself is on this side, and not its stand-in.
    here: AtomicBool,
    turn: Mutex<Turn>,
    changed: Condvar,
    kicked: AtomicBool,
    asked_where: AtomicBool,
    thread: AtomicU64,
    /// When this processor's timer is looked at next: on the far side.
    look: Mutex<Option<Instant>>,
    look_now: AtomicBool,
    /// Its thread is out of the machine for good: the machine ends.
    out: AtomicBool,
    answer: Mutex<Option<Vec<u8>>>,
    answered: Condvar,
}

#[derive(Default)]
struct Out {
    stream: Option<TcpStream>,
    /// The pages asked of the other half and not yet come, with how.
    asked: HashMap<u64, Holds>,
    since: HashMap<u64, Instant>,
    /// The pages that came to be written, with until when each is kept.
    kept: HashMap<u64, Instant>,
    keep_for: Duration,
    twins: twins::Twins,
    /// What happened to each page, for a log: kept only when asked for.
    past: Option<HashMap<u64, std::collections::VecDeque<(u64, String)>>>,
    offset: u64,
}

impl Out {
    fn note(&mut self, page: u64, what: impl FnOnce() -> String) {
        if let Some(past) = &mut self.past {
            let events = past.entry(page).or_default();
            if events.len() >= 14 {
                events.pop_front();
            }
            events.push_back((arch::time_here().wrapping_add(self.offset) >> 11, what()));
        }
    }

    /// Sends what the other half may learn something by: what changed in the
    /// twins since it last heard goes before it.
    fn tell(&mut self, head: Head, body: &[u8]) -> std::io::Result<()> {
        let Some(stream) = &mut self.stream else {
            return Ok(());
        };
        for news in self.twins.news() {
            match news {
                twins::News::Untwinned(page) => wire::send(
                    stream,
                    Head {
                        at: page,
                        ..Head::new(Kind::Untwin)
                    },
                    &[],
                )?,
                twins::News::Changed(page, entries) => {
                    let body: Vec<u8> = entries
                        .iter()
                        .flat_map(|(at, entry)| {
                            let mut bytes = [0; 10];
                            bytes[..2].copy_from_slice(&at.to_le_bytes());
                            bytes[2..].copy_from_slice(&entry.to_le_bytes());
                            bytes
                        })
                        .collect();
                    wire::send(
                        stream,
                        Head {
                            at: page,
                            ..Head::new(Kind::Changed)
                        },
                        &body,
                    )?;
                }
            }
        }
        wire::send(stream, head, body)
    }
}

/// What came of an ask of the other half's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Lending {
    Done,
    /// The page came a moment ago: it is left for what waits for it here.
    Fresh,
    /// This half asked for the same first: once it has the page, it lends it.
    Later,
}

#[derive(Debug, Default)]
pub struct Counts {
    pub asked: AtomicU64,
    pub lent: AtomicU64,
    pub interrupts: AtomicU64,
    pub accesses: AtomicU64,
    pub twins: AtomicU64,
    /// How long the pages that came took to come, in all, in microseconds,
    /// and those lent waited here before they were.
    pub came_us: AtomicU64,
    pub came: AtomicU64,
    pub left_us: AtomicU64,
    pub left: AtomicU64,
}

pub struct Half {
    side: Side,
    vm: Arc<VmFd>,
    memory: Arc<Memory>,
    slot: Mutex<Option<standin::Slot>>,
    host: arch::Host,
    map: twins::Map,
    seats: Vec<Option<Seat>>,
    out: Mutex<Out>,
    ended: Mutex<Option<String>>,
    over: AtomicBool,
    falling: AtomicBool,
    pub counts: Counts,
    /// Runs the accesses that the other half's processors make of the
    /// devices, which are here.
    accesses: Mutex<Option<std::sync::mpsc::Sender<Access>>>,
    fallen: Box<dyn Fn(&str) + Send + Sync>,
}

pub struct Access {
    pub cpu: u32,
    pub port: bool,
    pub at: u64,
    /// What is written, or how many bytes are read.
    pub what: Result<Vec<u8>, usize>,
}

fn message(vector: u8, cpu: usize) -> kvm_msi {
    kvm_msi {
        address_lo: 0xfee0_0000 | u32::try_from(cpu & 0xff).unwrap_or(0) << 12,
        data: match vector {
            standin::NMI => 0x400,
            vector => u32::from(vector),
        },
        ..Default::default()
    }
}

impl Half {
    fn new(
        side: Side,
        vm: Arc<VmFd>,
        memory: Arc<Memory>,
        present: &[bool],
        stream: TcpStream,
        twins: twins::Twins,
        fallen: Box<dyn Fn(&str) + Send + Sync>,
    ) -> anyhow::Result<Self> {
        let slot = standin::Slot::new(&vm)?;
        let map = twins.map().clone();
        Ok(Self {
            side,
            vm,
            memory,
            slot: Mutex::new(Some(slot)),
            host: arch::Host::new(&kvm_ioctls::Kvm::new()?)?,
            map,
            seats: present
                .iter()
                .map(|present| {
                    present.then(|| Seat {
                        here: AtomicBool::new(side == Side::Home),
                        turn: Mutex::default(),
                        changed: Condvar::new(),
                        kicked: AtomicBool::new(false),
                        asked_where: AtomicBool::new(false),
                        thread: AtomicU64::new(0),
                        look: Mutex::new(None),
                        look_now: AtomicBool::new(false),
                        out: AtomicBool::new(false),
                        answer: Mutex::new(None),
                        answered: Condvar::new(),
                    })
                })
                .collect(),
            out: Mutex::new(Out {
                stream: Some(stream),
                asked: HashMap::new(),
                kept: HashMap::new(),
                since: HashMap::new(),
                keep_for: std::env::var("VIRTAX_HALVES_KEEP_US")
                    .ok()
                    .and_then(|kept| kept.parse().ok())
                    .map_or(KEPT_FOR, Duration::from_micros),
                twins,
                past: std::env::var_os("VIRTAX_HALVES_HOT").map(|_| HashMap::new()),
                offset: 0,
            }),
            ended: Mutex::new(None),
            over: AtomicBool::new(false),
            falling: AtomicBool::new(false),
            counts: Counts::default(),
            accesses: Mutex::new(None),
            fallen,
        })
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
    /// cannot, on either side. First every processor here is taken out of the
    /// machine, so that none goes on with what is left of its memory; then
    /// the memory is said to be lost, so that nothing waits any longer for a
    /// page that never comes, and nothing read from it from then on is passed
    /// on, to a disk or to anybody; and then the machine ends, with why.
    fn fall(self: &Arc<Self>, why: &str) {
        let mut ended = lock(&self.ended);
        if ended.is_some() || self.is_over() {
            return;
        }
        *ended = Some(why.to_owned());
        drop(ended);
        self.falling.store(true, Ordering::Release);
        tracing::error!(side = ?self.side, why, "the machine's halves are parted for good");
        self.wake_all();
        let (half, why) = (self.clone(), why.to_owned());
        let falls = move || {
            let began = Instant::now();
            while !half.all_out() && began.elapsed() < OUT_WITHIN {
                for seat in half.seats.iter().flatten() {
                    nudge(seat);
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

    /// Has every processor's thread say where its processor is, on both sides.
    pub fn say_where(self: &Arc<Self>, at: u64) {
        if self.side == Side::Home {
            self.say(
                Head {
                    at,
                    ..Head::new(Kind::Where)
                },
                &[],
            );
        }
        if at != 0
            && let Some(page) = self.map.page(at)
        {
            let mut buffer = Box::new(PageBuffer([0; 4096]));
            let held = self.memory.look(page, &mut buffer);
            let offset = (at & 0xff8) as usize;
            if let Some(past) = lock(&self.out).past.as_ref().and_then(|past| past.get(&page)) {
                for (when, what) in past {
                    eprintln!("past {when} {:?} {what}", self.side);
                }
            }
            eprintln!(
                "{:?} holds page {page:x} as {held:?}, at {at:x} is {:02x?}",
                self.side,
                &buffer.0[offset..offset + 8]
            );
        }
        for seat in self.seats.iter().flatten() {
            seat.asked_where.store(true, Ordering::Release);
            nudge(seat);
        }
        let out = lock(&self.out);
        eprintln!("{:?} waits for {:x?}", self.side, out.asked);
        eprintln!("{:?} twins {} crossed {}", self.side, out.twins.said(), out.twins.crossed);
    }

    fn wake_all(&self) {
        for seat in self.seats.iter().flatten() {
            seat.changed.notify_all();
            seat.answered.notify_all();
        }
    }

    fn fallen(&self) -> Option<String> {
        lock(&self.ended).clone()
    }

    fn say(self: &Arc<Self>, head: Head, body: &[u8]) {
        let mut out = lock(&self.out);
        let said = out.tell(head, body);
        drop(out);
        if let Err(error) = said {
            self.fall(&format!("the other half is not reached: {error}"));
        }
    }

    // --- the memory

    /// Asks the other half for each page this half's faults wait for.
    fn ask(self: &Arc<Self>) {
        let mut wants = [0u64; 64];
        let tell = std::env::var_os("VIRTAX_HALVES_HOT").is_some();
        let mut hot: HashMap<u64, (u32, u32)> = HashMap::new();
        let mut told = Instant::now();
        let mut beat = Instant::now();
        while !self.is_over() && self.fallen().is_none() {
            if tell && told.elapsed() > Duration::from_secs(2) {
                let mut all: Vec<_> = hot.drain().collect();
                all.sort_by_key(|(_, (reads, writes))| std::cmp::Reverse(reads + writes));
                let total: u32 = all.iter().map(|(_, (reads, writes))| reads + writes).sum();
                let top: Vec<String> = all
                    .iter()
                    .take(24)
                    .map(|(page, (reads, writes))| format!("{page:x}:{reads}r{writes}w"))
                    .collect();
                let take = |count: &AtomicU64| count.swap(0, Ordering::Relaxed);
                let (came, came_us) = (take(&self.counts.came), take(&self.counts.came_us));
                let (left, left_us) = (take(&self.counts.left), take(&self.counts.left_us));
                eprintln!(
                    "{:?} came {came} pages, {} us each; {left} of the other's left, {} us each",
                    self.side,
                    came_us / came.max(1),
                    left_us / left.max(1)
                );
                eprintln!("{:?} asked {total} of {} pages in 2 s: {}", self.side, all.len(), top.join(" "));
                told = Instant::now();
            }
            if beat.elapsed() > BEATS {
                beat = Instant::now();
                self.say(Head::new(Kind::Beat), &[]);
            }
            let count = match self.memory.wants(&mut wants, Duration::from_millis(100)) {
                Ok(count) => count,
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(error) => return self.fall(&format!("the host module gives no asks: {error}")),
            };
            for want in &wants[..count] {
                let how = if want & 1 == 1 { Holds::Sole } else { Holds::Shared };
                self.want(want >> 1, how);
                if tell {
                    let seen = hot.entry(want >> 1).or_default();
                    match how {
                        Holds::Shared => seen.0 += 1,
                        Holds::Sole => seen.1 += 1,
                    }
                }
            }
        }
    }

    fn want(self: &Arc<Self>, page: u64, how: Holds) {
        let mut out = lock(&self.out);
        if out.twins.is_twin(page) {
            // It became a twin after a fault asked for it, which has gone on.
            return;
        }
        self.counts.asked.fetch_add(1, Ordering::Relaxed);
        out.asked.insert(page, how);
        out.since.insert(page, Instant::now());
        out.note(page, || format!("asks {how:?}"));
        let head = Head {
            how: how.code(),
            at: page,
            ..Head::new(Kind::Want)
        };
        let said = out.stream.as_mut().map(|stream| wire::send(stream, head, &[]));
        drop(out);
        if let Some(Err(error)) = said {
            self.fall(&format!("the other half is not reached: {error}"));
        }
    }

    /// Lends the page, given up and sent in one step: an ask of this half's
    /// for it must not overtake it.
    fn lend(&self, page: u64, how: Holds, patient: bool, buffer: &mut PageBuffer) -> anyhow::Result<Lending> {
        let mut out = lock(&self.out);
        if out.twins.is_twin(page) {
            // Asked for before the other half had its own.
            return Ok(Lending::Done);
        }
        // Both read it and both ask to write it: home goes first. Looked at
        // here, where it would be given up, and not where the ask came in:
        // home may have asked since, while the page was left for a moment, and
        // two halves that give up to each other would both have it alone.
        if self.side == Side::Home
            && how == Holds::Sole
            && out.asked.get(&page) == Some(&Holds::Sole)
        {
            out.note(page, || "goes first".into());
            return Ok(Lending::Later);
        }
        if how == Holds::Sole && out.twins.is_hot(page) {
            // It may be here only to read, with this half asking for it too:
            // from now on both may write it. It is this half's to write before
            // its entries are read and marked: the thread that would fetch it
            // is this one.
            if self.memory.look(page, buffer)? & 1 == 0 {
                out.tell(
                    Head {
                        at: page,
                        ..Head::new(Kind::Gone)
                    },
                    &[],
                )?;
                return Ok(Lending::Done);
            }
            self.memory.come(page, Holds::Sole, &Came::AsItIs)?;
            if let Some((table, entries)) = out.twins.twin(page) {
                out.asked.remove(&page);
                self.counts.twins.fetch_add(1, Ordering::Relaxed);
                let body: Vec<u8> = entries.iter().flat_map(|entry| entry.to_le_bytes()).collect();
                let head = Head {
                    at: page,
                    how: table.code(),
                    more: table.above.map_or(0, |above| above + 1),
                    ..Head::new(Kind::Twin)
                };
                out.tell(head, &body)?;
                return Ok(Lending::Done);
            }
        }
        if patient && let Some(until) = out.kept.get(&page) {
            if Instant::now() < *until {
                return Ok(Lending::Fresh);
            }
            out.kept.remove(&page);
        }
        let lent = self
            .memory
            .lend(page, how, patient, buffer)
            .with_context(|| format!("the host module does not lend page {page:#x}"))?;
        let body: &[u8] = match lent {
            Lent::Bytes => &buffer.0,
            Lent::Zeros => &[],
            Lent::Fresh => {
                return Ok(Lending::Fresh);
            }
            // It was asked for twice, by a fault and by the gathering, and went
            // with the first: said, so that the other half sees that it has it.
            Lent::NotHere => {
                out.tell(
                    Head {
                        at: page,
                        ..Head::new(Kind::Gone)
                    },
                    &[],
                )?;
                return Ok(Lending::Done);
            }
        };
        self.counts.lent.fetch_add(1, Ordering::Relaxed);
        out.note(page, || format!("lends {how:?} {lent:?}"));
        if how == Holds::Sole && lent == Lent::Bytes {
            out.twins.seen(page, &buffer.0);
        }
        let head = Head {
            how: how.code(),
            at: page,
            ..Head::new(Kind::Give)
        };
        out.tell(head, body)?;
        Ok(Lending::Done)
    }

    // --- what the other half says

    fn hear(self: &Arc<Self>, stream: TcpStream) {
        if let Err(error) = self.heard(stream)
            && !self.is_over()
        {
            self.fall(&format!("the other half is gone: {error:#}"));
        }
    }

    fn heard(self: &Arc<Self>, stream: TcpStream) -> anyhow::Result<()> {
        // In the middle of a message as between two.
        stream.set_read_timeout(Some(GONE_AFTER))?;
        let quick = stream.try_clone()?;
        let mut from = BufReader::with_capacity(256 << 10, stream);
        let mut buffer = Box::new(PageBuffer([0; 4096]));
        let mut came = Box::new(PageBuffer([0; 4096]));
        // Pages asked for that came a moment ago, with when they are lent
        // whether or not anything used them.
        let mut left: Vec<(u64, Holds, Instant)> = Vec::new();
        // At home: what the far half asked for while this one was asking for
        // the same page to write. Home goes first.
        let mut later: HashMap<u64, Holds> = HashMap::new();
        loop {
            if !left.is_empty() {
                let mut at = 0;
                while at < left.len() {
                    let (page, how, until) = left[at];
                    match self.lend(page, how, Instant::now() < until, &mut buffer)? {
                        Lending::Fresh => at += 1,
                        Lending::Done => {
                            left.swap_remove(at);
                            let waited = LEFT_FOR.saturating_sub(until.saturating_duration_since(Instant::now()));
                            self.counts.left_us.fetch_add(waited.as_micros() as u64, Ordering::Relaxed);
                            self.counts.left.fetch_add(1, Ordering::Relaxed);
                        }
                        Lending::Later => {
                            left.swap_remove(at);
                            later.insert(page, how);
                        }
                    }
                }
                if !left.is_empty() && from.buffer().is_empty() && !readable(&quick, Duration::from_micros(25))? {
                    continue;
                }
            }
            if from.buffer().is_empty() {
                let until = Instant::now() + AWAKE_FOR;
                let heard = Instant::now();
                while !readable(&quick, Duration::ZERO)? && Instant::now() < until {
                    std::hint::spin_loop();
                }
                while !readable(&quick, BEATS)? {
                    if self.fallen().is_some() || self.is_over() {
                        return Ok(());
                    }
                    anyhow::ensure!(
                        heard.elapsed() < GONE_AFTER,
                        "nothing was heard of it for {GONE_AFTER:?}"
                    );
                }
            }
            let head = wire::receive(&mut from)?;
            match head.kind {
                Kind::Want => {
                    let how = Holds::of(head.how).context("a page asked for in no known way")?;
                    match self.lend(head.at, how, true, &mut buffer)? {
                        Lending::Done => {}
                        Lending::Fresh => left.push((head.at, how, Instant::now() + LEFT_FOR)),
                        Lending::Later => {
                            later.insert(head.at, how);
                        }
                    }
                }
                Kind::Give => {
                    let how = Holds::of(head.how).context("a page given in no known way")?;
                    let what = match head.bytes as usize {
                        0 => Came::Zeros,
                        wire::PAGE => {
                            std::io::Read::read_exact(&mut from, &mut came.0)?;
                            Came::Bytes(&came)
                        }
                        other => anyhow::bail!("a page of {other} bytes"),
                    };
                    let was = match lock(&self.out).past {
                        Some(_) => {
                            let mut look = Box::new(PageBuffer([0; 4096]));
                            self.memory.look(head.at, &mut look).unwrap_or(99)
                        }
                        None => 0,
                    };
                    {
                        let mut out = lock(&self.out);
                        out.asked.remove(&head.at);
                        if let Some(since) = out.since.remove(&head.at) {
                            let took = since.elapsed().as_micros() as u64;
                            self.counts.came_us.fetch_add(took, Ordering::Relaxed);
                            self.counts.came.fetch_add(1, Ordering::Relaxed);
                        }
                    }
                    self.memory
                        .come(head.at, how, &what)
                        .with_context(|| format!("page {:#x} cannot be laid", head.at))?;
                    let mut out = lock(&self.out);
                    out.note(head.at, || format!("got {how:?} was {was}"));
                    if how == Holds::Sole && !out.keep_for.is_zero() {
                        let now = Instant::now();
                        if out.kept.len() > 4096 {
                            out.kept.retain(|_, until| *until > now);
                        }
                        let until = now + out.keep_for;
                        out.kept.insert(head.at, until);
                    }
                    drop(out);
                    if let Some(how) = later.remove(&head.at) {
                        left.push((head.at, how, Instant::now() + LEFT_FOR));
                    }
                }
                Kind::Beat => {}
                Kind::Where => self.say_where(head.at),
                Kind::Gone => {
                    let mut out = lock(&self.out);
                    out.asked.remove(&head.at);
                    out.since.remove(&head.at);
                    drop(out);
                    // A page that is on neither side is lost, and the machine
                    // with it: never gone on from.
                    anyhow::ensure!(
                        self.memory.look(head.at, &mut buffer)? & 1 == 1,
                        "page {:#x} of the machine is on neither side",
                        head.at
                    );
                }
                Kind::Twin => {
                    anyhow::ensure!(head.bytes as usize == wire::PAGE, "a table of {} bytes", head.bytes);
                    std::io::Read::read_exact(&mut from, &mut came.0)?;
                    let mut entries = Box::new([0u64; 512]);
                    for (entry, bytes) in entries.iter_mut().zip(came.0.as_chunks::<8>().0) {
                        *entry = u64::from_le_bytes(*bytes);
                    }
                    let mut out = lock(&self.out);
                    out.asked.remove(&head.at);
                    let above = head.more.checked_sub(1);
                    let table = twins::Table::of(head.how, above);
                    if !out.twins.is_named(head.at, &table) {
                        // It was let go of here meanwhile: it is the other
                        // half's alone, and asked for as any page is.
                        out.tell(
                            Head {
                                at: head.at,
                                ..Head::new(Kind::Alone)
                            },
                            &[],
                        )?;
                        drop(out);
                        self.want(head.at, Holds::Sole);
                        continue;
                    }
                    self.memory.come(head.at, Holds::Sole, &Came::Bytes(&came))?;
                    out.twins.twinned(head.at, table, &entries);
                    drop(out);
                    self.counts.twins.fetch_add(1, Ordering::Relaxed);
                    later.remove(&head.at);
                }
                Kind::Untwin => {
                    let mut out = lock(&self.out);
                    if self.side == Side::Home && !out.twins.is_twin(head.at) {
                        // Both let go of it: it is home's.
                        continue;
                    }
                    out.twins.untwinned(head.at);
                    // It is the other half's alone from now on.
                    self.memory.lend(head.at, Holds::Sole, false, &mut buffer)?;
                }
                Kind::Alone => lock(&self.out).twins.untwinned(head.at),
                Kind::Changed => {
                    let body = wire::body(&mut from, &head)?;
                    let entries: Vec<(u16, u64)> = body
                        .as_chunks::<10>()
                        .0
                        .iter()
                        .map(|bytes| {
                            let mut entry = [0; 8];
                            entry.copy_from_slice(&bytes[2..]);
                            (u16::from_le_bytes([bytes[0], bytes[1]]), u64::from_le_bytes(entry))
                        })
                        .collect();
                    lock(&self.out).twins.changed(head.at, &entries)?;
                }
                Kind::Interrupt => {
                    self.interrupt(head.cpu as usize, u8::try_from(head.how)?)?;
                }
                Kind::Kick => {
                    let seat = self.seat(head.cpu as usize)?;
                    seat.kicked.store(true, Ordering::Release);
                    nudge(seat);
                }
                Kind::Io => {
                    let what = match head.how >> 1 {
                        0 => Ok(wire::body(&mut from, &head)?),
                        length @ 1..=8 => Err(length as usize),
                        length => anyhow::bail!("an access of {length} bytes"),
                    };
                    let access = Access {
                        cpu: head.cpu,
                        port: head.how & 1 == 1,
                        at: head.at,
                        what,
                    };
                    self.counts.accesses.fetch_add(1, Ordering::Relaxed);
                    if let Some(accesses) = &*lock(&self.accesses) {
                        let _ = accesses.send(access);
                    }
                }
                Kind::IoDone => {
                    let read = wire::body(&mut from, &head)?;
                    let seat = self.seat(head.cpu as usize)?;
                    *lock(&seat.answer) = Some(read);
                    seat.answered.notify_all();
                }
                Kind::Processor => {
                    let state = wire::body(&mut from, &head)?;
                    let state = saved::Processor::decode(state.as_slice())?;
                    let seat = self.seat(head.cpu as usize)?;
                    let mut turn = lock(&seat.turn);
                    turn.ask = Some(Ask::Arrive(Box::new(state)));
                    turn.arriving = true;
                    drop(turn);
                    let (half, cpu) = (self.clone(), head.cpu as usize);
                    std::thread::Builder::new()
                        .name("virtax-arrives".into())
                        .spawn(move || {
                            while let Ok(seat) = half.seat(cpu)
                                && lock(&seat.turn).arriving
                                && half.fallen().is_none()
                            {
                                nudge(seat);
                                std::thread::sleep(NUDGE);
                            }
                        })?;
                    nudge(seat);
                }
                Kind::Arrived => {
                    let seat = self.seat(head.cpu as usize)?;
                    seat.changed.notify_all();
                    *lock(&seat.answer) = Some(Vec::new());
                    seat.answered.notify_all();
                }
                Kind::Recall => {
                    let half = self.clone();
                    let cpu = head.cpu as usize;
                    std::thread::Builder::new()
                        .name("virtax-recall".into())
                        .spawn(move || {
                            if let Err(error) = half.leave(cpu) {
                                half.fall(&format!("processor {cpu} cannot leave: {error:#}"));
                            }
                        })?;
                }
                Kind::End => {
                    let why = wire::body(&mut from, &head)?;
                    if why.is_empty() {
                        self.over.store(true, Ordering::Release);
                        self.wake_all();
                        return Ok(());
                    }
                    anyhow::bail!("{}", String::from_utf8_lossy(&why));
                }
                Kind::Hello | Kind::Welcome | Kind::Time => {
                    anyhow::bail!("{:?} out of turn", head.kind)
                }
            }
        }
    }

    // --- the processors

    /// Sends processor `cpu`, wherever it is by now, the interrupt that its
    /// stand-in on the other side took.
    fn interrupt(&self, cpu: usize, vector: u8) -> anyhow::Result<()> {
        let seat = self.seat(cpu)?;
        let mut turn = lock(&seat.turn);
        if turn.arriving {
            turn.held.push(vector);
            return Ok(());
        }
        drop(turn);
        self.vm
            .signal_msi(message(vector, cpu))
            .with_context(|| format!("cannot pass vector {vector} on to processor {cpu}"))?;
        Ok(())
    }

    /// On the far side, a thread of its own: has each processor that is here
    /// look at its timer when it said it would.
    fn look_at_timers(&self) {
        while !self.is_over() && self.fallen().is_none() {
            let now = Instant::now();
            let mut next = now + Duration::from_millis(5);
            for seat in self.seats.iter().flatten() {
                if !seat.here.load(Ordering::Acquire) {
                    continue;
                }
                let mut look = lock(&seat.look);
                match *look {
                    Some(at) if at > now => next = next.min(at),
                    _ => {
                        *look = Some(now + Duration::from_millis(5));
                        drop(look);
                        seat.look_now.store(true, Ordering::Release);
                        nudge(seat);
                    }
                }
            }
            std::thread::sleep(next.saturating_duration_since(Instant::now()));
        }
    }

    fn time_to_look(&self, id: usize) -> bool {
        self.seat(id)
            .is_ok_and(|seat| seat.look_now.swap(false, Ordering::AcqRel))
    }

    fn look_again(&self, id: usize, after: Duration) {
        if let Ok(seat) = self.seat(id) {
            *lock(&seat.look) = Some(Instant::now() + after);
        }
    }

    /// The thread of processor `id` runs here: what interrupts it.
    pub fn sits(&self, id: usize) {
        if let Ok(seat) = self.seat(id) {
            // SAFETY: pthread_self has no preconditions.
            seat.thread
                .store(unsafe { libc::pthread_self() } as u64, Ordering::Release);
        }
    }

    /// What is asked of processor `id` is done, by its own thread, before it
    /// runs again.
    pub fn before_run(self: &Arc<Self>, id: usize, vcpu: &mut VcpuFd) {
        let Ok(seat) = self.seat(id) else { return };
        if seat.kicked.swap(false, Ordering::AcqRel)
            && let Ok(state) = vcpu.get_mp_state()
            && state.mp_state == kvm_bindings::KVM_MP_STATE_HALTED
        {
            let _ = vcpu.set_mp_state(kvm_mp_state {
                mp_state: kvm_bindings::KVM_MP_STATE_RUNNABLE,
            });
        }
        if seat.asked_where.swap(false, Ordering::AcqRel) {
            eprintln!(
                "{:?} processor {id} ({}) is at {}",
                self.side,
                if seat.here.load(Ordering::Acquire) { "itself" } else { "stand-in" },
                arch::whereabouts(vcpu)
            );
            if seat.here.load(Ordering::Acquire)
                && let Ok(regs) = vcpu.get_regs()
            {
                let word = |at: u64| {
                    let found = vcpu.translate_gva(at).ok().filter(|found| found.valid != 0)?;
                    self.map.word(found.physical_address)
                };
                let stack: Vec<String> = (0..160)
                    .filter_map(|at| word(regs.rsp + at * 8))
                    .filter(|word| word >> 31 == 0x1_ffff_ffff)
                    .map(|word| format!("@{word:x}"))
                    .take(36)
                    .collect();
                eprintln!(
                    "   rdi at {:x?} rdi {:x}={:x?} rbx {:x}={:x?} from {}",
                    vcpu.translate_gva(regs.rdi).map(|found| found.physical_address),
                    regs.rdi,
                    word(regs.rdi & !7),
                    regs.rbx,
                    word(regs.rbx & !7),
                    stack.join(" ")
                );
            }
        }
        // The lock is let go before anything is done: KVM writes into the
        // machine's memory for some of it, and a page that has to come needs
        // the thread that hears the other half, which takes this lock.
        let ask = lock(&seat.turn).ask.take();
        if ask.is_some() {
            // An access of a device that KVM has begun ends on this side.
            super::vcpu::settle(vcpu);
        }
        match ask {
            Some(ask @ Ask::Arrive(_)) if arch::is_busy(vcpu).unwrap_or(false) => {
                // Its stand-in is in the middle of an interrupt: once it said it.
                lock(&seat.turn).ask.get_or_insert(ask);
            }
            None => {}
            Some(Ask::Leave) => match arch::leave_processor(vcpu, &self.host) {
                Ok(None) => {
                    lock(&seat.turn).ask.get_or_insert(Ask::Leave);
                }
                Ok(Some(mut state)) => {
                    if self.side == Side::Far {
                        arch::let_timer(&mut state);
                    }
                    if let Err(error) = standin::stand_in(vcpu, id) {
                        return self.fall(&format!("processor {id} has no stand-in: {error:#}"));
                    }
                    seat.here.store(false, Ordering::Release);
                    self.say(
                        Head {
                            cpu: id as u32,
                            ..Head::new(Kind::Processor)
                        },
                        &state.encode_to_vec(),
                    );
                    seat.changed.notify_all();
                }
                Err(error) => self.fall(&format!("processor {id} cannot be read: {error:#}")),
            },
            Some(Ask::Arrive(state)) => {
                if let Err(error) = arch::arrive_processor(vcpu, &state) {
                    return self.fall(&format!("processor {id} cannot be set: {error:#}"));
                }
                seat.here.store(true, Ordering::Release);
                let mut turn = lock(&seat.turn);
                turn.arriving = false;
                let held = std::mem::take(&mut turn.held);
                drop(turn);
                for vector in held {
                    if let Err(error) = self.interrupt(id, vector) {
                        return self.fall(&format!("{error:#}"));
                    }
                }
                self.say(
                    Head {
                        cpu: id as u32,
                        ..Head::new(Kind::Arrived)
                    },
                    &[],
                );
                seat.changed.notify_all();
            }
        }
    }

    /// The stand-in of processor `id` said this.
    pub fn said(self: &Arc<Self>, id: usize, port: u16, value: u8) {
        let Ok(seat) = self.seat(id) else { return };
        let mut head = Head {
            cpu: id as u32,
            how: u32::from(value),
            ..Head::new(Kind::Interrupt)
        };
        match port {
            standin::VECTOR => {
                self.counts.interrupts.fetch_add(1, Ordering::Relaxed);
                let mut turn = lock(&seat.turn);
                if turn.arriving {
                    turn.held.push(value);
                    return;
                }
            }
            _ => head.kind = Kind::Kick,
        }
        self.say(head, &[]);
    }

    /// Has processor `cpu` leave this side, and waits until its state is on
    /// its way.
    fn leave(self: &Arc<Self>, cpu: usize) -> anyhow::Result<()> {
        let seat = self.seat(cpu)?;
        let mut turn = lock(&seat.turn);
        anyhow::ensure!(turn.ask.is_none(), "processor {cpu} is on its way already");
        turn.ask = Some(Ask::Leave);
        drop(turn);
        let until = Instant::now() + PATIENCE;
        while seat.here.load(Ordering::Acquire) {
            if let Some(why) = self.fallen() {
                anyhow::bail!("{why}");
            }
            if Instant::now() > until {
                let asked = lock(&seat.turn).ask.take();
                anyhow::ensure!(
                    asked.is_none(),
                    "processor {cpu} was never between two instructions it could leave at"
                );
            }
            nudge(seat);
            std::thread::sleep(NUDGE);
        }
        Ok(())
    }

    fn arrival(self: &Arc<Self>, cpu: usize) -> anyhow::Result<()> {
        let seat = self.seat(cpu)?;
        let until = Instant::now() + PATIENCE;
        let mut answer = lock(&seat.answer);
        while answer.take().is_none() {
            if let Some(why) = self.fallen() {
                anyhow::bail!("{why}");
            }
            anyhow::ensure!(Instant::now() < until, "processor {cpu} did not arrive");
            answer = seat
                .answered
                .wait_timeout(answer, Duration::from_millis(50))
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .0;
        }
        Ok(())
    }

    /// At home: has processor `cpu` go on on the other side. How long it
    /// stood still, from here to there.
    pub fn send(self: &Arc<Self>, cpu: usize) -> anyhow::Result<Duration> {
        anyhow::ensure!(!self.is_away(cpu), "processor {cpu} is away already");
        *lock(&self.seat(cpu)?.answer) = None;
        let began = Instant::now();
        self.leave(cpu)?;
        self.arrival(cpu)?;
        Ok(began.elapsed())
    }

    /// At home: has processor `cpu` come back.
    pub fn fetch(self: &Arc<Self>, cpu: usize) -> anyhow::Result<Duration> {
        anyhow::ensure!(self.is_away(cpu), "processor {cpu} is at home");
        let seat = self.seat(cpu)?;
        let began = Instant::now();
        self.say(
            Head {
                cpu: cpu as u32,
                ..Head::new(Kind::Recall)
            },
            &[],
        );
        let until = began + PATIENCE;
        while !seat.here.load(Ordering::Acquire) {
            if let Some(why) = self.fallen() {
                anyhow::bail!("{why}");
            }
            anyhow::ensure!(Instant::now() < until, "processor {cpu} did not come back");
            std::thread::sleep(NUDGE);
        }
        Ok(began.elapsed())
    }

    /// At home: one machine on one worker again. Every processor comes back,
    /// then every page that is not here alone.
    pub fn gather(self: &Arc<Self>) -> anyhow::Result<u64> {
        for cpu in self.away() {
            self.fetch(cpu as usize)?;
        }
        let mut brought = 0;
        loop {
            let mut from = 0;
            let mut asked = 0u64;
            while let Some(page) = self.memory.next_not_sole(from)? {
                if let Some(why) = self.fallen() {
                    anyhow::bail!("{why}");
                }
                from = page + 1;
                if lock(&self.out).asked.contains_key(&page) {
                    continue;
                }
                self.want(page, Holds::Sole);
                asked += 1;
                while lock(&self.out).asked.len() >= 256 {
                    std::thread::sleep(Duration::from_micros(50));
                    if let Some(why) = self.fallen() {
                        anyhow::bail!("{why}");
                    }
                }
            }
            if asked == 0 && lock(&self.out).asked.is_empty() {
                break;
            }
            brought += asked;
            std::thread::sleep(Duration::from_micros(200));
        }
        self.memory.join()?;
        self.over.store(true, Ordering::Release);
        self.say(Head::new(Kind::End), &[]);
        let mut out = lock(&self.out);
        if let Some(stream) = out.stream.take() {
            let _ = stream.shutdown(std::net::Shutdown::Write);
        }
        drop(out);
        // No stand-in runs any more: their slot goes.
        if let Some(slot) = lock(&self.slot).take() {
            slot.close(&self.vm)?;
        }
        Ok(brought)
    }

    // --- the devices, which are at home

    /// On the far side: a processor's access of a port or of a device's
    /// memory, made at home.
    pub fn read(self: &Arc<Self>, id: usize, port: bool, at: u64, into: &mut [u8]) {
        let read = self.access(id, (into.len() as u32) << 1 | u32::from(port), at, &[]);
        into.fill(0xff);
        let length = read.len().min(into.len());
        into[..length].copy_from_slice(&read[..length]);
    }

    /// The processor goes on once the write is done at home: what it writes
    /// to memory after it is seen there after it.
    pub fn write(self: &Arc<Self>, id: usize, port: bool, at: u64, data: &[u8]) {
        self.access(id, u32::from(port), at, data);
    }

    fn access(self: &Arc<Self>, id: usize, how: u32, at: u64, data: &[u8]) -> Vec<u8> {
        let Ok(seat) = self.seat(id) else {
            return Vec::new();
        };
        *lock(&seat.answer) = None;
        self.say(
            Head {
                cpu: id as u32,
                how,
                at,
                ..Head::new(Kind::Io)
            },
            data,
        );
        let mut answer = lock(&seat.answer);
        loop {
            if let Some(read) = answer.take() {
                return read;
            }
            if self.is_over() || self.fallen().is_some() {
                return Vec::new();
            }
            answer = seat
                .answered
                .wait_timeout(answer, Duration::from_millis(100))
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .0;
        }
    }

    /// At home: `run` makes the accesses the far processors ask for, in
    /// order, on a thread of its own.
    fn serve(self: &Arc<Self>, run: impl Fn(&Access) -> Vec<u8> + Send + 'static) -> std::io::Result<()> {
        let (sender, accesses) = std::sync::mpsc::channel::<Access>();
        *lock(&self.accesses) = Some(sender);
        let half = self.clone();
        std::thread::Builder::new()
            .name("virtax-far-io".into())
            .spawn(move || {
                while let Ok(access) = accesses.recv() {
                    let read = run(&access);
                    half.say(
                        Head {
                            cpu: access.cpu,
                            ..Head::new(Kind::IoDone)
                        },
                        &read,
                    );
                }
            })?;
        Ok(())
    }

    fn start(self: &Arc<Self>, stream: TcpStream) -> std::io::Result<()> {
        let asks = self.clone();
        std::thread::Builder::new()
            .name("virtax-asks".into())
            .spawn(move || asks.ask())?;
        let hears = self.clone();
        std::thread::Builder::new()
            .name("virtax-hears".into())
            .spawn(move || hears.hear(stream))?;
        Ok(())
    }
}

/// Interrupts the thread of a seat's processor out of the machine.
fn nudge(seat: &Seat) {
    let thread = seat.thread.load(Ordering::Acquire);
    if thread != 0 {
        super::vcpu::kick_thread(thread as libc::pthread_t);
    }
}

fn readable(stream: &TcpStream, within: Duration) -> std::io::Result<bool> {
    let mut poll = libc::pollfd {
        fd: std::os::fd::AsRawFd::as_raw_fd(stream),
        events: libc::POLLIN,
        revents: 0,
    };
    let wait = libc::timespec {
        tv_sec: within.as_secs() as i64,
        tv_nsec: i64::from(within.subsec_nanos()),
    };
    // SAFETY: one pollfd and one timespec, both living through the call, and no signal mask.
    let ready = unsafe { libc::ppoll(&raw mut poll, 1, &raw const wait, std::ptr::null()) };
    if ready < 0 {
        let error = std::io::Error::last_os_error();
        return match error.kind() {
            std::io::ErrorKind::Interrupted => Ok(false),
            _ => Err(error),
        };
    }
    Ok(ready > 0)
}

/// What the home half is made of.
pub struct Home<'a> {
    pub vm: Arc<VmFd>,
    pub guest: &'a vm_memory::GuestMemoryMmap,
    pub memory: Arc<Memory>,
    pub present: Vec<bool>,
    pub possible: u8,
    /// The state of each processor present, read while the machine is held
    /// for a moment.
    pub processors: Vec<saved::Processor>,
    /// Where the machine's assets are, and their bytes.
    pub assets: Option<(u64, &'a [u8])>,
    pub time_offset: u64,
}

impl Half {
    /// Begins the second half on the worker that waits at `with`: from now on
    /// each page is where it was last needed, all of them here at first.
    pub fn home(
        home: Home<'_>,
        with: &str,
        key: &str,
        run: impl Fn(&Access) -> Vec<u8> + Send + 'static,
        fallen: Box<dyn Fn(&str) + Send + Sync>,
    ) -> anyhow::Result<Arc<Self>> {
        use vm_memory::{GuestMemoryBackend, GuestMemoryRegion};
        let mut stream = TcpStream::connect(with).with_context(|| format!("cannot reach {with}"))?;
        watch(&stream)?;
        stream.set_read_timeout(Some(PATIENCE))?;
        let map = twins::Map(
            home.guest
                .iter()
                .map(|region| {
                    let vm_memory::GuestAddress(at) = region.start_addr();
                    twins::Stretch {
                        at,
                        size: region.len(),
                        offset: region.file_offset().map_or(0, |file| file.start()),
                        here: region.as_ptr().expose_provenance(),
                    }
                })
                .collect(),
        );
        let first = home
            .processors
            .first()
            .context("a machine without processors")?;
        let (top, levels) = arch::page_tables(first)?;
        let (tops, tables) = twins::kernel_tables(&map, top, levels);
        let setup = proto::HalvesSetup {
            levels: u32::from(levels),
            clock: home.vm.get_clock()?.clock,
            clock_at: arch::time_here().wrapping_add(home.time_offset),
            kernel: tops.map_or_else(Vec::new, |tops| tops.kernel.to_vec()),
            tables: tables
                .iter()
                .map(|(page, table)| proto::HalvesTable {
                    page: *page,
                    level: u32::from(table.level),
                    above: table.above,
                })
                .collect(),
            key: key.to_owned(),
            memory: home.memory.size().0,
            stretches: home
                .guest
                .iter()
                .map(|region| {
                    use vm_memory::GuestAddress;
                    let GuestAddress(at) = region.start_addr();
                    proto::HalvesStretch {
                        at,
                        size: region.len(),
                        offset: region.file_offset().map_or(0, |file| file.start()),
                    }
                })
                .collect(),
            present: home
                .present
                .iter()
                .enumerate()
                .filter(|(_, present)| **present)
                .filter_map(|(id, _)| u32::try_from(id).ok())
                .collect(),
            possible: u32::from(home.possible),
            processors: home.processors,
            assets_at: home.assets.map_or(0, |(at, _)| at),
            assets_bytes: home.assets.map_or(0, |(_, bytes)| bytes.len() as u64),
        };
        wire::send(&mut stream, Head::new(Kind::Hello), &setup.encode_to_vec())?;
        if let Some((_, bytes)) = home.assets {
            use std::io::Write;
            stream.write_all(bytes)?;
        }
        // The far half asks what time it is here until it knows it well.
        loop {
            let head = wire::receive(&mut stream)?;
            match head.kind {
                Kind::Time => wire::send(
                    &mut stream,
                    Head {
                        at: arch::time_here().wrapping_add(home.time_offset),
                        ..Head::new(Kind::Time)
                    },
                    &[],
                )?,
                Kind::Welcome => break,
                Kind::End => {
                    let why = wire::body(&mut stream, &head)?;
                    anyhow::bail!("the other worker refuses: {}", String::from_utf8_lossy(&why));
                }
                other => anyhow::bail!("{other:?} before a welcome"),
            }
        }
        let half = Arc::new(Self::new(
            Side::Home,
            home.vm,
            home.memory.clone(),
            &home.present,
            stream.try_clone()?,
            twins::Twins::new(map, tops, tables),
            fallen,
        )?);
        half.serve(run)?;
        home.memory
            .part(true)
            .context("this worker's host module cannot keep a memory in two halves")?;
        half.start(stream)?;
        Ok(half)
    }
}
