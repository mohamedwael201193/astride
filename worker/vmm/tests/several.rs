//! A real Linux on several halves in one host, each half a vmm of its own: home
//! and those that lend, which are killed here as a server that loses power
//! ends. worker/try/halves/several prepares what these tests boot and runs them.
//!
//! The machine has four processors. The first ones are home's, and the last one
//! or two are sent to the halves that lend, one to each. What runs in it are the
//! programs of worker/try/halves, which check every word they write.
//!
//! A half may go at any moment and nothing goes with it: the programs that ran
//! there go on at home, and what they did is there once, not twice and not in
//! part. So the halves are killed at moments that nobody chose. Only a program
//! that writes more than the line carries may end with its half, and home says so
//! before.
//!
//! Beside each test stands its control: the same check of a machine in which
//! something is wrong on purpose, and there it has to fail.
#![cfg(target_arch = "x86_64")]

use std::collections::HashSet;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use prost::Message;
use tokio_stream::StreamExt as _;
use tonic::transport::Channel;
use virtax_host_module::{Control, MemoryLayerName, MemoryName, RegionName};
use virtax_init_proto::init;
use virtax_machine::{Bytes, proto as machine};
use virtax_vmm::proto::halves_request::Order;
use virtax_vmm::vmm_client::VmmClient;
use virtax_vmm::*;

const CPUS: u32 = 4;
const MIB: u64 = 1 << 20;
/// A slow server, one that is a virtual machine itself, is given so many times as long.
fn slow() -> u32 {
    static OF: std::sync::LazyLock<u32> = std::sync::LazyLock::new(|| {
        std::env::var("SEVERAL_SLOW").map_or(1, |many| many.parse().expect("a number"))
    });
    *OF
}
/// How long anything may take that takes a moment on a server with time to spare.
fn patience() -> Duration {
    Duration::from_secs(45) * slow()
}
/// How late a timer of a processor that sleeps elsewhere may be, in milliseconds: it is looked
/// at once a second there, and gone off once the server gives that processor a turn.
fn late() -> String {
    (1000 + 500 * slow()).to_string()
}
/// How soon after a loss it has to be known what comes of the machine: a half
/// is taken for gone after 5 seconds of silence, and at once when its vmm ends.
const KNOWN_WITHIN: Duration = Duration::from_secs(20);
/// How many rounds the one program does that keeps each on the disk before it
/// goes on: a server's disk is at home, so that takes far longer from another
/// half.
const ON_DISK: usize = 24;

fn wanted(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| panic!("{name} is not set"))
}

fn held<T>(of: &Mutex<T>) -> MutexGuard<'_, T> {
    of.lock().expect("not poisoned")
}

/// What a test did, in a line for whoever watches, and in the table that
/// VIRTAX_TRY_TABLE names.
fn did(test: &str, what: &str) {
    println!("several: {test}: {what}");
    let Ok(table) = std::env::var("VIRTAX_TRY_TABLE") else {
        return;
    };
    let mut table = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(table)
        .expect("the table is there");
    writeln!(table, "| {test} | {} |", what.replace('|', "/")).expect("a line of the table");
}

/// A vmm of its own: a process, whose log is a file.
struct Vmm {
    child: Child,
    log: PathBuf,
    orders: VmmClient<Channel>,
}

impl Vmm {
    async fn start(work: &Path, name: &str) -> Self {
        let (socket, log) = (
            work.join(format!("{name}.sock")),
            work.join(format!("{name}.log")),
        );
        let into = std::fs::File::create(&log).expect("a log");
        let mut child = Command::new(env!("CARGO_BIN_EXE_virtax-vmm"))
            .arg("--orders")
            .arg(&socket)
            .arg("--assets")
            .arg(work.join(format!("{name}.assets")))
            .stdout(into.try_clone().expect("a log"))
            .stderr(into)
            .stdin(Stdio::null())
            .spawn()
            .expect("the vmm starts");
        let since = Instant::now();
        let mut orders = VmmClient::new(virtax_program::unix_channel(&socket));
        while orders.holding(HoldingRequest::default()).await.is_err() {
            let ended = child.try_wait().expect("the vmm is there");
            assert!(ended.is_none(), "{name} ended: {}", said(&log));
            assert!(since.elapsed() < patience(), "{name} takes no orders");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        Self { child, log, orders }
    }

    /// Ends it as a loss of power would: it has no time to say anything.
    fn kill(&mut self) {
        self.child.kill().expect("the vmm is killed");
    }

    /// Holds it where it is, with its connections open.
    fn holds_still(&self) {
        let vmm = i32::try_from(self.child.id()).expect("a process");
        // SAFETY: the call sends a signal to a child of this process that was not waited for yet.
        assert_eq!(unsafe { libc::kill(vmm, libc::SIGSTOP) }, 0);
    }
}

impl Drop for Vmm {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// The last lines of a log.
fn said(log: &Path) -> String {
    let all = std::fs::read(log).unwrap_or_default();
    let all = String::from_utf8_lossy(&all);
    let lines: Vec<_> = all.lines().collect();
    lines[lines.len().saturating_sub(40)..].join("\n")
}

/// The machine's memory at home, in the host module.
struct Region {
    control: Control,
    region: RegionName,
}

impl Region {
    fn make(name: &str, size: u64) -> Self {
        let control = Control::open().expect("the host module is loaded");
        let own = MemoryLayerName::try_from(name).expect("a name");
        let region = control
            .create(Bytes(size), &[], &own)
            .expect("the host module answers")
            .expect("a memory")
            .name;
        control
            .map(
                &region,
                &MemoryName::try_from(name).expect("a name"),
                Bytes(0),
            )
            .expect("the host module answers")
            .expect("the memory has a name");
        Self { control, region }
    }
}

impl Drop for Region {
    fn drop(&mut self) {
        let removed = self.control.remove(&self.region);
        // What stays there takes room of the server's until the module goes.
        if !matches!(removed, Ok(Ok(_))) {
            println!("the machine's memory stays in the host module: {removed:?}");
        }
    }
}

/// What a program in the machine said, and how it ended.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Ran {
    output: String,
    ended: String,
}

/// A program that runs in the machine.
struct Program {
    output: Arc<Mutex<String>>,
    runs: tokio::task::JoinHandle<Ran>,
}

impl Program {
    /// Waits until it has said so much.
    async fn says(&self, what: &str) {
        let since = Instant::now();
        while !held(&self.output).contains(what) {
            assert!(!self.runs.is_finished(), "a program ended too early");
            assert!(
                since.elapsed() < patience(),
                "a program does not say {what}"
            );
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }

    async fn ends(self) -> Ran {
        self.ends_within(patience()).await
    }

    async fn ends_within(self, within: Duration) -> Ran {
        tokio::time::timeout(within, self.runs)
            .await
            .expect("the program ends")
            .expect("its end is heard of")
    }
}

/// What became of a machine that lost a half.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Came {
    /// Every processor of it runs programs, and they compute right.
    GoesOn,
    Ended(String),
    Silence,
}

struct Machine {
    home: Vmm,
    others: Vec<Vmm>,
    /// What the host module has its memory under.
    name: String,
    // After the vmms: the host module takes back what nobody has.
    _memory: Region,
    work: tempfile::TempDir,
}

/// A test that fails says what the vmms had to say.
impl Drop for Machine {
    fn drop(&mut self) {
        if std::thread::panicking() {
            for vmm in std::iter::once(&self.home).chain(&self.others) {
                println!("{}:\n{}", vmm.log.display(), said(&vmm.log));
            }
            let console = said(&self.work.path().join("console.log"));
            println!("the machine's console:\n{console}");
        }
    }
}

/// What a machine is to be like.
#[derive(Clone, Copy)]
struct Shape {
    memory: u64,
    /// How many processors each half that lends is to have.
    others: &'static [u32],
    /// How much of the memory a half may hold, when no half may hold all.
    room: Option<u64>,
    /// How much the host module keeps in memory before it puts away what is used least:
    /// with that home goes on without the others though it has no room for all.
    keep: Option<u64>,
    /// Tell the machine's kernel of a node for each half, with this much
    /// memory in each.
    nodes: Option<u64>,
}

const SMALL: Shape = Shape {
    memory: 512 * MIB,
    others: &[1, 1],
    room: None,
    keep: None,
    nodes: None,
};

impl Machine {
    /// Boots one, and puts it on its halves with no processor away yet.
    async fn new(shape: Shape) -> Self {
        let work = tempfile::tempdir_in(wanted("VIRTAX_TRY_WORK")).expect("a directory");
        let at = work.path();
        for disk in ["root", "data"] {
            let from = PathBuf::from(wanted("VIRTAX_TRY_DISKS")).join(format!("{disk}.ext4"));
            std::fs::copy(from, at.join(disk)).expect("a disk of its own");
        }
        let name = format!("several-{}", at.file_name().expect("a name").display());
        let memory = Region::make(&name, shape.memory);
        let mut home = Vmm::start(at, "home").await;
        listens(&mut home, at.join("console.log")).await;
        let taken = home.orders.take(asks(shape, at, &name)).await;
        taken.expect("the vmm takes the machine");
        let starts = home.orders.start(StartRequest::default()).await;
        starts.expect("the machine starts");
        let mut machine = Self {
            home,
            others: Vec::new(),
            name,
            _memory: memory,
            work,
        };
        machine.is_up().await;
        machine.goes_on_others(shape).await;
        machine
    }

