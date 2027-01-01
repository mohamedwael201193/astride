//! What a vmm may do beside running its machine: nothing.
//!
//! A vmm is what stands between a machine and its server. Whoever breaks out of a machine is in its vmm first, with all
//! that the vmm may do. One that runs as root with every right may do anything to the server, to the machines beside
//! it and to the cluster; and a vmm that lends holds the memory of a machine whose home is elsewhere.
//!
//! So as the first thing, before it has a second thread, it gives all of that up for good ([`enters`]):
//!
//! - It is a user of its own, whom nobody else on the server is, in the one group of all vmms, and can gain no right. What
//!   belongs to others it cannot open, signal or trace. Of root's capabilities it keeps one, which is to read: the
//!   files that its machine starts from are root's alone on a server, and all that it can read by it is what it is shown.
//! - It sees a file system of its own with what it needs in it: five devices that are its own, the storage server's
//!   sockets, and the kernels and assets that machines start from, to read. The disks of the server, its secrets and the
//!   sockets of other vmms are not refused to it: they are not there.
//! - It makes no file, runs no program and begins no process. It listens and connects only at the ports of the lines
//!   between the halves of a machine ([`LINES`]): not to a control node, not to a cloud's metadata.
//! - Calls of the kernel that it never makes are refused: those that load code into the kernel, mount, trace, read other
//!   processes, or change the clock. This is a list of what is refused, not of what is allowed: a call that no test met must not
//!   end a machine.
//!
//! - It can use up little that others need: so much memory of its own beside its machine's, so many threads, files so large
//!   ([`takes_little`]). Its user is its own, so nobody else counts against these.
//!
//! What it reaches in the storage server and the host module is theirs to refuse, by its user.
//!
//! It is tried on a child of the vmm first. If a server cannot have it, the vmm ends and says why: no machine runs there
//! without it unknown to whoever runs the server. `VIRTAX_JAIL=off` in the worker's environment is how to ask for that.

use std::ffi::{CString, c_int, c_long};
use std::io::{self, Read as _, Write as _};
use std::os::unix::ffi::OsStrExt as _;
use std::os::unix::fs::{MetadataExt as _, OpenOptionsExt as _};
use std::path::{Path, PathBuf};

use anyhow::{Context as _, ensure};
use virtax_storage::vmms::GROUP;

/// The ports at which halves listen for each other, below those that the kernel gives out.
pub const LINES: std::ops::RangeInclusive<u16> = 24_576..=25_599;

const DEVICES: [&str; 7] = [
    "/dev/null",
    "/dev/urandom",
    "/dev/kvm",
    "/dev/net/tun",
    "/dev/vhost-net",
    "/dev/virtax-memory",
    "/dev/virtax-control",
];

/// What the vmm asks of the host module and of KVM where the kernel says it.
const MODULES: [&str; 3] = [
    "/sys/module/virtax_host",
    "/sys/module/kvm_amd",
    "/sys/module/kvm_intel",
];

/// How busy the whole server is: `/proc/stat`, which the jail's own `/proc` does not have.
const BUSY: &str = "/stat";

/// What the kernel says of how busy the server is, in a jail or not.
pub fn how_busy() -> io::Result<String> {
    std::fs::read_to_string("/proc/stat").or_else(|_| std::fs::read_to_string(BUSY))
}

/// What the jail of one vmm has in it.
#[derive(Debug, Clone)]
pub struct Jail {
    pub user: u32,
    /// A directory of the host that the new root is laid over, in this vmm's sight alone.
    pub over: PathBuf,
    /// Files and directories to read, at the places where the host has them, and sockets to connect to.
    pub shows: Vec<PathBuf>,
    /// A directory in one of these to write into: for the assets with what its machine gained.
    pub writes: Option<PathBuf>,
}

fn done(what: &'static str, result: c_int) -> anyhow::Result<()> {
    ensure!(result == 0, "{what}: {}", io::Error::last_os_error());
    Ok(())
}

fn path(path: &Path) -> anyhow::Result<CString> {
    Ok(CString::new(path.as_os_str().as_bytes())?)
}

