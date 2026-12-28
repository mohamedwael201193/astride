use std::fs::File;
use std::io;
use std::os::fd::AsRawFd;
use std::path::Path;

use virtax_machine::Bytes;

use crate::abi::{self, Plain};
use crate::failures::{NoSuchMemory, unknown};
use crate::names::MemoryName;
use crate::{MEMORY, PAGE, open_device};

pub struct Memory {
    file: File,
    size: Bytes,
}

impl Memory {
    pub fn take(memory: &MemoryName) -> io::Result<Result<Self, NoSuchMemory>> {
        Self::take_at(Path::new(MEMORY), memory)
    }

    /// Takes the memory open: [`Control::write`](crate::Control::write) may
    /// go on laying into its regions until [`Memory::seal`], which a vmm
    /// calls before it first runs the machine. An ABI 1 module refuses the
    /// mode (EINVAL).
    pub fn take_open(memory: &MemoryName) -> io::Result<Result<Self, NoSuchMemory>> {
        Self::taken(Path::new(MEMORY), memory, abi::TAKE_OPEN)
    }

    pub fn take_at(device: &Path, memory: &MemoryName) -> io::Result<Result<Self, NoSuchMemory>> {
        Self::taken(device, memory, 0)
    }

    /// Seals an open take: from then on write() refuses the memory's regions.
    /// Returns once no write() into them is in flight. Sealing again, or a
    /// plain take, changes nothing and says it was sealed already.
    pub fn seal(&self) -> io::Result<Sealed> {
        // SAFETY: the ioctl takes no argument, on a descriptor this owns.
        Ok(match unsafe { abi::seal(self.file.as_raw_fd()) }? {
            0 => Sealed::Now,
            _ => Sealed::Already,
        })
    }

    fn taken(
        device: &Path,
        memory: &MemoryName,
        mode: u32,
    ) -> io::Result<Result<Self, NoSuchMemory>> {
        let file = open_device(device)?;
        let mut argument = abi::Take::zeroed();
        argument.memory = memory.encode();
        argument.mode = mode;
        // SAFETY: the argument is the struct this ioctl takes, and lives through the call.
        unsafe { abi::take(file.as_raw_fd(), &mut *argument) }?;
        Ok(match argument.failure {
            abi::NONE => Ok(Self {
                file,
                size: Bytes(argument.size),
            }),
            abi::NO_SUCH_MEMORY => Err(NoSuchMemory {
                memory: memory.clone(),
            }),
            other => return Err(unknown(other)),
        })
    }

    pub fn size(&self) -> Bytes {
        self.size
    }

    pub fn file(&self) -> &File {
        &self.file
    }

    pub fn release(&self, first: u64, count: u64) -> io::Result<u64> {
        let mut argument = abi::Release {
            first,
            count,
            released: 0,
        };
        // SAFETY: the argument is the struct this ioctl takes, and lives through the call.
        unsafe { abi::release(self.file.as_raw_fd(), &mut argument) }?;
        Ok(argument.released)
    }
}

/// How a half of a machine may use a page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Holds {
    /// Both halves may read it, neither may write it.
    Shared,
    /// This half alone has it, and may write it.
    Sole,
}

impl Holds {
    pub fn code(self) -> u32 {
        match self {
            Self::Shared => abi::PAGE_SHARED,
            Self::Sole => abi::PAGE_SOLE,
        }
    }

    pub fn of(code: u32) -> Option<Self> {
        match code {
            abi::PAGE_SHARED => Some(Self::Shared),
            abi::PAGE_SOLE => Some(Self::Sole),
            _ => None,
        }
    }
}

/// The bytes of one page, on a page of their own.
#[repr(C, align(4096))]
pub struct PageBuffer(pub [u8; 4096]);

/// What became of a page asked of this half.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lent {
    /// Its bytes are in the buffer.
    Bytes,
    /// It reads as zeros: the buffer is untouched.
    Zeros,
    /// This half does not have it.
    NotHere,
    /// It came a moment ago and nothing has used it yet: ask again soon.
    Fresh,
}

/// A page as the other half sent it.
pub enum Came<'a> {
    Bytes(&'a PageBuffer),
    Zeros,
    /// It is here already, shared: only the right to write it came.
    AsItIs,
}

/// The memory in two halves: two vmms, each on a worker of its own, have it
/// at once (zig/Apart.zig says how a page is held).
impl Memory {
    /// Begins it: every page is here, or none is.
    pub fn part(&self, all_here: bool) -> io::Result<()> {
        self.parted(all_here, false)
    }

    /// As [`Memory::part`], with every page here, and one that is given up
    /// stays as it was, where nothing here can reach it: it is this half's
    /// again as it lies there, should the other be lost ([`Memory::keep`]).
    pub fn part_and_keep(&self) -> io::Result<()> {
        self.parted(true, true)
    }

