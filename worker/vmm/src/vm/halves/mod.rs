//! One running machine on two workers at once: a live move stopped halfway.
//!
//! Each half is a vmm with the whole machine: its memory, whose pages the
//! host module keeps so that a page is written on one side or read on both
//! (worker/kernel/zig/Apart.zig), and all its processors, each of which runs
//! the machine on one side and a stand-in on the other ([`standin`]). The
//! devices stay at home. A processor goes over alone, while the others run.

pub mod far;
mod standin;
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
/// How often a processor asked to leave is interrupted until it can.
const NUDGE: Duration = Duration::from_micros(200);
/// How long an order of one processor may take.
const PATIENCE: Duration = Duration::from_secs(10);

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
    thread: AtomicU64,
    answer: Mutex<Option<Vec<u8>>>,
    answered: Condvar,
}

#[derive(Default)]
struct Out {
    stream: Option<TcpStream>,
    /// The pages asked of the other half and not yet come, with how.
    asked: HashMap<u64, Holds>,
}

#[derive(Debug, Default)]
pub struct Counts {
    pub asked: AtomicU64,
    pub lent: AtomicU64,
    pub interrupts: AtomicU64,
    pub accesses: AtomicU64,
}

pub struct Half {
    side: Side,
    vm: Arc<VmFd>,
    memory: Arc<Memory>,
    slot: Mutex<Option<standin::Slot>>,
    host: arch::Host,
    seats: Vec<Option<Seat>>,
    out: Mutex<Out>,
    ended: Mutex<Option<String>>,
    over: AtomicBool,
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
        fallen: Box<dyn Fn(&str) + Send + Sync>,
    ) -> anyhow::Result<Self> {
        let slot = standin::Slot::new(&vm)?;
        Ok(Self {
            side,
            vm,
            memory,
            slot: Mutex::new(Some(slot)),
            host: arch::Host::new(&kvm_ioctls::Kvm::new()?)?,
            seats: present
                .iter()
                .map(|present| {
                    present.then(|| Seat {
                        here: AtomicBool::new(side == Side::Home),
                        turn: Mutex::default(),
                        changed: Condvar::new(),
                        kicked: AtomicBool::new(false),
                        thread: AtomicU64::new(0),
                        answer: Mutex::new(None),
                        answered: Condvar::new(),
                    })
                })
                .collect(),
            out: Mutex::new(Out {
                stream: Some(stream),
                asked: HashMap::new(),
            }),
            ended: Mutex::new(None),
            over: AtomicBool::new(false),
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
    /// cannot, on either side, unless all of it is here.
    fn fall(&self, why: &str) {
        let mut ended = lock(&self.ended);
        if ended.is_some() || self.is_over() {
            return;
        }
        *ended = Some(why.to_owned());
        drop(ended);
        tracing::error!(side = ?self.side, why, "the machine's halves are parted for good");
        let _ = self.memory.join();
        self.wake_all();
        (self.fallen)(why);
    }

    /// This side cannot go on: the other is told why, and the machine ends.
    pub fn stops(&self, why: &str) {
        self.say(Head::new(Kind::End), why.as_bytes());
        self.fall(why);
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

    fn say(&self, head: Head, body: &[u8]) {
        let mut out = lock(&self.out);
        let said = match &mut out.stream {
            Some(stream) => wire::send(stream, head, body),
            None => return,
        };
        drop(out);
        if let Err(error) = said {
            self.fall(&format!("the other half is not reached: {error}"));
        }
    }

    // --- the memory

    /// Asks the other half for each page this half's faults wait for.
    fn ask(self: &Arc<Self>) {
        let mut wants = [0u64; 64];
        while !self.is_over() && self.fallen().is_none() {
            let count = match self.memory.wants(&mut wants, Duration::from_millis(100)) {
                Ok(count) => count,
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(error) => return self.fall(&format!("the host module gives no asks: {error}")),
            };
            for want in &wants[..count] {
                let how = if want & 1 == 1 { Holds::Sole } else { Holds::Shared };
                self.want(want >> 1, how);
            }
        }
    }

    fn want(&self, page: u64, how: Holds) {
        self.counts.asked.fetch_add(1, Ordering::Relaxed);
        let mut out = lock(&self.out);
        out.asked.insert(page, how);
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
    /// for it must not overtake it. False when it came a moment ago and is
    /// left for what waits for it.
    fn lend(&self, page: u64, how: Holds, patient: bool, buffer: &mut PageBuffer) -> anyhow::Result<bool> {
        let mut out = lock(&self.out);
        let lent = self
            .memory
            .lend(page, how, patient, buffer)
            .with_context(|| format!("the host module does not lend page {page:#x}"))?;
        let body: &[u8] = match lent {
            Lent::Bytes => &buffer.0,
            Lent::Zeros => &[],
            Lent::Fresh => return Ok(false),
            // It was asked for twice, and went with the first.
            Lent::NotHere => return Ok(true),
        };
        self.counts.lent.fetch_add(1, Ordering::Relaxed);
        let head = Head {
            how: how.code(),
            at: page,
            ..Head::new(Kind::Give)
        };
        if let Some(stream) = &mut out.stream {
            wire::send(stream, head, body)?;
        }
        Ok(true)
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
        stream.set_read_timeout(None)?;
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
                    if self.lend(page, how, Instant::now() < until, &mut buffer)? {
                        left.swap_remove(at);
                    } else {
                        at += 1;
                    }
                }
                if !left.is_empty() && from.buffer().is_empty() && !readable(&quick, Duration::from_micros(50))? {
                    continue;
                }
            }
            let head = wire::receive(&mut from)?;
            match head.kind {
                Kind::Want => {
                    let how = Holds::of(head.how).context("a page asked for in no known way")?;
                    if self.side == Side::Home
                        && how == Holds::Sole
                        && lock(&self.out).asked.get(&head.at) == Some(&Holds::Sole)
                    {
                        later.insert(head.at, how);
                    } else if !self.lend(head.at, how, true, &mut buffer)? {
                        left.push((head.at, how, Instant::now() + LEFT_FOR));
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
                    lock(&self.out).asked.remove(&head.at);
                    self.memory
                        .come(head.at, how, &what)
                        .with_context(|| format!("page {:#x} cannot be laid", head.at))?;
                    if let Some(how) = later.remove(&head.at) {
                        left.push((head.at, how, Instant::now() + LEFT_FOR));
                    }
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
                        length => Err(length as usize),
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
                    lock(&seat.turn).ask = Some(Ask::Arrive(Box::new(state)));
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
        if !seat.here.load(Ordering::Acquire) && matches!(turn.ask, Some(Ask::Arrive(_))) {
            turn.held.push(vector);
            return Ok(());
        }
        drop(turn);
        self.vm
            .signal_msi(message(vector, cpu))
            .with_context(|| format!("cannot pass vector {vector} on to processor {cpu}"))?;
        Ok(())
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
    pub fn before_run(&self, id: usize, vcpu: &VcpuFd) {
        let Ok(seat) = self.seat(id) else { return };
        if seat.kicked.swap(false, Ordering::AcqRel)
            && let Ok(state) = vcpu.get_mp_state()
            && state.mp_state == kvm_bindings::KVM_MP_STATE_HALTED
        {
            let _ = vcpu.set_mp_state(kvm_mp_state {
                mp_state: kvm_bindings::KVM_MP_STATE_RUNNABLE,
            });
        }
        let mut turn = lock(&seat.turn);
        match turn.ask.take() {
            None => {}
            Some(Ask::Leave) => match arch::leave_processor(vcpu, &self.host) {
                Ok(None) => turn.ask = Some(Ask::Leave),
                Ok(Some(state)) => {
                    seat.here.store(false, Ordering::Release);
                    drop(turn);
                    if let Err(error) = standin::stand_in(vcpu, id) {
                        return self.fall(&format!("processor {id} has no stand-in: {error:#}"));
                    }
                    self.say(
                        Head {
                            cpu: id as u32,
                            ..Head::new(Kind::Processor)
                        },
                        &state.encode_to_vec(),
                    );
                    seat.changed.notify_all();
                }
                Err(error) => {
                    drop(turn);
                    self.fall(&format!("processor {id} cannot be read: {error:#}"));
                }
            },
            Some(Ask::Arrive(state)) => {
                if let Err(error) = arch::arrive_processor(vcpu, &state) {
                    drop(turn);
                    return self.fall(&format!("processor {id} cannot be set: {error:#}"));
                }
                seat.here.store(true, Ordering::Release);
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
    pub fn said(&self, id: usize, port: u16, value: u8) {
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
                if matches!(turn.ask, Some(Ask::Arrive(_))) {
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
    fn leave(&self, cpu: usize) -> anyhow::Result<()> {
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
                let mut turn = lock(&seat.turn);
                if matches!(turn.ask, Some(Ask::Leave)) {
                    turn.ask = None;
                    anyhow::bail!("processor {cpu} was never between two instructions it could leave at");
                }
            }
            nudge(seat);
            std::thread::sleep(NUDGE);
        }
        Ok(())
    }

    fn arrival(&self, cpu: usize) -> anyhow::Result<()> {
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
    pub fn send(&self, cpu: usize) -> anyhow::Result<Duration> {
        anyhow::ensure!(!self.is_away(cpu), "processor {cpu} is away already");
        *lock(&self.seat(cpu)?.answer) = None;
        let began = Instant::now();
        self.leave(cpu)?;
        self.arrival(cpu)?;
        Ok(began.elapsed())
    }

    /// At home: has processor `cpu` come back.
    pub fn fetch(&self, cpu: usize) -> anyhow::Result<Duration> {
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
    pub fn gather(&self) -> anyhow::Result<u64> {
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
    pub fn read(&self, id: usize, port: bool, at: u64, into: &mut [u8]) {
        let Ok(seat) = self.seat(id) else { return };
        *lock(&seat.answer) = None;
        self.say(
            Head {
                cpu: id as u32,
                how: (into.len() as u32) << 1 | u32::from(port),
                at,
                ..Head::new(Kind::Io)
            },
            &[],
        );
        let mut answer = lock(&seat.answer);
        loop {
            if let Some(read) = answer.take() {
                let length = read.len().min(into.len());
                into[..length].copy_from_slice(&read[..length]);
                return;
            }
            if self.is_over() || self.fallen().is_some() {
                into.fill(0xff);
                return;
            }
            answer = seat
                .answered
                .wait_timeout(answer, Duration::from_millis(100))
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .0;
        }
    }

    pub fn write(&self, id: usize, port: bool, at: u64, data: &[u8]) {
        self.say(
            Head {
                cpu: id as u32,
                how: u32::from(port),
                at,
                ..Head::new(Kind::Io)
            },
            data,
        );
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
                    if access.what.is_err() {
                        half.say(
                            Head {
                                cpu: access.cpu,
                                ..Head::new(Kind::IoDone)
                            },
                            &read,
                        );
                    }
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
        tv_sec: 0,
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
        stream.set_nodelay(true)?;
        stream.set_read_timeout(Some(PATIENCE))?;
        let setup = proto::HalvesSetup {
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