fn mounts(
    from: Option<&Path>,
    at: &Path,
    kind: Option<&str>,
    flags: libc::c_ulong,
    data: Option<&str>,
) -> anyhow::Result<()> {
    let from = from.map(path).transpose()?;
    let at = path(at)?;
    let kind = kind.map(CString::new).transpose()?;
    let data = data.map(CString::new).transpose()?;
    let or_null =
        |text: &Option<CString>| text.as_ref().map_or(std::ptr::null(), |text| text.as_ptr());
    // SAFETY: each pointer is null or a C string that lives through the call.
    let mounted = unsafe {
        libc::mount(
            or_null(&from),
            at.as_ptr(),
            or_null(&kind),
            flags,
            or_null(&data).cast(),
        )
    };
    done("a mount", mounted)
}

/// A file system of its own, with what `jail` shows and the devices in it, is the root from here on.
fn sees_its_own(jail: &Jail) -> anyhow::Result<()> {
    let devices = DEVICES
        .iter()
        .filter_map(|device| Some((Path::new(device), std::fs::metadata(device).ok()?)))
        .collect::<Vec<_>>();
    // SAFETY: a call of plain numbers, in a process with one thread.
    done("a sight of its own", unsafe {
        libc::unshare(libc::CLONE_NEWNS | libc::CLONE_NEWIPC | libc::CLONE_NEWUTS)
    })?;
    mounts(
        None,
        Path::new("/"),
        None,
        libc::MS_REC | libc::MS_PRIVATE,
        None,
    )?;
    // What is shown may lie under the place of the new root.
    let lies = |path: &Path| {
        // Opens only where it lies: a socket has no other way to be opened.
        let mut options = std::fs::File::options();
        let open = options.read(true).custom_flags(libc::O_PATH).open(path);
        open.with_context(|| format!("{} is to be shown", path.display()))
    };
    let busy = lies(Path::new("/proc/stat"))?;
    let modules = MODULES.iter().map(PathBuf::from);
    let modules = modules.filter(|module| module.exists());
    let mut shown = Vec::new();
    for shows in jail.shows.iter().cloned().chain(modules) {
        let open = lies(&shows)?;
        shown.push((shows, open));
    }
    let writes = match &jail.writes {
        Some(writes) => Some((writes, lies(writes)?)),
        None => None,
    };
    // A service may have its files made for itself alone.
    // SAFETY: a call of a plain number that cannot fail.
    unsafe { libc::umask(0o022) };
    let root = jail.over.as_path();
    let held = libc::MS_NOSUID | libc::MS_NOEXEC;
    mounts(
        Some(Path::new("virtax-vmm")),
        root,
        Some("tmpfs"),
        held,
        Some("mode=0755,size=1m"),
    )?;
    let under = |path: &Path| root.join(path.strip_prefix("/").unwrap_or(path));
    std::fs::create_dir_all(root.join("dev/net"))?;
    for (device, host) in devices {
        let at = path(&under(device))?;
        let kind = libc::S_IFCHR | 0o600;
        // SAFETY: the path is a C string that lives through both calls.
        unsafe {
            done(
                "a device of its own",
                libc::mknod(at.as_ptr(), kind, host.rdev()),
            )?;
            done(
                "a device of its own",
                libc::chown(at.as_ptr(), jail.user, GROUP),
            )?;
        }
    }
    // Of processes it sees itself alone.
    std::fs::create_dir(root.join("proc"))?;
    mounts(
        Some(Path::new("proc")),
        &root.join("proc"),
        Some("proc"),
        libc::MS_RDONLY | libc::MS_NODEV | held,
        Some("hidepid=2,subset=pid"),
    )?;
    shown.push((BUSY.into(), busy));
    for (shows, open) in shown {
        use std::os::fd::AsRawFd as _;
        let at = under(&shows);
        if open.metadata()?.is_dir() {
            std::fs::create_dir_all(&at)?;
        } else {
            std::fs::create_dir_all(at.parent().unwrap_or(root))?;
            std::fs::File::create(&at)?;
        }
        let from = PathBuf::from(format!("/proc/self/fd/{}", open.as_raw_fd()));
        mounts(Some(&from), &at, None, libc::MS_BIND, None)
            .with_context(|| format!("{} is to be shown", shows.display()))?;
        let to_read = libc::MS_BIND | libc::MS_REMOUNT | libc::MS_RDONLY | libc::MS_NODEV | held;
        mounts(None, &at, None, to_read, None)?;
    }
    if let Some((writes, open)) = writes {
        use std::os::fd::AsRawFd as _;
        let from = PathBuf::from(format!("/proc/self/fd/{}", open.as_raw_fd()));
        let at = under(writes);
        mounts(Some(&from), &at, None, libc::MS_BIND, None)?;
        mounts(
            None,
            &at,
            None,
            libc::MS_BIND | libc::MS_REMOUNT | libc::MS_NODEV | held,
            None,
        )?;
    }
    // SAFETY: each path is a C string literal; the new root is laid over the old one, which is then taken from under it.
    unsafe {
        done("the new root", libc::chdir(path(root)?.as_ptr()))?;
        let pivoted = libc::syscall(libc::SYS_pivot_root, c".".as_ptr(), c".".as_ptr());
        done("the new root", if pivoted == 0 { 0 } else { -1 })?;
        done(
            "the old root",
            libc::umount2(c".".as_ptr(), libc::MNT_DETACH),
        )?;
        done("the new root", libc::chdir(c"/".as_ptr()))?;
    }
    mounts(
        None,
        Path::new("/"),
        None,
        libc::MS_REMOUNT | libc::MS_RDONLY | held,
        None,
    )
}

