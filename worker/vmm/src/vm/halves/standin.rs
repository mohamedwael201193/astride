//! What runs in the place of a processor that is on the other worker.
//!
//! KVM keeps the local APIC of every processor of a machine, and drops an
//! interrupt sent to one it does not have. So each half has all of the
//! machine's processors, and one that is on the other side runs this instead
//! of the machine: 32-bit code in a slot of its own, no page of the
//! machine's, halted until something interrupts it. KVM delivers to it what
//! the machine's processors, its devices and KVM itself send, by its rules;
//! each handler says its vector with one OUT, which ends in this vmm, and
//! this vmm has the other half send the same to the processor itself.
//! Nothing of the machine and nothing of KVM is changed for it.

use anyhow::Context;
use kvm_bindings::{kvm_mp_state, kvm_regs, kvm_segment, kvm_userspace_memory_region};
use kvm_ioctls::{VcpuFd, VmFd};
use vm_memory::mmap::MmapRegion;

use crate::vm::arch;

/// Where the stand-ins' slot is: between the machine's PCI windows and its
/// I/O APIC, where it has nothing.
const AT: u32 = 0xfd00_0000;
const SIZE: u32 = 0x1_0000;
/// Where nothing else of a machine may be.
pub const SPAN: (u64, u64) = (AT as u64, SIZE as u64);
/// Far above the slots a machine's memory takes.
const SLOT: u32 = 500;
const COMMON: u32 = 0x100;
const OF_NMI: u32 = 0x200;
const STUBS: u32 = 0x1000;
const IDT: u32 = 0x2000;
const GDT: u32 = 0x3000;
const STACKS: u32 = 0x4000;
const STACK: u32 = 0x80;
const _: () = assert!(STACKS + 256 * STACK <= SIZE);
/// The port a stand-in says a vector on, and the one it says that its halt
/// ended with no interrupt on: another processor of the machine kicked it
/// through KVM (KVM_HC_KICK_CPU).
pub const VECTOR: u16 = 0xe7;
pub const KICKED: u16 = 0xe8;
/// The vector of an NMI: no other interrupt can have it.
pub const NMI: u8 = 2;
/// What stands for a kick where a vector is said: no interrupt has this one.
pub const KICK: u8 = 1;

/// The slot the stand-ins of one half run in.
pub struct Slot(MmapRegion);