    async fn is_up(&mut self) {
        let since = Instant::now();
        let request = init::BeginRequest {
            run: Some(init::Run {
                command: vec!["/bin/sleep".into(), "infinity".into()],
                ..Default::default()
            }),
            machine: "several".into(),
            name: Some("several".into()),
            mounts: vec![init::Mount {
                block: "data".into(),
                at: "/data".into(),
            }],
            ..Default::default()
        };
        loop {
            let call = calls(&mut self.home.orders, "/virtax.init.Init/Begin", &request);
            match tokio::time::timeout(Duration::from_secs(10), call).await {
                Ok(Ok(_)) => return,
                other => assert!(
                    since.elapsed() < patience(),
                    "init does not answer: {:?}\n{}",
                    other.map(|answered| answered.map(|_| ())),
                    said(&self.home.log)
                ),
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }

    async fn goes_on_others(&mut self, shape: Shape) {
        let mut lenders = Vec::new();
        for most in shape.others {
            let name = format!("other-{}", self.others.len());
            let mut other = Vmm::start(self.work.path(), &name).await;
            let lends = other.orders.lend(LendRequest {
                machine: "several".into(),
                at: "127.0.0.1".into(),
                memory: shape.memory,
                room: shape.room.unwrap_or(0),
            });
            let lends = lends.await.expect("it lends").into_inner();
            lenders.push(HalvesLender {
                with: format!("127.0.0.1:{}", lends.port),
                key: lends.key,
                most: *most,
                room: shape.room.unwrap_or(0),
            });
            self.others.push(other);
        }
        let since = Instant::now();
        while self.asks(Order::Look(HalvesLook {})).await.starting {
            assert!(since.elapsed() < patience(), "the kernel is starting still");
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        let many = lenders.len();
        let room = shape.room.unwrap_or(0);
        let parted = self
            .asks(Order::Part(HalvesPart {
                lenders,
                room,
                keep: shape.keep.unwrap_or(0),
            }))
            .await;
        assert!(parted.parted && parted.lenders as usize == many);
        // From here on processors move when a test says so.
        self.sends(&[]).await;
    }

    /// Brings the machine together at home, from the half that is left if one is,
    /// and puts it on new ones.
    async fn is_on_others_again(&mut self, shape: Shape) {
        let gathered = self.asks(Order::Gather(HalvesGather {})).await;
        assert!(!gathered.parted);
        self.others.clear();
        self.goes_on_others(shape).await;
    }

    /// The halves that the host module has of vmms that are no more.
    fn left_behind(&self) -> Vec<String> {
        let control = Control::open().expect("the host module is loaded");
        let listed = control.regions().expect("the module answers");
        let names = listed.unwrap_or_default().into_iter();
        let of = |name: &String| name.strip_prefix("half-")?.split('-').next()?.parse().ok();
        names
            .map(|one| one.own.to_string())
            .filter(|name| {
                of(name).is_some_and(|vmm: u32| !Path::new(&format!("/proc/{vmm}")).exists())
            })
            .collect()
    }

    async fn asks(&mut self, order: Order) -> HalvesAnswer {
        let request = HalvesRequest { order: Some(order) };
        match self.home.orders.halves(request).await {
            Ok(answer) => answer.into_inner(),
            Err(status) => panic!("{}\n{}", status.message(), said(&self.home.log)),
        }
    }

    async fn sends(&mut self, cpus: &[u32]) {
        let moves = HalvesMoves {
            send: cpus.to_vec(),
            fetch: Vec::new(),
        };
        let mut away = self.asks(Order::Moves(moves)).await.away;
        away.retain(|cpu| cpus.contains(cpu));
        assert_eq!(away, cpus, "these are away");
    }

    fn runs(&self, words: &[&str]) -> Program {
        let output = Arc::new(Mutex::new(String::new()));
        let request = init::ExecRequest {
            command: words.iter().map(|word| (*word).to_owned()).collect(),
            ..Default::default()
        };
        let (mut orders, saying) = (self.home.orders.clone(), output.clone());
        let runs = tokio::spawn(async move {
            let ended = follows(&mut orders, &request, &saying).await;
            let output = held(&saying).clone();
            Ran {
                output,
                ended: ended.unwrap_or_else(|status| format!("unheard of: {}", status.message())),
            }
        });
        Program { output, runs }
    }

    async fn ran(&self, words: &[&str]) -> Ran {
        self.runs(words).ends().await
    }

    /// Why the machine ended, if it did.
    async fn why_ended(&mut self) -> Option<String> {
        let holding = match self.home.orders.holding(HoldingRequest::default()).await {
            Ok(answer) => answer.into_inner().holding,
            Err(status) => {
                tokio::time::sleep(Duration::from_millis(100)).await;
                let ended = self.home.child.try_wait().expect("it is a child");
                panic!("home's vmm does not answer, and ended with {ended:?}: {status}");
            }
        };
        let Some(holding_answer::Holding::Busy(busy)) = holding else {
            panic!("home's vmm has no machine");
        };
        (busy.phase() == machine::Phase::Stopped).then(|| busy.why_ended.unwrap_or_default())
    }

    /// What comes of the machine, once it is known: it goes on when each of its
    /// processors has run a program that computed right.
    async fn comes_of_it(&mut self, within: Duration) -> Came {
        let since = Instant::now();
        let each: Vec<Program> = (0..CPUS)
            .map(|cpu| self.runs(&["/one", "computes", &cpu.to_string(), "0.2"]))
            .collect();
        while since.elapsed() < within {
            if let Some(why) = self.why_ended().await {
                return match why.is_empty() {
                    true => Came::Silence,
                    false => Came::Ended(why),
                };
            }
            if each.iter().all(|program| program.runs.is_finished()) {
                for program in each {
                    let ran = program.ends().await;
                    if !ran.ended.starts_with("unheard") {
                        is_right(&ran);
                        continue;
                    }
                    // It ended while they ran, and says so in a moment.
                    tokio::time::sleep(Duration::from_millis(500)).await;
                    return match self.why_ended().await {
                        Some(why) if !why.is_empty() => Came::Ended(why),
                        _ => Came::Silence,
                    };
                }
                return Came::GoesOn;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        Came::Silence
    }

    /// The machine goes on: after how long each of its processors had run a program that
    /// computed right. What comes late is told apart from what never comes.
    async fn goes_on(&mut self) -> Duration {
        let since = Instant::now();
        let came = self.comes_of_it(patience().max(KNOWN_WITHIN)).await;
        let took = since.elapsed();
        let load = std::fs::read_to_string("/proc/loadavg").unwrap_or_default();
        println!(
            "several: it is {came:?} after {took:.1?}, at a load of {}",
            load.trim()
        );
        assert_eq!(came, Came::GoesOn);
        assert!(
            took < KNOWN_WITHIN * slow(),
            "it went on only after {took:.1?}"
        );
        took
    }

    /// The processors that are on other halves now.
    async fn away(&mut self) -> Vec<u32> {
        self.asks(Order::Look(HalvesLook {})).await.away
    }

    /// The last line that home's vmm said with this in it, without its colours.
    fn log_line(&self, with: &str) -> String {
        let all = std::fs::read(&self.home.log).unwrap_or_default();
        let all = bare(&String::from_utf8_lossy(&all));
        let line = all.lines().rfind(|line| line.contains(with));
        line.unwrap_or_default().to_owned()
    }

    /// Why it ended, and what the vmm says of that beside it.
    fn with_the_log(&self, why: &str) -> String {
        let line = self.log_line("cannot go on without the half");
        match line.split_once("why=") {
            Some((_, more)) => format!("{why}; {}", more.trim_matches('"')),
            None => why.to_owned(),
        }
    }
}

/// Keeps what the machine's kernel says on its console.
async fn listens(vmm: &mut Vmm, log: PathBuf) {
    let typed = tokio_stream::pending::<ConsoleRequest>();
    let console = vmm.orders.console(typed).await.expect("the console opens");
    let mut written = console.into_inner();
    let mut log = std::fs::File::create(log).expect("a log");
    tokio::spawn(async move {
        while let Some(Ok(characters)) = written.next().await {
            let _ = log.write_all(&characters.bytes);
        }
    });
}

/// How the machine is made: from the disks, the guest kernel and init of this
/// repository.
fn asks(shape: Shape, at: &Path, memory: &str) -> TakeRequest {
    let library = wanted("VIRTAX_TRY_LIBRARY");
    let nodes = shape.nodes.map_or_else(Vec::new, |memory| {
        let home = CPUS - shape.others.iter().sum::<u32>();
        std::iter::once(&home)
            .chain(shape.others)
            .map(|cpus| Node {
                cpus: *cpus,
                memory,
            })
            .collect()
    });
    let blocks = [("boot", "root"), ("data", "data")];
    TakeRequest {
        machine: Some(machine::Machine {
            id: "several".into(),
            cpus: CPUS,
            memory: shape.memory,
            most: Some(machine::Most {
                cpus: CPUS,
                memory: shape.memory,
            }),
            blocks: blocks
                .map(|(name, _)| machine::Block {
                    name: name.into(),
                    volume: name.into(),
                })
                .to_vec(),
            boot: Some(machine::Boot {
                by: machine::boot::By::Kernel.into(),
                block: "boot".into(),
            }),
            nets: Vec::new(),
        }),
        fittings: Some(Fittings {
            interrupt_controller: virtax_vmm::proto::saved::InterruptController::GicV3.into(),
            nodes,
            seen: None,
            boot: Some(fittings::Boot::Kernel(KernelBoot {
                kernel: wanted("VIRTAX_TRY_KERNEL"),
                command_line: format!(
                    "console=ttyS0 panic=-1 root=/dev/pmem0 rootfstype=erofs rootflags=dax ro init=/init/root -- --library {library}"
                ),
                initramfs: None,
            })),
            taps: Vec::new(),
            memory: Some(memory.to_owned()),
            assets: Some(Assets {
                from: vec![wanted("VIRTAX_TRY_ASSETS")],
            }),
            files: blocks
                .map(|(name, file)| File {
                    block: name.into(),
                    file: at.join(file).display().to_string(),
                })
                .to_vec(),
            state: None,
        }),
    }
}

/// One question to the machine's init, whose answers are read to their end.
async fn calls(
    vmm: &mut VmmClient<Channel>,
    method: &str,
    request: &impl Message,
) -> Result<Vec<Characters>, tonic::Status> {
    let mut answers = asked(vmm, method, request).await?;
    let mut all = Vec::new();
    while let Some(answer) = answers.next().await {
        all.push(answer?);
    }
    Ok(all)
}

async fn asked(
    vmm: &mut VmmClient<Channel>,
    method: &str,
    request: &impl Message,
) -> Result<tonic::Streaming<Characters>, tonic::Status> {
    let said = CallRequest {
        method: method.to_owned(),
        said: Some(Characters {
            bytes: request.encode_to_vec(),
        }),
    };
    let answer = vmm.call(tokio_stream::once(said)).await?;
    Ok(answer.into_inner())
}

/// Hears what a program says until it ends: its code, or the signal.
async fn follows(
    vmm: &mut VmmClient<Channel>,
    request: &init::ExecRequest,
    into: &Mutex<String>,
) -> Result<String, tonic::Status> {
    use init::exited::Exited;
    use init::written::Written;
    let mut answers = asked(vmm, "/virtax.init.Init/Exec", request).await?;
    while let Some(answer) = answers.next().await {
        let written = init::Written::decode(answer?.bytes.as_slice())
            .map_err(|error| tonic::Status::internal(error.to_string()))?;
        match written.written {
            Some(Written::Output(bytes) | Written::Errors(bytes)) => {
                held(into).push_str(&String::from_utf8_lossy(&bytes));
            }
            Some(Written::Exited(exited)) => {
                return Ok(match exited.exited {
                    Some(Exited::Code(code)) => code.to_string(),
                    Some(Exited::Signal(signal)) => signal,
                    None => "with no code".into(),
                });
            }
            _ => {}
        }
    }
    Err(tonic::Status::unknown("the machine ended first"))
}

/// The program ended by itself, and found every word as it should be.
fn is_right(ran: &Ran) {
    assert!(
        ran.ended == "0" && ran.output.contains(" 0 wrong"),
        "{ran:?}"
    );
}

/// A program on each processor, all of them the same: each word that one
/// writes comes of all it did before, and it says so in a line for each round.
/// The first of them is at home all along. And one more on the last processor,
/// which also has each line on the disk before it goes on.
struct Work {
    each: Vec<Program>,
    rounds: usize,
    on_disk: Program,
}

impl Work {
    /// Each does so many `rounds`: enough that those that are away have some left
    /// at the last loss.
    fn begins(machine: &Machine, rounds: usize) -> Self {
        let (each_does, on_disk) = (rounds.to_string(), ON_DISK.to_string());
        let each = (0..CPUS).map(|cpu| {
            let mask = format!("{:x}", 1 << cpu);
            machine.runs(&["/bin/taskset", &mask, "/whole", "64", &each_does, "1000000"])
        });
        let last = format!("{:x}", 1 << (CPUS - 1));
        let on_disk = [
            "/bin/taskset",
            &last,
            "/whole",
            "64",
            &on_disk,
            "1000",
            "/data/whole",
        ];
        Self {
            each: each.collect(),
            rounds,
            on_disk: machine.runs(&on_disk),
        }
    }

    /// Waits until each has done so many rounds more, and then for a moment that
    /// nobody chose: those that are away run still.
    async fn does(&self, more: usize) {
        let since = Instant::now();
        let done = || -> Vec<usize> {
            let each = self.each.iter();
            each.map(|one| held(&one.output).lines().count()).collect()
        };
        let before = done();
        while done()
            .iter()
            .zip(&before)
            .any(|(now, was)| *now < (was + more).min(self.rounds))
        {
            let waits = since.elapsed();
            assert!(
                waits < patience(),
                "{:?} rounds, {before:?} before {waits:?}",
                done()
            );
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        let any = std::time::SystemTime::UNIX_EPOCH.elapsed();
        let any = any.expect("a clock").subsec_micros() % 200_000;
        tokio::time::sleep(Duration::from_micros(any.into())).await;
        let mut away = self.each.iter().skip(2);
        assert!(
            !away.any(|one| one.runs.is_finished()),
            "a program ended too early"
        );
    }

    /// Each has said the same as the one at home, line by line, and what was to be
    /// on the disk is there. The longest that one waited between two rounds.
    async fn all_is_there(self, machine: &Machine) -> f64 {
        let mut at_home = None;
        let mut longest: f64 = 0.0;
        for (cpu, program) in self.each.into_iter().enumerate() {
            let ran = program.ends().await;
            assert_eq!(ran.ended, "0", "the program on {cpu}");
            let (rounds, waited) = rounds_of(&ran.output);
            longest = longest.max(waited);
            let right = at_home.get_or_insert_with(|| rounds.clone());
            assert_eq!(right.len(), self.rounds, "rounds of the program at home");
            is_the_same(right, &rounds).unwrap_or_else(|why| panic!("on {cpu}: {why}"));
        }
        let on_disk = ON_DISK.to_string();
        let right = machine.ran(&["/whole", "64", &on_disk, "1000"]).await;
        let right = rounds_of(&right.output).0;
        assert_eq!(right.len(), ON_DISK);
        let said = self.on_disk.ends().await;
        assert_eq!(said.ended, "0", "the program that writes to the disk");
        let kept = machine.ran(&["/bin/cat", "/data/whole"]).await;
        for of in [said, kept] {
            let rounds = rounds_of(&of.output).0;
            is_the_same(&right, &rounds).unwrap_or_else(|why| panic!("of the disk: {why}"));
        }
        longest
    }
}

/// The lines of the rounds, and the longest time between two of them.
fn rounds_of(output: &str) -> (Vec<String>, f64) {
    let longest = |line: &str| {
        line.strip_prefix("longest ")?
            .strip_suffix(" ms")?
            .parse()
            .ok()
    };
    let waited = output.lines().find_map(longest).unwrap_or(0.0);
    let rounds = output.lines().filter(|line| !line.starts_with("longest "));
    (rounds.map(str::to_owned).collect(), waited)
}

/// Whether a program did what the right one did, each round once.
fn is_the_same(right: &[String], other: &[String]) -> Result<(), String> {
    let differs = right
        .iter()
        .zip(other)
        .position(|(one, other)| one != other);
    match differs {
        Some(at) => Err(format!("{:?} stands for {:?}", other[at], right[at])),
        None if right.len() != other.len() => {
            Err(format!("{} rounds for {}", other.len(), right.len()))
        }
        None => Ok(()),
    }
}

/// Kills these halves at one moment, whatever they do. Those that are left are
/// counted anew.
fn kill(machine: &mut Machine, others: &[usize]) {
    for other in others {
        machine.others[*other].kill();
    }
    let mut at = 0..;
    let is_killed = |_: &mut Vmm| at.next().is_some_and(|at| others.contains(&at));
    machine.others.extract_if(.., is_killed).for_each(drop);
}

/// What the vmm said of what was lost, without what stands before it.
fn told(machine: &Machine) -> String {
    let line = machine.log_line("half that is gone go on here");
    let mut words = Vec::new();
    for name in ["pages", "lost_pages", "killed", "given_up", "took"] {
        let found = line.split(' ').find_map(|word| {
            let (key, value) = word.split_once('=')?;
            (key == name).then(|| format!("{} {value}", name.replace('_', " ")))
        });
        words.extend(found);
    }
    words.join(", ")
}

/// A log without its colours.
fn bare(log: &str) -> String {
    let mut plain = String::new();
    let mut inside = false;
    for letter in log.chars() {
        match letter {
            '\u{1b}' => inside = true,
            'm' if inside => inside = false,
            _ if !inside => plain.push(letter),
            _ => {}
        }
    }
    plain
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "boots a machine on several halves: needs KVM, the host module and what worker/try/halves/several prepares"]
async fn programs_on_three_halves_add_to_the_same_words_and_none_is_lost() {
    let mut machine = Machine::new(SMALL).await;
    // They are there before the program begins: all it does is done on three.
    machine.sends(&[2, 3]).await;
    let ran = machine.ran(&["/check", "6", "4"]).await;
    is_right(&ran);
    assert_eq!(machine.away().await, [2, 3]);
    let each = ran
        .output
        .lines()
        .find_map(|line| line.split_once("by each processor:"));
    let (_, each) = each.expect("what each has done");
    let each: Vec<u64> = each
        .split_whitespace()
        .filter_map(|many| many.parse().ok())
        .collect();
    assert!(
        each.len() == 4 && !each.contains(&0),
        "each has its part: {each:?}"
    );
    let sums = ran.output.lines().last().unwrap_or_default();
    did(
        "programs on three halves add to the same words",
        &format!("all is there: {sums}. By each processor, the last two away: {each:?}"),
    );
}

/// Two programs begin on processor 2 and may go to 3, while each processor at home
/// has a program of its own and no time to look for others. Then it says which
/// ones the two are on, as the machine's kernel has it, ten times a second.
const TWO_SHARE: &str = r#"
for mask in 1 2 4 4; do taskset $mask sh -c 'while :; do :; done' & all="$all $!"; [ $mask = 4 ] && two="$two $!"; done
sleep 1
for p in $two; do taskset -p c $p > /dev/null; done
for look in $(seq $LOOKS); do
    on=; for p in $two; do read stat < /proc/$p/stat; set -- $stat; on="$on ${39}"; done
    echo $on; sleep 0.1
done
kill $all"#;

#[tokio::test(flavor = "multi_thread")]
#[ignore = "boots a machine on several halves: needs KVM, the host module and what worker/try/halves/several prepares"]
async fn two_programs_on_one_lent_processor_part_while_home_is_busy() {
    let mut machine = Machine::new(SMALL).await;
    machine.sends(&[2, 3]).await;
    // What looks stays at home: a processor that it left would look for something to do.
    let many = 100 * slow() as usize;
    let looks = machine
        .ran(&[
            "taskset",
            "3",
            "sh",
            "-c",
            &format!("LOOKS={many}{TWO_SHARE}"),
        ])
        .await
        .output;
    let share = |look: &str| look.split(' ').next() == look.split(' ').nth(1);
    let looks: Vec<_> = looks.lines().map(share).collect();
    assert_eq!(looks.len(), many, "it looked as often");
    let shared = looks.iter().filter(|share| **share).count();
    did(
        "two programs share a lent processor while another has nothing to do and home is busy",
        &format!(
            "they part: of {} seconds they shared it for {} ms",
            many / 10,
            shared * 100
        ),
    );
    // Those that nobody parts share it at all looks. Seven runs on a server that was
    // busy with other work had 4 to 32 of 100: how soon it is depends on when a turn ends there.
    // One that is a slow virtual machine itself gives a turn so rarely that it had 82, and once
    // all 100: it is looked at for longer, and they have to part at all.
    let most = if slow() > 1 { many - many / 10 } else { 50 };
    assert!(
        shared <= most,
        "they shared it for {shared} looks of {many}"
    );
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "boots a machine on several halves: needs KVM, the host module and what worker/try/halves/several prepares"]
async fn locks_that_are_alone_on_their_pages_keep_all_others_out() {
    let mut machine = Machine::new(SMALL).await;
    machine.sends(&[2, 3]).await;
    let ran = machine.ran(&["/locks", "10", "4"]).await;
    did(
        "programs on three halves take locks that are alone on their pages, all zeros while they are free",
        ran.output.trim(),
    );
    assert_eq!(ran.ended, "0", "{}", ran.output);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "boots a machine on several halves: needs KVM, the host module and what worker/try/halves/several prepares"]
async fn control_the_same_program_without_its_locks_is_found_wrong() {
    let mut machine = Machine::new(SMALL).await;
    machine.sends(&[2, 3]).await;
    let ran = machine.ran(&["/check-unlocked", "4", "4"]).await;
    assert_eq!(ran.ended, "1", "{ran:?}");
    did(
        "control: the same program without its locks",
        &format!(
            "found wrong, as it has to be: {}",
            ran.output.lines().last().unwrap_or_default()
        ),
    );
}

/// More of them than the machine's kernel takes note of for a lent processor, which sleeps
/// meanwhile; and some that were set at home before the processor went.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "boots a machine on several halves: needs KVM, the host module and what worker/try/halves/several prepares"]
async fn every_timer_of_a_lent_processor_that_sleeps_goes_off() {
    let mut machine = Machine::new(SMALL).await;
    // Set while it is at home: nobody notes these.
    let before = machine.runs(&["/naps", "3", "24", &late()]);
    tokio::time::sleep(Duration::from_millis(500)).await;
    machine.sends(&[2, 3]).await;
    let ahead = before.ends().await;
    assert_eq!(ahead.ended, "0", "{}", ahead.output);
    let ran = machine.ran(&["/naps", "3", "24", &late()]).await;
    assert_eq!(ran.ended, "0", "{}", ran.output);
    did(
        "24 threads wait with a time limit on one lent processor that has nothing else to do, set there and set before it was lent",
        &format!(
            "each wakes: {}; {}",
            ran.output.lines().last().unwrap_or_default(),
            ahead.output.lines().last().unwrap_or_default()
        ),
    );
}

/// Whose memory each half is the house of a third of: it goes there as the machine
/// comes to them, for a second or so.
const HOUSES: Shape = Shape {
    memory: 768 * MIB,
    others: &[1, 1],
    room: None,
    keep: None,
    nodes: Some(256 * MIB),
};

#[tokio::test(flavor = "multi_thread")]
#[ignore = "boots a machine on several halves: needs KVM, the host module and what worker/try/halves/several prepares"]
async fn a_half_is_killed_while_the_memory_moves_in_and_the_machine_goes_on() {
    let mut machine = Machine::new(HOUSES).await;
    let mut losses = Vec::new();
    for (time, after) in [0, 2, 5, 10, 20, 40].into_iter().enumerate() {
        if time > 0 {
            machine.is_on_others_again(HOUSES).await;
        }
        tokio::time::sleep(Duration::from_millis(after)).await;
        // The second is still to get its part while the first is given its own.
        kill(&mut machine, &[1]);
        assert_eq!(
            machine.comes_of_it(KNOWN_WITHIN).await,
            Came::GoesOn,
            "killed after {after} ms"
        );
        // A page that went to nobody would be waited for: all of them are used.
        let all = machine.ran(&["/large", "560", "2"]).await;
        assert_eq!(all.ended, "0", "killed after {after} ms: {}", all.output);
        losses.push(format!("{after} ms"));
    }
    did(
        "a half is killed while its part of the memory is on its way to it",
        &format!(
            "the machine goes on each time, and 560 of its 768 MiB are written and read back: killed after {}",
            losses.join(", ")
        ),
    );
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "boots a machine on several halves: needs KVM, the host module and what worker/try/halves/several prepares"]
async fn halves_are_killed_at_any_moment_and_every_program_goes_on() {
    let mut machine = Machine::new(SMALL).await;
    let work = Work::begins(&machine, 8000);
    work.does(1).await;
    machine.sends(&[2, 3]).await;
    let mut losses = Vec::new();
    for (time, other) in [1, 0, 1].into_iter().enumerate() {
        if time > 0 {
            assert_eq!(machine.left_behind().len(), 1, "the one that was killed");
            machine.is_on_others_again(SMALL).await;
            machine.sends(&[2, 3]).await;
            assert_eq!(machine.left_behind(), [""; 0], "a new one takes it out");
        }
        work.does(60).await;
        // The same before anything is lost: what it takes on this server by itself.
        machine.goes_on().await;
        kill(&mut machine, &[other]);
        machine.goes_on().await;
        let left = [3, 2][other];
        assert_eq!(
            machine.away().await,
            [left],
            "the other half has its processor still"
        );
        losses.push(told(&machine));
    }
    let longest = work.all_is_there(&machine).await;
    did(
        "a half is killed while programs compute and write there, three times over",
        &format!(
            "every program goes on: 5000 rounds of each are the same as those at home, each once, and so are {ON_DISK} that were written to the disk from there with fsync; the longest wait of one was {longest} ms. The losses: {}. After each but the last the machine was brought together from the half that was left, and put on two new ones",
            losses.join("; ")
        ),
    );
}

/// `asks` on the last processor, whose half is killed so many `times` while it waits
/// for its answers: what it says at its end. It asks for `seconds`, for longer than the
/// last loss takes to come: one that was through before would have been in no danger.
async fn asks_as_halves_are_killed(kind: &str, seconds: u64, more: &[&str], times: u64) -> String {
    // A fault that takes a word on its way at that instant shows at one loss of several: who
    // looks for one has more of them.
    let more_often =
        std::env::var("SEVERAL_TIMES").map_or(1, |many| many.parse().expect("a number"));
    let (seconds, times) = (seconds * more_often, times * more_often);
    let long = seconds.to_string();
    let words: Vec<&str> = ["/asks", kind, &long]
        .into_iter()
        .chain(more.iter().copied())
        .collect();
    let mut machine = Machine::new(SMALL).await;
    machine.sends(&[2, 3]).await;
    let asks = machine.runs(&words);
    for time in 0..times {
        if time > 0 {
            machine.is_on_others_again(SMALL).await;
            machine.sends(&[2, 3]).await;
        }
        tokio::time::sleep(Duration::from_millis(700 + 130 * (time % 4))).await;
        kill(&mut machine, &[1]);
        assert_eq!(machine.comes_of_it(KNOWN_WITHIN).await, Came::GoesOn);
    }
    assert!(
        !asks.runs.is_finished(),
        "it was through before the last loss"
    );
    let ran = asks
        .ends_within(patience() + Duration::from_secs(seconds))
        .await;
    is_right(&ran);
    ran.output.trim().to_owned()
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "boots a machine on several halves: needs KVM, the host module and what worker/try/halves/several prepares"]
async fn halves_are_killed_with_a_processor_in_the_middle_of_a_device() {
    // At each it is about one time in three that a number is on its way.
    let said = asks_as_halves_are_killed("ports", 80, &["3"], 10).await;
    did(
        "a half is killed ten times over while a program there writes to a device and reads from it, each number once",
        &said,
    );
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "boots a machine on several halves: needs KVM, the host module and what worker/try/halves/several prepares"]
async fn halves_are_killed_with_others_waiting_for_an_answer_from_there() {
    let said = asks_as_halves_are_killed("flushes", 40, &["3", "0"], 4).await;
    did(
        "a half is killed four times over while a processor at home waits for the answer to an interrupt from there",
        &said,
    );
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "boots a machine on several halves: needs KVM, the host module and what worker/try/halves/several prepares"]
async fn control_a_program_that_does_a_part_once_more_is_found() {
    let machine = Machine::new(SMALL).await;
    let right = machine.ran(&["/whole", "64", "50", "1000"]).await;
    let again = "/whole 64 30 1000; exec /whole 64 50 1000";
    let twice = machine.ran(&["/bin/sh", "-c", again]).await;
    let less = machine.ran(&["/whole", "64", "49", "1000"]).await;
    let other = machine.ran(&["/whole", "64", "50", "1001"]).await;
    let [right, twice, less, other] = [right, twice, less, other].map(|ran| {
        assert_eq!(ran.ended, "0");
        rounds_of(&ran.output).0
    });
    is_the_same(&right, &right.clone()).expect("the same is the same");
    let found = [twice, less, other].map(|wrong| is_the_same(&right, &wrong));
    assert!(found.iter().all(Result::is_err), "{found:?}");
    did(
        "control: a program that does a part twice, one that does less, and one that does something else",
        "all three are found",
    );
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "boots a machine on several halves: needs KVM, the host module and what worker/try/halves/several prepares"]
async fn a_half_is_killed_while_threads_on_all_three_add_to_the_same_words() {
    let mut machine = Machine::new(SMALL).await;
    machine.sends(&[2, 3]).await;
    let checks = machine.runs(&["/check-small", "8", "4"]);
    checks.says("3 s, ").await;
    kill(&mut machine, &[1]);
    assert_eq!(machine.comes_of_it(KNOWN_WITHIN).await, Came::GoesOn);
    let ran = checks.ends().await;
    is_right(&ran);
    did(
        "a half is killed while threads on all three add to the same words",
        &format!(
            "the program goes on and all is there once: {} ({})",
            ran.output.lines().last().unwrap_or_default(),
            told(&machine)
        ),
    );
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "boots a machine on several halves: needs KVM, the host module and what worker/try/halves/several prepares"]
async fn a_half_is_killed_with_a_program_in_the_kernel_and_it_goes_on() {
    let mut machine = Machine::new(SMALL).await;
    let calls = machine.runs(&["/one", "calls", "3", "8"]);
    machine.sends(&[2, 3]).await;
    let mut could = 0;
    for _ in 0..100 {
        let look = machine.asks(Order::Look(HalvesLook {})).await;
        could += u32::from(look.if_lost[1].ends.is_empty());
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    kill(&mut machine, &[1]);
    let what = match machine.comes_of_it(KNOWN_WITHIN).await {
        Came::GoesOn => {
            let ran = calls.ends().await;
            is_right(&ran);
            let calls = ran.output.trim();
            format!(
                "the machine and the program WENT ON: {calls} ({}). Before, home said in {could} of 100 looks that it could",
                told(&machine)
            )
        }
        Came::Ended(why) => panic!("the machine ENDED: {}", machine.with_the_log(&why)),
        Came::Silence => panic!("neither goes on nor ends"),
    };
    did(
        "a half is killed with a program there in the kernel all the time",
        &what,
    );
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "boots a machine on several halves: needs KVM, the host module and what worker/try/halves/several prepares"]
async fn a_half_that_is_held_still_is_taken_for_gone_and_nothing_is_lost() {
    let mut machine = Machine::new(SMALL).await;
    let calls = machine.runs(&["/one", "calls", "3", "8"]);
    machine.sends(&[2, 3]).await;
    tokio::time::sleep(Duration::from_secs(1)).await;
    machine.others[1].holds_still();
    let held = day_ms(SystemTime::now());
    // It is not taken for gone yet: the control for what silence looks like.
    let came = machine.comes_of_it(Duration::from_millis(150)).await;
    assert_eq!(came, Came::Silence);
    assert_eq!(machine.comes_of_it(KNOWN_WITHIN).await, Came::GoesOn);
    is_right(&calls.ends().await);
    let on = said_at(&machine.log_line("go on here"));
    let took = on.checked_sub(held).expect("before midnight");
    did(
        "a half is held still and says nothing, as a server without power",
        &format!(
            "after 150 ms there is silence, and {took} ms after it was stopped its processors went on at home, with nothing lost ({})",
            told(&machine)
        ),
    );
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "boots a machine on several halves: needs KVM, the host module and what worker/try/halves/several prepares"]
async fn two_halves_are_killed_at_once_and_every_program_goes_on() {
    let mut machine = Machine::new(SMALL).await;
    let work = Work::begins(&machine, 2000);
    work.does(1).await;
    machine.sends(&[2, 3]).await;
    work.does(150).await;
    kill(&mut machine, &[0, 1]);
    assert_eq!(machine.comes_of_it(KNOWN_WITHIN).await, Came::GoesOn);
    assert!(machine.away().await.is_empty());
    let longest = work.all_is_there(&machine).await;
    did(
        "two halves are killed at the same moment",
        &format!(
            "every program goes on: 2000 rounds of each are the same as those at home, each once, and so are {ON_DISK} that were written to the disk from there with fsync; the longest wait of one was {longest} ms"
        ),
    );
}

/// Milliseconds since midnight.
fn day_ms(at: SystemTime) -> u128 {
    let since = at.duration_since(UNIX_EPOCH).expect("after 1970");
    since.as_millis() % (24 * 60 * 60 * 1000)
}

/// The same of a line of a log, which begins with when it was said.
fn said_at(line: &str) -> u128 {
    let time = line.split_once('T').expect("a time").1;
    let part = |at: std::ops::Range<usize>| time[at].parse::<u128>().expect("a number");
    ((part(0..2) * 60 + part(3..5)) * 60 + part(6..8)) * 1000 + part(9..12)
}

/// How many pages of a file are whole, lost, and neither.
async fn pages(machine: &Machine, file: &str) -> [u32; 3] {
    pages_by("/one", machine, file).await
}

async fn pages_by(program: &str, machine: &Machine, file: &str) -> [u32; 3] {
    let ran = machine.ran(&[program, "reads", "0", "0", file]).await;
    println!("{file}: {}", ran.output.trim());
    let last = ran.output.lines().rfind(|line| line.contains("whole"));
    let numbers: Vec<u32> = last
        .unwrap_or_default()
        .split_whitespace()
        .filter_map(|word| word.parse().ok())
        .collect();
    numbers.try_into().unwrap_or_else(|_| panic!("{ran:?}"))
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "boots a machine on several halves: needs KVM, the host module and what worker/try/halves/several prepares"]
async fn a_half_is_killed_that_writes_shared_pages_and_none_is_lost() {
    let mut machine = Machine::new(SMALL).await;
    // 1 MiB each 200 ms: the line carries that.
    let write = shares(&mut machine, "10", "200").await;
    kill(&mut machine, &[0, 1]);
    assert_eq!(machine.comes_of_it(KNOWN_WITHIN).await, Came::GoesOn);
    for program in write {
        assert_eq!(program.ends().await.ended, "0");
    }
    for (file, _) in SHARED {
        assert_eq!(pages(&machine, file).await, [256, 0, 0], "{file}");
    }
    did(
        "two halves are killed where programs write a shared file and shared memory",
        &format!(
            "both programs go on, and all 256 pages of each are whole ({}). Control: 256 pages of zeros are found wrong",
            told(&machine)
        ),
    );
}

/// What programs share, and on which processor each writes it.
const SHARED: [(&str, &str); 2] = [("/data/shared", "2"), ("/dev/shm/shared", "3")];

/// Two programs that write memory which others can read, and are on other halves
/// for a second when this is over.
async fn shares(machine: &mut Machine, seconds: &str, rest: &str) -> Vec<Program> {
    let write =
        SHARED.map(|(file, cpu)| machine.runs(&["/one", "shares", cpu, seconds, file, rest]));
    for program in &write {
        program.says("shared").await;
    }
    // The check knows a page that is whole, and one that is wrong.
    for (file, _) in SHARED {
        assert_eq!(pages(machine, file).await, [256, 0, 0], "{file}");
    }
    let zeros = [
        "/bin/dd",
        "if=/dev/zero",
        "of=/data/zeros",
        "bs=4096",
        "count=256",
    ];
    machine.ran(&zeros).await;
    assert_eq!(pages(machine, "/data/zeros").await, [0, 0, 256]);
    machine.sends(&[2, 3]).await;
    tokio::time::sleep(Duration::from_secs(1)).await;
    write.into()
}

/// A program on the last processor that writes 16 MiB of its own again and
/// again and reads it back, on the second half from here on.
async fn pours(machine: &mut Machine) -> Program {
    let writes = machine.runs(&["/bin/taskset", "8", "/holds", "16", "0", "1000000"]);
    writes.says("written").await;
    machine.sends(&[2, 3]).await;
    writes
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "boots a machine on several halves: needs KVM, the host module and what worker/try/halves/several prepares"]
async fn a_program_that_writes_more_than_the_line_carries_goes_on_too() {
    let mut machine = Machine::new(SMALL).await;
    let beside = ["1", "2"].map(|cpu| machine.runs(&["/one", "computes", cpu, "22"]));
    let writes = pours(&mut machine).await;
    tokio::time::sleep(Duration::from_secs(2)).await;
    let look = machine.asks(Order::Look(HalvesLook {})).await;
    assert_eq!(look.if_lost[1].ends, "", "the machine would end");
    kill(&mut machine, &[1]);
    assert_eq!(machine.comes_of_it(KNOWN_WITHIN).await, Came::GoesOn);
    let rounds = |output: &str| output.lines().filter(|line| line.contains("wrong")).count();
    let before = rounds(&held(&writes.output));
    for program in beside {
        is_right(&program.ends().await);
    }
    assert!(!writes.runs.is_finished(), "it ended with the half");
    let output = held(&writes.output).clone();
    assert!(rounds(&output) > before, "it stands still");
    let mut checked = output.lines().filter(|line| line.contains("wrong"));
    assert!(checked.all(|line| line.ends_with(" 0 wrong")), "{output}");
    did(
        "a half is killed where a program writes more than the line carries",
        &format!(
            "it goes on with all that it wrote, and so do the others and the machine ({})",
            told(&machine)
        ),
    );
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "boots a machine on several halves: needs KVM, the host module and what worker/try/halves/several prepares"]
async fn shared_pages_are_whole_whatever_becomes_of_the_program_that_wrote_them() {
    let mut machine = Machine::new(SMALL).await;
    let beside = machine.runs(&["/one", "computes", "2", "12"]);
    // 16 MiB, far more than the line carries.
    let writes = machine.runs(&["/one-large", "shares", "3", "12", "/dev/shm/shared"]);
    writes.says("shared").await;
    machine.sends(&[2, 3]).await;
    tokio::time::sleep(Duration::from_secs(4)).await;
    kill(&mut machine, &[1]);
    assert_eq!(machine.comes_of_it(KNOWN_WITHIN).await, Came::GoesOn);
    is_right(&beside.ends().await);
    assert_eq!(writes.ends().await.ended, "0");
    let [whole, lost, wrong] = pages_by("/one-large", &machine, "/dev/shm/shared").await;
    assert_eq!([whole, lost, wrong], [4096, 0, 0]);
    did(
        "a half is killed where a program writes 16 MiB of shared memory all the time",
        &format!(
            "all 4096 pages are whole; that program, the other and the machine go on ({})",
            told(&machine)
        ),
    );
}

/// The most that each half has held of the machine's memory, looked at all the
/// time, by the name of its region.
struct Watch {
    over: Arc<std::sync::atomic::AtomicBool>,
    looks: std::thread::JoinHandle<Vec<u64>>,
}

impl Watch {
    fn begins(machine: &Machine) -> Self {
        let over = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let ended = over.clone();
        let mut names = vec![machine.name.clone()];
        let others = machine.others.iter();
        names.extend(others.map(|other| format!("half-{}-", other.child.id())));
        let control = Control::open().expect("the host module is loaded");
        let looks = std::thread::spawn(move || {
            let mut most = vec![0; names.len()];
            while !ended.load(std::sync::atomic::Ordering::Acquire) {
                let listed = control.regions().expect("the module answers");
                for one in listed.expect("it lists its regions") {
                    let own = one.own.to_string();
                    let at = names.iter().position(|name| own.starts_with(name));
                    if let Some(at) = at {
                        most[at] = most[at].max(one.held.0);
                    }
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            most
        });
        Self { over, looks }
    }

    fn ends(self) -> Vec<u64> {
        self.over.store(true, std::sync::atomic::Ordering::Release);
        self.looks.join().expect("it looked")
    }
}

const ROOM: u64 = 640 * MIB;
const LARGE: Shape = Shape {
    memory: 1536 * MIB,
    others: &[1, 1],
    room: Some(ROOM),
    keep: None,
    nodes: Some(512 * MIB),
};

/// Fills most of the machine's memory from all its processors and reads it back,
/// and then so much from one processor at home that not all of it has room there.
async fn filled(shape: Shape) -> (Vec<u64>, [Ran; 2]) {
    let mut machine = Machine::new(shape).await;
    machine.sends(&[2, 3]).await;
    let watch = Watch::begins(&machine);
    let by_all = machine.ran(&["/large", "1000", "4"]).await;
    let by_one = machine.ran(&["/large", "900", "1"]).await;
    let most = watch.ends();
    assert_eq!(most.iter().collect::<HashSet<_>>().len(), 3, "{most:?}");
    (most, [by_all, by_one])
}

fn mib(most: &[u64]) -> String {
    let each: Vec<_> = most.iter().map(|held| (held / MIB).to_string()).collect();
    each.join(", ")
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "boots a machine on several halves: needs KVM, the host module and what worker/try/halves/several prepares"]
async fn a_machine_with_more_memory_than_any_half_may_hold_is_filled_and_read_back() {
    let (most, both) = filled(LARGE).await;
    for ran in both {
        assert!(
            ran.ended == "0" && ran.output.contains("WRONG 0"),
            "{ran:?}"
        );
    }
    assert!(
        most.iter().all(|held| *held <= ROOM),
        "{} MiB were held, of {} at the most",
        mib(&most),
        ROOM / MIB
    );
    did(
        "a machine of 1536 MiB on three halves with room for 640 MiB each",
        &format!(
            "1000 MiB filled and read back by all processors and 900 by one at home, 0 wrong; the halves held {} MiB at the most",
            mib(&most)
        ),
    );
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "boots a machine on several halves: needs KVM, the host module and what worker/try/halves/several prepares"]
async fn control_the_same_machine_with_more_room_is_held_beyond_that_bound() {
    let (most, _) = filled(Shape {
        room: Some(1200 * MIB),
        ..LARGE
    })
    .await;
    assert!(
        most.iter().any(|held| *held > ROOM),
        "{} MiB, and each half was told that it may hold 1200",
        mib(&most)
    );
    did(
        "control: the same machine, and each half is told that it may hold 1200 MiB",
        &format!(
            "one holds more than 640 MiB, and it is seen: {} MiB",
            mib(&most)
        ),
    );
}

/// The host module puts memory away for as long as this is there.
struct PutsAway {
    control: Control,
    file: PathBuf,
    /// How much it keeps in memory.
    keep: u64,
}

impl PutsAway {
    /// Beyond `more` than it has now.
    fn beyond(more: u64) -> Self {
        // The same path each time: whatever of another machine on this server went into the
        // file stays there until it is used, and the module takes no other meanwhile.
        let file = PathBuf::from("/var/tmp/virtax-halves-away");
        let control = Control::open().expect("the host module is loaded");
        // One in which another machine has something is taken as it is, and never made anew.
        let is_free = matches!(control.put_away(None, None), Ok(Ok(_)));
        if is_free && std::fs::metadata(&file).map_or(0, |file| file.len()) != 2 << 30 {
            let mut made = std::fs::File::create(&file).expect("a file");
            let some = vec![0; 8 << 20];
            (0..256).for_each(|_| made.write_all(&some).expect("room on the disk"));
            made.sync_all().expect("it is written");
        }
        // What killed halves left there goes as the next ones are made.
        let listed = control.regions().expect("it answers").unwrap_or_default();
        let left = listed
            .iter()
            .filter(|one| !one.taken && one.own.to_string().starts_with("half-"));
        let left: u64 = left.map(|one| one.held.0).sum();
        let now = control.held().expect("it says what it has").in_memory.0;
        let now = now.saturating_sub(left);
        let made = Self {
            control,
            file,
            keep: now + more,
        };
        made.keeps(Some(made.keep));
        made
    }

    fn keeps(&self, keep: Option<u64>) {
        let file = virtax_machine::HostFile::from(self.file.clone());
        let done = self.control.put_away(Some(&file), keep.map(Bytes));
        done.expect("the host module answers")
            .expect("it puts away");
    }

    /// How much of this machine's memory at home is in the file: of no other's.
    fn away(&self, machine: &Machine) -> u64 {
        let listed = self
            .control
            .regions()
            .expect("it answers")
            .unwrap_or_default();
        let own = listed
            .iter()
            .find(|one| one.own.to_string() == machine.name);
        own.expect("its memory is there").away.0
    }
}

/// Kills that half, and what it had goes with it, as with a server of its own: all halves
/// share one host module here.
fn kill_with_its_memory(machine: &mut Machine, other: usize) {
    let of = format!("half-{}-", machine.others[other].child.id());
    kill(machine, &[other]);
    let control = Control::open().expect("the host module is loaded");
    let since = Instant::now();
    loop {
        let listed = control.regions().expect("it answers").unwrap_or_default();
        let mut left = listed
            .iter()
            .filter(|one| one.own.to_string().starts_with(&of))
            .peekable();
        if left.peek().is_none() {
            return;
        }
        left.for_each(|one| drop(control.remove(&one.region)));
        assert!(since.elapsed() < patience(), "its memory stays");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// The machine goes on: how long it took until every processor of it had run a program, which is
/// slow while what was lost comes from the disk. If it does not, how much room the file had: with
/// none left everything waits, and that says nothing of the halves.
async fn goes_on_with_room(machine: &mut Machine, puts: &PutsAway) -> Duration {
    let since = Instant::now();
    let came = machine.comes_of_it(patience()).await;
    let held = puts.control.held().expect("it says what it has");
    assert_eq!(came, Came::GoesOn, "{held:?}, to keep {}", puts.keep);
    since.elapsed()
}

impl Drop for PutsAway {
    fn drop(&mut self) {
        let file = virtax_machine::HostFile::from(self.file.clone());
        let _ = self.control.put_away(Some(&file), None);
        if matches!(self.control.put_away(None, None), Ok(Ok(_))) {
            let _ = std::fs::remove_file(&self.file);
        }
    }
}

/// How much of the machine home has on its disk before anything is lost.
const ON_DISK_AT_LEAST: u64 = 64 * MIB;

/// A machine with more memory than any half may hold, whose home has the rest on its disk, is
/// filled and read back by programs on all three, each word known by its place and its round,
/// while first the one half is killed and then the other.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "boots a machine on several halves: needs KVM, the host module and what worker/try/halves/several prepares"]
async fn a_machine_larger_than_any_half_goes_on_without_one_and_then_without_all() {
    let times: u32 =
        std::env::var("SEVERAL_TIMES").map_or(1, |many| many.parse().expect("a number"));
    let mut said = Vec::new();
    for time in 0..times {
        let puts = PutsAway::beyond(1700 * MIB);
        let mut machine = Machine::new(Shape {
            keep: Some(puts.keep),
            ..LARGE
        })
        .await;
        machine.sends(&[2, 3]).await;
        // A call to its init may find a machine that is too slow to answer, as one is that has just
        // been parted: the program has begun only once it is there.
        let mut calls = 0;
        let fills = loop {
            calls += 1;
            let fills = machine.runs(&["/large", "700", "4", "6"]);
            tokio::time::sleep(Duration::from_secs(1)).await;
            let there = machine
                .ran(&["/bin/sh", "-c", "cat /proc/[0-9]*/comm"])
                .await;
            if there.output.lines().any(|name| name == "large") {
                break fills;
            }
            println!("call {calls} did not begin it: {there:?}");
            // One that was not heard may begin it all the same, later.
            machine
                .ran(&["/bin/busybox", "killall", "-9", "large"])
                .await;
            assert!(calls < 8, "the program does not begin");
        };
        let look = machine.asks(Order::Look(HalvesLook {})).await;
        let ends: Vec<_> = look.if_lost.iter().map(|one| one.ends.as_str()).collect();
        assert_eq!(ends, ["", ""], "why it would end without one of them");
        // Once much of it is on the disk, and a little later each time.
        // Others on this server have memory in the module too, more or less of it at any time: so
        // it is to keep less and less until this machine's is among what goes.
        let (since, mut less) = (Instant::now(), 0);
        while puts.away(&machine) < ON_DISK_AT_LEAST {
            assert!(
                since.elapsed() < patience(),
                "little goes to the disk; what the program said: {}",
                held(&fills.output)
            );
            if since.elapsed().as_millis() > 3000 + 300 * u128::from(less) && less < 80 {
                less += 1;
                puts.keeps(Some(puts.keep - 16 * less * MIB));
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        tokio::time::sleep(Duration::from_millis(370 * u64::from(time))).await;
        let before = puts.away(&machine);
        kill_with_its_memory(&mut machine, 1 - time as usize % 2);
        let one = goes_on_with_room(&mut machine, &puts).await;
        let first = told(&machine);
        let between = puts.away(&machine);
        kill_with_its_memory(&mut machine, 0);
        let other = goes_on_with_room(&mut machine, &puts).await;
        let is_over = fills.runs.is_finished();
        let ran = fills.ends_within(8 * patience()).await;
        assert!(
            ran.ended == "0" && ran.output.contains("WRONG 0"),
            "{ran:?}"
        );
        let after = puts.away(&machine);
        // Once they are back it is on all of them again. What they have takes the room of this one
        // server too, beside all that is at home by now.
        let keep = puts.keep + 800 * MIB;
        puts.keeps(Some(keep));
        let shape = Shape {
            keep: Some(keep),
            ..LARGE
        };
        machine.is_on_others_again(shape).await;
        machine.sends(&[2, 3]).await;
        let fills = || machine.runs(&["/large", "700", "4", "1"]);
        let mut again = fills().ends_within(8 * patience()).await;
        if again.output.is_empty() && again.ended.starts_with("unheard") {
            // The connection to its init ended while the machine was slow: the next call makes one.
            println!("a call was not heard: {}", again.ended);
            again = fills().ends_within(8 * patience()).await;
        }
        assert!(
            again.ended == "0" && again.output.contains("WRONG 0"),
            "{again:?}"
        );
        said.push(format!(
            "without one ({first}), then without the other{}, and all 700 MiB were right in each of 6 rounds, and once more with new halves in the place of the lost; all processors had run a program {one:.1?} after the first loss and {other:.1?} after the second; the disk had {} MiB, {} and {} at the end",
            if is_over { " once it was done" } else { "" },
            before / MIB,
            between / MIB,
            after / MIB
        ));
        println!("{}", said.last().expect("it was said"));
        assert!(!is_over, "it was filled and read before all were lost");
    }
    did(
        "a machine of 1536 MiB on three halves with room for 640 MiB each, whose home has the rest on its disk, goes on",
        &said.join("; "),
    );
}

/// What the limit in HALVES.md says, shown: with its file full whoever needs room waits. Home
/// stands still then, its lenders take it for gone, and nothing is wrong once there is room.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "boots a machine on several halves: needs KVM, the host module and what worker/try/halves/several prepares"]
async fn a_full_file_holds_the_machine_up_until_there_is_room() {
    let puts = PutsAway::beyond(700 * MIB);
    let mut machine = Machine::new(Shape {
        keep: Some(puts.keep),
        ..LARGE
    })
    .await;
    machine.sends(&[2, 3]).await;
    let fills = machine.runs(&["/large", "1100", "4", "2"]);
    let held_now = || puts.control.held().expect("it says what it has");
    let (since, mut full) = (Instant::now(), None::<Instant>);
    // Full for so long that the others have taken home for gone.
    while full.is_none_or(|full| full.elapsed() < Duration::from_secs(45)) {
        assert!(!fills.runs.is_finished(), "it had room for all");
        assert!(
            since.elapsed() < patience(),
            "it is not full: {:?}",
            held_now()
        );
        full = match held_now().room.0 < 4 * MIB {
            true => full.or(Some(Instant::now())),
            false => None,
        };
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let (said, when_full) = (held(&fills.output).clone(), held_now());
    let stood = machine.comes_of_it(Duration::from_secs(10)).await;
    let as_full = machine.log_line("it goes on without why");
    println!(
        "several: full for 45 s: {when_full:?}, the machine is {stood:?}; its program had said {said:?}; lost: {as_full:?}"
    );
    puts.keeps(None);
    let since = Instant::now();
    let after = machine.comes_of_it(patience()).await;
    let took = since.elapsed();
    let ran = fills.ends_within(8 * patience()).await;
    println!("several: with room again it is {after:?} after {took:.1?}; the program: {ran:?}");
    assert_eq!((stood, after), (Came::Silence, Came::GoesOn));
    assert!(
        ran.ended == "0" && ran.output.contains("WRONG 0"),
        "{ran:?}"
    );
    did(
        "the file in which home keeps what it has no room for is full",
        &format!(
            "the machine stands still; with room again every processor ran a program after {took:.1?}, and all 1100 MiB were right"
        ),
    );
}