/// To read what belongs to others (`linux/capability.h`): of what it sees, which is little.
const READS: u32 = 2;

/// Keeps one capability out of all, or none if it may not.
fn keeps_reading() -> c_int {
    #[repr(C)]
    struct Head {
        version: u32,
        pid: c_int,
    }
    #[repr(C)]
    struct Set {
        effective: u32,
        permitted: u32,
        inheritable: u32,
    }
    let head = Head {
        version: 0x2008_0522,
        pid: 0,
    };
    let set = |has: u32| Set {
        effective: has,
        permitted: has,
        inheritable: 0,
    };
    let sets = [set(1 << READS), set(0)];
    // SAFETY: this version of the call reads a head and two sets, which live through it.
    let kept = unsafe { libc::syscall(libc::SYS_capset, &raw const head, sets.as_ptr()) };
    if kept == 0 { 0 } else { -1 }
}

/// Its threads that pass pages may still go before others, without a right of root's to it.
fn may_go_first() -> c_int {
    // 20 less the nice value: -20.
    let limit = libc::rlimit {
        rlim_cur: 40,
        rlim_max: 40,
    };
    // SAFETY: the limit lives through the call.
    unsafe { libc::setrlimit(libc::RLIMIT_NICE, &raw const limit) }
}

/// As many threads as a vmm may have: one on four servers with eight processors has some two hundred.
pub const THREADS: u64 = 4096;
/// As long as a file of a vmm may be: its log, which is in the server's memory, and the assets with what its machine gained.
pub const FILE: u64 = 512 << 20;
/// Of its own memory it may have half of the server's, and this on any server. What it keeps of lenders' is in it; its machine's
/// memory is the host module's, and is not.
const MEMORY: u64 = 2 << 30;

/// How much memory of its own a vmm may have on a server with `all`.
pub fn memory_of(all: u64) -> u64 {
    MEMORY.max(all / 2)
}

/// It may use up so much and no more.
fn takes_little() -> anyhow::Result<()> {
    // SAFETY: both calls take plain numbers.
    let (pages, size) = unsafe {
        (
            libc::sysconf(libc::_SC_PHYS_PAGES),
            libc::sysconf(libc::_SC_PAGESIZE),
        )
    };
    let all = u64::try_from(pages).unwrap_or(0) * u64::try_from(size).unwrap_or(0);
    for (which, most) in [
        (libc::RLIMIT_DATA, memory_of(all)),
        (libc::RLIMIT_NPROC, THREADS),
        (libc::RLIMIT_FSIZE, FILE),
        (libc::RLIMIT_CORE, 0),
    ] {
        let limit = libc::rlimit {
            rlim_cur: most,
            rlim_max: most,
        };
        // SAFETY: the limit lives through the call.
        done("a limit", unsafe {
            libc::setrlimit(which, &raw const limit)
        })?;
    }
    // A write past the end of what it may write fails, and does not end the vmm.
    // SAFETY: a signal that is ignored has no handler.
    unsafe { libc::signal(libc::SIGXFSZ, libc::SIG_IGN) };
    Ok(())
}

