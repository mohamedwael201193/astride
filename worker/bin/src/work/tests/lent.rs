//! A machine here whose record says that other workers run some of its
//! processors: what this worker asks of them and of the machine's vmm.

use virtax_vmm::proto::HalvesLender;
use virtax_vmm::proto::halves_request::Order;

use super::*;
use crate::proto::workers_server::{Workers, WorkersServer};
use crate::proto::{LendAnswer, LendRequest};
use crate::state::Lent;
use crate::waiting::Source;

/// The machines: names of their own, as why a machine waits is one table for
/// all tests.
const M: &str = "m-lent";
const LOSES: &str = "m-loses-one";
const IN_PART: &str = "m-in-part";

/// What a stand-in vmm has of its machine on other workers.
#[derive(Default)]
pub(super) struct Halves {
    /// The vmm is of a build that has no halves.
    has_none: bool,
    parted: Vec<HalvesLender>,
    /// Which of them are lost since, by their places.
    lost: Vec<u32>,
    /// This vmm refuses so many times to bring its machine together.
    stays_apart: u32,
    /// Where this vmm reaches nobody.
    unreached: Option<&'static str>,
    most: Vec<u32>,
    /// The most of the machine's memory this vmm is to hold: 0 for all.
    room: u64,
    /// What the host module keeps in memory, where the vmm is to keep all the same what is
    /// elsewhere: 0 where not.
    keep: u64,
    /// How many times its init had been told what it runs as it was parted.
    begun: usize,
    /// The orders that changed something, in words.
    said: Vec<String>,
}

impl Halves {
    pub(super) fn ordered(
        &mut self,
        order: Order,
        begun: usize,
    ) -> Result<Response<vmm::HalvesAnswer>, Status> {
        if self.has_none {
            return Err(Status::unimplemented("this vmm has no halves"));
        }
        match order {
            Order::Part(part) => {
                if !self.parted.is_empty() {
                    return Err(Status::failed_precondition("it is on others already"));
                }
                if let Some(at) = self.unreached
                    && part.lenders.iter().any(|one| one.with == at)
                {
                    return Err(Status::failed_precondition(format!("no half at {at}")));
                }
                self.most = part.lenders.iter().map(|one| one.most).collect();
                let each: Vec<String> = part
                    .lenders
                    .iter()
                    .map(|one| format!("{}/{} {}", one.with, one.key, one.most))
                    .collect();
                self.said.push(format!("part {}", each.join(", ")));
                self.parted = part.lenders;
                self.lost.clear();
                self.room = part.room;
                self.keep = part.keep;
                self.begun = begun;
            }
            Order::Most(most) => {
                if self.parted.is_empty() {
                    return Err(Status::failed_precondition("the machine is on one worker"));
                }
                if self.most != most.each {
                    self.said.push(format!("most {:?}", most.each));
                    self.most = most.each;
                }
            }
            Order::Gather(_) if self.stays_apart > 0 && !self.parted.is_empty() => {
                self.stays_apart -= 1;
                return Err(Status::failed_precondition("a half was lost"));
            }
            Order::Gather(_) if !self.parted.is_empty() => {
                self.parted.clear();
                self.said.push("gather".to_owned());
            }
            Order::Gather(_) | Order::Look(_) | Order::Moves(_) => {}
        }
        Ok(Response::new(vmm::HalvesAnswer {
            parted: !self.parted.is_empty(),
            lenders: u32::try_from(self.parted.len().saturating_sub(self.lost.len())).unwrap(),
            lost: self.lost.clone(),
            ..Default::default()
        }))
    }
}

/// Another worker: it has a vmm for whoever asks, or says why not.
#[derive(Clone)]
struct Lender {
    name: &'static str,
    asked: Arc<Mutex<Vec<LendRequest>>>,
    refuses: Arc<Mutex<Option<&'static str>>>,
}

#[tonic::async_trait]
impl Workers for Lender {
    async fn lend(&self, request: Request<LendRequest>) -> Result<Response<LendAnswer>, Status> {
        if let Some(why) = *self.refuses.lock().unwrap() {
            return Err(Status::failed_precondition(why));
        }
        let mut asked = self.asked.lock().unwrap();
        asked.push(request.into_inner());
        Ok(Response::new(LendAnswer {
            at: self.name.to_owned(),
            port: 7,
            key: format!("key{}", asked.len()),
        }))
    }
}

