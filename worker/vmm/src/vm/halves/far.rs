//! The half of a machine on the worker that lends it processors: no devices
//! and no boot, only the machine's memory, its processors and their
//! stand-ins. What its processors ask of devices is asked at home.

use std::net::{TcpListener, TcpStream};
use std::sync::atomic::Ordering;
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::Context;
use kvm_bindings::{KVM_CAP_SPLIT_IRQCHIP, kvm_enable_cap, kvm_userspace_memory_region};
use kvm_ioctls::{Kvm, VcpuExit, VcpuFd, VmFd};
use prost::Message;
use virtax_host_module::{Control, Memory, MemoryLayerName, MemoryName, RegionName};
use virtax_machine::Bytes;
use vm_memory::FileOffset;
use vm_memory::mmap::MmapRegion;

use super::wire::{self, Head, Kind};
use super::{Half, PATIENCE, Side, standin, twins};
use crate::proto;
use crate::vm::arch;

const PINS: u64 = 24;
/// How often the far half asks what time it is at home: the quickest answer
/// is the one it goes by.
const ASKS_OF_TIME: u32 = 400;

/// How long the timer of a processor that computes is put off at most, unless
/// told otherwise. Each tick of a machine's kernel reads and writes what its
/// processors have in common, the time above all, which home writes at each
/// tick of its own: every tick here fetches those pages, and has home fetch
/// them back. A tick that comes late counts for those it stands for (Linux
/// reckons by the time, not by the ticks), as on any machine whose processor
/// was taken away for a while.
const TICK: Duration = Duration::from_millis(20);
/// How often a timer is looked at: one the machine set since for sooner is
/// late by this much at most when the processor halts.
const LOOK: Duration = Duration::from_millis(5);

/// The timer of one processor here, kept by this vmm. KVM lets a machine set
/// its timer without this vmm hearing of it, so the timer is left to KVM but
/// kept from interrupting (its entry in the local APIC is masked): from time
/// to time the processor is stopped for a moment, what it set is read, and the
/// interrupt is sent once it is due.
struct Timer {
    halts: Halts,
    halted: u64,
    /// When the last one was sent.
    sent: std::time::Instant,
    most: Duration,
    per_ms: u64,
}

/// What a look at a timer found.
#[derive(Debug, PartialEq, Eq)]
enum Due {
    Now,
    Later(Duration),
}

/// Whether a timer set to go off at `at` is sent at `now`, on a processor that
/// halted since the last look or not, `since` the last one was sent.
fn due(at: u64, now: u64, halted: bool, since: Duration, most: Duration, per_ms: u64) -> Due {
    if at == 0 {
        return Due::Later(LOOK);
    }
    match at.checked_sub(now) {
        None | Some(0) if halted || since >= most => Due::Now,
        None | Some(0) => Due::Later((most - since).min(LOOK)),
        Some(ahead) => {
            let ahead = Duration::from_micros(ahead.saturating_mul(1000) / per_ms.max(1));
            Due::Later(ahead.clamp(Duration::from_micros(50), LOOK))
        }
    }
}

impl Timer {
    fn new(vcpu: &VcpuFd, most: Duration) -> anyhow::Result<Self> {
        Ok(Self {
            halts: Halts::of(vcpu)?,
            halted: 0,
            sent: std::time::Instant::now(),
            most,
            per_ms: u64::from(vcpu.get_tsc_khz()?),
        })
    }

    /// Looks at the timer, on the processor's own thread, and sends its
    /// interrupt when it is due: when to look again.
    fn look(&mut self, id: usize, vcpu: &VcpuFd, half: &Arc<Half>, offset: u64) -> anyhow::Result<Duration> {
        let halted = self.halts.count();
        let slept = halted != self.halted;
        self.halted = halted;
        let vector = arch::hush_timer(vcpu)?;
        let now = arch::time_here().wrapping_add(offset);
        let at = arch::deadline(vcpu)?;
        match due(at, now, slept, self.sent.elapsed(), self.most, self.per_ms) {
            Due::Later(after) => Ok(after),
            Due::Now => {
                arch::set_deadline(vcpu, 0)?;
                self.sent = std::time::Instant::now();
                half.vm.signal_msi(super::message(vector, id))?;
                Ok(LOOK)
            }
        }
    }
}

/// How often a processor halted, as KVM counts it.
struct Halts {
    counts: std::fs::File,
    at: u64,
}