/// It is `user` from here on, with no capability but [`READS`], and can gain none.
fn is_nobody(user: u32) -> anyhow::Result<()> {
    // SAFETY: calls of plain numbers, and a list of none.
    unsafe {
        done(
            "a capability kept",
            libc::prctl(libc::PR_SET_KEEPCAPS, 1, 0, 0, 0),
        )?;
        for capability in 0..64 {
            // Past the last one that this kernel knows.
            if libc::prctl(libc::PR_CAPBSET_DROP, capability, 0, 0, 0) != 0 {
                break;
            }
        }
        done("its threads' turns", may_go_first())?;
        takes_little()?;
        done("no other group", libc::setgroups(0, std::ptr::null()))?;
        done("its group", libc::setresgid(GROUP, GROUP, GROUP))?;
        done("its user", libc::setresuid(user, user, user))?;
        done("a capability kept", keeps_reading())?;
        done(
            "no right to gain",
            libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0),
        )?;
    }
    Ok(())
}

/// The kernel's words for Landlock (`linux/landlock.h`).
mod landlock {
    pub const VERSION: u32 = 1;
    pub const PATH: i32 = 1;
    pub const PORT: i32 = 2;
    /// To run, to write, to cut short; to make and remove whatever a directory can have; to link and rename from one to another.
    pub const EXECUTE: u64 = 1;
    pub const WRITE: u64 = 1 << 1;
    pub const MAKES: u64 = 0b1_1111_1111 << 4;
    pub const REFERS: u64 = 1 << 13;
    pub const TRUNCATES: u64 = 1 << 14;
    pub const BIND: u64 = 1;
    pub const CONNECT: u64 = 1 << 1;
    /// Sockets without a file, and signals, of whoever is outside.
    pub const SCOPES: u64 = 0b11;

    #[repr(C)]
    pub struct Rules {
        pub files: u64,
        pub network: u64,
        pub scoped: u64,
    }
    #[repr(C, packed)]
    pub struct Under {
        pub allowed: u64,
        pub at: i32,
    }
    #[repr(C)]
    pub struct Port {
        pub allowed: u64,
        pub port: u64,
    }
}

/// It makes and runs no file, connects and listens only at [`LINES`], and signals nobody. What of that this kernel
/// does not have.
fn keeps_to_itself(into: Option<&Path>) -> anyhow::Result<Vec<&'static str>> {
    use landlock::{
        BIND, CONNECT, EXECUTE, MAKES, PATH, PORT, Port, REFERS, Rules, SCOPES, TRUNCATES, Under,
        VERSION, WRITE,
    };
    use std::os::fd::{AsRawFd as _, FromRawFd as _, OwnedFd};
    let mut lacks = Vec::new();
    // SAFETY: asks for the version alone, with no rules.
    let version = unsafe {
        libc::syscall(
            libc::SYS_landlock_create_ruleset,
            std::ptr::null::<Rules>(),
            0usize,
            VERSION,
        )
    };
    if version < 1 {
        return Ok(vec!["Landlock"]);
    }
    let mut rules = Rules {
        files: EXECUTE | WRITE | MAKES,
        network: 0,
        scoped: 0,
    };
    for (since, file, what) in [
        (2, REFERS, "Landlock's rule for links"),
        (3, TRUNCATES, "Landlock's rule for files cut short"),
    ] {
        match version >= since {
            true => rules.files |= file,
            false => lacks.push(what),
        }
    }
    match version >= 4 {
        true => rules.network = BIND | CONNECT,
        false => lacks.push("Landlock's rules for ports"),
    }
    match version >= 6 {
        true => rules.scoped = SCOPES,
        false => lacks.push("Landlock's scopes"),
    }
    let size = match version {
        ..4 => 8,
        4..6 => 16,
        _ => size_of::<Rules>(),
    };
    // SAFETY: the rules live through the call, and `size` is what this version knows of them.
    let made =
        unsafe { libc::syscall(libc::SYS_landlock_create_ruleset, &raw const rules, size, 0) };
    ensure!(made >= 0, "no rules: {}", io::Error::last_os_error());
    // SAFETY: the call returned a new descriptor that nothing else owns.
    let made = unsafe { OwnedFd::from_raw_fd(c_int::try_from(made)?) };
    let adds = |kind: i32, rule: *const libc::c_void| -> anyhow::Result<()> {
        // SAFETY: each rule is of its kind and lives through the call.
        let added =
            unsafe { libc::syscall(libc::SYS_landlock_add_rule, made.as_raw_fd(), kind, rule, 0) };
        ensure!(added == 0, "a rule: {}", io::Error::last_os_error());
        Ok(())
    };
    // Its devices are all that it writes to.
    let devices = std::fs::File::open("/dev")?;
    let writes = Under {
        allowed: WRITE | (rules.files & TRUNCATES),
        at: devices.as_raw_fd(),
    };
    adds(PATH, (&raw const writes).cast())?;
    if let Some(writes) = into {
        let directory = std::fs::File::open(writes)?;
        let writes = Under {
            allowed: rules.files & (WRITE | MAKES | REFERS | TRUNCATES),
            at: directory.as_raw_fd(),
        };
        adds(PATH, (&raw const writes).cast())?;
    }
    if rules.network != 0 {
        for port in LINES {
            let port = Port {
                allowed: rules.network,
                port: port.into(),
            };
            adds(PORT, (&raw const port).cast())?;
        }
    }
    // SAFETY: a call of plain numbers.
    let kept = unsafe { libc::syscall(libc::SYS_landlock_restrict_self, made.as_raw_fd(), 0) };
    ensure!(kept == 0, "the rules: {}", io::Error::last_os_error());
    Ok(lacks)
}