impl Lender {
    /// `name`, served where `bench`'s worker reaches it.
    fn of(bench: &Bench, name: &'static str) -> Self {
        let lender = Self {
            name,
            asked: Arc::default(),
            refuses: Arc::default(),
        };
        let at = bench._directory.path().join(format!("{name}.sock"));
        bench.local.reaches(name, at.clone());
        let (serving, stop) = (lender.clone(), bench.stop.clone());
        tokio::spawn(async move {
            let server =
                tonic::transport::Server::builder().add_service(WorkersServer::new(serving));
            virtax_program::serve_unix(server, &at, stop).await
        });
        lender
    }

    fn times_asked(&self) -> usize {
        self.asked.lock().unwrap().len()
    }
}

fn lends(bench: &Bench, each: &[(&str, u32)]) {
    lends_to(bench, M, each);
}

/// The record says that these workers run so many of the machine's processors.
fn lends_to(bench: &Bench, id: &str, each: &[(&str, u32)]) {
    let lent = each
        .iter()
        .map(|(by, cpus)| Lent {
            by: (*by).into(),
            cpus: *cpus,
            memory: 0,
            room: 64 * MIB,
        })
        .collect();
    bench
        .local
        .change(|state| {
            let machine = state.machines.get_mut(&MachineId::from(id)).unwrap();
            machine.lent = lent;
        })
        .unwrap();
}

/// What the vmm of the machine `id` has of halves, once one has the machine.
fn halves_of<T>(bench: &Bench, id: &str, read: impl FnOnce(&mut Halves) -> T) -> Option<T> {
    let running = bench.processes.running.lock().unwrap();
    let mut held = running
        .values()
        .map(|(_, vmm)| vmm.0.lock().unwrap())
        .find(|held| held.holding.as_ref().is_some_and(|(m, _)| m.id == id))?;
    Some(read(&mut held.halves))
}

fn halves<T>(bench: &Bench, read: impl FnOnce(&mut Halves) -> T) -> T {
    halves_of(bench, M, read).expect("a vmm has the machine")
}

async fn said(bench: &Bench, wanted: &[&str]) {
    said_of(bench, M, wanted).await;
}

/// Waits until the machine's vmm was told exactly this since it was last asked.
async fn said_of(bench: &Bench, id: &str, wanted: &[&str]) {
    let read = |bench: &Bench| halves_of(bench, id, |halves| halves.said.len()).unwrap();
    let told = tokio::time::timeout(Duration::from_secs(20), async {
        while read(bench) < wanted.len() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    });
    let in_time = told.await.is_ok();
    let said = halves_of(bench, id, |halves| std::mem::take(&mut halves.said));
    let why = crate::waiting::reason(&MachineId::from(id), Source::Lent);
    assert_eq!(said.unwrap(), wanted, "in time: {in_time}, as {why:?}");
}

async fn until_why(wanted: Option<&str>) {
    until_why_of(M, wanted).await;
}