    fn parted(&self, all_here: bool, keeps: bool) -> io::Result<()> {
        let mut argument = abi::Part {
            all_here: u32::from(all_here),
            keeps: u32::from(keeps),
        };
        // SAFETY: the argument is the struct this ioctl takes, and lives through the call.
        unsafe { abi::part(self.file.as_raw_fd(), &mut argument) }?;
        Ok(())
    }

    /// The pages this half's faults wait for, each with whether it is to be
    /// written: waits up to `wait` for the first, awake for `awake` of it.
    pub fn wants(
        &self,
        into: &mut [u64],
        wait: std::time::Duration,
        awake: std::time::Duration,
    ) -> io::Result<usize> {
        let mut argument = abi::Wants {
            pages: into.as_mut_ptr().addr() as u64,
            capacity: u32::try_from(into.len()).unwrap_or(u32::MAX),
            wait_ms: u32::try_from(wait.as_millis()).unwrap_or(u32::MAX),
            awake_us: u32::try_from(awake.as_micros()).unwrap_or(u32::MAX),
            ..Default::default()
        };
        // SAFETY: the argument is the struct this ioctl takes, and `into` holds as many as it says.
        unsafe { abi::wants(self.file.as_raw_fd(), &mut argument) }?;
        Ok(argument.count as usize)
    }

    /// How long each thread has waited for pages of the other half in all, in
    /// nanoseconds, by the number the kernel knows it by.
    pub fn waited(&self) -> io::Result<Vec<(i32, u64)>> {
        let mut entries = vec![abi::Wait::default(); 512];
        let mut argument = abi::Waits {
            entries: entries.as_mut_ptr().addr() as u64,
            capacity: entries.len() as u32,
            count: 0,
        };
        // SAFETY: the argument is the struct this ioctl takes, and `entries` has room for as many as it says.
        unsafe { abi::waits(self.file.as_raw_fd(), &mut argument) }?;
        Ok(entries
            .iter()
            .take(argument.count as usize)
            .filter_map(|entry| Some((i32::try_from(entry.thread).ok()?, entry.waited)))
            .collect())
    }

    /// Lets the other half have the page as `how`: `Sole` gives it up here.
    pub fn lend(
        &self,
        page: u64,
        how: Holds,
        patient: bool,
        into: &mut PageBuffer,
    ) -> io::Result<Lent> {
        let mut argument = abi::Passed {
            page,
            buffer: into.0.as_mut_ptr().addr() as u64,
            how: how.code(),
            patient: u32::from(patient),
            ..Default::default()
        };
        // SAFETY: the argument is the struct this ioctl takes, and the buffer is a whole page.
        unsafe { abi::lend(self.file.as_raw_fd(), &mut argument) }?;
        Ok(match (argument.answer, argument.zero) {
            (0, 0) => Lent::Bytes,
            (0, _) => Lent::Zeros,
            (1, _) => Lent::NotHere,
            _ => Lent::Fresh,
        })
    }

    /// How the page is held (bit 0 here, 1 alone, 2 asked for, 3 not yet used
    /// since it came, 4 a fault waited for it) and what this half's copy of it holds, changing
    /// nothing: for a log.
    pub fn look(&self, page: u64, into: &mut PageBuffer) -> io::Result<u32> {
        into.0.fill(0);
        let mut argument = abi::Passed {
            page,
            buffer: into.0.as_mut_ptr().addr() as u64,
            how: abi::THERE,
            ..Default::default()
        };
        // SAFETY: the argument is the struct this ioctl takes, and the buffer is a whole page.
        unsafe { abi::lend(self.file.as_raw_fd(), &mut argument) }?;
        Ok(argument.answer & 31)
    }

    /// What a page that the other half has holds by now: it stays that
    /// half's.
    pub fn keep(&self, page: u64, holds: &Came<'_>) -> io::Result<()> {
        self.laid(page, abi::THERE, holds)
    }

    /// Takes in a page that the other half lent, and wakes what waits for it.
    pub fn come(&self, page: u64, how: Holds, came: &Came<'_>) -> io::Result<()> {
        self.laid(page, how.code(), came)
    }

    fn laid(&self, page: u64, how: u32, came: &Came<'_>) -> io::Result<()> {
        let mut argument = abi::Passed {
            page,
            buffer: match came {
                Came::Bytes(bytes) => bytes.0.as_ptr().addr() as u64,
                Came::Zeros | Came::AsItIs => 0,
            },
            how,
            zero: u32::from(matches!(came, Came::Zeros)),
            ..Default::default()
        };
        // SAFETY: the argument is the struct this ioctl takes, and the buffer, when there is one, is a whole page.
        unsafe { abi::come(self.file.as_raw_fd(), &mut argument) }?;
        Ok(())
    }

