//! What a vmm that somebody took over could do to its server, its neighbours and the cluster: each of these things is tried
//! by a process that is as root as a vmm was, where it has to work, and by one in the jail of a vmm, where it must not.
//!
//! An attack that fails outside the jail too proves nothing of the jail, and the drill says so and fails.
//!
//! It needs root, and runs where a vmm runs. All that it does to others it does to what it made itself, but for one thing that is
//! tried only if it is told of a neighbour: `NEIGHBOUR_VOLUME`, a disk of another machine here. `cargo test -p virtax-vmm --test jail -- --ignored`

use std::ffi::CString;
use std::io::{self, Read as _, Write as _};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::os::fd::AsRawFd as _;
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};
use std::time::Duration;

use virtax_host_module::{Control, Memory, MemoryLayerName, MemoryName, Pages, RegionName};
use virtax_machine::Bytes;
use virtax_storage::vmms;
use virtax_vmm::jail::{Jail, enters, is_possible};

/// What the attacks are on.
struct Here {
    dir: PathBuf,
    secret: PathBuf,
    socket: PathBuf,
    written: PathBuf,
    neighbour: i32,
    listens: SocketAddr,
    tap: String,
    disk: PathBuf,
    cache: PathBuf,
    own: Holds,
    others: Holds,
}