/// Waits until this is why the machine says that its processors are not lent.
async fn until_why_of(id: &str, wanted: Option<&str>) {
    let why = || crate::waiting::reason(&MachineId::from(id), Source::Lent);
    let says = async {
        while why().as_deref() != wanted {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    };
    tokio::time::timeout(Duration::from_secs(20), says)
        .await
        .unwrap_or_else(|_| panic!("it says {:?} and not {wanted:?}", why()));
}

fn wanted(phase: Phase) -> Want {
    wanted_of(M, phase)
}

fn wanted_of(id: &str, phase: Phase) -> Want {
    Want::Want {
        machine: id.into(),
        phase,
    }
}

async fn running(id: &str) -> (Bench, Lender, Lender) {
    let bench = Bench::new().await;
    bench.create(id, "10.64.0.3").await;
    want(&bench.local, phase_of(id, Phase::Running)).await;
    let (one, two) = (Lender::of(&bench, "w1"), Lender::of(&bench, "w2"));
    (bench, one, two)
}

#[tokio::test]
async fn a_machine_is_on_all_the_workers_its_record_names_and_on_no_other() {
    let (bench, one, two) = running(M).await;

    // Both are asked, and their vmms reached in one order, as the record has them.
    lends(&bench, &[("w2", 3), ("w1", 2)]);
    said(&bench, &["part w2:7/key1 3, w1:7/key1 2"]).await;
    let asked = one.asked.lock().unwrap()[0].clone();
    assert_eq!(
        (asked.machine.as_str(), asked.from.as_str()),
        (M, "worker-0")
    );
    assert_eq!((asked.memory, asked.room), (64 * MIB, 0), "all of it");
    let room: Vec<u64> = halves(&bench, |halves| {
        halves.parted.iter().map(|one| one.room).collect()
    });
    assert_eq!(room, [0, 0], "its memory is not shared out");

    // Other shares of the same workers part nothing.
    lends(&bench, &[("w2", 1), ("w1", 4)]);
    said(&bench, &["most [1, 4]"]).await;

    // One is lost, and the machine goes on with the other: it is parted anew.
    halves(&bench, |halves| halves.lost = vec![1]);
    said(&bench, &["gather", "part w2:7/key2 1, w1:7/key2 4"]).await;

    // Whoever is to lend no more is let go though its successor does not
    // answer, and the other lends on.
    lends(&bench, &[("w2", 1), ("w3", 3)]);
    let part = format!("part w2:7/key{} 1", two.times_asked() + 1);
    said(&bench, &["gather", &part]).await;
    until_why(Some("it is not known where w3 is reached")).await;

    // A paused machine is whole, and is lent its processors as it runs again.
    lends(&bench, &[("w1", 3)]);
    let part = format!("part w1:7/key{} 3", one.times_asked() + 1);
    said(&bench, &["gather", &part]).await;
    want(&bench.local, wanted(Phase::Paused)).await;
    said(&bench, &["gather"]).await;
    let part = format!("part w1:7/key{} 3", one.times_asked() + 1);
    want(&bench.local, wanted(Phase::Running)).await;
    said(&bench, &[&part]).await;

    // None lends: it is whole.
    lends(&bench, &[]);
    said(&bench, &["gather"]).await;
    until_why(None).await;

    // The vmm of a build that has no halves goes on as it is, and says why.
    halves(&bench, |halves| halves.has_none = true);
    lends(&bench, &[("w1", 1), ("w2", 1)]);
    until_why(Some(
        "its vmm is of a build that lends none: it is once it has moved or started again",
    ))
    .await;
    lends(&bench, &[]);
    until_why(None).await;
    bench.end().await;
}

/// A machine that lost a lender goes on, with those that are there, and is on
/// all of them again once the lost one is back or another has its place.
#[tokio::test]
async fn a_machine_that_lost_a_lender_keeps_the_others_until_all_have_a_vmm_again() {
    let (bench, one, two) = running(LOSES).await;
    let lost = || halves_of(&bench, LOSES, |halves| halves.lost = vec![1]).unwrap();
    let ready = |lender: &Lender| *lender.refuses.lock().unwrap() = None;
    lends_to(&bench, LOSES, &[("w1", 2), ("w2", 3)]);
    said_of(&bench, LOSES, &["part w1:7/key1 2, w2:7/key1 3"]).await;

    // It is lost, and nobody has found it dead yet. The other lends on, as many
    // as the record says, and is not asked for a vmm at every look.
    *two.refuses.lock().unwrap() = Some("it is cut off");
    lost();
    let cut_off = "w2 does not lend it processors: it is cut off";
    until_why_of(LOSES, Some(cut_off)).await;
    let asked = one.times_asked();
    for cpus in [1, 2, 4] {
        lends_to(&bench, LOSES, &[("w1", cpus), ("w2", 3)]);
        let most = format!("most [{cpus}, 3]");
        said_of(&bench, LOSES, &[&most]).await;
    }
    assert_eq!(one.times_asked(), asked);

    // It is found dead: nobody is asked anything for as long as it is.
    bench.local.finds("w2", true);
    until_why_of(LOSES, Some("w2 is down")).await;
    ready(&two);
    let asked = (one.times_asked(), two.times_asked());
    tokio::time::sleep(Duration::from_secs(6)).await;
    assert_eq!((one.times_asked(), two.times_asked()), asked);
    said_of(&bench, LOSES, &[]).await;

    // What it has to be whole for costs it only the one that is down.
    want(&bench.local, wanted_of(LOSES, Phase::Paused)).await;
    said_of(&bench, LOSES, &["gather"]).await;
    want(&bench.local, wanted_of(LOSES, Phase::Running)).await;
    let part = format!("part w1:7/key{} 4", asked.0 + 1);
    said_of(&bench, LOSES, &[&part]).await;
    until_why_of(LOSES, Some("w2 is down")).await;

    // It is back, and the machine is on both again.
    bench.local.finds("w2", false);
    let part = format!("part w1:7/key{} 4, w2:7/key{} 3", asked.0 + 2, asked.1 + 1);
    said_of(&bench, LOSES, &["gather", &part]).await;
    until_why_of(LOSES, None).await;

    // It dies again, and another has its place in the record: the machine keeps
    // the one that is there until the new one answers.
    lost();
    bench.local.finds("w2", true);
    until_why_of(LOSES, Some("w2 is down")).await;
    lends_to(&bench, LOSES, &[("w1", 4), ("w3", 3)]);
    until_why_of(LOSES, Some("it is not known where w3 is reached")).await;
    said_of(&bench, LOSES, &["most [4, 0]"]).await;
    // The machine's vmm does not reach the new one: the others lend all the
    // same, asked once more at once, and it is not brought together for that one
    // at every look.
    let asked = one.times_asked();
    halves_of(&bench, LOSES, |halves| halves.unreached = Some("w3:7"));
    let three = Lender::of(&bench, "w3");
    let part = format!("part w1:7/key{} 4", asked + 2);
    said_of(&bench, LOSES, &["gather", &part]).await;
    assert_eq!(three.times_asked(), 1);
    tokio::time::sleep(Duration::from_secs(6)).await;
    said_of(&bench, LOSES, &[]).await;
    halves_of(&bench, LOSES, |halves| halves.unreached = None);
    let part = format!("part w1:7/key{} 4, w3:7/key2 3", asked + 3);
    said_of(&bench, LOSES, &["gather", &part]).await;
    until_why_of(LOSES, None).await;

    // Its vmm still sees to the loss as it is asked to bring it together, and
    // is asked again at once.
    halves_of(&bench, LOSES, |halves| halves.stays_apart = 3);
    let asked = one.times_asked();
    lost();
    let part = format!("part w1:7/key{} 4, w3:7/key3 3", asked + 1);
    said_of(&bench, LOSES, &["gather", &part]).await;

    // It cannot be brought together for a while: it goes on with those that are
    // there, and they are not asked for vmms at every look that wait in vain.
    halves_of(&bench, LOSES, |halves| halves.stays_apart = u32::MAX);
    let asked = one.times_asked();
    lost();
    let apart = "it cannot be brought together on its own worker: the vmm refused to have its processors run on other workers: a half was lost";
    until_why_of(LOSES, Some(apart)).await;
    tokio::time::sleep(Duration::from_secs(6)).await;
    assert_eq!(one.times_asked(), asked + 1);
    said_of(&bench, LOSES, &[]).await;
    assert_eq!(bench.phase(LOSES), Phase::Running);
    halves_of(&bench, LOSES, |halves| halves.stays_apart = 0);
    let part = format!("part w1:7/key{} 4, w3:7/key5 3", asked + 2);
    said_of(&bench, LOSES, &["gather", &part]).await;
    until_why_of(LOSES, None).await;

    // Both are lost at once: it has all its processors at home, and runs on.
    halves_of(&bench, LOSES, |halves| halves.parted.clear());
    bench.local.finds("w1", true);
    bench.local.finds("w3", true);
    until_why_of(LOSES, Some("w1 is down; w3 is down")).await;
    assert_eq!(bench.phase(LOSES), Phase::Running);
    said_of(&bench, LOSES, &[]).await;
    bench.end().await;
}

/// Waits until `done`, and says `what` if that does not come.
async fn until_done(what: &str, done: impl Fn() -> bool) {
    let comes = async {
        while !done() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    };
    let within = tokio::time::timeout(Duration::from_secs(20), comes);
    within.await.unwrap_or_else(|_| panic!("{what}"));
}

/// A machine with more memory than this worker holds of it is not made here
/// before each of its lenders has a vmm for it, its command is begun only once
/// each has its part, and it is never brought together.
#[tokio::test]
async fn a_machine_that_is_here_only_in_part_runs_once_all_of_it_is_somewhere() {
    let bench = Bench::new().await;
    let (one, two) = (Lender::of(&bench, "w1"), Lender::of(&bench, "w2"));
    *two.refuses.lock().unwrap() = Some("it starts");
    let volume = format!("{IN_PART}.root");
    let made = Want::Volume {
        volume: volume.as_str().into(),
        size: 64 * MIB,
        over: Vec::new(),
    };
    want(&bench.local, made).await;
    let id = MachineId::from(IN_PART);
    bench
        .local
        .change(|state| {
            machines::lone_machine(state, IN_PART, None);
            let machine = state.machines.get_mut(&id).unwrap();
            machine.phase = Phase::Stopped;
            machine.wanted = Phase::Running;
            machine.boot = Boot::Kernel {
                kernel: "/kernel".into(),
                command_line: String::new(),
                assets: None,
            };
            machine.disks = vec![Disk {
                name: "root".into(),
                volume: volume.as_str().into(),
            }];
            machine.begin = Some(begin_of(IN_PART, &[]));
            machine.shape.memory = 96 * MIB;
            machine.kept = Some(40 * MIB);
            machine.lent = [("w1", 32), ("w2", 32)]
                .map(|(by, memory)| Lent {
                    by: by.into(),
                    cpus: 1,
                    memory: memory * MIB,
                    room: 40 * MIB,
                })
                .into();
        })
        .unwrap();
    let why = |source: Source| crate::waiting::reason(&id, source).unwrap_or_default();
    until_done("it says who does not answer", || {
        why(Source::Worker) == "w2 does not lend it processors: it starts"
    })
    .await;
    assert_eq!(halves_of(&bench, IN_PART, |_| ()), None, "no vmm has it");

    *two.refuses.lock().unwrap() = None;
    want(&bench.local, phase_of(IN_PART, Phase::Running)).await;
    let (room, keep, rooms, begun) = halves_of(&bench, IN_PART, |halves| {
        let rooms: Vec<u64> = halves.parted.iter().map(|one| one.room).collect();
        (halves.room, halves.keep, rooms, halves.begun)
    })
    .unwrap();
    assert_eq!(keep, 0, "this worker puts nothing away");
    assert_eq!((room, rooms), (40 * MIB, vec![40 * MIB, 40 * MIB]));
    assert_eq!(begun, 0, "its command begins only then");
    let asked = one.asked.lock().unwrap().last().cloned().unwrap();
    assert_eq!((asked.memory, asked.room), (96 * MIB, 40 * MIB));

    // Nor does it wait for a change of its devices: it was given what it has.
    let changes = || bench.local.change(|_| ()).unwrap();
    for _ in 0..5 {
        changes();
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert_eq!(why(Source::Devices), "");
    }

    // Nothing brings it together: neither an order, were the record to allow
    // it, nor the loss of a lender.
    want(
        &bench.local,
        Want::Want {
            machine: IN_PART.into(),
            phase: Phase::Paused,
        },
    )
    .await;
    until_done("it says why it is not paused", || {
        why(Source::Worker).contains("all of it would have to be here")
    })
    .await;
    want(
        &bench.local,
        Want::Want {
            machine: IN_PART.into(),
            phase: Phase::Running,
        },
    )
    .await;
    halves_of(&bench, IN_PART, |halves| halves.lost = vec![1]);
    until_done("it says that one is lost", || {
        why(Source::Lent).starts_with("1 of the 2 workers that have a part of it are lost")
    })
    .await;
    let said = halves_of(&bench, IN_PART, |halves| halves.said.clone()).unwrap();
    assert_eq!(said.len(), 1, "parted once, and never gathered: {said:?}");
    bench.end().await;
}

#[test]
fn a_machine_larger_than_this_worker_has_a_node_for_each_that_lends() {
    let here = u32::try_from(std::thread::available_parallelism().unwrap().get()).unwrap();
    let mut state = State::new(64 * MIB, Vec::new());
    machines::lone_machine(&mut state, M, None);
    let mut machine = state.machines[&MachineId::from(M)].clone();
    machine.shape.cpus = here + 7;
    machine.lent = [("w1", 4), ("w2", 3)]
        .map(|(by, cpus)| Lent {
            by: by.into(),
            cpus,
            memory: 0,
            room: 64 * MIB,
        })
        .into();
    let nodes = |machine: &Machine| -> Vec<(u32, u64)> {
        crate::work::lent::nodes(machine)
            .iter()
            .map(|node| (node.cpus, node.memory))
            .collect()
    };
    assert_eq!(nodes(&machine), [(here, 0), (4, 0), (3, 0)]);
    machine.shape.cpus = here;
    assert_eq!(nodes(&machine), [], "all of them may run here");
    // Memory that has its place elsewhere makes nodes of it too, on a server of any size.
    let all = here.max(8);
    machine.shape.cpus = all;
    machine.shape.memory = 100 * MIB;
    machine.lent[0].memory = 30 * MIB;
    machine.lent[1].memory = 20 * MIB;
    assert_eq!(
        nodes(&machine),
        [(all - 7, 50 * MIB), (4, 30 * MIB), (3, 20 * MIB)]
    );
    machine.shape.cpus = here + 7;
    machine.lent.clear();
    assert_eq!(nodes(&machine), []);
}

/// Whoever holds a part of a machine only keeps what is elsewhere too where its disk has
/// room for that, and for all else that may come to it.
#[test]
fn the_rest_of_a_machine_is_kept_where_the_file_has_room_for_it() {
    const GIB: u64 = 1 << 30;
    let mut state = State::new(64 * MIB, Vec::new());
    machines::lone_machine(&mut state, M, None);
    let mut large = state.machines[&MachineId::from(M)].clone();
    large.on = Some("w0".into());
    large.shape.memory = 12 * GIB;
    large.kept = Some(4 * GIB);
    large.lent = vec![Lent {
        by: "w1".into(),
        cpus: 1,
        memory: 9 * GIB,
        room: 11 * GIB,
    }];
    let held = |room: u64| crate::memory::PutAwayHeld {
        keep: 6 * GIB,
        in_memory: GIB,
        put_away: GIB,
        room,
    };
    let keeps = |machines: &[&Machine], on: &str, room: Option<u64>| {
        let machines = machines.iter().copied();
        crate::work::lent::keeps_the_rest(machines, &on.into(), room.map(held))
    };
    // Eight are beyond what it is to hold, one of the file's is taken, by this one perhaps,
    // and a little of the file is left free.
    assert_eq!(keeps(&[&large], "w0", Some(8 * GIB)), 6 * GIB);
    assert_eq!(keeps(&[&large], "w0", Some(7 * GIB)), 0);
    assert_eq!(keeps(&[&large], "w0", None), 0, "nothing is put away");
    // Another of two: fourteen of them, and six and nine take them.
    let mut other = large.clone();
    (other.kept, other.shape.memory) = (None, 2 * GIB);
    other.lent.clear();
    assert_eq!(keeps(&[&large, &other], "w0", Some(8 * GIB)), 6 * GIB);
    other.shape.memory = 3 * GIB;
    assert_eq!(keeps(&[&large, &other], "w0", Some(8 * GIB)), 0);
    // What it holds of a machine that is on another counts as well, and no other's.
    other.on = Some("w2".into());
    assert_eq!(keeps(&[&large, &other], "w0", Some(8 * GIB)), 6 * GIB);
    other.lent = vec![Lent {
        by: "w0".into(),
        cpus: 1,
        memory: 0,
        room: 3 * GIB,
    }];
    assert_eq!(keeps(&[&large, &other], "w0", Some(8 * GIB)), 0);
}

/// A disk that cannot be given to the running machine (an arm64 vmm, a volume
/// that is not warm, a disk still in use) is tried at every pass: the machine
/// is then brought together and parted again each time, for as long as it lasts.
#[tokio::test]
async fn a_change_that_cannot_be_made_does_not_part_and_gather_the_machine_for_ever() {
    const STUCK: &str = "m-stuck-change";
    let (bench, one, _two) = running(STUCK).await;
    lends_to(&bench, STUCK, &[("w1", 2)]);
    said_of(&bench, STUCK, &["part w1:7/key1 2"]).await;
    {
        let running = bench.processes.running.lock().unwrap();
        for (_, vmm) in running.values() {
            vmm.0.lock().unwrap().refuses_plugs = true;
        }
    }
    let volume = format!("{STUCK}.data");
    let made = Want::Volume {
        volume: volume.as_str().into(),
        size: 64 * MIB,
        over: Vec::new(),
    };
    want(&bench.local, made).await;
    bench
        .local
        .change(|state| {
            let machine = state.machines.get_mut(&MachineId::from(STUCK)).unwrap();
            machine.disks.push(Disk {
                name: "data".into(),
                volume: volume.as_str().into(),
            });
        })
        .unwrap();
    tokio::time::sleep(Duration::from_secs(20)).await;
    let said = halves_of(&bench, STUCK, |halves| halves.said.clone()).unwrap();
    let asked = one.times_asked();
    let devices = crate::waiting::reason(&MachineId::from(STUCK), Source::Devices);
    assert!(
        said.len() <= 5,
        "in 20 s it was told {} times to gather or part, the lender was asked {asked} times, waiting: {devices:?}: {said:?}",
        said.len()
    );
    bench.end().await;
}

/// One lender is lost and does not answer; the other is drained and replaced in
/// the record. The drained one is to be let go all the same.
#[tokio::test]
async fn a_replaced_lender_is_let_go_though_another_is_lost() {
    const BOTH: &str = "m-lost-and-drained";
    let (bench, one, _two) = running(BOTH).await;
    let _three = Lender::of(&bench, "w3");
    lends_to(&bench, BOTH, &[("w1", 2), ("w2", 3)]);
    said_of(&bench, BOTH, &["part w1:7/key1 2, w2:7/key1 3"]).await;
    // w1's vmm is gone and w1 cannot be reached from here; the cluster still
    // hears it.
    *one.refuses.lock().unwrap() = Some("it is cut off");
    halves_of(&bench, BOTH, |halves| halves.lost = vec![0]).unwrap();
    until_why_of(BOTH, Some("w1 does not lend it processors: it is cut off")).await;
    halves_of(&bench, BOTH, |halves| halves.said.clear());
    // w2 drains: the record names w3 in its place.
    lends_to(&bench, BOTH, &[("w1", 2), ("w3", 3)]);
    tokio::time::sleep(Duration::from_secs(12)).await;
    let (said, on) = halves_of(&bench, BOTH, |halves| {
        let on: Vec<String> = halves.parted.iter().map(|one| one.with.clone()).collect();
        (halves.said.clone(), on)
    })
    .unwrap();
    assert!(
        !on.iter().any(|at| at == "w2:7"),
        "still on the drained w2: it is on {on:?}, told {said:?}"
    );
    bench.end().await;
}

/// The spare vmm that a lender asks has a machine after all, by a name that two of them came
/// to share: it is that machine's, and is not ended for what it answers. One that refuses for
/// another reason is of no use to anybody, and is.
#[tokio::test]
async fn a_vmm_that_has_a_machine_is_not_ended_as_it_lends_nothing() {
    let (bench, _one, _two) = running("m-beside-a-lender").await;
    bench
        .local
        .reaches("worker-0", bench._directory.path().join("worker-0.sock"));
    for has_a_machine in [true, false] {
        *bench.processes.lends_not.lock().unwrap() = Some(has_a_machine);
        bench.processes.ended_as_asked.lock().unwrap().clear();
        let machine = MachineId::from("m-of-another-worker");
        let lent = bench.shared.lends(&machine, 64 * MIB, 0).await;
        let why = lent.expect_err("it lends nothing").to_string();
        let said = ["it has no room", "this vmm already has a machine"];
        assert_eq!(why, said[usize::from(has_a_machine)]);
        let ended = || bench.processes.ended_as_asked.lock().unwrap().len();
        for _ in 0..40 {
            tokio::time::sleep(Duration::from_millis(50)).await;
            if ended() > 0 {
                break;
            }
        }
        assert_eq!(ended() == 0, has_a_machine, "ended: {}", ended());
    }
    bench.end().await;
}
