//! A real Linux on several halves in one host, each half a vmm of its own: home
//! and those that lend, which are killed here as a server that loses power
//! ends. worker/try/halves/several prepares what these tests boot and runs them.
//!
//! The machine has four processors. The first ones are home's, and the last one
//! or two are sent to the halves that lend, one to each. What runs in it are the
//! programs of worker/try/halves, which check every word they write.
//!
//! Beside each test stands its control: the same check of a machine in which
//! something is wrong on purpose, and there it has to fail.
#![cfg(target_arch = "x86_64")]

use std::collections::HashSet;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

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
/// How long anything may take that takes a moment on a server with time to spare.
const PATIENCE: Duration = Duration::from_secs(45);
/// How soon after a loss it has to be known what comes of the machine: a half
/// is taken for gone after 5 seconds of silence, and at once when its vmm ends.
const KNOWN_WITHIN: Duration = Duration::from_secs(20);
/// How many seconds the programs compute: longer than the kill and all that is
/// looked at before and after it take.
const COMPUTES: &str = "9";
/// The same when a moment is waited for at which two halves can be lost.
const COMPUTES_LONG: &str = "20";
/// And how long it is waited for.
const FOR_A_MOMENT: Duration = Duration::from_secs(5);
const FOR_A_LONG_ONE: Duration = Duration::from_secs(15);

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
            assert!(since.elapsed() < PATIENCE, "{name} takes no orders");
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
        self.signals(libc::SIGSTOP);
    }

    fn goes_on(&self) {
        self.signals(libc::SIGCONT);
    }

    fn signals(&self, signal: i32) {
        let vmm = i32::try_from(self.child.id()).expect("a process");
        // SAFETY: the call sends a signal to a child of this process that was not waited for yet.
        assert_eq!(unsafe { libc::kill(vmm, signal) }, 0);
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
            assert!(since.elapsed() < PATIENCE, "a program does not say {what}");
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }

    async fn ends(self) -> Ran {
        tokio::time::timeout(PATIENCE, self.runs)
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
    /// Tell the machine's kernel of a node for each half, with this much
    /// memory in each.
    nodes: Option<u64>,
}

