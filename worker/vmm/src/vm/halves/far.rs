//! The half of a machine on the worker that lends it processors: no devices
//! and no boot, only the machine's memory, its processors and their
//! stand-ins. What its processors ask of devices is asked at home.

use std::io::Read;
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::Context;
use kvm_bindings::{KVM_CAP_SPLIT_IRQCHIP, kvm_enable_cap, kvm_userspace_memory_region};
use kvm_ioctls::{Kvm, VcpuExit, VcpuFd, VmFd};
use prost::Message;
use virtax_host_module::{Control, Memory, MemoryLayerName, MemoryName, RegionName};
use virtax_machine::Bytes;
use vm_memory::FileOffset;
use vm_memory::mmap::MmapRegion;

use super::wire::{self, Head, Kind};
use super::{Begun, Half, PATIENCE, Side, clock, standin, twins};
use crate::proto;
use crate::vm::arch;

const PINS: u64 = 24;
/// How often the far half asks what time it is at home: the quickest answer
/// is the one it goes by.
const ASKS_OF_TIME: u32 = 400;

/// What a region of the host module with such a half in it is named by, before
/// the vmm that made it.
const NAMED: &str = "half-";

/// The memory of this half, made in the host module and taken out again.
pub(super) struct Held {
    control: Control,
    region: RegionName,
    pub(super) memory: Option<Arc<Memory>>,
}

impl Held {
    pub(super) fn make(size: u64) -> anyhow::Result<Self> {
        let control = Control::open().context("this worker has no host module")?;
        clear_left(&control);
        let name = format!("{NAMED}{}-{:x}", std::process::id(), arch::time_here());
        let own = MemoryLayerName::try_from(name.as_str())?;
        let region = control
            .create(Bytes(size), &[], &own)
            .map_err(|error| anyhow::anyhow!("{error:?}"))?
            .map_err(|error| anyhow::anyhow!("{error:?}"))?
            .name;
        let mut made = Self {
            control,
            region,
            memory: None,
        };
        let held = MemoryName::try_from(name.as_str())?;
        made.control
            .map(&made.region, &held, Bytes(0))?
            .map_err(|error| anyhow::anyhow!("{error:?}"))?;
        let memory = Memory::take(&held)?.map_err(|error| anyhow::anyhow!("{error:?}"))?;
        made.memory = Some(Arc::new(memory));
        Ok(made)
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        self.memory = None;
        match self.control.remove(&self.region) {
            Ok(Ok(_)) => {}
            other => {
                tracing::warn!(?other, region = %self.region, "this half's memory stays in the host module")
            }
        }
    }
}

/// The vmm that made the half in a region of this name, when it is one's.
fn made_by(name: &str) -> Option<u32> {
    name.strip_prefix(NAMED)?.split('-').next()?.parse().ok()
}

/// Takes out the halves of vmms that ended with no time to do it themselves,
/// killed, before this one makes its own.
fn clear_left(control: &Control) {
    let listed = match control.regions() {
        Ok(listed) => listed.unwrap_or_default(),
        Err(error) => {
            tracing::warn!(%error, "it is not known what halves were left here");
            return;
        }
    };
    for region in listed.iter().map(|listed| &listed.region) {
        let Some(vmm) = made_by(&region.to_string()) else {
            continue;
        };
        if std::path::Path::new(&format!("/proc/{vmm}")).exists() {
            continue;
        }
        let taken = control.remove(region);
        tracing::info!(%region, ?taken, "the half of a machine that a vmm left as it was killed");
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
        anyhow::ensure!(
            head.kind == Kind::Time,
            "{:?} for an answer of time",
            head.kind
        );
        let way = came.wrapping_sub(asked);
        if way < best.0 {
            best = (way, head.at.wrapping_sub(asked.wrapping_add(way / 2)));
        }
    }
    Ok((best.1, best.0))
}

struct Mapped(
    #[expect(dead_code, reason = "kept for as long as the machine's slots name it")] MmapRegion,
);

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

/// The most assets a machine is shown: they are copied here whole.
const MOST_ASSETS: u64 = 1 << 30;
/// How long a machine's home may take to come once it was told where to.
const COMES_WITHIN: Duration = Duration::from_secs(30);
/// How long one that came may take to show the key.
const SAYS_WITHIN: Duration = Duration::from_secs(1);