/// What no vmm ever asks of the kernel. Each is refused as if it had no right to it.
const NEVER: &[c_long] = &[
    // Code in the kernel, or another kernel.
    libc::SYS_init_module,
    libc::SYS_finit_module,
    libc::SYS_delete_module,
    libc::SYS_bpf,
    libc::SYS_perf_event_open,
    libc::SYS_kexec_load,
    libc::SYS_kexec_file_load,
    libc::SYS_reboot,
    // Another sight of the system.
    libc::SYS_mount,
    libc::SYS_umount2,
    libc::SYS_pivot_root,
    libc::SYS_chroot,
    libc::SYS_open_tree,
    libc::SYS_move_mount,
    libc::SYS_fsopen,
    libc::SYS_fsconfig,
    libc::SYS_fsmount,
    libc::SYS_fspick,
    libc::SYS_mount_setattr,
    libc::SYS_unshare,
    libc::SYS_setns,
    libc::SYS_open_by_handle_at,
    libc::SYS_name_to_handle_at,
    // Other processes, and another program in this one.
    libc::SYS_ptrace,
    libc::SYS_process_vm_readv,
    libc::SYS_process_vm_writev,
    libc::SYS_process_madvise,
    libc::SYS_pidfd_open,
    libc::SYS_pidfd_getfd,
    libc::SYS_pidfd_send_signal,
    libc::SYS_kcmp,
    libc::SYS_execve,
    libc::SYS_execveat,
    // What is the whole server's.
    libc::SYS_settimeofday,
    libc::SYS_clock_settime,
    libc::SYS_clock_adjtime,
    libc::SYS_adjtimex,
    libc::SYS_sethostname,
    libc::SYS_setdomainname,
    libc::SYS_swapon,
    libc::SYS_swapoff,
    libc::SYS_acct,
    libc::SYS_quotactl,
    libc::SYS_syslog,
    libc::SYS_vhangup,
    // Much used to break out by, and not by a vmm for anything else.
    libc::SYS_keyctl,
    libc::SYS_add_key,
    libc::SYS_request_key,
    libc::SYS_userfaultfd,
    libc::SYS_io_uring_setup,
    libc::SYS_io_uring_enter,
    libc::SYS_io_uring_register,
    libc::SYS_mknodat,
    libc::SYS_personality,
    #[cfg(target_arch = "x86_64")]
    libc::SYS_mknod,
    #[cfg(target_arch = "x86_64")]
    libc::SYS_iopl,
    #[cfg(target_arch = "x86_64")]
    libc::SYS_ioperm,
    #[cfg(target_arch = "x86_64")]
    libc::SYS_modify_ldt,
    #[cfg(target_arch = "x86_64")]
    libc::SYS_fork,
    #[cfg(target_arch = "x86_64")]
    libc::SYS_vfork,
];

#[cfg(target_arch = "x86_64")]
const ARCHITECTURE: u32 = 0xc000_003e;
#[cfg(target_arch = "aarch64")]
const ARCHITECTURE: u32 = 0xc000_00b7;