fn program(memory: &mut [u8]) {
    let mut put = |at: u32, bytes: &[u8]| {
        let at = at as usize;
        memory[at..at + bytes.len()].copy_from_slice(bytes);
    };
    // Lets every interrupt in and stops the timer, by the machine's own means,
    // so that nothing that arrives meanwhile is overwritten; then waits. The
    // local APIC is turned on, whether or not the processor's own is: that one
    // says what the processor takes.
    #[rustfmt::skip]
    let main = [
        0x31, 0xd2,                               // xor edx, edx
        0xb8, 0xff, 0x01, 0x00, 0x00,
        0xb9, 0x0f, 0x08, 0x00, 0x00, 0x0f, 0x30, // spurious vector = 0xff, and on
        0x31, 0xc0,                               // xor eax, eax
        0xb9, 0x08, 0x08, 0x00, 0x00, 0x0f, 0x30, // TPR = 0
        0xb8, 0x00, 0x00, 0x01, 0x00,
        0xb9, 0x32, 0x08, 0x00, 0x00, 0x0f, 0x30, // LVT timer = masked
        0x31, 0xdb,                               // xor ebx, ebx
        0xfb,                                     // sti
        0xf4,                                     // again: hlt
        0x85, 0xdb,                               // test ebx, ebx
        0x75, 0x02,                               // jnz seen
        0xe6, KICKED as u8,                       // out KICKED, al
        0x31, 0xdb,                               // seen: xor ebx, ebx
        0xeb, 0xf5,                               // jmp again
    ];
    put(0, &main);
    #[rustfmt::skip]
    let common = [
        0xe6, VECTOR as u8,                       // out VECTOR, al
        0xbb, 0x01, 0x00, 0x00, 0x00,             // mov ebx, 1
        0x31, 0xc0, 0x31, 0xd2,
        0xb9, 0x0b, 0x08, 0x00, 0x00, 0x0f, 0x30, // EOI
        0xcf,                                     // iret
    ];
    put(COMMON, &common);
    // An NMI comes in the middle of anything, the handler of another interrupt too, whose
    // vector is in al until its end is said: it leaves all as it was but ebx, which every
    // handler sets. It has no end of interrupt.
    #[rustfmt::skip]
    let of_nmi = [
        0x50,                                     // push eax
        0xb0, NMI,                                // mov al, NMI
        0xe6, VECTOR as u8,                       // out VECTOR, al
        0xbb, 0x01, 0x00, 0x00, 0x00,             // mov ebx, 1
        0x58,                                     // pop eax
        0xcf,                                     // iret
    ];
    put(OF_NMI, &of_nmi);
    for vector in 0..=255u8 {
        let at = STUBS + u32::from(vector) * 8;
        let jump = COMMON.wrapping_sub(at + 7).to_le_bytes();
        put(
            at,
            &[0xb0, vector, 0xe9, jump[0], jump[1], jump[2], jump[3]],
        );
        let handler = AT + if vector == NMI { OF_NMI } else { at };
        let gate =
            u64::from(handler & 0xffff) | 8 << 16 | 0x8e00 << 32 | u64::from(handler >> 16) << 48;
        put(IDT + u32::from(vector) * 8, &gate.to_le_bytes());
    }
    for (at, entry) in [0, 0x00cf_9b00_0000_ffffu64, 0x00cf_9300_0000_ffff]
        .into_iter()
        .enumerate()
    {
        put(GDT + at as u32 * 8, &entry.to_le_bytes());
    }
}

impl Slot {
    pub fn new(vm: &VmFd) -> anyhow::Result<Self> {
        let region = MmapRegion::new(SIZE as usize)?;
        // SAFETY: the region is a fresh private mapping of this size that nothing else has yet.
        program(unsafe { std::slice::from_raw_parts_mut(region.as_ptr(), SIZE as usize) });
        let slot = kvm_userspace_memory_region {
            slot: SLOT,
            flags: 0,
            guest_phys_addr: u64::from(AT),
            memory_size: u64::from(SIZE),
            userspace_addr: region.as_ptr().addr() as u64,
        };
        // SAFETY: the mapping is kept in Slot, which is let go only once the slot is taken out.
        unsafe { vm.set_user_memory_region(slot) }.context("no slot for the stand-ins")?;
        Ok(Self(region))
    }

    /// Takes the slot out of the machine: no stand-in runs any more.
    pub fn close(self, vm: &VmFd) -> anyhow::Result<()> {
        let slot = kvm_userspace_memory_region {
            slot: SLOT,
            flags: 0,
            guest_phys_addr: u64::from(AT),
            memory_size: 0,
            userspace_addr: self.0.as_ptr().addr() as u64,
        };
        // SAFETY: a size of 0 takes the slot away; the mapping goes after.
        unsafe { vm.set_user_memory_region(slot) }?;
        Ok(())
    }
}