/// Who may have the other half of its machine here, and with how much memory.
pub struct Guest {
    pub key: String,
    pub memory: u64,
}

/// Lends this worker's processors to one machine: waits at `listener` for its
/// home, and returns once the machine is whole there again. One that shows
/// another key is sent away, and the machine's own is waited for still.
pub fn lend(listener: &TcpListener, guest: &Guest) -> anyhow::Result<()> {
    listener.set_nonblocking(true)?;
    let until = Instant::now() + COMES_WITHIN;
    loop {
        anyhow::ensure!(
            Instant::now() < until,
            "the machine's home did not come within {COMES_WITHIN:?}"
        );
        let (mut stream, from) = match listener.accept() {
            Ok(came) => came,
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(2));
                continue;
            }
            Err(error) => return Err(error.into()),
        };
        stream.set_nonblocking(false)?;
        super::watch(&stream)?;
        let setup = match introduced(&mut stream, guest) {
            Ok(setup) => setup,
            Err(error) => {
                tracing::warn!(%from, "sent away: {error:#}");
                let _ = wire::send(&mut stream, Head::new(Kind::End), b"it is not let in here");
                continue;
            }
        };
        tracing::info!(%from, "a machine's home is here");
        let mut refuse = stream.try_clone()?;
        let hosted = hosted(&mut stream, setup);
        if let Err(error) = &hosted {
            let _ = wire::send(
                &mut refuse,
                Head::new(Kind::End),
                format!("{error:#}").as_bytes(),
            );
        }
        return hosted;
    }
}

/// Reads who comes, and what its machine is made of once it has shown the key.
/// Who has none is not listened to for long, nor for much.
fn introduced(stream: &mut TcpStream, guest: &Guest) -> anyhow::Result<proto::HalvesSetup> {
    let mut hello = vec![0; wire::HEAD + guest.key.len()];
    let (mut heard, until) = (0, Instant::now() + SAYS_WITHIN);
    while let Some(rest) = hello.get_mut(heard..).filter(|rest| !rest.is_empty()) {
        let left = until.saturating_duration_since(Instant::now());
        anyhow::ensure!(!left.is_zero(), "it says nothing");
        stream.set_read_timeout(Some(left))?;
        match stream.read(rest)? {
            0 => anyhow::bail!("it left"),
            more => heard += more,
        }
    }
    let (head, shown) = hello.split_first_chunk().context("no hello")?;
    let head = Head::decode(head)?;
    let same = shown
        .iter()
        .zip(guest.key.as_bytes())
        .fold(0, |differ, (shown, key)| differ | (shown ^ key))
        == 0;
    anyhow::ensure!(
        head.kind == Kind::Hello && head.bytes as usize == shown.len() && same,
        "it shows another key"
    );
    stream.set_read_timeout(Some(PATIENCE))?;
    let head = wire::receive(stream)?;
    anyhow::ensure!(head.kind == Kind::Machine, "{:?} for a machine", head.kind);
    let setup = proto::HalvesSetup::decode(wire::body(stream, &head)?.as_slice())?;
    fits(&setup, guest.memory)?;
    Ok(setup)
}

