//! A machine here whose record says that other workers run some of its
//! processors: what this worker asks of them and of the machine's vmm.

use virtax_vmm::proto::HalvesLender;
use virtax_vmm::proto::halves_request::Order;

use super::*;
use crate::proto::workers_server::{Workers, WorkersServer};
use crate::proto::{LendAnswer, LendRequest};
use crate::state::Lent;
use crate::waiting::Source;

/// The machine: a name of its own, as why a machine waits is one table for all
/// tests.
const M: &str = "m-lent";

/// What a stand-in vmm has of its machine on other workers.
#[derive(Default)]
pub(super) struct Halves {
    /// The vmm is of a build that has no halves.
    has_none: bool,
    parted: Vec<HalvesLender>,
    /// How many of them are lost since.
    lost: usize,
    most: Vec<u32>,
    /// The orders that changed something, in words.
    said: Vec<String>,
}

impl Halves {
    pub(super) fn ordered(&mut self, order: Order) -> Result<Response<vmm::HalvesAnswer>, Status> {
        if self.has_none {
            return Err(Status::unimplemented("this vmm has no halves"));
        }
        match order {
            Order::Part(part) => {
                if !self.parted.is_empty() {
                    return Err(Status::failed_precondition("it is on others already"));
                }
                self.most = part.lenders.iter().map(|one| one.most).collect();
                let each: Vec<String> = part
                    .lenders
                    .iter()
                    .map(|one| format!("{}/{} {}", one.with, one.key, one.most))
                    .collect();
                self.said.push(format!("part {}", each.join(", ")));
                self.parted = part.lenders;
                self.lost = 0;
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
            Order::Gather(_) if !self.parted.is_empty() => {
                self.parted.clear();
                self.said.push("gather".to_owned());
            }
            Order::Gather(_) | Order::Look(_) | Order::Moves(_) => {}
        }
        Ok(Response::new(vmm::HalvesAnswer {
            parted: !self.parted.is_empty(),
            lenders: u32::try_from(self.parted.len().saturating_sub(self.lost)).unwrap(),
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

/// The record says that these workers run so many of the machine's processors.
fn lends(bench: &Bench, each: &[(&str, u32)]) {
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
            let machine = state.machines.get_mut(&MachineId::from(M)).unwrap();
            machine.lent = lent;
        })
        .unwrap();
}

/// What the machine's vmm has of halves.
fn halves<T>(bench: &Bench, read: impl FnOnce(&mut Halves) -> T) -> T {
    let running = bench.processes.running.lock().unwrap();
    let mut held = running
        .values()
        .map(|(_, vmm)| vmm.0.lock().unwrap())
        .find(|held| held.holding.as_ref().is_some_and(|(m, _)| m.id == M))
        .expect("a vmm has the machine");
    read(&mut held.halves)
}

/// Waits until the machine's vmm was told exactly this since it was last asked.
async fn said(bench: &Bench, wanted: &[&str]) {
    let told = tokio::time::timeout(Duration::from_secs(20), async {
        while halves(bench, |halves| halves.said.len()) < wanted.len() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    });
    let in_time = told.await.is_ok();
    let said = halves(bench, |halves| std::mem::take(&mut halves.said));
    assert_eq!(said, wanted, "in time: {in_time}");
}

/// Why the machine says that its processors are not lent.
fn why() -> Option<String> {
    crate::waiting::reason(&MachineId::from(M), Source::Lent)
}

async fn until_why(wanted: Option<&str>) {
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
    Want::Want {
        machine: M.into(),
        phase,
    }
}

async fn running() -> (Bench, Lender, Lender) {
    let bench = Bench::new().await;
    bench.create(M, "10.64.0.3").await;
    want(&bench.local, phase_of(M, Phase::Running)).await;
    let (one, two) = (Lender::of(&bench, "w1"), Lender::of(&bench, "w2"));
    (bench, one, two)
}

#[tokio::test]
async fn a_machine_is_on_all_the_workers_its_record_names_and_on_no_other() {
    let (bench, one, two) = running().await;

    // Both are asked, and their vmms reached in one order, as the record has them.
    lends(&bench, &[("w2", 3), ("w1", 2)]);
    said(&bench, &["part w2:7/key1 3, w1:7/key1 2"]).await;
    let asked = one.asked.lock().unwrap()[0].clone();
    assert_eq!(
        (asked.machine.as_str(), asked.from.as_str()),
        (M, "worker-0")
    );
    assert_eq!((asked.memory, asked.room), (64 * MIB, 64 * MIB));
    let room: Vec<u64> = halves(&bench, |halves| {
        halves.parted.iter().map(|one| one.room).collect()
    });
    assert_eq!(room, [64 * MIB, 64 * MIB]);

    // Other shares of the same workers part nothing.
    lends(&bench, &[("w2", 1), ("w1", 4)]);
    said(&bench, &["most [1, 4]"]).await;

    // One is lost, and the machine goes on with the other: it is parted anew.
    halves(&bench, |halves| halves.lost = 1);
    said(&bench, &["gather", "part w2:7/key2 1, w1:7/key2 4"]).await;

    // While the lost one does not answer, the machine keeps the other.
    *one.refuses.lock().unwrap() = Some("it starts");
    halves(&bench, |halves| halves.lost = 1);
    until_why(Some("w1 does not lend it processors: it starts")).await;
    let before = two.times_asked();
    for cpus in [2, 3, 2, 3, 2, 3] {
        lends(&bench, &[("w2", 1), ("w1", cpus)]);
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(two.times_asked() <= before + 1, "not asked at every look");
    assert_eq!(halves(&bench, |halves| halves.parted.len()), 2);
    *one.refuses.lock().unwrap() = None;
    let gathered = tokio::time::timeout(Duration::from_secs(20), async {
        while halves(&bench, |halves| halves.lost) == 1 {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    });
    gathered.await.expect("it is parted anew once both answer");
    until_why(None).await;
    halves(&bench, |halves| halves.said.clear());

    // Whoever is to lend no more is let go though its successor does not answer.
    lends(&bench, &[("w2", 1), ("w3", 3)]);
    said(&bench, &["gather"]).await;
    until_why(Some("it is not known where w3 is reached")).await;

    // A paused machine is whole, and is lent its processors as it runs again.
    lends(&bench, &[("w1", 3)]);
    let part = format!("part w1:7/key{} 3", one.times_asked() + 1);
    said(&bench, &[&part]).await;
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
    machine.shape.cpus = here + 7;
    machine.lent.clear();
    assert_eq!(nodes(&machine), []);
}