/// Has processor `id`, which has just left or never was here, run the
/// stand-in from its next run on. What is pending in its local APIC stays
/// pending: the stand-in takes it.
pub fn stand_in(vcpu: &VcpuFd, id: usize) -> anyhow::Result<()> {
    arch::quiet_processor(vcpu)?;
    let mut sregs = vcpu.get_sregs()?;
    let code = kvm_segment {
        base: 0,
        limit: u32::MAX,
        selector: 8,
        type_: 11,
        present: 1,
        db: 1,
        s: 1,
        g: 1,
        ..Default::default()
    };
    let data = kvm_segment {
        selector: 16,
        type_: 3,
        ..code
    };
    sregs.cs = code;
    sregs.ds = data;
    sregs.es = data;
    sregs.fs = data;
    sregs.gs = data;
    sregs.ss = data;
    sregs.cr0 = 1;
    sregs.cr3 = 0;
    sregs.cr4 = 0;
    sregs.cr8 = 0;
    sregs.efer = 0;
    sregs.idt.base = u64::from(AT + IDT);
    sregs.idt.limit = 256 * 8 - 1;
    sregs.gdt.base = u64::from(AT + GDT);
    sregs.gdt.limit = 3 * 8 - 1;
    sregs.interrupt_bitmap = [0; 4];
    vcpu.set_sregs(&sregs)
        .context("a stand-in's registers are refused")?;
    vcpu.set_regs(&kvm_regs {
        rip: u64::from(AT),
        rsp: u64::from(AT + STACKS + (u32::try_from(id)? + 1) * STACK - 16),
        rflags: 2,
        ..Default::default()
    })?;
    vcpu.set_mp_state(kvm_mp_state {
        mp_state: kvm_bindings::KVM_MP_STATE_RUNNABLE,
    })?;
    Ok(())
}

/// Has KVM run the stand-in that has just taken the place of processor `id`,
/// however the processor left.
///
/// While a processor waits for a page KVM lets it sleep, until the page is
/// there (an artificial halt, of its asynchronous page faults). One that left
/// so has no page to wait for any more, and nothing would end the sleep: only
/// an interrupt could, and the stand-in lets none in before its first
/// instructions ran. All that was sent to the processor from then on would lie
/// there. A kick ends every halt.
pub fn wake(vm: &VmFd, id: usize) -> anyhow::Result<()> {
    vm.signal_msi(super::processors::message(KICK, id))
        .context("KVM takes no kick")?;
    Ok(())
}