/// Whether what a home says of its machine holds together, before anything is
/// made of it here: every stretch and table inside the memory agreed on, and
/// every processor one that the machine can have.
fn fits(setup: &proto::HalvesSetup, memory: u64) -> anyhow::Result<()> {
    const PAGE: u64 = wire::PAGE as u64;
    anyhow::ensure!(
        setup.memory > 0 && setup.memory <= memory && setup.memory.is_multiple_of(PAGE),
        "a machine of {} bytes, where {memory} were agreed on",
        setup.memory
    );
    anyhow::ensure!(!setup.stretches.is_empty(), "a machine with no memory");
    let mut spans = Vec::new();
    for stretch in &setup.stretches {
        let ends = |from: u64| from.checked_add(stretch.size);
        anyhow::ensure!(
            stretch.size > 0
                && [stretch.at, stretch.size, stretch.offset]
                    .iter()
                    .all(|bytes| bytes.is_multiple_of(PAGE))
                && ends(stretch.offset).is_some_and(|end| end <= setup.memory)
                && ends(stretch.at).is_some_and(|end| end < 1 << 52),
            "a stretch of memory outside of the machine's"
        );
        spans.push((stretch.at, stretch.size));
    }
    if setup.assets_bytes > 0 {
        anyhow::ensure!(
            setup.assets_bytes <= MOST_ASSETS
                && setup.assets_at.is_multiple_of(PAGE)
                && setup.assets_bytes.is_multiple_of(PAGE)
                && setup.assets_at < 1 << 52,
            "assets of {} bytes",
            setup.assets_bytes
        );
        spans.push((setup.assets_at, setup.assets_bytes));
    }
    spans.push(standin::SPAN);
    spans.sort_unstable();
    anyhow::ensure!(
        spans
            .windows(2)
            .all(|pair| matches!(pair, [(at, size), (next, _)] if at + size <= *next)),
        "stretches of memory one over another"
    );
    anyhow::ensure!(
        (1..=255).contains(&setup.possible)
            && !setup.present.is_empty()
            && setup.present.len() == setup.processors.len()
            && setup.present.iter().all(|id| *id < setup.possible)
            && setup
                .present
                .windows(2)
                .all(|pair| matches!(pair, [one, next] if one < next)),
        "processors that no machine has"
    );
    anyhow::ensure!(
        matches!(setup.levels, 4 | 5)
            && setup
                .tables
                .iter()
                .all(|table| table.page < setup.memory / PAGE
                    && table.above.is_none_or(|above| above < setup.memory / PAGE)
                    && (1..setup.levels).contains(&table.level)),
        "tables outside of the machine's memory"
    );
    Ok(())
}

