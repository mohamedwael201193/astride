//! What a processor of the machine loses by writing to a page that is protected.
//!
//! After each lot the pages in it are protected, so that the next one has what is
//! written since. A program that writes all over a large memory meets that at almost
//! every write, and gets next to nothing done, while its processor never waits for
//! anything: the host counts all of it as time in which the machine ran. So the
//! faults are counted, and what one costs is measured here once. That differs a lot:
//! a worker that is a virtual machine itself pays many times what a server does.

use std::time::{Duration, Instant};

use anyhow::Context;
use kvm_bindings::{kvm_regs, kvm_userspace_memory_region};
use kvm_ioctls::{Kvm, VcpuExit};
use vm_memory::MmapRegion;

const PAGE: usize = super::wire::PAGE;
/// As many as one segment of 64 KiB has beside the program.
const PAGES: usize = 15;
const TIMES: usize = 9;

/// Writes a byte to each page from the second on, then halts:
/// `mov bx, 0x1000; mov [bx], al; add bx, 0x1000; jnz -8; hlt`.
const PROGRAM: [u8; 12] = [
    0xbb, 0x00, 0x10, 0x88, 0x07, 0x81, 0xc3, 0x00, 0x10, 0x75, 0xf8, 0xf4,
];

/// How long a fault takes in which a page of a machine is found by this host: the
/// middle one of some tries, in a machine made for that alone.
pub fn cost(kvm: &Kvm) -> anyhow::Result<Duration> {
    let memory = MmapRegion::<()>::new((PAGES + 1) * PAGE)?;
    // SAFETY: the region is this function's own, and longer than the program.
    unsafe {
        std::ptr::copy_nonoverlapping(PROGRAM.as_ptr(), memory.as_ptr(), PROGRAM.len());
    }
    let vm = kvm.create_vm()?;
    let slot = kvm_userspace_memory_region {
        slot: 0,
        flags: 0,
        guest_phys_addr: 0,
        memory_size: memory.size() as u64,
        userspace_addr: memory.as_ptr().addr() as u64,
    };
    // SAFETY: the memory outlives the machine, which is made after it.
    unsafe { vm.set_user_memory_region(slot) }?;
    let mut vcpu = vm.create_vcpu(0)?;
    let mut sregs = vcpu.get_sregs()?;
    (sregs.cs.base, sregs.cs.selector) = (0, 0);
    vcpu.set_sregs(&sregs)?;
    let mut runs = || -> anyhow::Result<Duration> {
        vcpu.set_regs(&kvm_regs {
            rflags: 2,
            ..Default::default()
        })?;
        let since = Instant::now();
        match vcpu.run().context("a machine that only halts")? {
            VcpuExit::Hlt => Ok(since.elapsed()),
            other => anyhow::bail!("{other:?} in a machine that only halts"),
        }
    };
    let mut each = Vec::with_capacity(TIMES);
    for _ in 0..TIMES {
        // SAFETY: nothing but the machine uses these pages, which find them empty again.
        let freed = unsafe {
            libc::madvise(
                memory.as_ptr().add(PAGE).cast(),
                PAGES * PAGE,
                libc::MADV_DONTNEED,
            )
        };
        anyhow::ensure!(freed == 0, "{}", std::io::Error::last_os_error());
        let with = runs()?;
        // The same with every page there.
        let without = runs()?;
        each.push(with.saturating_sub(without) / PAGES as u32);
    }
    each.sort_unstable();
    Ok(each[TIMES / 2])
}

/// How many faults the thread met, of its line in `/proc`.
pub fn of(stat: &str) -> Option<u64> {
    // The name before it may have anything in it.
    let (_, after) = stat.rsplit_once(')')?;
    after.split_ascii_whitespace().nth(7)?.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_faults_are_the_tenth_number_whatever_the_thread_is_called() {
        let line = "42 (a ) b 7) S 1 2 3 4 5 6 1234 8 9 10";
        assert_eq!(of(line), Some(1234));
        assert_eq!(of("42 (a) S 1"), None);
    }

    #[test]
    #[ignore = "needs /dev/kvm"]
    fn a_fault_costs_something_and_not_a_millisecond() {
        let cost = cost(&Kvm::new().expect("/dev/kvm")).expect("measured");
        println!("a fault costs {cost:?} here");
        assert!(cost > Duration::from_nanos(200) && cost < Duration::from_millis(1));
    }
}