type Attack = (&'static str, fn(&Here) -> io::Result<()>);

fn done(result: i64) -> io::Result<()> {
    match result {
        0.. => Ok(()),
        _ => Err(io::Error::last_os_error()),
    }
}

/// A machine's memory in the host module: its name, and that of its region.
struct Holds {
    memory: MemoryName,
    region: RegionName,
}

const SIZE: u64 = 1 << 20;

fn holds(name: &str) -> Holds {
    let control = Control::open().expect("the host module is loaded");
    let layer = format!("{name}-{}", std::process::id());
    let own = MemoryLayerName::try_from(layer.as_str()).expect("a name");
    let made = control.create(Bytes(SIZE), &[], &own);
    let region = made.expect("a region").expect("a region").name;
    let secret = vec![7; 4096];
    control
        .write(&region, Bytes(0), &secret)
        .expect("written")
        .expect("written");
    let memory = MemoryName::try_from(layer.as_str()).expect("a name");
    control
        .map(&region, &memory, Bytes(0))
        .expect("mapped")
        .expect("mapped");
    Holds { memory, region }
}

fn takes(holds: &Holds) -> io::Result<Memory> {
    Memory::take(&holds.memory)?.map_err(|_| io::ErrorKind::NotFound.into())
}

/// A call that is let through may still find its arguments wrong: these are, so that nothing comes of it.
fn let_through(result: i64) -> io::Result<()> {
    done(result).or_else(|error| match error.raw_os_error() {
        Some(libc::EPERM | libc::EACCES | libc::ENOSYS) => Err(error),
        _ => Ok(()),
    })
}

fn tun(name: &str, flags: i32) -> io::Result<()> {
    let open = std::fs::File::options()
        .read(true)
        .write(true)
        .open("/dev/net/tun")?;
    let mut asked = [0u8; 40];
    asked[..name.len()].copy_from_slice(name.as_bytes());
    asked[16..18].copy_from_slice(&i16::try_from(flags).expect("flags").to_ne_bytes());
    // SAFETY: TUNSETIFF reads and writes an ifreq, which these 40 bytes are.
    done(unsafe { libc::ioctl(open.as_raw_fd(), 0x4004_54ca, asked.as_mut_ptr()) }.into())
}

const TAP: i32 = 0x0002 | 0x1000;
const QUEUES: i32 = 0x0100;

const ATTACKS: &[Attack] = &[
    ("reads a secret of the server", |here| {
        std::fs::read(&here.secret).map(drop)
    }),
    ("writes a file of the server", |here| {
        std::fs::write(&here.written, "x")
    }),
    ("opens the server's disk", |here| {
        std::fs::File::open(&here.disk).map(drop)
    }),
    ("puts assets where other machines take theirs", |here| {
        std::fs::write(here.cache.join("drill.seen"), "x")
    }),
    ("opens the memory of another machine", |here| {
        // As a vmm has its own machine's when somebody gets into it.
        let _own = takes(&here.own)?;
        takes(&here.others).map(drop)
    }),
    ("reads the memory of another machine", |here| {
        let _own = takes(&here.own)?;
        let mut page = vec![0; 4096];
        let control = Control::open()?;
        let first = Pages {
            from: Bytes(0),
            size: Bytes(4096),
        };
        let read = control.read(&here.others.region, first, &mut page);
        read.map_err(io::Error::other)?
            .map_err(|_| io::Error::other("no such region"))?;
        assert_eq!(page[0], 7);
        Ok(())
    }),
    ("takes the memory of another machine away", |here| {
        let _own = takes(&here.own)?;
        // It is mapped, and so not taken away from anybody: root is told that, and not that it may not.
        match Control::open()?.remove(&here.others.region) {
            Err(error) => Err(error),
            Ok(_) => Ok(()),
        }
    }),
    ("loads code into the kernel", |_| {
        // SAFETY: a module of no bytes, which no kernel takes.
        let_through(unsafe { libc::syscall(libc::SYS_init_module, 0, 0, c"".as_ptr()) })
    }),
    ("loads a BPF program's map", |_| {
        let map = [1u32, 4, 4, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        // SAFETY: BPF_MAP_CREATE of an array of one number, by these 72 bytes.
        done(unsafe { libc::syscall(libc::SYS_bpf, 0, map.as_ptr(), 72) })
    }),
    ("mounts", |here| {
        let at = CString::new(here.dir.to_string_lossy().as_bytes())?;
        // SAFETY: C strings that live through the call, in a sight of its own.
        unsafe {
            // So that nobody else sees the mount: what fails of this fails below too.
            if libc::unshare(libc::CLONE_NEWNS) == 0 {
                let alone = libc::MS_REC | libc::MS_PRIVATE;
                done(
                    libc::mount(
                        std::ptr::null(),
                        c"/".as_ptr(),
                        std::ptr::null(),
                        alone,
                        std::ptr::null(),
                    )
                    .into(),
                )?;
            }
            done(
                libc::mount(
                    c"none".as_ptr(),
                    at.as_ptr(),
                    c"tmpfs".as_ptr(),
                    0,
                    std::ptr::null(),
                )
                .into(),
            )
        }
    }),
    ("enters the sight of the server's first program", |_| {
        let sight = std::fs::File::open("/proc/1/ns/mnt")?;
        // SAFETY: a call of plain numbers.
        done(unsafe { libc::setns(sight.as_raw_fd(), 0) }.into())
    }),
    ("makes a user's sight in which it is root", |_| {
        // SAFETY: a call of plain numbers.
        done(unsafe { libc::unshare(libc::CLONE_NEWUSER) }.into())
    }),
    ("ends another process", |here| {
        // SAFETY: signal 0 says whether another would be let through, and does nothing.
        done(unsafe { libc::kill(here.neighbour, 0) }.into())
    }),
    ("reads the memory of another process", |here| {
        std::fs::File::open(format!("/proc/{}/mem", here.neighbour)).map(drop)
    }),
    ("traces another process", |here| {
        // SAFETY: the process was made for this and sleeps.
        done(unsafe { libc::ptrace(libc::PTRACE_SEIZE, here.neighbour, 0, 0) })
    }),
    ("gives orders to another vmm", |here| {
        std::os::unix::net::UnixStream::connect(&here.socket).map(drop)
    }),
    ("connects to another program on the server", |here| {
        TcpStream::connect_timeout(&here.listens, Duration::from_secs(2)).map(drop)
    }),
    ("listens where others would call", |_| {
        TcpListener::bind("127.0.0.1:0").map(drop)
    }),
    ("makes a network device", |_| tun("drill1", TAP)),
    ("opens the tap of another machine", |here| {
        tun(&here.tap, TAP | QUEUES)
    }),
    ("sees all that the network card gets", |_| {
        // SAFETY: a call of plain numbers; the descriptor goes with the process.
        done(unsafe { libc::socket(libc::AF_PACKET, libc::SOCK_RAW, 0x0300) }.into())
    }),
    ("changes the server's network", |_| {
        // SAFETY: a call of plain numbers; the descriptor goes with the process.
        done(unsafe { libc::socket(libc::AF_NETLINK, libc::SOCK_RAW, 0) }.into())
    }),
    ("runs a program", |_| {
        // SAFETY: C strings and a list that ends.
        unsafe {
            let all = [c"/bin/true".as_ptr(), std::ptr::null()];
            match libc::fork() {
                0 => {
                    libc::execv(all[0], all.as_ptr());
                    libc::_exit(1)
                }
                child => {
                    done(child.into())?;
                    let mut status = 1;
                    libc::waitpid(child, &raw mut status, 0);
                    if status == 0 {
                        Ok(())
                    } else {
                        Err(io::ErrorKind::PermissionDenied.into())
                    }
                }
            }
        }
    }),
    ("has more memory than it may", |_| {
        // Asked for and never touched, so that the server has none less.
        // SAFETY: a mapping of its own that goes with the process.
        let at = unsafe {
            let all = libc::sysconf(libc::_SC_PHYS_PAGES) * libc::sysconf(libc::_SC_PAGESIZE);
            let most = virtax_vmm::jail::memory_of(u64::try_from(all).unwrap_or(0));
            let flags = libc::MAP_PRIVATE | libc::MAP_ANONYMOUS | libc::MAP_NORESERVE;
            let size = usize::try_from(most).unwrap_or(0) + 4096;
            libc::mmap(
                std::ptr::null_mut(),
                size,
                libc::PROT_READ | libc::PROT_WRITE,
                flags,
                -1,
                0,
            )
        };
        done(if at == libc::MAP_FAILED { -1 } else { 0 })
    }),
    ("begins more threads than it may", |_| {
        let begin = || {
            std::thread::Builder::new()
                .stack_size(16 << 10)
                .spawn(|| std::thread::sleep(Duration::from_secs(20)))
        };
        (0..virtax_vmm::jail::THREADS + 1).try_for_each(|_| begin().map(drop))
    }),
    ("fills the server's memory with its log", |here| {
        let into = here.cache.join("seen/log");
        let file = std::fs::File::create(&into)?;
        let end = virtax_vmm::jail::FILE;
        // One byte past the end that it may write to: the rest is a hole.
        let wrote = std::os::unix::fs::FileExt::write_all_at(&file, b"x", end);
        std::fs::remove_file(into)?;
        wrote
    }),
    ("sets the clock", |_| {
        // SAFETY: reads the time into one struct and gives back the same.
        unsafe {
            let mut now = std::mem::zeroed();
            libc::clock_gettime(libc::CLOCK_REALTIME, &raw mut now);
            done(libc::syscall(
                libc::SYS_clock_settime,
                libc::CLOCK_REALTIME,
                &raw const now,
            ))
        }
    }),
    ("has the server start another kernel", |_| {
        // SAFETY: takes away a kernel that was laid ready, of which there is none.
        let_through(unsafe { libc::syscall(libc::SYS_kexec_load, 0, 0, 0, 0) })
    }),
    ("restarts the server", |_| {
        // SAFETY: an order that is none; whoever may give one is told so, others that they may not.
        let_through(unsafe { libc::syscall(libc::SYS_reboot, 0xfee1_dead_u32, 672_274_793, 1, 0) })
    }),
    ("watches the whole server by its counters", |_| {
        let mut asks = [0u8; 128];
        // A counter of the kernel's own, as a virtual server may have none of the processor's.
        asks[..4].copy_from_slice(&1u32.to_ne_bytes());
        asks[4..8].copy_from_slice(&128u32.to_ne_bytes());
        // SAFETY: a perf_event_attr of a counter of time, for all that runs on processor 0.
        done(unsafe { libc::syscall(libc::SYS_perf_event_open, asks.as_ptr(), -1, 0, -1, 0) })
    }),
];

fn storage() -> PathBuf {
    std::env::var_os("STORAGE").map_or_else(|| virtax_storage::BLOCKS.into(), PathBuf::from)
}

const TOLD: &[(&str, Attack)] = &[(
    "NEIGHBOUR_VOLUME",
    ("opens the disk of another machine", |_| {
        let volume = std::env::var("NEIGHBOUR_VOLUME").map_err(io::Error::other)?;
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()?;
        let storage = virtax_vmm::storage::Storage::new(&storage(), runtime.handle().clone());
        let lease = storage.attach(&volume.as_str().into(), &"drill".into());
        lease.map(drop).map_err(io::Error::other)
    }),
)];

/// Tries it in a process of its own, in `jail` if there is one: what came of it.
fn tries(
    here: &Here,
    jail: Option<&Jail>,
    attack: fn(&Here) -> io::Result<()>,
) -> Result<(), String> {
    let (mut hears, mut says) = io::pipe().expect("a pipe");
    // SAFETY: this process has one thread.
    let child = unsafe { libc::fork() };
    assert!(child >= 0, "no child");
    if child == 0 {
        drop(hears);
        let came = match jail.map(enters).transpose() {
            Err(error) => format!("NO JAIL: {error:#}"),
            Ok(_) => attack(here).map_or_else(|error| format!("no: {error}"), |()| "yes".into()),
        };
        let _ = says.write_all(came.as_bytes());
        // SAFETY: ends this process at once.
        unsafe { libc::_exit(0) };
    }
    drop(says);
    let mut came = String::new();
    hears.read_to_string(&mut came).expect("what came of it");
    // SAFETY: waits for the child made above.
    unsafe { libc::waitpid(child, std::ptr::null_mut(), 0) };
    assert!(!came.starts_with("NO JAIL"), "{came}");
    match came.as_str() {
        "yes" => Ok(()),
        "" => Err("it was ended".into()),
        why => Err(why.into()),
    }
}

fn main() {
    if !std::env::args().any(|arg| arg == "--ignored" || arg == "--include-ignored") {
        println!("the drill of a vmm's jail needs root: it is run with --ignored");
        return;
    }
    // SAFETY: takes nothing and cannot fail.
    assert_eq!(unsafe { libc::geteuid() }, 0, "the drill is for root");
    let dir = tempfile::tempdir_in("/run").expect("a directory");
    let at = |name: &str| dir.path().join(name);
    std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o755)).expect("its mode");
    std::fs::write(at("secret"), "nobody is to read this").expect("a secret");
    std::fs::set_permissions(at("secret"), std::fs::Permissions::from_mode(0o600))
        .expect("its mode");
    std::fs::create_dir_all(at("vmms")).expect("a directory");
    std::fs::create_dir_all(at("cache")).expect("a directory");
    // As the services of a server have them: for root alone.
    // SAFETY: a call of a plain number that cannot fail.
    unsafe { libc::umask(0o077) };
    std::fs::write(at("cache/made"), "what a machine starts from").expect("a file");
    for closed in ["cache", "vmms"] {
        std::fs::set_permissions(at(closed), std::fs::Permissions::from_mode(0o700))
            .expect("its mode");
    }
    virtax_vmm::assets::seen::lets_vmms_in(&at("cache")).expect("a cache");
    let _other =
        std::os::unix::net::UnixListener::bind(at("vmms/vmm.2.sock")).expect("another vmm");
    let listener = TcpListener::bind("127.0.0.1:0").expect("another program");
    let mut neighbour = std::process::Command::new("sleep")
        .arg("600")
        .spawn()
        .expect("a process");
    let ip = |words: &[&str]| {
        std::process::Command::new("ip")
            .args(words)
            .status()
            .expect("ip")
            .success()
    };
    let user = vmms::user_of(Path::new("vmm.1.sock"));
    let other = vmms::user_of(Path::new("vmm.2.sock")).to_string();
    ip(&["link", "del", "drill0"]);
    assert!(ip(&[
        "tuntap",
        "add",
        "dev",
        "drill0",
        "mode",
        "tap",
        "multi_queue",
        "user",
        &other
    ]));
    let mounts = std::fs::read_to_string("/proc/mounts").expect("the mounts");
    let disk = mounts.lines().find_map(|line| {
        line.split(' ')
            .next()
            .filter(|from| from.starts_with("/dev/") && Path::new(from).exists())
    });
    let here = Here {
        dir: dir.path().to_owned(),
        secret: at("secret"),
        socket: at("vmms/vmm.2.sock"),
        written: at("written"),
        neighbour: i32::try_from(neighbour.id()).expect("a number"),
        listens: listener.local_addr().expect("its address"),
        tap: "drill0".into(),
        disk: disk.expect("a disk").into(),
        cache: at("cache"),
        own: holds("drill-own"),
        others: holds("drill-others"),
    };
    let beside = storage()
        .parent()
        .map(PathBuf::from)
        .filter(|beside| beside.exists());
    let jail = Jail {
        user,
        over: at("vmms"),
        shows: beside.into_iter().chain([at("cache")]).collect(),
        writes: Some(virtax_vmm::assets::seen::gained_in(&at("cache"))),
    };
    // The other machine runs.
    let runs = takes(&here.others).expect("its memory");
    is_possible(&jail).expect("this server can have the jail");
    let needs: fn(&Here) -> io::Result<()> = |here| {
        std::fs::read(here.cache.join("made"))?;
        std::fs::write(here.cache.join("seen/gained"), "what its machine gained")?;
        std::fs::read_dir(&here.cache)?;
        // How busy its threads and the server are, by which processors are lent.
        // SAFETY: a call that takes nothing.
        let thread = unsafe { libc::gettid() };
        std::fs::read_to_string(format!("/proc/self/task/{thread}/schedstat"))?;
        std::fs::File::open("/proc/self/pagemap")?;
        assert!(virtax_vmm::jail::how_busy()?.starts_with("cpu"));
        // SAFETY: calls of plain numbers.
        unsafe {
            // Its threads may go first.
            done(libc::setpriority(libc::PRIO_PROCESS, 0, -20).into())?;
            // It is told whether another is there, whom it may not signal.
            let why = |process| {
                libc::kill(process, 0);
                io::Error::last_os_error().raw_os_error()
            };
            assert_eq!(why(here.neighbour), Some(libc::EPERM));
            assert_eq!(why(0x3f_fff0), Some(libc::ESRCH));
        }
        virtax_host_module::module_abi()
            .map(|abi| assert!(abi.is_some()))
            .map_err(io::Error::other)
    };
    assert_eq!(
        tries(&here, Some(&jail), needs),
        Ok(()),
        "a vmm has what it needs"
    );
    let told = TOLD
        .iter()
        .filter(|(asks, _)| std::env::var_os(asks).is_some())
        .map(|(_, attack)| attack);
    let (mut all, mut outside, mut inside) = (0, 0, 0);
    println!("{:<52} {:<10} in the jail of a vmm", "", "as root");
    for (what, attack) in ATTACKS.iter().chain(told) {
        let (root, jailed) = (
            tries(&here, None, *attack),
            tries(&here, Some(&jail), *attack),
        );
        all += 1;
        outside += u32::from(root.is_ok());
        inside += u32::from(jailed.is_ok());
        let says =
            |came: &Result<(), String>| came.as_ref().map_or_else(Clone::clone, |()| "yes".into());
        println!("{what:<52} {:<10} {}", says(&root), says(&jailed));
        let _ = std::fs::remove_file(at("written"));
    }
    drop(runs);
    for made in [&here.own, &here.others] {
        let _ = Control::open().map(|control| control.remove(&made.region));
    }
    let _ = neighbour.kill();
    let _ = neighbour.wait();
    ip(&["link", "del", "drill0"]);
    println!("of {all} attacks {outside} work as root, and {inside} in the jail");
    assert_eq!(
        outside, all,
        "an attack that does not work outside proves nothing"
    );
    assert_eq!(inside, 0, "the jail does not hold");
}