fn hosted(stream: &mut TcpStream, setup: proto::HalvesSetup) -> anyhow::Result<()> {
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
    let (offset, way) = time(stream)?;
    for (_, vcpu) in &vcpus {
        arch::set_time_offset(vcpu, offset)?;
    }
    tracing::info!(way_and_back = way, "the machine's time is known here");
    let (fell, falls) = mpsc::channel::<String>();
    let fell = Mutex::new(fell);
    let begun = Begun {
        side: Side::Far,
        vm: vm.clone(),
        memory: memory.clone(),
        present: &present,
        ways: vec![(
            stream.try_clone()?,
            twins::Twins::new(map.clone(), tops, tables),
        )],
        map,
        time_offset: offset,
    };
    let fallen = Box::new(move |why: &str| {
        let _ = crate::vm::bus::lock(&fell).send(why.to_owned());
    });
    let half = Arc::new(Half::new(begun, fallen)?);
    for (id, vcpu) in &vcpus {
        arch::see_breakpoints(vcpu, true)?;
        standin::stand_in(vcpu, *id)?;
    }
    wire::send(stream, Head::new(Kind::Welcome), &[])?;
    let per_us = match vcpus.first() {
        Some((_, vcpu)) => u64::from(vcpu.get_tsc_khz()?) / 1000,
        None => 1,
    };
    let mut threads = Vec::new();
    for (id, vcpu) in vcpus {
        let half = half.clone();
        let timer = clock::Timer::new(&vcpu)?;
        half.has_halts(id, &vcpu)?;
        threads.push(
            std::thread::Builder::new()
                .name(format!("virtax-cpu-{id}"))
                .spawn(move || run(id, vcpu, &half, timer))?,
        );
    }
    half.start(vec![stream.try_clone()?])?;
    half.runs("virtax-ticks", move |half| half.keep_time(per_us))?;
    while !half.is_over() && half.fallen().is_none() {
        let _ = falls.recv_timeout(Duration::from_millis(50));
    }
    for seat in half.seats.iter().flatten() {
        seat.nudge();
    }
    for thread in threads {
        while !thread.is_finished() {
            for seat in half.seats.iter().flatten() {
                seat.nudge();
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

fn run(id: usize, mut vcpu: VcpuFd, half: &Arc<Half>, mut timer: clock::Timer) {
    crate::vm::vcpu::sit(&mut vcpu);
    half.sits(id);
    // Every processor is home still, and this its stand-in's thread.
    super::goes_first();
    while !half.is_done() {
        half.before_run(id, &mut vcpu);
        if let Err(error) = half.keep_clock(id, &vcpu, &mut timer) {
            half.stops(&format!("the time of processor {id}: {error:#}"));
        }
        let away = half.is_away(id);
        half.goes_in(id);
        half.looks_again(id, &vcpu);
        let ran = vcpu.run();
        half.comes_out(id);
        let why = match ran {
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
            Ok(VcpuExit::Debug(met)) => match half.meets_breakpoint(id, &vcpu, met.pc) {
                Ok(()) => continue,
                Err(error) => format!("a breakpoint: {error:#}"),
            },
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
    half.stands_up(id);
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use super::*;

    const MEMORY: u64 = 1 << 30;

    fn setup() -> proto::HalvesSetup {
        proto::HalvesSetup {
            memory: MEMORY,
            stretches: vec![proto::HalvesStretch {
                at: 0,
                size: MEMORY,
                offset: 0,
            }],
            present: vec![0, 1, 3],
            possible: 8,
            processors: vec![Default::default(); 3],
            assets_at: 0x1_0000_0000,
            assets_bytes: 4096,
            levels: 4,
            tables: vec![proto::HalvesTable {
                page: 7,
                level: 3,
                above: None,
            }],
            ..Default::default()
        }
    }

    #[test]
    fn a_machine_that_holds_together_is_taken_in_and_nothing_else() {
        assert!(fits(&setup(), MEMORY).is_ok());
        type Spoil = fn(&mut proto::HalvesSetup);
        let spoil: [(&str, Spoil); 14] = [
            ("more memory than agreed", |setup| setup.memory *= 2),
            ("no memory", |setup| setup.stretches.clear()),
            ("past the memory's end", |setup| {
                setup.stretches[0].offset = 4096
            }),
            ("past every address", |setup| {
                setup.stretches[0].at = u64::MAX - 4095
            }),
            ("no whole page", |setup| setup.stretches[0].at = 100),
            ("over the assets", |setup| setup.assets_at = 4096),
            ("over the stand-ins", |setup| setup.assets_at = 0xfd00_0000),
            ("endless assets", |setup| {
                setup.assets_bytes = u64::MAX - 4095
            }),
            ("a processor less", |setup| {
                setup.processors.pop();
            }),
            ("a processor twice", |setup| setup.present[1] = 0),
            ("a processor too many", |setup| setup.present[2] = 8),
            ("more than any machine has", |setup| setup.possible = 300),
            ("a table outside", |setup| {
                setup.tables[0].page = MEMORY / 4096
            }),
            ("a table of no level", |setup| setup.tables[0].level = 4),
        ];
        for (what, spoil) in spoil {
            let mut setup = setup();
            spoil(&mut setup);
            assert!(fits(&setup, MEMORY).is_err(), "{what} is taken in");
        }
    }

    /// Whoever comes first and is not the machine's home does not take its
    /// place, nor learn why.
    #[test]
    fn one_with_another_key_is_sent_away_and_the_next_is_still_heard() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
        let at = listener.local_addr().expect("an address");
        let guest = Guest {
            key: "k".repeat(64),
            memory: MEMORY,
        };
        let waits = std::thread::spawn(move || lend(&listener, &guest));
        let says = |key: &str, memory: u64| {
            let mut stream = TcpStream::connect(at).expect("a connection");
            let said = proto::HalvesSetup { memory, ..setup() };
            let mut hello = Vec::new();
            wire::put(&mut hello, Head::new(Kind::Hello), key.as_bytes());
            wire::put(&mut hello, Head::new(Kind::Machine), &said.encode_to_vec());
            stream.write_all(&hello).expect("said");
            let head = wire::receive(&mut stream).expect("an answer");
            assert_eq!(head.kind, Kind::End);
            wire::body(&mut stream, &head).expect("why")
        };
        assert_eq!(says(&"x".repeat(64), MEMORY), b"it is not let in here");
        assert_eq!(says("", MEMORY), b"it is not let in here");
        assert_eq!(says(&"k".repeat(64), MEMORY * 4), b"it is not let in here");
        // One that says nothing does not keep the others waiting.
        let silent = TcpStream::connect(at).expect("a connection");
        let since = Instant::now();
        assert_eq!(says(&"x".repeat(64), MEMORY), b"it is not let in here");
        assert!(since.elapsed() < SAYS_WITHIN * 2);
        drop(silent);
        assert!(!waits.is_finished());
    }

    #[test]
    fn a_half_left_behind_is_known_by_its_vmm() {
        assert_eq!(made_by("half-4711-9ab"), Some(4711));
        assert_eq!(made_by("mch_half-4711"), None);
        assert_eq!(made_by("half-x-1"), None);
    }
}
