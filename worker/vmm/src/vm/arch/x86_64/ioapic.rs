//! The I/O APIC as a processor on another worker reads and writes it. KVM
//! keeps the machine's own, at home, and serves the processors here from the
//! kernel: an access that comes from afar is made on the chip's state, which
//! KVM gives and takes whole. Linux moves an interrupt of a line from one
//! processor to another there, on the processor that took it last, wherever
//! that is; were the writing lost, it would wait at the new one for an
//! interrupt that goes on coming to the old.
//!
//! The machine's kernel holds a lock of its own around each choice of a
//! register and what it does with it, so no other processor's access comes
//! between the reading of the state and its setting. An interrupt that does is
//! delivered as any is, by the entry as it was.

use kvm_bindings::{KVM_IRQCHIP_IOAPIC, kvm_ioapic_state, kvm_irqchip};
use kvm_ioctls::VmFd;

const AT: u64 = super::layout::IOAPIC;
const SIZE: u64 = 0x1000;
/// Which register the window shows.
const SELECT: u64 = 0;
const WINDOW: u64 = 0x10;
const ID: u32 = 0;
const VERSION: u32 = 1;
const ARBITRATION: u32 = 2;
const ENTRIES: u32 = 0x10;
/// Of an entry, what only the chip itself sets: that it is on its way, and that
/// a level it delivered is not yet acknowledged.
const ITS_OWN: u64 = 1 << 12 | 1 << 14;
const LEVEL: u64 = 1 << 15;

pub fn is_at(at: u64) -> bool {
    (AT..AT + SIZE).contains(&at)
}

/// Whether KVM answers a processor at home by itself that reads there, a port or
/// memory: this chip, and the two older ones. Far it comes out to the vmm.
pub fn is_kvms(port: bool, at: u64) -> bool {
    match port {
        true => matches!(at, 0x20 | 0x21 | 0xa0 | 0xa1 | 0x4d0 | 0x4d1),
        false => is_at(at),
    }
}

fn entry(state: &mut kvm_ioapic_state) -> Option<(&mut u64, bool)> {
    let number = state.ioregsel.checked_sub(ENTRIES)?;
    let entry = state.redirtbl.get_mut(number as usize / 2)?;
    // SAFETY: both of the union's fields are the same 64 bits, and any is a valid number.
    Some((unsafe { &mut entry.bits }, number % 2 == 1))
}

fn read(state: &mut kvm_ioapic_state, at: u64) -> u32 {
    match at - AT {
        SELECT => state.ioregsel,
        WINDOW => match state.ioregsel {
            ID | ARBITRATION => (state.id & 0xf) << 24,
            VERSION => 0x11 | (state.redirtbl.len() as u32 - 1) << 16,
            _ => entry(state).map_or(0, |(bits, high)| match high {
                true => (*bits >> 32) as u32,
                false => *bits as u32,
            }),
        },
        _ => 0,
    }
}

/// Whether the chip is changed by it.
fn write(state: &mut kvm_ioapic_state, at: u64, value: u32) -> bool {
    match at - AT {
        SELECT => state.ioregsel = value & 0xff,
        WINDOW => match state.ioregsel {
            ID => state.id = value >> 24 & 0xf,
            _ => {
                let Some((bits, high)) = entry(state) else {
                    return false;
                };
                let value = u64::from(value);
                *bits = match high {
                    true => *bits & 0xffff_ffff | value << 32,
                    false => {
                        // A line that is an edge has nothing to acknowledge.
                        let keeps = if value & LEVEL != 0 {
                            ITS_OWN
                        } else {
                            ITS_OWN & !(1 << 14)
                        };
                        *bits & (0xffff_ffff << 32 | keeps) | value & !ITS_OWN
                    }
                };
            }
        },
        _ => return false,
    }
    true
}

/// Makes the access on the chip that KVM has: what it reads, for a read.
pub fn access(vm: &VmFd, at: u64, what: &Result<Vec<u8>, usize>) -> anyhow::Result<Vec<u8>> {
    let mut chip = kvm_irqchip {
        chip_id: KVM_IRQCHIP_IOAPIC,
        ..Default::default()
    };
    vm.get_irqchip(&mut chip)?;
    // SAFETY: the chip asked for is the I/O APIC, so this is the field KVM filled, and any bits are a valid state.
    let state = unsafe { &mut chip.chip.ioapic };
    match what {
        Err(length) => {
            let mut read = read(state, at & !3).to_le_bytes().to_vec();
            read.resize(*length, 0);
            Ok(read)
        }
        Ok(written) => {
            let mut value = [0; 4];
            let length = written.len().min(4);
            value[..length].copy_from_slice(&written[..length]);
            if write(state, at & !3, u32::from_le_bytes(value)) {
                vm.set_irqchip(&chip)?;
            }
            Ok(Vec::new())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bits(state: &kvm_ioapic_state, number: usize) -> u64 {
        // SAFETY: as in `entry`.
        unsafe { state.redirtbl[number].bits }
    }

    /// As Linux moves line 4 to another processor.
    #[test]
    fn an_interrupt_of_a_line_is_moved_as_the_kernel_does_it() {
        let mut state = kvm_ioapic_state::default();
        assert!(write(&mut state, AT, 0x18) && write(&mut state, AT + WINDOW, 0x1_0024));
        assert!(write(&mut state, AT, 0x19) && write(&mut state, AT + WINDOW, 3 << 24));
        assert_eq!(bits(&state, 4), 3 << 56 | 0x1_0024);
        assert!(write(&mut state, AT, 0x18) && write(&mut state, AT + WINDOW, 0x25));
        assert_eq!(bits(&state, 4), 3 << 56 | 0x25);
        assert_eq!(read(&mut state, AT + WINDOW), 0x25);
        assert_eq!(read(&mut state, AT), 0x18);
    }

    #[test]
    fn what_the_chip_sets_itself_is_not_written() {
        let mut state = kvm_ioapic_state::default();
        state.redirtbl[9].bits = LEVEL | 1 << 14 | 1 << 12 | 0x30;
        state.ioregsel = 0x22;
        assert!(write(&mut state, AT + WINDOW, (LEVEL | 0x31) as u32));
        assert_eq!(bits(&state, 9), LEVEL | 1 << 14 | 1 << 12 | 0x31);
        assert!(write(&mut state, AT + WINDOW, 0x1_4031));
        assert_eq!(
            bits(&state, 9),
            1 << 12 | 0x1_0031,
            "an edge is never unacknowledged"
        );
    }

    #[test]
    fn it_says_how_many_lines_it_has_and_ignores_registers_it_has_not() {
        let mut state = kvm_ioapic_state {
            ioregsel: VERSION,
            ..Default::default()
        };
        assert_eq!(read(&mut state, AT + WINDOW), 0x17_0011);
        for register in [VERSION, 0x7f, 0xff] {
            state.ioregsel = register;
            assert!(!write(&mut state, AT + WINDOW, u32::MAX));
        }
        assert!(is_at(AT + WINDOW) && !is_at(AT - 1) && !is_at(AT + SIZE));
    }

    #[test]
    fn what_kvm_answers_at_home_is_told_from_the_vmms_own_devices() {
        assert!(is_kvms(false, AT) && is_kvms(false, AT + WINDOW) && is_kvms(true, 0x21));
        assert!(!is_kvms(false, AT - 4) && !is_kvms(false, AT + SIZE) && !is_kvms(false, 0x21));
        assert!(!is_kvms(true, 0x3f8));
    }
}