impl Halts {
    fn of(vcpu: &VcpuFd) -> anyhow::Result<Self> {
        use std::os::fd::{AsRawFd, FromRawFd};
        use std::os::unix::fs::FileExt;
        const GET_STATS: libc::c_ulong = 0xaece;
        // SAFETY: the order takes no argument and answers with a new descriptor.
        let fd = unsafe { libc::ioctl(vcpu.as_raw_fd(), GET_STATS, 0) };
        anyhow::ensure!(fd >= 0, "KVM gives no counts: {}", std::io::Error::last_os_error());
        // SAFETY: the descriptor is new and nothing else owns it.
        let counts = unsafe { std::fs::File::from_raw_fd(fd) };
        // The head: flags, length of a name, how many, and where the names,
        // their descriptions and the counts are (struct kvm_stats_header).
        let mut head = [0; 24];
        counts.read_exact_at(&mut head, 0)?;
        let word = |at: usize| u32::from_le_bytes([head[at], head[at + 1], head[at + 2], head[at + 3]]);
        let (named, many, described, counted) = (word(4), word(8), word(16), word(20));
        let each = 16 + named as usize;
        for one in 0..many as usize {
            let mut description = vec![0; each];
            counts.read_exact_at(&mut description, u64::from(described) + (one * each) as u64)?;
            let name = description[16..].split(|byte| *byte == 0).next().unwrap_or(&[]);
            if name == b"halt_exits" {
                let offset = u32::from_le_bytes([description[8], description[9], description[10], description[11]]);
                return Ok(Self {
                    counts,
                    at: u64::from(counted) + u64::from(offset),
                });
            }
        }
        anyhow::bail!("KVM does not count a processor's halts")
    }

    fn count(&self) -> u64 {
        use std::os::unix::fs::FileExt;
        let mut count = [0; 8];
        match self.counts.read_exact_at(&mut count, self.at) {
            Ok(()) => u64::from_le_bytes(count),
            Err(_) => 0,
        }
    }
}

/// The memory of this half, made in the host module and taken out again.
struct Held {
    control: Control,
    region: RegionName,
    memory: Option<Arc<Memory>>,
}

impl Held {
    fn make(size: u64) -> anyhow::Result<Self> {
        let control = Control::open().context("this worker has no host module")?;
        let name = format!("half-{}-{:x}", std::process::id(), arch::time_here());
        let own = MemoryLayerName::try_from(name.as_str())?;
        let region = control
            .create(Bytes(size), &[], &own)
            .map_err(|error| anyhow::anyhow!("{error:?}"))?
            .map_err(|error| anyhow::anyhow!("{error:?}"))?
            .name;
        let held = MemoryName::try_from(name.as_str())?;
        control
            .map(&region, &held, Bytes(0))?
            .map_err(|error| anyhow::anyhow!("{error:?}"))?;
        let memory = Memory::take(&held)?.map_err(|error| anyhow::anyhow!("{error:?}"))?;
        Ok(Self {
            control,
            region,
            memory: Some(Arc::new(memory)),
        })
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        self.memory = None;
        match self.control.remove(&self.region) {
            Ok(Ok(_)) => {}
            other => tracing::warn!(?other, region = %self.region, "this half's memory stays in the host module"),
        }
    }
}

/// How far ahead of this host's count of time the machine's is: asked of
/// home many times, and taken from the answer that came quickest, in the
/// middle of its way there and back.
fn time(stream: &mut TcpStream) -> anyhow::Result<(u64, u64)> {
    let mut best = (u64::MAX, 0);
    for _ in 0..ASKS_OF_TIME {
        let asked = arch::time_here();
        wire::send(stream, Head::new(Kind::Time), &[])?;
        let head = wire::receive(stream)?;
        let came = arch::time_here();
        anyhow::ensure!(head.kind == Kind::Time, "{:?} for an answer of time", head.kind);
        let way = came.wrapping_sub(asked);
        if way < best.0 {
            best = (way, head.at.wrapping_sub(asked.wrapping_add(way / 2)));
        }
    }
    Ok((best.1, best.0))
}