/// The program that the kernel asks at each call: [`NEVER`], a process, which a clone without a thread's flag would be,
/// and sockets of other kinds than to files and to the network are refused.
fn refuses() -> Vec<libc::sock_filter> {
    // The offsets in a seccomp_data: the call, the architecture, the first argument's lower half.
    const CALL: u32 = 0;
    const FOR: u32 = 4;
    const FIRST: u32 = 16;
    const LOADS: u32 = libc::BPF_LD | libc::BPF_W | libc::BPF_ABS;
    const IS: u32 = libc::BPF_JMP | libc::BPF_JEQ | libc::BPF_K;
    const HAS: u32 = libc::BPF_JMP | libc::BPF_JSET | libc::BPF_K;
    const FROM: u32 = libc::BPF_JMP | libc::BPF_JGE | libc::BPF_K;
    const SAYS: u32 = libc::BPF_RET | libc::BPF_K;
    let does = |code: u32, k: u32, jt: u8, jf: u8| libc::sock_filter {
        code: u16::try_from(code).unwrap_or(u16::MAX),
        jt,
        jf,
        k,
    };
    let refused = |error: c_int| {
        let error = u32::try_from(error).unwrap_or(1);
        does(SAYS, libc::SECCOMP_RET_ERRNO | error, 0, 0)
    };
    let number = |call: c_long| u32::try_from(call).unwrap_or(u32::MAX);
    let mut all = vec![
        does(LOADS, FOR, 0, 0),
        does(IS, ARCHITECTURE, 1, 0),
        refused(libc::EPERM),
        does(LOADS, CALL, 0, 0),
    ];
    #[cfg(target_arch = "x86_64")]
    {
        // The same calls by their other numbers (x32).
        all.extend([does(FROM, 0x4000_0000, 0, 1), refused(libc::EPERM)]);
    }
    #[cfg(not(target_arch = "x86_64"))]
    let _ = FROM;
    for call in NEVER {
        all.extend([does(IS, number(*call), 0, 1), refused(libc::EPERM)]);
    }
    all.extend([
        // Its flags are in memory, where nobody can look from here. Without it the C library takes the older call.
        does(IS, number(libc::SYS_clone3), 0, 1),
        refused(libc::ENOSYS),
        does(IS, number(libc::SYS_clone), 0, 4),
        does(LOADS, FIRST, 0, 0),
        does(HAS, u32::try_from(libc::CLONE_THREAD).unwrap_or(0), 1, 0),
        refused(libc::EPERM),
        does(SAYS, libc::SECCOMP_RET_ALLOW, 0, 0),
        does(IS, number(libc::SYS_socket), 0, 5),
        does(LOADS, FIRST, 0, 0),
        does(IS, u32::try_from(libc::AF_UNIX).unwrap_or(0), 3, 0),
        does(IS, u32::try_from(libc::AF_INET).unwrap_or(0), 2, 0),
        does(IS, u32::try_from(libc::AF_INET6).unwrap_or(0), 1, 0),
        refused(libc::EAFNOSUPPORT),
        does(SAYS, libc::SECCOMP_RET_ALLOW, 0, 0),
    ]);
    all
}

fn asks_for_less() -> anyhow::Result<()> {
    let mut program = refuses();
    let all = libc::sock_fprog {
        len: u16::try_from(program.len())?,
        filter: program.as_mut_ptr(),
    };
    // SAFETY: the program lives through the call, which copies it.
    done("the calls that it never makes", unsafe {
        libc::prctl(
            libc::PR_SET_SECCOMP,
            libc::SECCOMP_MODE_FILTER,
            &raw const all,
        )
    })
}

/// Gives up all that a vmm does not need, for good. To be called by a process with one thread. What this kernel does not
/// have of it. After an error the process is somewhere between, and has to end.
pub fn enters(jail: &Jail) -> anyhow::Result<Vec<&'static str>> {
    sees_its_own(jail)?;
    is_nobody(jail.user)?;
    let lacks = keeps_to_itself(jail.writes.as_deref())?;
    asks_for_less()?;
    Ok(lacks)
}

/// Whether a process that is in it has what a vmm needs.
fn has_what_it_needs() -> anyhow::Result<()> {
    for device in DEVICES {
        let open = std::fs::File::options().read(true).write(true).open(device);
        // A server without the module for quicker networks has no such device, in a jail or not.
        if let Err(error) = open
            && !(device == "/dev/vhost-net" && error.kind() == io::ErrorKind::NotFound)
            && device != "/dev/urandom"
        {
            return Err(error).context(device);
        }
    }
    let threads = std::thread::Builder::new().spawn(|| {});
    ensure!(threads?.join().is_ok(), "it has no second thread");
    Ok(())
}