    /// Has those of the pages from `from` on whose bits are set go to the other
    /// half with no bytes, but for those that something wrote: `bits` says
    /// which went. Or takes them in, when the other half gave them so.
    pub fn pass_untouched(&self, from: u64, bits: &mut Untouched, give: bool) -> io::Result<()> {
        let mut argument = abi::Untouched {
            from,
            bits: bits.0.as_mut_ptr().addr() as u64,
            count: abi::UNTOUCHED as u32,
            give: u32::from(give),
        };
        let left = self.size().0 / PAGE - from.min(self.size().0 / PAGE);
        argument.count = argument.count.min(u32::try_from(left).unwrap_or(u32::MAX));
        // SAFETY: the argument is the struct this ioctl takes, and `bits` has a bit for each of the pages.
        unsafe { abi::untouched(self.file.as_raw_fd(), &mut argument) }?;
        Ok(())
    }

    /// While `on`, a thread that waits for a page as long as nothing else needs
    /// this process's lock of its memory stops waiting once a signal is
    /// pending for it: said after the signals were sent.
    pub fn hurry(&self, on: bool) -> io::Result<()> {
        // SAFETY: the ioctl takes a number, on a descriptor this owns.
        unsafe { abi::hurry(self.file.as_raw_fd(), u64::from(on)) }?;
        Ok(())
    }

    /// Has the pages that are told as written ([`crate::Control::written`]) pass
    /// over these from now on, or tell of them again: they stay writable
    /// meanwhile, and marked.
    pub fn leave(&self, pages: &[u64], leave: bool) -> io::Result<()> {
        for some in pages.chunks(1 << 20) {
            let argument = abi::Left {
                pages: some.as_ptr().addr() as u64,
                count: some.len() as u32,
                leave: u32::from(leave),
            };
            // SAFETY: the argument is the struct this ioctl takes and points at as many numbers as it says; both live through the call.
            unsafe { abi::leave(self.file.as_raw_fd(), &argument) }?;
        }
        Ok(())
    }

    /// Whole again: every page is this half's from now on.
    pub fn join(&self) -> io::Result<()> {
        // SAFETY: the ioctl takes no argument, on a descriptor this owns.
        unsafe { abi::join(self.file.as_raw_fd()) }?;
        Ok(())
    }

    /// The other half is gone for good, and the pages it had alone with it.
    pub fn lose(&self) -> io::Result<()> {
        // SAFETY: the ioctl takes no argument, on a descriptor this owns.
        unsafe { abi::lose(self.file.as_raw_fd()) }?;
        Ok(())
    }

    /// The next page from `from` on that this half does not hold alone.
    pub fn next_not_sole(&self, from: u64) -> io::Result<Option<u64>> {
        let mut argument = abi::Next {
            from,
            there: 1,
            ..Default::default()
        };
        // SAFETY: the argument is the struct this ioctl takes, and lives through the call.
        unsafe { abi::next(self.file.as_raw_fd(), &mut argument) }?;
        Ok((argument.found != u64::MAX).then_some(argument.found))
    }
}

/// Some of the pages of a memory, a bit for each of [`Untouched::MANY`].
pub struct Untouched(pub [u64; abi::UNTOUCHED / 64]);

impl Untouched {
    pub const MANY: u64 = abi::UNTOUCHED as u64;

    pub fn none() -> Box<Self> {
        Box::new(Self([0; abi::UNTOUCHED / 64]))
    }

    pub fn has(&self, at: u64) -> bool {
        self.0
            .get((at / 64) as usize)
            .is_some_and(|word| word >> (at % 64) & 1 == 1)
    }

    pub fn put(&mut self, at: u64) {
        if let Some(word) = self.0.get_mut((at / 64) as usize) {
            *word |= 1 << (at % 64);
        }
    }

    pub fn many(&self) -> u32 {
        self.0.iter().map(|word| word.count_ones()).sum()
    }
}

/// How often a machine's memory, by the file it is mapped from, was in two
/// halves and lost one. Who reads the memory to pass on what it holds, asks
/// before and after: another answer says that what it read may be no memory
/// of the machine's. 0 for a file that is not the host module's, and for a
/// module that keeps no halves: neither has one to lose.
pub fn losses(file: &File) -> u32 {
    // SAFETY: the ioctl takes no argument, on a descriptor the caller has.
    unsafe { abi::lost(file.as_raw_fd()) }
        .ok()
        .and_then(|losses| u32::try_from(losses).ok())
        .unwrap_or(0)
}

/// What [`Memory::seal`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sealed {
    /// This call sealed the take.
    Now,
    /// The take was sealed already: a plain take, or one sealed before.
    Already,
}