const SMALL: Shape = Shape {
    memory: 512 * MIB,
    others: &[1, 1],
    room: None,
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
                    since.elapsed() < PATIENCE,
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
            assert!(since.elapsed() < PATIENCE, "the kernel is starting still");
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        let many = lenders.len();
        let room = shape.room.unwrap_or(0);
        let parted = self.asks(Order::Part(HalvesPart { lenders, room })).await;
        assert!(parted.parted && parted.lenders as usize == many);
        // From here on processors move when a test says so.
        self.sends(&[]).await;
    }

    /// Once every half that lent is gone and home has all of the machine: puts it
    /// on new ones, where its programs compute right.
    async fn is_on_others_again(&mut self) {
        let since = Instant::now();
        while self.asks(Order::Look(HalvesLook {})).await.parted {
            assert!(since.elapsed() < PATIENCE, "it is not whole at home");
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        self.others.clear();
        self.goes_on_others(SMALL).await;
        self.sends(&[2, 3]).await;
        is_right(&self.ran(&["/check", "3", "4"]).await);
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

    /// Takes away the guest module's word that it knows of losses.
    async fn forgets(&self) {
        let ran = self.ran(&["/one", "forgets"]).await;
        assert_eq!(ran.ended, "0", "{}", ran.output);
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

/// The programs that run on processors of the machine while a half is lost,
/// and one at home that writes to the disk.
struct Work {
    writer: Program,
    each: Vec<(u32, Program)>,
}

impl Work {
    /// Starts one that computes on each processor, but for one that is to do
    /// `kind` on `cpu`, and sends `away` over.
    async fn begins(machine: &mut Machine, away: &[u32], other: Option<(u32, &str)>) -> Self {
        Self::begins_for(COMPUTES, machine, away, other).await
    }

    async fn begins_for(
        seconds: &str,
        machine: &mut Machine,
        away: &[u32],
        other: Option<(u32, &str)>,
    ) -> Self {
        let writer = machine.runs(&["/one", "writes", "0", seconds, "/data/numbers"]);
        let each = (1..CPUS)
            .map(|cpu| {
                let kind = other.filter(|(at, _)| *at == cpu);
                let kind = kind.map_or("computes", |(_, kind)| kind);
                let words = ["/one", kind, &cpu.to_string(), seconds];
                (cpu, machine.runs(&words))
            })
            .collect();
        writer.says("\n").await;
        machine.sends(away).await;
        // They compute there for a while.
        tokio::time::sleep(Duration::from_secs(1)).await;
        Self { writer, each }
    }

    /// After the loss of the halves with these processors: the programs that
    /// ran there were killed and no others, those found no wrong word, and the
    /// disk has every number that was said to be on it.
    async fn is_all_there_but_on(self, machine: &Machine, lost: &[u32]) -> u64 {
        for (cpu, program) in self.each {
            let ran = program.ends().await;
            match lost.contains(&cpu) {
                true => assert_eq!(
                    ran.ended, "kill",
                    "the program on {cpu} ran on a half that is lost"
                ),
                false => is_right(&ran),
            }
        }
        let wrote = self.writer.ends().await;
        assert_eq!(wrote.ended, "0", "{wrote:?}");
        let last = wrote.output.lines().last().and_then(|at| at.parse().ok());
        let last: u64 = last.expect("the last number that was said");
        let read = machine
            .ran(&["/one", "counts", "0", "0", "/data/numbers"])
            .await;
        assert_eq!(read.output.trim(), last.to_string(), "numbers on the disk");
        last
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

/// Kills these halves at one moment at which home says that the machine would
/// go on without them: from then on it has to. A processor that is in the
/// kernel at that moment takes the machine with it, by design, and even a
/// program that only computes is there now and then, for a tick. So home is
/// asked until it says so, the halves are held still, and home is asked once
/// more. How many times it was asked, and how many times it said so.
async fn kill_what_it_can_lose(machine: &mut Machine, others: &[usize]) -> String {
    let since = Instant::now();
    let patience = match others.len() {
        1 => FOR_A_MOMENT,
        _ => FOR_A_LONG_ONE,
    };
    let (mut asked, mut would) = (0, 0);
    loop {
        asked += 1;
        if would_go_on(machine, others).await {
            would += 1;
            others
                .iter()
                .for_each(|at| machine.others[*at].holds_still());
            // What they had said by then is heard.
            tokio::time::sleep(Duration::from_millis(5)).await;
            if would_go_on(machine, others).await {
                kill(machine, others);
                return format!("home said that it can lose it in {would} of {asked} looks");
            }
            others.iter().for_each(|at| machine.others[*at].goes_on());
        }
        assert!(
            since.elapsed() < patience,
            "home says {asked} times that it cannot go on without them: {:?}",
            machine.asks(Order::Look(HalvesLook {})).await.if_lost
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

/// In how many of a hundred looks, a second long in all, home could lose this
/// half, whatever comes of it: how often a server that is lost at any moment
/// would take the machine with it. And why it could not, most of the time.
async fn how_often(machine: &mut Machine, other: usize) -> String {
    let mut why = std::collections::BTreeMap::<String, u32>::new();
    for _ in 0..100 {
        let look = machine.asks(Order::Look(HalvesLook {})).await;
        // Up to the numbers, which are others each time.
        let ends = look.if_lost[other].ends.split([',', '(', '0']).next();
        let ends = ends.unwrap_or_default().to_owned();
        *why.entry(ends).or_default() += 1;
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let would = why.remove("").unwrap_or(0);
    let most = why.into_iter().max_by_key(|(_, many)| *many);
    match most {
        Some((why, many)) => format!(
            "{would} of 100 moments (else, {many} times: {})",
            why.trim()
        ),
        None => format!("{would} of 100 moments"),
    }
}

async fn would_go_on(machine: &mut Machine, others: &[usize]) -> bool {
    let look = machine.asks(Order::Look(HalvesLook {})).await;
    assert_eq!(look.if_lost.len(), machine.others.len());
    others.iter().all(|at| look.if_lost[*at].ends.is_empty())
}

/// What the vmm said of what was lost, without what stands before it.
fn told(machine: &Machine) -> String {
    let line = machine.log_line("half that is gone are killed");
    let mut words = Vec::new();
    for name in ["lost_pages", "killed", "given_up", "took"] {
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
    let each = ran.output.lines().find_map(|line| line.split_once("by each processor:"));
    let (_, each) = each.expect("what each has done");
    let each: Vec<u64> = each.split_whitespace().filter_map(|many| many.parse().ok()).collect();
    assert!(each.len() == 4 && !each.contains(&0), "each has its part: {each:?}");
    let sums = ran.output.lines().last().unwrap_or_default();
    did(
        "programs on three halves add to the same words",
        &format!("all is there: {sums}. By each processor, the last two away: {each:?}"),
    );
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

#[tokio::test(flavor = "multi_thread")]
#[ignore = "boots a machine on several halves: needs KVM, the host module and what worker/try/halves/several prepares"]
async fn a_half_is_killed_and_only_the_programs_that_ran_there_end() {
    let mut machine = Machine::new(SMALL).await;
    let work = Work::begins(&mut machine, &[2, 3], None).await;
    let often = how_often(&mut machine, 1).await;
    let asked = kill_what_it_can_lose(&mut machine, &[1]).await;
    assert_eq!(machine.comes_of_it(KNOWN_WITHIN).await, Came::GoesOn);
    assert_eq!(
        machine.away().await,
        [2],
        "the other half has its processor still"
    );
    let numbers = work.is_all_there_but_on(&machine, &[3]).await;
    let lost = told(&machine);

    // The half that is left goes as well, and home has all of it: it is on two
    // new ones then.
    kill_what_it_can_lose(&mut machine, &[0]).await;
    machine.is_on_others_again().await;
    did(
        "a half is killed while programs compute there",
        &format!(
            "{asked}; the machine goes on ({lost}); the program there was killed and no other; {numbers} numbers written with fsync, all on the disk; on two new halves after, 0 wrong. A loss could be borne at {often}"
        ),
    );
}

/// The half that is left does not keep the machine from being whole again: a
/// pause, a capture and a move all begin with that.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "boots a machine on several halves: needs KVM, the host module and what worker/try/halves/several prepares"]
async fn a_machine_that_lost_one_half_is_brought_together_from_the_other() {
    let mut machine = Machine::new(SMALL).await;
    let work = Work::begins(&mut machine, &[2, 3], None).await;
    kill_what_it_can_lose(&mut machine, &[1]).await;
    assert_eq!(machine.comes_of_it(KNOWN_WITHIN).await, Came::GoesOn);
    let gathered = machine.asks(Order::Gather(HalvesGather {})).await;
    assert!(!gathered.parted);
    work.is_all_there_but_on(&machine, &[3]).await;
    did(
        "a half is killed, and the machine is brought together from the other",
        "whole at home; the program of the half that was left goes on, 0 wrong",
    );
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "boots a machine on several halves: needs KVM, the host module and what worker/try/halves/several prepares"]
async fn control_a_guest_that_knows_nothing_of_losses_ends_with_the_half() {
    let mut machine = Machine::new(SMALL).await;
    machine.forgets().await;
    let _work = Work::begins(&mut machine, &[2, 3], None).await;
    kill(&mut machine, &[1]);
    let came = machine.comes_of_it(KNOWN_WITHIN).await;
    let Came::Ended(why) = came else {
        panic!("{came:?}")
    };
    did(
        "control: a half killed with a guest that knows nothing of losses",
        &format!("the machine ends, as it has to: {why}"),
    );
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "boots a machine on several halves: needs KVM, the host module and what worker/try/halves/several prepares"]
async fn a_half_is_killed_with_a_program_in_the_kernel_and_the_machine_goes_on_or_says_why() {
    let mut machine = Machine::new(SMALL).await;
    let work = Work::begins(&mut machine, &[2, 3], Some((3, "calls"))).await;
    kill(&mut machine, &[1]);
    let what = match machine.comes_of_it(KNOWN_WITHIN).await {
        Came::GoesOn => {
            work.is_all_there_but_on(&machine, &[3]).await;
            format!("the machine WENT ON, 0 wrong ({})", told(&machine))
        }
        Came::Ended(why) => format!(
            "the machine ENDED and says why: {}",
            machine.with_the_log(&why)
        ),
        Came::Silence => panic!("neither goes on nor ends\n{}", said(&machine.home.log)),
    };
    did(
        "a half is killed with a program there in the kernel all the time",
        &what,
    );
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "boots a machine on several halves: needs KVM, the host module and what worker/try/halves/several prepares"]
async fn control_a_half_that_is_held_still_is_silence() {
    let mut machine = Machine::new(SMALL).await;
    let _work = Work::begins(&mut machine, &[2, 3], Some((3, "calls"))).await;
    machine.others[1].holds_still();
    // It is not taken for gone yet.
    let came = machine.comes_of_it(Duration::from_secs(2)).await;
    assert_eq!(came, Came::Silence);
    did(
        "control: the same half held still, and looked at before it is taken for gone",
        "silence, and found to be that",
    );
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "boots a machine on several halves: needs KVM, the host module and what worker/try/halves/several prepares"]
async fn two_halves_are_killed_at_once_and_the_machine_goes_on() {
    let mut machine = Machine::new(SMALL).await;
    let work = Work::begins_for(COMPUTES_LONG, &mut machine, &[2, 3], None).await;
    let asked = kill_what_it_can_lose(&mut machine, &[0, 1]).await;
    assert_eq!(machine.comes_of_it(KNOWN_WITHIN).await, Came::GoesOn);
    assert!(machine.away().await.is_empty());
    let numbers = work.is_all_there_but_on(&machine, &[2, 3]).await;
    machine.is_on_others_again().await;
    did(
        "two halves are killed at the same moment",
        &format!(
            "{asked}; the machine goes on at home; the two programs there were killed and no others; {numbers} numbers written with fsync, all on the disk; on two new halves after, 0 wrong"
        ),
    );
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "boots a machine on several halves: needs KVM, the host module and what worker/try/halves/several prepares"]
async fn control_two_halves_are_killed_at_once_and_a_guest_that_knows_nothing_ends() {
    let mut machine = Machine::new(SMALL).await;
    machine.forgets().await;
    let _work = Work::begins(&mut machine, &[2, 3], None).await;
    kill(&mut machine, &[0, 1]);
    let came = machine.comes_of_it(KNOWN_WITHIN).await;
    let Came::Ended(why) = came else {
        panic!("{came:?}")
    };
    did(
        "control: both killed with a guest that knows nothing of losses",
        &format!("the machine ends, as it has to: {why}"),
    );
}

/// How many pages of a file are whole, lost, and neither.
async fn pages(machine: &Machine, file: &str) -> [u32; 3] {
    let ran = machine.ran(&["/one", "reads", "0", "0", file]).await;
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
async fn a_half_is_killed_that_wrote_shared_pages_and_they_are_given_up() {
    let shape = Shape {
        others: &[1, 2],
        ..SMALL
    };
    shared_pages_are_given_up(shape, &[1], "a half is killed").await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "boots a machine on several halves: needs KVM, the host module and what worker/try/halves/several prepares"]
async fn two_halves_are_killed_at_once_that_wrote_shared_pages_and_they_are_given_up() {
    shared_pages_are_given_up(SMALL, &[0, 1], "two halves are killed at once").await;
}

/// The programs on the last two processors write a file and shared memory, and
/// the halves they run on are killed.
async fn shared_pages_are_given_up(shape: Shape, killed: &[usize], how: &str) {
    let mut machine = Machine::new(shape).await;
    let files = [("/data/shared", "2"), ("/dev/shm/shared", "3")];
    let mut write = Vec::new();
    for (file, cpu) in files {
        write.push(machine.runs(&["/one", "shares", cpu, COMPUTES_LONG, file]));
    }
    for program in &write {
        program.says("shared").await;
    }
    // Nothing is lost before, and the check knows a page that is wrong.
    for (file, _) in files {
        assert_eq!(pages(&machine, file).await, [256, 0, 0], "{file}");
    }
    let zeros = [
        "/bin/dd",
        "if=/dev/zero",
        "of=/data/zeros",
        "bs=4096",
        "count=256",
    ];
    machine.ran(&zeros).await;
    assert_eq!(pages(&machine, "/data/zeros").await, [0, 0, 256]);

    machine.sends(&[2, 3]).await;
    tokio::time::sleep(Duration::from_secs(1)).await;
    let asked = kill_what_it_can_lose(&mut machine, killed).await;
    assert_eq!(machine.comes_of_it(KNOWN_WITHIN).await, Came::GoesOn);
    for program in write {
        assert_eq!(program.ends().await.ended, "kill");
    }
    let [whole, lost, wrong] = pages(&machine, files[0].0).await;
    assert!(
        whole + lost == 256 && wrong == 0,
        "of the file: {whole} whole, {lost} lost, {wrong} wrong"
    );
    let [kept, gone, bad] = pages(&machine, files[1].0).await;
    assert!(
        kept + gone == 256 && gone > 0 && bad == 0,
        "of the shared memory: {kept} whole, {gone} lost, {bad} wrong"
    );
    did(
        &format!("{how} that wrote a shared file and shared memory"),
        &format!(
            "{asked}; the machine goes on ({}); of 256 pages of the file {whole} are read again and {lost} are said to be lost, of 256 of shared memory {kept} and {gone}; 0 wrong. Control: nothing is lost before the kill, and 256 pages of zeros are found wrong",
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
async fn control_the_same_machine_with_no_bound_is_held_beyond_that_room() {
    let (most, _) = filled(Shape {
        room: None,
        ..LARGE
    })
    .await;
    assert!(
        most.iter().any(|held| *held > ROOM),
        "{} MiB, and no half was told to hold less than all",
        mib(&most)
    );
    did(
        "control: the same machine, and no half is told of a bound",
        &format!(
            "one holds more than 640 MiB, and it is seen: {} MiB",
            mib(&most)
        ),
    );
}