/// Tries it on a child that ends after: an error says why this server cannot have it, and nothing is changed then.
pub fn is_possible(jail: &Jail) -> anyhow::Result<()> {
    let (mut hears, mut says) = io::pipe()?;
    // SAFETY: this process has one thread, so the child may do whatever it could; it ends without going back.
    let child = unsafe { libc::fork() };
    ensure!(child >= 0, "no child: {}", io::Error::last_os_error());
    if child == 0 {
        drop(hears);
        let tried = enters(jail).and_then(|_| has_what_it_needs());
        if let Err(error) = &tried {
            let _ = write!(says, "{error:#}");
        }
        // SAFETY: ends this process at once.
        unsafe { libc::_exit(c_int::from(tried.is_err())) };
    }
    drop(says);
    let mut why = String::new();
    hears.read_to_string(&mut why)?;
    let mut status = 0;
    // SAFETY: waits for the child made above, and writes into `status`.
    let ended = unsafe { libc::waitpid(child, &raw mut status, 0) };
    ensure!(
        ended == child && libc::WIFEXITED(status) && libc::WEXITSTATUS(status) == 0,
        "{}",
        if why.is_empty() { "it ended" } else { &why }
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs the program as the kernel does, for a call and its first argument.
    fn asked(program: &[libc::sock_filter], architecture: u32, call: u32, first: u32) -> u32 {
        let (mut at, mut has) = (0usize, 0u32);
        loop {
            let does = program[at];
            at += 1;
            let code = u32::from(does.code);
            if code == libc::BPF_LD | libc::BPF_W | libc::BPF_ABS {
                has = match does.k {
                    0 => call,
                    4 => architecture,
                    _ => first,
                };
                continue;
            }
            if code == libc::BPF_RET | libc::BPF_K {
                return does.k;
            }
            let goes = match code & 0xf0 {
                libc::BPF_JEQ => has == does.k,
                libc::BPF_JSET => has & does.k != 0,
                _ => has >= does.k,
            };
            at += usize::from(if goes { does.jt } else { does.jf });
        }
    }

    #[test]
    fn what_no_vmm_asks_is_refused_and_all_else_is_not() {
        let program = refuses();
        let call = |call: c_long, first: c_int| {
            asked(
                &program,
                ARCHITECTURE,
                u32::try_from(call).unwrap(),
                u32::from_ne_bytes(first.to_ne_bytes()),
            )
        };
        let no = |error: c_int| libc::SECCOMP_RET_ERRNO | u32::try_from(error).unwrap();
        for never in NEVER {
            assert_eq!(call(*never, 0), no(libc::EPERM), "{never}");
        }
        for does in [
            libc::SYS_read,
            libc::SYS_ioctl,
            libc::SYS_mmap,
            libc::SYS_openat,
            libc::SYS_futex,
            libc::SYS_memfd_create,
            libc::SYS_exit_group,
        ] {
            assert_eq!(call(does, 0), libc::SECCOMP_RET_ALLOW, "{does}");
        }
        let thread = libc::CLONE_VM | libc::CLONE_FILES | libc::CLONE_SIGHAND | libc::CLONE_THREAD;
        assert_eq!(call(libc::SYS_clone, thread), libc::SECCOMP_RET_ALLOW);
        assert_eq!(call(libc::SYS_clone, libc::SIGCHLD), no(libc::EPERM));
        assert_eq!(call(libc::SYS_clone3, 0), no(libc::ENOSYS));
        for (family, may) in [
            (libc::AF_UNIX, true),
            (libc::AF_INET, true),
            (libc::AF_INET6, true),
            (libc::AF_NETLINK, false),
            (libc::AF_PACKET, false),
            (libc::AF_VSOCK, false),
        ] {
            let says = if may {
                libc::SECCOMP_RET_ALLOW
            } else {
                no(libc::EAFNOSUPPORT)
            };
            assert_eq!(call(libc::SYS_socket, family), says, "{family}");
        }
        let other = asked(&program, 0x4000_0003, 11, 0);
        assert_eq!(other, no(libc::EPERM), "the calls of 32 bits");
    }
}