/// Whether what runs is a stand-in still. The machine may have started the
/// processor anew, with an INIT that reached its local APIC here: it then has
/// the state of a processor that was just turned on.
pub fn is_itself(vcpu: &VcpuFd) -> bool {
    vcpu.get_sregs()
        .is_ok_and(|sregs| sregs.idt.base == u64::from(AT + IDT))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_vector_has_a_gate_to_a_stub_that_says_it() {
        let mut memory = vec![0u8; SIZE as usize];
        program(&mut memory);
        for vector in (0..=255usize).filter(|vector| *vector != usize::from(NMI)) {
            let gate = IDT as usize + vector * 8;
            let low = u16::from_le_bytes([memory[gate], memory[gate + 1]]);
            let high = u16::from_le_bytes([memory[gate + 6], memory[gate + 7]]);
            let handler = (u32::from(high) << 16 | u32::from(low)) - AT;
            let stub = &memory[handler as usize..handler as usize + 7];
            assert_eq!(
                (stub[0], usize::from(stub[1]), stub[2]),
                (0xb0, vector, 0xe9)
            );
            let jump = i32::from_le_bytes([stub[3], stub[4], stub[5], stub[6]]);
            assert_eq!(handler as i32 + 7 + jump, COMMON as i32);
        }
    }

    #[test]
    fn an_nmi_has_a_handler_that_leaves_the_vector_of_another_as_it_was() {
        let mut memory = vec![0u8; SIZE as usize];
        program(&mut memory);
        let gate = &memory[IDT as usize + usize::from(NMI) * 8..];
        let handler = u32::from_le_bytes([gate[0], gate[1], gate[6], gate[7]]);
        assert_eq!(handler, AT + OF_NMI);
        let code = &memory[OF_NMI as usize..][..12];
        assert_eq!(
            (code[0], code[10], code[11]),
            (0x50, 0x58, 0xcf),
            "eax is kept"
        );
        assert!(!code.contains(&0x30), "it says no end of interrupt");
    }

    /// Runs what the processor runs until it says something or a second went by.
    fn says(vcpu: &mut VcpuFd) -> Option<(u16, u8)> {
        crate::vm::vcpu::sit(vcpu);
        let (thread, (done, waits)) = (crate::vm::vcpu::task(), std::sync::mpsc::channel::<()>());
        std::thread::scope(|scope| {
            scope.spawn(move || {
                if waits
                    .recv_timeout(std::time::Duration::from_secs(1))
                    .is_err()
                {
                    crate::vm::vcpu::kick_task(thread);
                }
            });
            let said = match vcpu.run() {
                Ok(kvm_ioctls::VcpuExit::IoOut(port, data)) => Some((port, data[0])),
                Ok(other) => panic!("{other:?}"),
                Err(error) => {
                    assert_eq!(error.errno(), libc::EINTR);
                    None
                }
            };
            vcpu.set_kvm_immediate_exit(0);
            let _ = done.send(());
            said
        })
    }

    /// A machine of one processor, its local APIC on or off still, and the
    /// stand-ins' slot.
    fn machine(on: bool) -> (VmFd, VcpuFd, Slot) {
        let kvm = kvm_ioctls::Kvm::new().expect("/dev/kvm");
        let vm = kvm.create_vm().expect("a machine");
        vm.create_irq_chip().expect("its interrupt controllers");
        let slot = Slot::new(&vm).expect("the slot");
        let vcpu = vm.create_vcpu(0).expect("a processor");
        let cpuid = kvm
            .get_supported_cpuid(kvm_bindings::KVM_MAX_CPUID_ENTRIES)
            .expect("a CPUID");
        vcpu.set_cpuid2(&cpuid).expect("the CPUID");
        let mut sregs = vcpu.get_sregs().expect("registers");
        for bit in [1 << 11, 1 << 10] {
            sregs.apic_base |= bit;
            vcpu.set_sregs(&sregs).expect("the local APIC as an x2APIC");
        }
        let mut lapic = vcpu.get_lapic().expect("the local APIC");
        (lapic.regs[0xf0], lapic.regs[0xf1]) = (-1, i8::from(on));
        vcpu.set_lapic(&lapic).expect("the local APIC");
        (vm, vcpu, slot)
    }

    /// Whether the processor's local APIC took the vector.
    fn takes(vm: &VmFd, vector: u8) -> bool {
        vm.signal_msi(super::super::processors::message(vector, 0))
            .expect("sent")
            == 1
    }

    /// The machine was parted before it had started this processor.
    #[test]
    #[ignore = "needs /dev/kvm"]
    fn a_stand_in_hears_whether_or_not_the_processors_own_local_apic_is_on() {
        let (vm, mut vcpu, _slot) = machine(false);
        assert!(!takes(&vm, 0x31), "it is off");
        stand_in(&vcpu, 0).expect("it takes the place");
        assert_eq!(says(&mut vcpu), None, "it sleeps");
        assert!(takes(&vm, 0x31));
        assert_eq!(says(&mut vcpu), Some((VECTOR, 0x31)));
    }

    #[test]
    #[ignore = "needs /dev/kvm"]
    fn a_processor_takes_interrupts_where_it_was_not_started_when_the_machine_was_parted() {
        let host = arch::Host::new(&kvm_ioctls::Kvm::new().expect("/dev/kvm")).expect("the host");
        let (_home, there, _slot) = machine(true);
        let state = arch::leave_processor(&there, &host)
            .expect("its state")
            .expect("it may leave");
        let (vm, here, _other) = machine(false);
        assert!(!takes(&vm, 0x31), "it is off");
        arch::arrive_processor(&here, &state).expect("it arrives");
        assert!(takes(&vm, 0x31), "it came with its local APIC on");
    }

    /// Home's machine has its I/O APIC in KVM, the far one's has not. A processor
    /// that goes on at home in the middle of a read takes no interrupt until the read
    /// comes out to this vmm (`reads_again`): one of the I/O APIC never does.
    #[test]
    #[ignore = "needs /dev/kvm"]
    fn a_read_that_kvm_answers_at_home_never_comes_out() {
        for blocks in [false, true] {
            let (vm, mut vcpu, _slot) = machine(true);
            let memory = MmapRegion::<()>::new(0x10000).expect("memory");
            // mov eax, [0xfec00010]; sti; hlt; jmp back to the hlt
            let program = [0xa1, 0x10, 0x00, 0xc0, 0xfe, 0xfb, 0xf4, 0xeb, 0xfd];
            // SAFETY: the region is this test's own, and nothing else has it yet.
            unsafe {
                std::ptr::copy_nonoverlapping(
                    program.as_ptr(),
                    memory.as_ptr().add(0x1000),
                    program.len(),
                )
            };
            let slot = kvm_userspace_memory_region {
                slot: 0,
                flags: 0,
                guest_phys_addr: 0,
                memory_size: 0x10000,
                userspace_addr: memory.as_ptr().addr() as u64,
            };
            // SAFETY: the memory outlives the machine's last run.
            unsafe { vm.set_user_memory_region(slot) }.expect("the machine's memory");
            stand_in(&vcpu, 0).expect("the registers of a flat machine");
            vcpu.set_regs(&kvm_regs {
                rip: 0x1000,
                rsp: u64::from(AT + STACKS + STACK - 16),
                rflags: 2,
                ..Default::default()
            })
            .expect("the program");
            // As `go_on_processor` does when the account says it was reading.
            arch::blocks_interrupts(&vcpu, blocks).expect("set");
            assert!(takes(&vm, 0x31), "sent");
            let first = says(&mut vcpu);
            let want = if blocks { None } else { Some((VECTOR, 0x31)) };
            assert_eq!(first, want);
        }
    }

    #[test]
    #[ignore = "needs /dev/kvm"]
    fn a_stand_in_says_what_was_sent_before_it_came_and_what_is_sent_after() {
        let (vm, mut vcpu, _slot) = machine(true);
        let send = |vector| {
            vm.signal_msi(super::super::processors::message(vector, 0))
                .expect("sent")
        };
        send(0x31);
        stand_in(&vcpu, 0).expect("it takes the place");
        assert_eq!(says(&mut vcpu), Some((VECTOR, 0x31)));
        assert_eq!(says(&mut vcpu), None, "it sleeps");
        send(0xec);
        send(0x41);
        assert_eq!(
            says(&mut vcpu),
            Some((VECTOR, 0xec)),
            "the more urgent one first"
        );
        assert_eq!(says(&mut vcpu), Some((VECTOR, 0x41)));
        send(KICK);
        assert_eq!(says(&mut vcpu).map(|(port, _)| port), Some(KICKED));
        send(NMI);
        assert_eq!(says(&mut vcpu), Some((VECTOR, NMI)));
        assert_eq!(says(&mut vcpu), None, "each is said once");
    }

    /// An NMI that comes between an interrupt's saying its vector and its end: the end is
    /// said all the same, else the processor would take no interrupt any more.
    #[test]
    #[ignore = "needs /dev/kvm"]
    fn an_nmi_in_the_middle_of_an_interrupt_takes_nothing_from_it() {
        let (vm, mut vcpu, _slot) = machine(true);
        stand_in(&vcpu, 0).expect("it takes the place");
        assert_eq!(says(&mut vcpu), None, "it sleeps");
        for vector in [0x31, 0x41, 0xec] {
            let send = |vector| {
                vm.signal_msi(super::super::processors::message(vector, 0))
                    .expect("sent")
            };
            send(vector);
            assert_eq!(says(&mut vcpu), Some((VECTOR, vector)));
            // It has said its vector, and is before the rest of its handler.
            send(NMI);
            assert_eq!(says(&mut vcpu), Some((VECTOR, NMI)));
            assert_eq!(says(&mut vcpu), None, "and sleeps again");
            assert!(
                !crate::vm::arch::is_busy(&vcpu).expect("its APIC"),
                "{vector:#x} has ended"
            );
        }
    }

    /// The processor waits for a page of the machine's as it leaves, and KVM
    /// had it sleep meanwhile. That is not its stand-in's sleep.
    #[test]
    #[ignore = "needs /dev/kvm"]
    fn a_stand_in_wakes_where_a_processor_left_that_waited_for_a_page() {
        let (vm, mut vcpu, _slot) = machine(true);
        let memory = MmapRegion::<()>::new(0x10000).expect("memory");
        // sti; nop; mov al, [0x5000]; hlt. KVM has only one that takes interrupts sleep so.
        let program = [0xfb, 0x90, 0xa0, 0x00, 0x50, 0x00, 0x00, 0xf4];
        // SAFETY: the region is this test's own, and nothing else has it yet.
        unsafe {
            std::ptr::copy_nonoverlapping(
                program.as_ptr(),
                memory.as_ptr().add(0x1000),
                program.len(),
            )
        };
        let page = memory.as_ptr().addr() as u64 + 0x5000;
        let faults = missing(page);
        let slot = kvm_userspace_memory_region {
            slot: 0,
            flags: 0,
            guest_phys_addr: 0,
            memory_size: 0x10000,
            userspace_addr: memory.as_ptr().addr() as u64,
        };
        // SAFETY: the memory outlives the machine's last run.
        unsafe { vm.set_user_memory_region(slot) }.expect("the machine's memory");
        stand_in(&vcpu, 0).expect("the registers of a flat machine");
        vcpu.set_regs(&kvm_regs {
            rip: 0x1000,
            rflags: 2,
            ..Default::default()
        })
        .expect("the program");
        assert_eq!(says(&mut vcpu), None, "it waits for the page");
        assert!(takes(&vm, 0x31), "sent as it leaves");
        std::thread::scope(|scope| {
            // KVM lets go of what the processor waited for once that is there.
            scope.spawn(|| {
                std::thread::sleep(std::time::Duration::from_millis(100));
                brought(&faults, page);
            });
            stand_in(&vcpu, 0).expect("it takes the place");
        });
        wake(&vm, 0).expect("and is woken");
        assert_eq!(
            says(&mut vcpu),
            Some((VECTOR, 0x31)),
            "what was sent is said"
        );
    }

    /// Brings the page at `at`, all zeros.
    fn brought(faults: &std::fs::File, at: u64) {
        let mut zeros = [at, 0x1000, 0, 0];
        // SAFETY: UFFDIO_ZEROPAGE reads and writes the whole of the array.
        let done = unsafe {
            libc::ioctl(
                std::os::fd::AsRawFd::as_raw_fd(faults),
                0xc020_aa04,
                zeros.as_mut_ptr(),
            )
        };
        assert_eq!(done, 0, "{}", std::io::Error::last_os_error());
    }

    /// The page at `at` is not there until it is brought.
    fn missing(at: u64) -> std::fs::File {
        // SAFETY: a plain call that makes a descriptor, which the file owns from then on.
        let faults = unsafe {
            let fd = libc::syscall(libc::SYS_userfaultfd, libc::O_CLOEXEC);
            assert!(fd >= 0, "{}", std::io::Error::last_os_error());
            <std::fs::File as std::os::fd::FromRawFd>::from_raw_fd(fd as i32)
        };
        let fd = std::os::fd::AsRawFd::as_raw_fd(&faults);
        // UFFDIO_API, then UFFDIO_REGISTER for the pages that are missing.
        let (mut api, mut register) = ([0xaau64, 0, 0], [at, 0x1000, 1, 0]);
        // SAFETY: each call reads and writes the whole of the array it is given.
        unsafe {
            assert_eq!(libc::ioctl(fd, 0xc018_aa3f, api.as_mut_ptr()), 0);
            assert_eq!(libc::ioctl(fd, 0xc020_aa00, register.as_mut_ptr()), 0);
        }
        faults
    }
}
