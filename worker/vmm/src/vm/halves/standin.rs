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
const STUBS: u32 = 0x1000;
const IDT: u32 = 0x2000;
const GDT: u32 = 0x3000;
const STACKS: u32 = 0x4000;
const STACK: u32 = 0x80;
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
    // so that nothing that arrives meanwhile is overwritten; then waits.
    #[rustfmt::skip]
    let main = [
        0x31, 0xd2,                               // xor edx, edx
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
        0x3c, NMI, 0x74, 0x0b,                    // an NMI has no end of interrupt
        0x31, 0xc0, 0x31, 0xd2,
        0xb9, 0x0b, 0x08, 0x00, 0x00, 0x0f, 0x30, // EOI
        0xcf,                                     // iret
    ];
    put(COMMON, &common);
    for vector in 0..=255u8 {
        let at = STUBS + u32::from(vector) * 8;
        let jump = COMMON.wrapping_sub(at + 7).to_le_bytes();
        put(at, &[0xb0, vector, 0xe9, jump[0], jump[1], jump[2], jump[3]]);
        let handler = AT + at;
        let gate = u64::from(handler & 0xffff)
            | 8 << 16
            | 0x8e00 << 32
            | u64::from(handler >> 16) << 48;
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
        for vector in 0..=255usize {
            let gate = IDT as usize + vector * 8;
            let low = u16::from_le_bytes([memory[gate], memory[gate + 1]]);
            let high = u16::from_le_bytes([memory[gate + 6], memory[gate + 7]]);
            let handler = (u32::from(high) << 16 | u32::from(low)) - AT;
            let stub = &memory[handler as usize..handler as usize + 7];
            assert_eq!((stub[0], usize::from(stub[1]), stub[2]), (0xb0, vector, 0xe9));
            let jump = i32::from_le_bytes([stub[3], stub[4], stub[5], stub[6]]);
            assert_eq!(handler as i32 + 7 + jump, COMMON as i32);
        }
    }

    #[test]
    fn the_last_processors_stack_ends_inside_the_slot() {
        assert!(STACKS + 255 * STACK <= SIZE);
    }
}
