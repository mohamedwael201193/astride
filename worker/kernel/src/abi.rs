pub const NAME_SIZE: usize = 64;
pub const PATH_SIZE: usize = 4096;
pub const MOST_LAYERS: usize = 64;
/// The number of this ABI, as abi.h and abi.zig say it.
pub const VERSION: u32 = 2;

pub type Name = [u8; NAME_SIZE];
pub type Path = [u8; PATH_SIZE];

pub const NONE: u32 = 0;
pub const NO_SUCH_LAYER: u32 = 1;
pub const NO_SUCH_REGION: u32 = 2;
pub const LAYER_EXISTS: u32 = 3;
pub const NOT_SHARED: u32 = 4;
pub const NO_SUCH_MEMORY: u32 = 5;
pub const LAYER_IN_USE: u32 = 6;
pub const REGION_IN_USE: u32 = 7;
pub const LAYER_INCOMPLETE: u32 = 8;
pub const NOT_TOGETHER: u32 = 9;
pub const NO_ROOM: u32 = 10;
pub const IN_MEMORY: u32 = 11;

pub const PROVIDED: u32 = 0;
pub const SHARED: u32 = 1;
pub const OWN: u32 = 2;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Layer {
    pub name: Name,
    pub is: u32,
    pub reserved: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Region {
    pub name: Name,
    pub size: u64,
    pub depth: u32,
    pub reserved: u32,
    pub chain: [Layer; MOST_LAYERS],
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Pages {
    pub from: u64,
    pub size: u64,
}

#[repr(C)]
pub struct Import {
    pub layer: Name,
    pub from: Path,
    pub failure: u32,
    pub reserved: u32,
}

#[repr(C)]
pub struct Create {
    pub size: u64,
    pub depth: u32,
    pub failure: u32,
    pub over: [Name; MOST_LAYERS],
    pub own: Name,
    pub missing: Name,
    pub region: Region,
}

#[repr(C)]
pub struct Export {
    pub layer: Name,
    pub to: Path,
    pub failure: u32,
    pub reserved: u32,
}

#[repr(C)]
pub struct Map {
    pub region: Name,
    pub into: Name,
    pub at: u64,
    pub failure: u32,
    pub reserved: u32,
}

#[repr(C)]
pub struct Freeze {
    pub failure: u32,
    pub reserved: u32,
    pub own: Name,
    pub region: Region,
}

#[repr(C)]
pub struct Merge {
    pub failure: u32,
    pub count: u32,
    pub layers: [Name; MOST_LAYERS],
    pub as_: Name,
    pub missing: Name,
    pub region: Region,
}

#[repr(C)]
pub struct Written {
    pub region: Name,
    pub runs: u64,
    pub capacity: u64,
    pub count: u64,
    pub from: u64,
    pub next: u64,
    pub failure: u32,
    pub look: u32,
}

/// What [`Written::look`] asks: that the pages are only told, or that those from
/// `from` up to `next` are protected and none is told, which `next` says was done.
pub const LOOKS: u32 = 1;
pub const PROTECTS: u32 = 2;
pub const PROTECTED: u64 = u64::MAX - 1;

#[repr(C)]
pub struct Read {
    pub region: Name,
    pub from: u64,
    pub size: u64,
    pub buffer: u64,
    pub zeros: u64,
    pub capacity: u64,
    pub count: u64,
    pub failure: u32,
    pub reserved: u32,
}

#[repr(C)]
pub struct Write {
    pub region: Name,
    pub from: u64,
    pub size: u64,
    pub buffer: u64,
    pub written: u64,
    pub failure: u32,
    pub reserved: u32,
}

#[repr(C)]
pub struct Receive {
    pub layer: Name,
    pub size: u64,
    pub failure: u32,
    pub reserved: u32,
}

#[repr(C)]
pub struct Holds {
    pub layer: Name,
    pub runs: u64,
    pub capacity: u64,
    pub count: u64,
    pub failure: u32,
    pub reserved: u32,
}

#[repr(C)]
pub struct Remove {
    pub region: Name,
    pub failure: u32,
    pub reserved: u32,
}

#[repr(C)]
pub struct Forget {
    pub layer: Name,
    pub failure: u32,
    pub reserved: u32,
}

#[repr(C)]
pub struct Open {
    pub layer: Name,
    pub size: u64,
    pub failure: u32,
    pub reserved: u32,
}

#[repr(C)]
pub struct Runs {
    pub runs: u64,
    pub capacity: u64,
    pub count: u64,
}

#[repr(C)]
pub struct Release {
    pub first: u64,
    pub count: u64,
    pub released: u64,
}

#[repr(C)]
pub struct PutAway {
    pub into: Path,
    pub keep: u64,
    pub keeping: u64,
    pub room: u64,
    pub failure: u32,
    pub reserved: u32,
}

#[repr(C)]
pub struct Held {
    pub in_memory: u64,
    pub put_away: u64,
    pub room: u64,
    pub layers: u64,
    pub regions: u64,
}

#[repr(C)]
pub struct Listed {
    pub region: Name,
    pub own: Name,
    pub memory: Name,
    pub size: u64,
    pub held: u64,
    pub away: u64,
    pub taken: u32,
    pub mapped: u32,
}

#[repr(C)]
pub struct Regions {
    pub entries: u64,
    pub capacity: u64,
    pub from: u64,
    pub count: u64,
    pub total: u64,
}

#[repr(C)]
pub struct Take {
    pub memory: Name,
    pub size: u64,
    pub failure: u32,
    pub mode: u32,
}

/// Takes a memory open: write() may lay into it until the taker seals it.
pub const TAKE_OPEN: u32 = 1;

nix::ioctl_readwrite!(import, b'x', 1, Import);
nix::ioctl_readwrite!(create, b'x', 2, Create);
nix::ioctl_readwrite!(export, b'x', 3, Export);
nix::ioctl_readwrite!(map, b'x', 4, Map);
nix::ioctl_readwrite!(freeze, b'x', 5, Freeze);
nix::ioctl_readwrite!(written, b'x', 6, Written);
nix::ioctl_readwrite!(receive, b'x', 7, Receive);
nix::ioctl_readwrite!(holds, b'x', 8, Holds);
nix::ioctl_readwrite!(remove, b'x', 9, Remove);
nix::ioctl_readwrite!(forget, b'x', 10, Forget);
nix::ioctl_readwrite!(put_away, b'x', 11, PutAway);
nix::ioctl_readwrite!(held, b'x', 12, Held);
nix::ioctl_readwrite!(merge, b'x', 13, Merge);
nix::ioctl_readwrite!(read, b'x', 14, Read);
nix::ioctl_readwrite!(write, b'x', 15, Write);
nix::ioctl_readwrite!(regions, b'x', 16, Regions);
nix::ioctl_readwrite!(take, b'x', 1, Take);
nix::ioctl_readwrite!(release, b'x', 2, Release);
nix::ioctl_none!(seal, b'x', 3);
/// A memory in two halves (zig/Apart.zig).
pub const THERE: u32 = 0;
pub const PAGE_SHARED: u32 = 1;
pub const PAGE_SOLE: u32 = 2;

#[repr(C)]
#[derive(Default)]
pub struct Part {
    pub all_here: u32,
    pub keeps: u32,
}

#[repr(C)]
#[derive(Default)]
pub struct Wants {
    pub pages: u64,
    pub capacity: u32,
    pub count: u32,
    pub wait_ms: u32,
    pub awake_us: u32,
}

#[repr(C)]
#[derive(Default)]
pub struct Passed {
    pub page: u64,
    pub buffer: u64,
    pub how: u32,
    pub zero: u32,
    pub patient: u32,
    pub answer: u32,
}

#[repr(C)]
#[derive(Default)]
pub struct Next {
    pub from: u64,
    pub found: u64,
    pub there: u32,
    pub reserved: u32,
}

/// The most pages that [`Untouched`] is about.
pub const UNTOUCHED: usize = 8192;

#[repr(C)]
#[derive(Default)]
pub struct Untouched {
    pub from: u64,
    pub bits: u64,
    pub count: u32,
    pub give: u32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct Wait {
    pub thread: u32,
    pub reserved: u32,
    pub waited: u64,
}

#[repr(C)]
#[derive(Default)]
pub struct Waits {
    pub entries: u64,
    pub capacity: u32,
    pub count: u32,
}

nix::ioctl_readwrite!(part, b'x', 4, Part);
nix::ioctl_readwrite!(wants, b'x', 5, Wants);
nix::ioctl_readwrite!(lend, b'x', 6, Passed);
nix::ioctl_readwrite!(come, b'x', 7, Passed);
nix::ioctl_none!(join, b'x', 8);
nix::ioctl_readwrite!(next, b'x', 9, Next);
nix::ioctl_none!(lose, b'x', 10);
nix::ioctl_none!(lost, b'x', 11);
nix::ioctl_readwrite!(untouched, b'x', 12, Untouched);
nix::ioctl_readwrite!(waits, b'x', 13, Waits);
nix::ioctl_write_int!(hurry, b'x', 14);

#[repr(C)]
pub struct Left {
    pub pages: u64,
    pub count: u32,
    pub leave: u32,
}

nix::ioctl_write_ptr!(leave, b'x', 15, Left);
nix::ioctl_readwrite!(outgoing, b'x', 1, Open);
nix::ioctl_readwrite!(incoming, b'x', 2, Open);
nix::ioctl_readwrite!(pages, b'x', 3, Runs);
nix::ioctl_none!(finish, b'x', 4);

/// # Safety
/// The type is made only of integers and arrays of them, so that all zeroes is a valid value.
pub unsafe trait Plain: Sized {
    fn zeroed() -> Box<Self> {
        // SAFETY: the trait's contract says all zeroes is a valid value of Self.
        unsafe { Box::<Self>::new_zeroed().assume_init() }
    }
}

macro_rules! plain {
    ($($t:ty),*) => {$(
        // SAFETY: the struct holds only integers and arrays of them.
        unsafe impl Plain for $t {}
    )*};
}

plain!(
    Import, Create, Export, Map, Freeze, Merge, Read, Write, Written, Receive, Holds, Remove,
    Forget, PutAway, Held, Open, Runs, Take, Listed, Regions
);