struct Mapped(#[expect(dead_code, reason = "kept for as long as the machine's slots name it")] MmapRegion);

fn slot(vm: &VmFd, number: usize, region: &MmapRegion, at: u64, flags: u32) -> anyhow::Result<()> {
    // SAFETY: the mapping is kept for as long as the VM is.
    unsafe {
        vm.set_user_memory_region(kvm_userspace_memory_region {
            slot: u32::try_from(number)?,
            flags,
            guest_phys_addr: at,
            memory_size: region.size() as u64,
            userspace_addr: region.as_ptr().addr() as u64,
        })
    }?;
    Ok(())
}

/// Lends this worker's processors to one machine: waits at `listen` for its
/// home, and returns once the machine is whole there again.
pub fn host(listener: &TcpListener, key: &str) -> anyhow::Result<()> {
    let (mut stream, from) = listener.accept()?;
    super::watch(&stream)?;
    stream.set_read_timeout(Some(PATIENCE))?;
    let mut refuse = stream.try_clone()?;
    tracing::info!(%from, "a machine's home is here");
    let hosted = hosted(&mut stream, key);
    if let Err(error) = &hosted {
        let _ = wire::send(&mut refuse, Head::new(Kind::End), format!("{error:#}").as_bytes());
    }
    hosted
}

fn hosted(stream: &mut TcpStream, key: &str) -> anyhow::Result<()> {
    let head = wire::receive(stream)?;
    anyhow::ensure!(head.kind == Kind::Hello, "{:?} for a hello", head.kind);
    let setup = proto::HalvesSetup::decode(wire::body(stream, &head)?.as_slice())?;
    let same = setup.key.len() == key.len()
        && setup
            .key
            .bytes()
            .zip(key.bytes())
            .fold(0, |differ, (a, b)| differ | (a ^ b))
            == 0;
    anyhow::ensure!(same, "the key is another");
    let kvm = Kvm::new().context("cannot open KVM")?;
    let vm = Arc::new(kvm.create_vm()?);
    let held = Held::make(setup.memory)?;
    let memory = held.memory.clone().context("no memory")?;
    // Before anything maps it: no page is here yet.
    memory
        .part(false)
        .context("this worker's host module cannot keep a memory in two halves")?;
    let mut kept = Vec::new();
    let mut map = twins::Map::default();
    let file = Arc::new(memory.file().try_clone()?);
    for (number, stretch) in setup.stretches.iter().enumerate() {
        let region = MmapRegion::from_file(
            FileOffset::from_arc(file.clone(), stretch.offset),
            usize::try_from(stretch.size)?,
        )?;
        slot(&vm, number, &region, stretch.at, 0)?;
        map.0.push(twins::Stretch {
            at: stretch.at,
            size: stretch.size,
            offset: stretch.offset,
            here: region.as_ptr().expose_provenance(),
        });
        kept.push(Mapped(region));
    }
    if setup.assets_bytes > 0 {
        let region = MmapRegion::new(usize::try_from(setup.assets_bytes)?)?;
        // SAFETY: the region is a fresh private mapping of this size that nothing else has yet.
        let into = unsafe { std::slice::from_raw_parts_mut(region.as_ptr(), region.size()) };
        std::io::Read::read_exact(stream, into)?;
        slot(
            &vm,
            setup.stretches.len(),
            &region,
            setup.assets_at,
            kvm_bindings::KVM_MEM_READONLY,
        )?;
        kept.push(Mapped(region));
    }
    let tables: Vec<_> = setup
        .tables
        .iter()
        .map(|table| {
            Ok((
                table.page,
                twins::Table {
                    level: u8::try_from(table.level)?,
                    above: table.above,
                    program: false,
                },
            ))
        })
        .collect::<anyhow::Result<_>>()?;
    let tops = match <[u64; 256]>::try_from(setup.kernel) {
        Ok(kernel) => Some(twins::Tops {
            levels: u8::try_from(setup.levels)?,
            kernel,
        }),
        Err(_) => None,
    };
    vm.set_tss_address(0xfffb_d000)?;
    // The I/O APIC is at home: only the processors' local APICs are KVM's here.
    let mut split = kvm_enable_cap {
        cap: KVM_CAP_SPLIT_IRQCHIP,
        ..Default::default()
    };
    split.args[0] = PINS;
    vm.enable_cap(&split)?;
    let mut present = vec![false; setup.possible as usize];
    let mut vcpus: Vec<(usize, VcpuFd)> = Vec::new();
    for (id, state) in setup.present.iter().zip(&setup.processors) {
        let vcpu = vm.create_vcpu(u64::from(*id))?;
        arch::seat_processor(&vcpu, state).with_context(|| format!("processor {id}"))?;
        *present
            .get_mut(*id as usize)
            .context("a processor past the machine's most")? = true;
        vcpus.push((*id as usize, vcpu));
    }
    let tick = std::env::var("VIRTAX_HALVES_TICK_MS")
        .ok()
        .and_then(|most| most.parse().ok())
        .map_or(TICK, Duration::from_millis);
    let (offset, way) = time(stream)?;
    for (_, vcpu) in &vcpus {
        arch::set_time_offset(vcpu, offset)?;
    }
    if let Some((_, vcpu)) = vcpus.first() {
        let passed = arch::time_here().wrapping_add(offset).wrapping_sub(setup.clock_at);
        let passed = u128::from(passed) * 1_000_000 / u128::from(vcpu.get_tsc_khz()?.max(1));
        vm.set_clock(&kvm_bindings::kvm_clock_data {
            clock: setup.clock + u64::try_from(passed)?,
            ..Default::default()
        })?;
    }
    tracing::info!(way_and_back = way, "the machine's time is known here");
    let (fell, falls) = mpsc::channel::<String>();
    let fell = Mutex::new(fell);
    let half = Arc::new(Half::new(
        Side::Far,
        vm.clone(),
        memory.clone(),
        &present,
        stream.try_clone()?,
        twins::Twins::new(map, tops, tables),
        Box::new(move |why| {
            let _ = crate::vm::bus::lock(&fell).send(why.to_owned());
        }),
    )?);
    for (id, vcpu) in &vcpus {
        standin::stand_in(vcpu, *id)?;
    }
    wire::send(stream, Head::new(Kind::Welcome), &[])?;
    let mut threads = Vec::new();
    for (id, vcpu) in vcpus {
        let half = half.clone();
        let timer = Timer::new(&vcpu, tick)?;
        threads.push(
            std::thread::Builder::new()
                .name(format!("virtax-cpu-{id}"))
                .spawn(move || run(id, vcpu, &half, timer, offset))?,
        );
    }
    half.start(stream.try_clone()?)?;
    let looks = half.clone();
    std::thread::Builder::new()
        .name("virtax-timers".into())
        .spawn(move || looks.look_at_timers())?;
    while !half.is_over() && half.fallen().is_none() {
        let _ = falls.recv_timeout(Duration::from_millis(50));
    }
    for seat in half.seats.iter().flatten() {
        super::nudge(seat);
    }
    for thread in threads {
        while !thread.is_finished() {
            for seat in half.seats.iter().flatten() {
                super::nudge(seat);
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        let _ = thread.join();
    }
    tracing::info!(counts = ?half.counts, "the machine left");
    let why = half.fallen();
    drop((kept, half, memory));
    match why {
        Some(why) => anyhow::bail!("{why}"),
        None => Ok(()),
    }
}

fn run(id: usize, mut vcpu: VcpuFd, half: &Arc<Half>, mut timer: Timer, offset: u64) {
    crate::vm::vcpu::sit(&mut vcpu);
    half.sits(id);
    while !half.is_over() && half.fallen().is_none() {
        half.before_run(id, &mut vcpu);
        let away = half.is_away(id);
        if !away
            && half.time_to_look(id)
            && let Some(looked) = timer
                .look(id, &vcpu, half, offset)
                .inspect_err(|error| half.stops(&format!("the timer of processor {id}: {error:#}")))
                .ok()
        {
            half.look_again(id, looked);
        }
        let why = match vcpu.run() {
            Ok(VcpuExit::IoOut(port, data)) if away => {
                half.said(id, port, data.first().copied().unwrap_or(0));
                continue;
            }
            Ok(VcpuExit::IoOut(port, data)) => {
                half.write(id, true, u64::from(port), data);
                continue;
            }
            Ok(VcpuExit::IoIn(port, data)) => {
                half.read(id, true, u64::from(port), data);
                continue;
            }
            Ok(VcpuExit::MmioWrite(at, data)) => {
                half.write(id, false, at, data);
                continue;
            }
            Ok(VcpuExit::MmioRead(at, data)) => {
                half.read(id, false, at, data);
                continue;
            }
            Ok(VcpuExit::Hlt | VcpuExit::IrqWindowOpen | VcpuExit::Intr) => continue,
            Ok(other) => format!("{other:?}"),
            Err(error) if matches!(error.errno(), libc::EINTR | libc::EAGAIN) => {
                vcpu.set_kvm_immediate_exit(0);
                continue;
            }
            Err(error) => format!("KVM: {error}"),
        };
        let at = vcpu.get_regs().map_or(0, |regs| regs.rip);
        half.stops(&format!(
            "processor {id}{} ended at {at:#x}: {why}",
            if away { "'s stand-in" } else { "" }
        ));
    }
    crate::vm::vcpu::stand_up();
    if let Ok(seat) = half.seat(id) {
        seat.out.store(true, Ordering::Release);
    }
    half.seats[id]
        .iter()
        .for_each(|seat| seat.thread.store(0, Ordering::Release));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_timer_of_a_processor_that_computes_is_put_off() {
        let (now, ms) = (5_000_000_000, 1_000_000);
        let most = Duration::from_millis(20);
        let due = |at, halted, since| due(at, now, halted, Duration::from_millis(since), most, ms);
        assert_eq!(due(now - 1, true, 0), Due::Now, "it slept: it is woken when it asked");
        assert_eq!(due(now - 1, false, 19), Due::Later(Duration::from_millis(1)));
        assert_eq!(due(now - 1, false, 20), Due::Now);
        assert_eq!(due(now + 2 * ms, true, 0), Due::Later(Duration::from_millis(2)));
        assert_eq!(due(now + 900 * ms, true, 0), Due::Later(LOOK), "it may set it again meanwhile");
        assert_eq!(due(0, true, 90), Due::Later(LOOK), "the timer is stopped");
    }
}
