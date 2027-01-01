//! The half of a machine on the worker that lends it processors: no devices
//! and no boot, only the machine's memory, its processors and their
//! stand-ins. What its processors ask of devices is asked at home.

use std::io::Read;
use std::net::TcpListener;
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

use super::rooms::Rooms;
use super::sealed::{self, Sealed};
use super::wire::{self, Head, Kind};
use super::{Begun, Half, PATIENCE, Side, Way, clock, kept, memory, standin, twins};
use crate::proto;
use crate::vm::arch;

const PINS: u64 = 24;
const PAGE: u64 = wire::PAGE as u64;
/// What each of the two connections of a half is for: with one the machine's
/// pages and all that has to come in one order with them, with the other what
/// time it is at home, which is to wait for nothing.
pub(super) const PAGES: &str = "pages";
pub(super) const TIME: &str = "time";
/// And the line on which a far half asks for pages.
pub(super) const ASKS: &str = "asks";

/// What the layer of a region of the host module with such a half in it is named
/// by, before the vmm that made it.
const NAMED: &str = "half-";

/// How long the threads of a half are given to let go of its memory.
const LET_GO_WITHIN: Duration = Duration::from_secs(2);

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

impl Held {
    /// What tells of this memory which pages were written, for lots.
    pub(super) fn keeper(&self, vcpus: Vec<Option<VcpuFd>>) -> anyhow::Result<kept::Keeper> {
        let size = self.memory.as_ref().context("no memory")?.size();
        let memory = (self.region.clone(), size);
        Ok(kept::Keeper::new(Control::open()?, memory, vcpus))
    }
}

#[cfg(test)]
impl Held {
    /// How many pages the host module has of it.
    pub(super) fn pages(&self) -> anyhow::Result<u64> {
        let listed = self.control.regions()?.unwrap_or_default();
        let own = listed.iter().find(|listed| listed.region == self.region);
        Ok(own.map_or(0, |own| own.held.0 / PAGE))
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        self.memory = None;
        // The half's threads let go of it as they end, one after another.
        let since = Instant::now();
        loop {
            match self.control.remove(&self.region) {
                Ok(Ok(_)) => return,
                Ok(Err(_)) if since.elapsed() < LET_GO_WITHIN => {
                    std::thread::sleep(Duration::from_millis(2));
                }
                other => {
                    tracing::warn!(?other, region = %self.region, "this half's memory stays in the host module");
                    return;
                }
            }
        }
    }
}

