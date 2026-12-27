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

/// The MSR a processor sets its timer by, to the count of time it goes off at.
const DEADLINE: u32 = 0x6e0;
/// A timer set for sooner than this is the kernel's tick, or a wait as short.
const TICK_MOST: Duration = Duration::from_millis(5);

/// How long a processor's tick is put off while it computes. Each tick of a
/// machine's kernel reads what its processors have in common, the time above
/// all, which home writes at every tick of its own: every tick here fetches
/// those pages, and has home fetch them back. A tick that comes late counts
/// for those it stands for (Linux reckons by the time, not by the ticks), as
/// it does on any machine whose processor was taken away for a while.
#[derive(Debug, Clone, Copy)]
struct Tick {
    every: u64,
    most: u64,
}

impl Tick {
    fn new(khz: u32, every: Duration) -> Self {
        let count = |time: Duration| u64::try_from(time.as_micros()).unwrap_or(0) * u64::from(khz) / 1000;
        Self {
            every: count(every),
            most: count(TICK_MOST),
        }
    }

    /// When a timer the machine sets to `asked` at `now` goes off: later, when
    /// the processor has computed since it last set one, and not slept.
    fn set(&self, asked: u64, now: u64, computed: bool) -> u64 {
        match asked.checked_sub(now) {
            Some(ahead) if computed && asked != 0 && ahead < self.most && ahead < self.every => {
                now + self.every
            }
            _ => asked,
        }
    }
}

/// Has every setting of a timer end in this vmm.
fn hear_timers(vm: &VmFd) -> anyhow::Result<()> {
    use kvm_bindings::{
        KVM_CAP_X86_USER_SPACE_MSR, KVM_MSR_EXIT_REASON_FILTER, KVM_MSR_FILTER_WRITE,
        kvm_msr_filter,
    };
    const SET_FILTER: libc::c_ulong = 0x4188_aec6;
    let mut told = kvm_enable_cap {
        cap: KVM_CAP_X86_USER_SPACE_MSR,
        ..Default::default()
    };
    told.args[0] = u64::from(KVM_MSR_EXIT_REASON_FILTER);
    vm.enable_cap(&told)?;
    let mut none = 0u8;
    let mut filter = kvm_msr_filter::default();
    filter.ranges[0].flags = KVM_MSR_FILTER_WRITE;
    filter.ranges[0].base = DEADLINE;
    filter.ranges[0].nmsrs = 1;
    filter.ranges[0].bitmap = &raw mut none;
    const { assert!(size_of::<kvm_msr_filter>() == 0x188) };
    // SAFETY: KVM reads the filter and the one byte its range names, both living through the call.
    let set = unsafe {
        libc::ioctl(
            std::os::fd::AsRawFd::as_raw_fd(vm),
            SET_FILTER,
            &raw const filter,
        )
    };
    anyhow::ensure!(set == 0, "KVM does not say when timers are set: {}", std::io::Error::last_os_error());
    Ok(())
}

/// How long this thread has had a processor of this host.
fn had() -> Duration {
    let mut time = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: the clock is always there, and the time is written into a timespec of this frame.
    unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &raw mut time) };
    Duration::new(time.tv_sec as u64, time.tv_nsec as u32)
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
    stream.set_nodelay(true)?;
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
    let tick = match std::env::var("VIRTAX_HALVES_TICK_MS").map(|every| every.parse::<u64>()) {
        Ok(Ok(0)) => None,
        Ok(Ok(every)) => Some(Duration::from_millis(every)),
        _ => Some(Duration::from_millis(10)),
    };
    if tick.is_some() {
        hear_timers(&vm)?;
    }
    let (offset, way) = time(stream)?;
    for (_, vcpu) in &vcpus {
        arch::set_time_offset(vcpu, offset)?;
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
        let tick = match tick {
            Some(every) => Some(Tick::new(vcpu.get_tsc_khz()?, every)),
            None => None,
        };
        threads.push(
            std::thread::Builder::new()
                .name(format!("virtax-cpu-{id}"))
                .spawn(move || run(id, vcpu, &half, tick, offset))?,
        );
    }
    half.start(stream.try_clone()?)?;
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

fn run(id: usize, mut vcpu: VcpuFd, half: &Half, tick: Option<Tick>, offset: u64) {
    let mut last = (std::time::Instant::now(), had());
    crate::vm::vcpu::sit(&mut vcpu);
    half.sits(id);
    while !half.is_over() && half.fallen().is_none() {
        half.before_run(id, &vcpu);
        let away = half.is_away(id);
        let why = match vcpu.run() {
            Ok(VcpuExit::X86Wrmsr(set)) if set.index == DEADLINE => {
                *set.error = 0;
                let asked = set.data;
                let now = (std::time::Instant::now(), had());
                let (passed, computed) = (now.0 - last.0, now.1 - last.1);
                last = now;
                let at = match tick {
                    Some(tick) => tick.set(
                        asked,
                        arch::time_here().wrapping_add(offset),
                        // The rest it waited for pages, or it slept: a
                        // processor that sleeps from tick to tick runs less.
                        computed * 10 > passed * 3,
                    ),
                    None => asked,
                };
                match arch::set_deadline(&vcpu, at) {
                    Ok(()) => continue,
                    Err(error) => format!("{error:#}"),
                }
            }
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
    half.seats[id]
        .iter()
        .for_each(|seat| seat.thread.store(0, Ordering::Release));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_tick_of_a_processor_that_computes_is_put_off() {
        let tick = Tick::new(1_000_000, Duration::from_millis(10));
        let now = 5_000_000_000;
        let after = |ms: u64| now + ms * 1_000_000;
        assert_eq!(tick.set(after(1), now, true), after(10));
        assert_eq!(tick.set(after(1), now, false), after(1), "it slept meanwhile");
        assert_eq!(tick.set(after(7), now, true), after(7), "no tick");
        assert_eq!(tick.set(0, now, true), 0, "the timer is stopped");
        assert_eq!(tick.set(now - 5, now, true), now - 5, "it is due already");
    }
}