#[cfg(test)]
impl Held {
    /// A memory as one that was laid over an older one: page `at` has 7s below, and
    /// zeros laid over them by the host module's own write.
    pub(super) fn make_over(size: u64, at: u64, zeros: bool) -> anyhow::Result<Self> {
        let control = Control::open().context("this worker has no host module")?;
        let now = arch::time_here();
        let below = MemoryLayerName::try_from(format!("older-{now:x}").as_str())?;
        let name = format!("{NAMED}{}-{now:x}", std::process::id());
        let own = MemoryLayerName::try_from(name.as_str())?;
        let region = control
            .create(Bytes(size), &[], &below)
            .map_err(|error| anyhow::anyhow!("{error:?}"))?
            .map_err(|error| anyhow::anyhow!("{error:?}"))?
            .name;
        control
            .write(&region, Bytes(at * PAGE), &[7; wire::PAGE])?
            .map_err(|error| anyhow::anyhow!("{error:?}"))?;
        control
            .freeze(&region, &own)?
            .map_err(|error| anyhow::anyhow!("{error:?}"))?;
        if zeros {
            control
                .write_zeros(
                    &region,
                    virtax_host_module::Pages {
                        from: Bytes(at * PAGE),
                        size: Bytes(PAGE),
                    },
                )?
                .map_err(|error| anyhow::anyhow!("{error:?}"))?;
        }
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

/// The vmm that made the half in a region of this name, when it is one's.
fn made_by(name: &str) -> Option<u32> {
    name.strip_prefix(NAMED)?.split('-').next()?.parse().ok()
}

/// Whether a process of this number is there, of whomever it is: a vmm in its jail sees no other in `/proc`, and may
/// signal none, but is told which of the two is why.
pub(super) fn is_there(process: u32) -> bool {
    let Ok(process) = i32::try_from(process) else {
        return false;
    };
    // SAFETY: signal 0 is none: it only says whether another would come there.
    let none = unsafe { libc::kill(process, 0) } != 0;
    !(none && std::io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH))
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
    for listed in &listed {
        // The module names each region itself: what the vmm named is its layer.
        let Some(vmm) = made_by(&listed.own.to_string()) else {
            continue;
        };
        if is_there(vmm) {
            continue;
        }
        let taken = control.remove(&listed.region);
        tracing::info!(region = %listed.region, ?taken, "the half of a machine that a vmm left as it was killed");
    }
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
/// How many may be here that have said nothing yet: the first of more goes.
const MOST_SILENT: usize = 256;

/// Who may have the other half of its machine here, and with how much memory.
pub struct Guest {
    pub key: String,
    pub memory: u64,
    /// How much of it may be here at a time: 0 for all of it.
    pub room: u64,
}

/// Those that came and were not let in yet, with when they came.
type Silent = std::collections::VecDeque<(std::net::TcpStream, std::net::SocketAddr, Instant)>;

/// The connection for `what` of the one that has the key: whoever comes and has
/// another is sent away, and the machine's own is waited for still. Each is greeted
/// on a thread of its own, for as long as one may take for that: whoever begins to
/// speak and says no more keeps nobody waiting either.
fn comes(
    listener: &TcpListener,
    guest: &Guest,
    what: &str,
    until: Instant,
    silent: &mut Silent,
) -> anyhow::Result<Sealed> {
    // Whoever came and has said nothing yet keeps none of the others waiting. And home comes
    // with its next connection as soon as it was answered on this one, which can be before
    // this is heard of here: that one waits for its turn, and is not sent away.
    for (.., since) in silent.iter_mut() {
        *since = Instant::now();
    }
    let (is_met, met) = std::sync::mpsc::channel::<(_, anyhow::Result<Sealed>)>();
    let mut greeted = 0;
    loop {
        while let Ok((from, line)) = met.try_recv() {
            greeted -= 1;
            match line {
                Ok(line) => {
                    line.stream().set_read_timeout(Some(PATIENCE))?;
                    tracing::info!(%from, what, "a machine's home is here");
                    return Ok(line);
                }
                Err(error) => tracing::warn!(%from, "sent away: {error:#}"),
            }
        }
        anyhow::ensure!(
            Instant::now() < until,
            "the machine's home did not come within {COMES_WITHIN:?}"
        );
        match listener.accept() {
            Ok((stream, from)) => {
                stream.set_nonblocking(true)?;
                silent.push_back((stream, from, Instant::now()));
                if silent.len() > MOST_SILENT {
                    silent.pop_front();
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {}
            Err(error) => return Err(error.into()),
        }
        silent.retain(|(_, _, since)| since.elapsed() < SAYS_WITHIN);
        // Who has not the key is told from the machine's home by the first word, and takes
        // no thread: however many of them come, home finds its place.
        let says = |stream: &std::net::TcpStream| {
            let mut said = [0; sealed::GREETS];
            let all = stream
                .peek(&mut said)
                .is_ok_and(|said| said == sealed::GREETS);
            let greets = |what: &str| sealed::is_greeting(&said, guest.key.as_bytes(), what);
            if all && !greets(what) && [TIME, ASKS].into_iter().any(greets) {
                return None;
            }
            all.then(|| greets(what))
        };
        silent.retain(|(stream, ..)| says(stream) != Some(false));
        let speaks = silent
            .iter()
            .position(|(stream, ..)| says(stream) == Some(true))
            .filter(|_| greeted < MOST_SILENT);
        let Some((stream, from, _)) = speaks.and_then(|at| silent.remove(at)) else {
            std::thread::sleep(Duration::from_millis(2));
            continue;
        };
        stream.set_nonblocking(false)?;
        super::watch(&stream)?;
        let says_until = Instant::now() + SAYS_WITHIN;
        let (key, what, is_met) = (guest.key.clone(), what.to_owned(), is_met.clone());
        std::thread::Builder::new()
            .name("virtax-greets".into())
            .spawn(move || {
                let line = Sealed::greeted(stream, key.as_bytes(), &what, says_until);
                let _ = is_met.send((from, line));
            })?;
        greeted += 1;
    }
}

/// Lends this worker's processors to one machine: waits at `listener` for its
/// home, and returns once the machine is whole there again.
pub fn lend(listener: &TcpListener, guest: &Guest) -> anyhow::Result<()> {
    listener.set_nonblocking(true)?;
    let until = Instant::now() + COMES_WITHIN;
    let mut silent = Silent::new();
    let mut line = comes(listener, guest, PAGES, until, &mut silent)?;
    let made = introduced(&mut line, guest).and_then(|setup| {
        let assets = assets(&mut line, &setup)?;
        let time = comes(listener, guest, TIME, until, &mut silent)?;
        let asks = comes(listener, guest, ASKS, until, &mut silent)?;
        make(setup, assets, time, asks)
    });
    // Whoever else came is kept no longer: the machine may be here for days.
    drop(silent);
    match made {
        Ok(made) => made.runs(line),
        Err(error) => {
            // Home says why the machine is not on this worker.
            let _ = wire::send(
                &mut line,
                Head::new(Kind::End),
                format!("{error:#}").as_bytes(),
            );
            Err(error)
        }
    }
}

/// Reads what the machine is made of.
fn introduced(line: &mut Sealed, guest: &Guest) -> anyhow::Result<proto::HalvesSetup> {
    let head = wire::receive(line)?;
    anyhow::ensure!(head.kind == Kind::Machine, "{:?} for a machine", head.kind);
    head.is_understood()?;
    let setup = proto::HalvesSetup::decode(wire::body(line, &head)?.as_slice())?;
    fits(&setup, guest.memory)?;
    if guest.room > 0 {
        let here = setup.house.as_ref().map_or(setup.memory, |house| {
            house.bytes.saturating_add(house.others)
        });
        anyhow::ensure!(
            here <= guest.room,
            "{here} bytes of the machine are to be here, where {} were agreed on",
            guest.room
        );
    }
    Ok(setup)
}

/// The assets the machine is shown, which come after what it is made of.
fn assets(line: &mut Sealed, setup: &proto::HalvesSetup) -> anyhow::Result<Option<MmapRegion>> {
    if setup.assets_bytes == 0 {
        return Ok(None);
    }
    let region = MmapRegion::new(usize::try_from(setup.assets_bytes)?)?;
    // SAFETY: the region is a fresh private mapping of this size that nothing else has yet.
    let into = unsafe { std::slice::from_raw_parts_mut(region.as_ptr(), region.size()) };
    line.read_exact(into)?;
    Ok(Some(region))
}

/// Whether what a home says of its machine holds together, before anything is
/// made of it here: every stretch and table inside the memory agreed on, and
/// every processor one that the machine can have.
fn fits(setup: &proto::HalvesSetup, memory: u64) -> anyhow::Result<()> {
    anyhow::ensure!(
        setup.memory > 0 && setup.memory <= memory && setup.memory.is_multiple_of(PAGE),
        "a machine of {} bytes, where {memory} were agreed on",
        setup.memory
    );
    anyhow::ensure!(!setup.stretches.is_empty(), "a machine with no memory");
    if let Some(house) = &setup.house {
        let end = house.from.checked_add(house.bytes);
        anyhow::ensure!(
            house.bytes > 0
                && house.from.is_multiple_of(PAGE)
                && house.bytes.is_multiple_of(PAGE)
                && end.is_some_and(|end| end <= setup.memory),
            "a house outside of the machine's memory"
        );
    }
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

/// A machine made here of what its home says of it, with no page of its memory
/// and no processor yet.
struct Made {
    vm: Arc<VmFd>,
    held: Held,
    memory: Arc<Memory>,
    kept: Vec<Mapped>,
    map: twins::Map,
    twins: twins::Twins,
    present: Vec<bool>,
    vcpus: Vec<(usize, VcpuFd)>,
    time: clock::Asks,
    offset: u64,
    rooms: Option<Rooms>,
    /// Maps what comes before it is touched ([`super::sight`]).
    helper: Option<VcpuFd>,
    asks: Sealed,
}

fn make(
    setup: proto::HalvesSetup,
    assets: Option<MmapRegion>,
    time: Sealed,
    asks: Sealed,
) -> anyhow::Result<Made> {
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
    if let Some(region) = assets {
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
    let half = |entries: &[u64]| <[u64; twins::ENTRIES / 2]>::try_from(entries).ok();
    let (first, second) = setup
        .kernel
        .split_at(setup.kernel.len().min(twins::ENTRIES / 2));
    let tops = match half(first) {
        Some(kernel) => Some(twins::Tops {
            levels: u8::try_from(setup.levels)?,
            kernel,
            second: half(second),
        }),
        None => None,
    };
    vm.set_tss_address(0xfffb_d000)?;
    // The I/O APIC is at home: only the processors' local APICs are KVM's here.
    let mut split = kvm_enable_cap {
        cap: KVM_CAP_SPLIT_IRQCHIP,
        ..Default::default()
    };
    split.args[0] = PINS;
    vm.enable_cap(&split)?;
    if let Some(first) = setup.processors.first() {
        arch::counts_as_here(&vm, first)?;
    }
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
    // One more, that the machine is never told of: it counts time as the others do.
    let helper = vcpus
        .first()
        .filter(|_| crate::vm::refill::possible(&vm))
        .and_then(|(_, first)| {
            let helper = vm.create_vcpu(u64::from(setup.possible)).ok()?;
            match arch::follow(&helper, first) {
                Ok(()) => Some(helper),
                Err(error) => {
                    tracing::info!("what comes here is mapped as it is touched: {error:#}");
                    None
                }
            }
        });
    let mut time = clock::Asks::new(time);
    let (offset, way) = time.first()?;
    for (_, vcpu) in &vcpus {
        arch::set_time_offset(vcpu, offset)?;
    }
    if let Some(helper) = &helper {
        arch::set_time_offset(helper, offset)?;
    }
    tracing::info!(way_and_back = way, "the machine's time is known here");
    Ok(Made {
        helper,
        asks,
        vm,
        held,
        memory,
        kept,
        twins: twins::Twins::new(map.clone(), tops, tables, 1),
        map,
        present,
        vcpus,
        time,
        offset,
        rooms: setup.house.map(|house| Rooms {
            own: house.from / PAGE..(house.from + house.bytes) / PAGE,
            theirs: Vec::new(),
            others: usize::try_from(house.others / PAGE).unwrap_or(usize::MAX),
            whole: house.whole,
            kept: house.whole || house.kept,
        }),
    })
}

/// A lot is put together in some megabytes, up to a hundred times in a second. The allocator
/// would have them of the kernel anew each time, page by page, and give them back.
fn keeps_its_buffers() {
    #[cfg(target_env = "gnu")]
    for (what, bytes) in [
        (libc::M_MMAP_THRESHOLD, 32 << 20),
        (libc::M_TRIM_THRESHOLD, 256 << 20),
    ] {
        // SAFETY: it sets a number of the allocator's, under its own lock.
        unsafe { libc::mallopt(what, bytes) };
    }
}

impl Made {
    /// Has the machine's processors come and go until it is whole at home.
    fn runs(self, line: Sealed) -> anyhow::Result<()> {
        let Self {
            vm,
            held,
            memory,
            kept,
            map,
            twins,
            present,
            vcpus,
            time,
            offset,
            rooms,
            helper,
            asks,
        } = self;
        let (fell, falls) = mpsc::channel::<String>();
        let fell = Mutex::new(fell);
        let stream = line.stream().try_clone()?;
        let (seals, heard) = line.parts();
        let mut home = Way::new(stream, seals);
        let stream = asks.stream().try_clone()?;
        home.asks = Some(super::talk::Asks::new(stream, asks.parts().0));
        let begun = Begun {
            side: Side::Far,
            vm: vm.clone(),
            memory: memory.clone(),
            present: &present,
            ways: vec![home],
            twins,
            map,
            mapped: Box::new(kept),
            time_offset: offset,
            rooms,
            disk: None,
            is_larger: false,
        };
        let fallen = Box::new(move |why: &str| {
            let _ = crate::vm::bus::lock(&fell).send(why.to_owned());
        });
        let half = Arc::new(Half::new(begun, fallen)?);
        if let Some(helper) = helper {
            half.maps_with(helper);
        }
        let mut again: Vec<Option<VcpuFd>> = present.iter().map(|_| None).collect();
        for (id, vcpu) in &vcpus {
            arch::see_breakpoints(vcpu, true)?;
            standin::stand_in(vcpu, *id)?;
            if let Some(again) = again.get_mut(*id) {
                *again = Some(once_more(&vm, vcpu)?);
            }
        }
        let welcome = Head {
            more: if half.is_kept() { wire::KEEPS } else { 0 },
            ..Head::first(Kind::Welcome)
        };
        half.say(memory::HOME, welcome, &[]);
        keeps_its_buffers();
        if half.is_kept() {
            let _ = half.keeper.set(held.keeper(again)?);
            half.line.lock().is_kept = true;
            match Kvm::new()
                .context("KVM")
                .and_then(|kvm| super::faults::cost(&kvm))
            {
                Ok(cost) => {
                    let ns = u64::try_from(cost.as_nanos()).unwrap_or(u64::MAX);
                    half.fault_ns
                        .store(ns, std::sync::atomic::Ordering::Release);
                    tracing::info!(?cost, "what a write to a protected page costs here");
                }
                Err(error) => tracing::warn!("what a fault costs is not known: {error:#}"),
            }
        }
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
        half.start(vec![heard], Vec::new())?;
        half.runs("virtax-ticks", move |half| half.keep_time(per_us))?;
        half.runs("virtax-time", move |half| half.asks_time(time))?;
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
        drop((half, memory, held));
        match why {
            Some(why) => anyhow::bail!("{why}"),
            None => Ok(()),
        }
    }
}

/// The same processor on another descriptor, for another thread.
pub fn once_more(vm: &VmFd, vcpu: &VcpuFd) -> anyhow::Result<VcpuFd> {
    use std::os::fd::{AsFd, IntoRawFd};
    let again = vcpu_descriptor(vcpu).as_fd().try_clone_to_owned()?;
    // SAFETY: the descriptor is a processor's of this VM, and nothing else owns it.
    Ok(unsafe { vm.create_vcpu_from_rawfd(again.into_raw_fd()) }?)
}

fn vcpu_descriptor(vcpu: &VcpuFd) -> std::os::fd::BorrowedFd<'_> {
    use std::os::fd::AsRawFd;
    // SAFETY: the descriptor is open for as long as the processor is borrowed.
    unsafe { std::os::fd::BorrowedFd::borrow_raw(vcpu.as_raw_fd()) }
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
        // A program is about to go home from here, and its memory with it.
        if let Ok(VcpuExit::IoOut(super::GOES, data)) = &ran
            && !away
        {
            let says = data.first_chunk().map(|says| u32::from_le_bytes(*says));
            while crate::vm::vcpu::settled(&mut vcpu).is_some() {}
            if let Some(says) = says
                && let Err(error) = half.goes_home_with(&vcpu, says)
            {
                tracing::debug!("what a program uses does not go home with it: {error:#}");
            }
            half.comes_out(id);
            continue;
        }
        let written = match &ran {
            Ok(VcpuExit::IoOut(port, data)) if !away => {
                Some((true, u64::from(*port), data.to_vec()))
            }
            Ok(VcpuExit::MmioWrite(at, data)) => Some((false, *at, data.to_vec())),
            _ => None,
        };
        if let Some(first) = written {
            // The instruction is over before anybody reads what the processor
            // is at: it is not run again, wherever the processor goes on.
            let mut written = vec![first];
            while let Some(more) = crate::vm::vcpu::settled(&mut vcpu) {
                written.push(more);
            }
            half.has_written(id, written);
            half.comes_out(id);
            half.write(id);
            continue;
        }
        let ends = match &ran {
            Ok(
                VcpuExit::IoOut(..)
                | VcpuExit::IoIn(..)
                | VcpuExit::MmioRead(..)
                | VcpuExit::Debug(_)
                | VcpuExit::Hlt
                | VcpuExit::IrqWindowOpen
                | VcpuExit::Intr,
            ) => None,
            Ok(other) => Some(format!("{other:?}")),
            Err(error) if matches!(error.errno(), libc::EINTR | libc::EAGAIN) => None,
            Err(error) => Some(format!("KVM: {error}")),
        };
        let who = if away { "'s stand-in" } else { "" };
        if let Some(why) = ends {
            let at = vcpu.get_regs().map_or(0, |regs| regs.rip);
            // Before anybody reads what it is at now: a processor that KVM has shut down is
            // at its reset, and home is to go on from what it was at before.
            half.stops(&format!("processor {id}{who} ended at {at:#x}: {why}"));
            half.comes_out(id);
            continue;
        }
        half.comes_out(id);
        match ran {
            Ok(VcpuExit::IoOut(port, data)) => {
                half.said(id, port, data.first().copied().unwrap_or(0));
            }
            Ok(VcpuExit::IoIn(port, data)) => half.read(id, true, u64::from(port), data),
            Ok(VcpuExit::MmioRead(at, data)) => half.read(id, false, at, data),
            Ok(VcpuExit::Debug(met)) => {
                if let Err(error) = half.meets_breakpoint(id, &vcpu, met.pc) {
                    half.stops(&format!("processor {id}{who}: a breakpoint: {error:#}"));
                }
            }
            Err(_) => vcpu.set_kvm_immediate_exit(0),
            Ok(_) => {}
        }
    }
    crate::vm::vcpu::stand_up();
    half.stands_up(id);
}

#[cfg(test)]
mod tests {
    use std::net::TcpStream;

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
    /// place, nor learn why; and home itself learns what is wrong.
    #[test]
    fn one_with_another_key_is_sent_away_and_the_next_is_still_heard() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
        let at = listener.local_addr().expect("an address");
        let guest = Guest {
            key: "k".repeat(64),
            memory: MEMORY,
            room: 0,
        };
        let waits = std::thread::spawn(move || lend(&listener, &guest));
        let connects = || TcpStream::connect(at).expect("a connection");
        let greets = |key: &str| Sealed::greets(connects(), key.as_bytes(), PAGES);
        // One that says nothing does not keep the others waiting.
        let silent = connects();
        let since = Instant::now();
        assert!(greets(&"x".repeat(64)).is_err());
        assert!(since.elapsed() < SAYS_WITHIN * 2);
        drop(silent);
        assert!(greets("").is_err());
        assert!(!waits.is_finished());
        let mut line = greets(&"k".repeat(64)).expect("it is let in");
        let said = proto::HalvesSetup {
            memory: MEMORY * 4,
            ..setup()
        };
        wire::send(&mut line, Head::first(Kind::Machine), &said.encode_to_vec()).expect("said");
        let head = wire::receive(&mut line).expect("an answer");
        assert_eq!(head.kind, Kind::End);
        let why = String::from_utf8(wire::body(&mut line, &head).expect("why")).expect("words");
        assert!(why.contains("were agreed on"), "{why}");
        assert!(waits.join().expect("no panic").is_err());
    }

    /// Home comes with its next connection once it was answered on this one, which may be
    /// before the lender has heard of its own answer.
    #[test]
    fn a_connection_that_comes_before_its_turn_is_not_sent_away() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
        listener.set_nonblocking(true).expect("a listener");
        let at = listener.local_addr().expect("an address");
        let guest = Guest {
            key: "k".repeat(64),
            memory: MEMORY,
            room: 0,
        };
        let comes_for = move |what: &'static str| {
            let stream = TcpStream::connect(at).expect("a connection");
            stream
                .set_read_timeout(Some(Duration::from_secs(5)))
                .expect("a timeout");
            std::thread::spawn(move || Sealed::greets(stream, "k".repeat(64).as_bytes(), what))
        };
        let early = comes_for(ASKS);
        // It is here, and is looked at, before the one whose turn it is.
        let later = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(100));
            comes_for(TIME).join().expect("no panic")
        });
        let until = Instant::now() + Duration::from_secs(5);
        let mut silent = Silent::new();
        for what in [TIME, ASKS] {
            let met = comes(&listener, &guest, what, until, &mut silent);
            assert!(met.is_ok(), "{what}: {:#}", met.err().unwrap());
        }
        for home in [later, early] {
            let met = home.join().expect("no panic");
            assert!(met.is_ok(), "{:#}", met.err().unwrap());
        }
    }

    #[test]
    fn a_half_left_behind_is_known_by_its_vmm() {
        assert_eq!(made_by("half-4711-9ab"), Some(4711));
        assert_eq!(made_by("mch_half-4711"), None);
        assert_eq!(made_by("half-x-1"), None);
    }

    #[test]
    fn what_lies_past_the_memory_is_no_house_and_under_no_table() {
        let mut far = setup();
        let house = far.house.get_or_insert_default();
        (house.from, house.bytes) = (MEMORY - 4096, 4096);
        assert!(fits(&far, MEMORY).is_ok());
        far.house.get_or_insert_default().bytes = 8192;
        assert!(fits(&far, MEMORY).is_err(), "a house past the end");
        let mut under = setup();
        under.tables[0].above = Some(MEMORY / 4096);
        assert!(fits(&under, MEMORY).is_err(), "a table under no page");
    }

    /// Whoever can reach the port, without the key, says as many bytes as home does first
    /// on six hundred connections, one after the other and without end, and nothing more:
    /// the machine's own home still gets in.
    #[test]
    fn strangers_that_greet_and_then_say_nothing_do_not_keep_home_out() {
        use std::io::Write;
        use std::sync::atomic::{AtomicBool, Ordering};
        const AT_ONCE: usize = 600;
        let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
        let at = listener.local_addr().expect("an address");
        let guest = Guest {
            key: "k".repeat(64),
            memory: MEMORY,
            room: 0,
        };
        let _waits = std::thread::spawn(move || lend(&listener, &guest));
        let comes = move || {
            let mut one = TcpStream::connect(at).ok()?;
            let mut greets = b"virtax halves 2\n".to_vec();
            greets.resize(sealed::GREETS, 9);
            one.write_all(&greets).ok()?;
            Some(one)
        };
        let mut strangers: std::collections::VecDeque<_> =
            (0..AT_ONCE).filter_map(|_| comes()).collect();
        let over = Arc::new(AtomicBool::new(false));
        let is_over = over.clone();
        let go_on = std::thread::spawn(move || {
            let mut came = strangers.len();
            while !is_over.load(Ordering::Acquire) {
                strangers.pop_front();
                strangers.extend(comes());
                came += 1;
            }
            came
        });
        let line = TcpStream::connect(at).expect("a connection");
        // As home waits for the lender's word (home.rs, `reaches`).
        line.set_read_timeout(Some(super::super::PATIENCE))
            .expect("a timeout");
        let since = Instant::now();
        let met = Sealed::greets(line, "k".repeat(64).as_bytes(), PAGES);
        let took = since.elapsed();
        let tasks = std::fs::read_dir("/proc/self/task").expect("this process has threads");
        let is_greeting =
            |name: std::io::Result<String>| name.is_ok_and(|name| name.trim() == "virtax-greets");
        let greets = tasks
            .flatten()
            .filter(|task| is_greeting(std::fs::read_to_string(task.path().join("comm"))))
            .count();
        over.store(true, Ordering::Release);
        assert!(go_on.join().expect("strangers") > AT_ONCE);
        assert!(greets < 5, "{greets} threads were given to strangers");
        assert!(
            met.is_ok(),
            "home is not let in after {took:?}: {:#}",
            met.err().unwrap()
        );
    }
}
