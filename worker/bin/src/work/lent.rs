//! Processors that other workers lend to a machine.
//!
//! The machine stays on its own worker, its home, with its devices and its
//! disks, and some of its processors run on the lenders, on each in a vmm that
//! has nothing else ([`virtax_vmm::vm::halves`]). The cluster's record says who
//! lends how many; each pass over the machine at home sees that its vmm has
//! all of the lenders', and as many processors of each as the record says.
//! Which processors are there then, and when, the vmm judges by what they do.
//!
//! What a machine is asked besides, it is asked whole: before its vmm pauses
//! it, saves it, sizes it or changes its devices, it is brought together at
//! home, which takes some milliseconds, and the first pass after has it lent
//! its processors again. So a machine with processors lent is captured,
//! hibernated, moved and changed as any other.
//!
//! A vmm takes all of its lenders at once. So a machine that is to have other
//! ones, or that lost one and goes on with the rest, is brought together and
//! parted anew; and only once every lender has answered, so that one that does
//! not costs the machine none of the others.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{Context, anyhow, bail};
use tracing::Instrument as _;
use virtax_vmm as vmm;
use virtax_vmm::proto::halves_request::Order;
use virtax_vmm::proto::{self as orders};

use super::{Hand, Orders, Shared, refused};
use crate::cluster::Cluster;
use crate::names::{MachineId, NodeName};
use crate::state::{Lent, Machine, Phase};
use crate::vmm::Processes;
use crate::waiting::{self, Source};

/// How long an order of one processor, or the gathering, may take.
const PATIENCE: Duration = Duration::from_secs(30);

/// How long a lender has to answer that a vmm of its own waits. The ones that
/// answered first wait for the machine meanwhile, for longer than this.
const ANSWERS_WITHIN: Duration = Duration::from_secs(10);

/// How soon lenders are asked again after one of them did not answer or
/// refused: the vmms of those that did wait in vain for as long as they do.
const ASKED_AGAIN: Duration = Duration::from_secs(5);

/// Who runs processors of a machine that is here, as its vmm was last asked.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) enum Lenders {
    #[default]
    Nobody,
    /// These, in this order, each with room for so much of its memory.
    By(Vec<(NodeName, u64)>),
    /// The vmm was found running by a worker started since: it is asked.
    NotKnown,
}

impl Lenders {
    fn of(lent: &[Lent]) -> Self {
        Self::By(
            lent.iter()
                .map(|lent| (lent.by.clone(), lent.room))
                .collect(),
        )
    }

    /// Whether one of them is none of the machine's lenders any more.
    fn has_one_that_is_not_among(&self, lent: &[Lent]) -> bool {
        match self {
            Self::Nobody => false,
            Self::By(by) => by
                .iter()
                .any(|(name, _)| lent.iter().all(|lent| lent.by != *name)),
            Self::NotKnown => true,
        }
    }
}

/// The lenders that were asked last, when that came to nothing, and why.
#[derive(Debug, Clone)]
pub(super) struct NotLent {
    at: Instant,
    by: Lenders,
    why: String,
}

/// A machine is lent processors once it uses all of its own.
#[derive(Debug, thiserror::Error)]
#[error("its kernel has not started all of its processors yet")]
struct Starting;

/// None from the vmm of a build that has no halves: a machine keeps the vmm it
/// runs in when its worker is replaced by a newer one.
async fn halves(orders: &mut Orders, order: Order) -> anyhow::Result<Option<orders::HalvesAnswer>> {
    let asked = orders.halves(orders::HalvesRequest { order: Some(order) });
    let answer = tokio::time::timeout(PATIENCE, asked)
        .await
        .context("the vmm does not answer")?;
    match answer {
        Ok(answer) => Ok(Some(answer.into_inner())),
        Err(status) if status.code() == tonic::Code::Unimplemented => Ok(None),
        Err(status) => Err(refused("have its processors run on other workers")(status)),
    }
}

/// How many of a machine's processors each worker is to run, this one first and
/// then its lenders in their order, for a machine that has more than this one:
/// none for any other, whose processors may all run here.
pub(super) fn nodes(wanted: &Machine) -> Vec<orders::Node> {
    let here = std::thread::available_parallelism().map_or(usize::MAX, usize::from);
    if wanted.lent.is_empty() || wanted.shape.cpus as usize <= here {
        return Vec::new();
    }
    let away: u32 = wanted.lent.iter().map(|lent| lent.cpus).sum();
    let own = wanted.shape.cpus.saturating_sub(away);
    std::iter::once(own)
        .chain(wanted.lent.iter().map(|lent| lent.cpus))
        .map(|cpus| orders::Node { cpus, memory: 0 })
        .collect()
}

fn look() -> Order {
    Order::Look(orders::HalvesLook::default())
}

/// Brings a machine together on this worker, whoever runs its processors. One
/// that is whole stays so, as is any whose vmm knows nothing of halves.
pub async fn gather(orders: &mut Orders) -> anyhow::Result<()> {
    halves(orders, Order::Gather(orders::HalvesGather {}))
        .await
        .map(drop)
}

impl super::Running {
    /// Brings the machine together for what its vmm is asked next.
    pub(super) async fn together(&mut self, id: &MachineId) -> anyhow::Result<()> {
        if self.lenders == Lenders::Nobody {
            return Ok(());
        }
        let began = std::time::Instant::now();
        gather(&mut self.orders)
            .await
            .context("it cannot be brought together on its own worker")?;
        self.lenders = Lenders::Nobody;
        tracing::info!(%id, took = ?began.elapsed(), "the machine is together on its own worker");
        Ok(())
    }
}

impl<C: Cluster, P: Processes> Hand<C, P> {
    /// Has other workers run as many of the machine's processors as the record
    /// says, or none.
    pub(super) async fn lend(&mut self, id: &MachineId, wanted: &Machine) {
        match self.lent(id, wanted).await {
            Ok(()) => waiting::over(id, Source::Lent),
            Err(error) if error.is::<Starting>() => {
                waiting::says(id, Source::Lent, error.to_string());
            }
            Err(error) => {
                tracing::warn!(%id, "other workers do not run the machine's processors yet: {error:#}");
                waiting::says(id, Source::Lent, format!("{error:#}"));
            }
        }
    }

    async fn lent(&mut self, id: &MachineId, wanted: &Machine) -> anyhow::Result<()> {
        let Some(running) = self.running.as_mut() else {
            return Ok(());
        };
        if running.phase != Phase::Running
            || wanted.wanted != Phase::Running
            || wanted.moving.is_some()
            || wanted.lent.is_empty() && running.lenders == Lenders::Nobody
        {
            return Ok(());
        }
        let now = halves(&mut running.orders, look()).await?;
        let there = now
            .as_ref()
            .filter(|now| now.parted)
            .map(|now| now.lenders as usize);
        if there.is_none() {
            running.lenders = Lenders::Nobody;
        }
        if now.as_ref().is_some_and(|now| now.starting) && !wanted.lent.is_empty() {
            return Err(Starting.into());
        }
        // Whoever is to lend no more is let go before any other is asked. So is
        // each after a restart of this worker, which does not know who lends.
        if running.lenders.has_one_that_is_not_among(&wanted.lent) {
            running.together(id).await?;
        }
        if wanted.lent.is_empty() {
            return Ok(());
        }
        if now.is_none() {
            bail!(
                "its vmm is of a build that lends none: it is once it has moved or started again"
            );
        }
        let as_wanted = running.lenders == Lenders::of(&wanted.lent);
        let lost = as_wanted && there.is_some_and(|there| there < wanted.lent.len());
        if lost {
            tracing::warn!(%id, there, of = wanted.lent.len(), "a worker that lent the machine processors is lost: the machine goes on, and is parted anew");
        }
        if lost || !as_wanted {
            self.part(id, wanted).await?;
        }
        let running = self
            .running
            .as_mut()
            .ok_or_else(|| anyhow!("it has no vmm on this worker"))?;
        halves(
            &mut running.orders,
            Order::Most(orders::HalvesMost {
                each: wanted.lent.iter().map(|lent| lent.cpus).collect(),
            }),
        )
        .await?;
        Ok(())
    }

    /// Asks every lender for a vmm that waits for the machine, and once all
    /// have one, has the machine's own vmm reach them.
    async fn part(&mut self, id: &MachineId, wanted: &Machine) -> anyhow::Result<()> {
        let by = Lenders::of(&wanted.lent);
        let not = self
            .running
            .as_mut()
            .and_then(|running| running.not_lent.take())
            .filter(|not| not.by == by && not.at.elapsed() < ASKED_AGAIN);
        let parted = match &not {
            Some(not) => Err(anyhow!("{}", not.why)),
            None => match self.asked_of_each(id, wanted).await {
                Ok(lenders) => self.parted(id, wanted, lenders).await,
                Err(error) => Err(error),
            },
        };
        if let Err(error) = &parted
            && let Some(running) = self.running.as_mut()
        {
            running.not_lent = not.or(Some(NotLent {
                at: Instant::now(),
                by,
                why: format!("{error:#}"),
            }));
        }
        parted
    }

    async fn parted(
        &mut self,
        id: &MachineId,
        wanted: &Machine,
        lenders: Vec<orders::HalvesLender>,
    ) -> anyhow::Result<()> {
        let running = self
            .running
            .as_mut()
            .ok_or_else(|| anyhow!("it has no vmm on this worker"))?;
        running.together(id).await?;
        halves(
            &mut running.orders,
            Order::Part(orders::HalvesPart {
                lenders,
                room: wanted.kept.unwrap_or(0),
            }),
        )
        .await
        .with_context(|| format!("its vmm does not reach those of {}", names(&wanted.lent)))?;
        running.lenders = Lenders::of(&wanted.lent);
        tracing::info!(%id, by = %names(&wanted.lent), "the machine is on other workers too");
        Ok(())
    }

    /// What each of the lenders has for the machine, all asked at once.
    async fn asked_of_each(
        &mut self,
        id: &MachineId,
        wanted: &Machine,
    ) -> anyhow::Result<Vec<orders::HalvesLender>> {
        let (built, _) = self.asked_built(true).await;
        // With what it may grow to: its memory is made for that.
        let memory = built.as_ref().map_or(wanted.shape.memory, |built| {
            built.memory.saturating_add(built.room_memory)
        });
        let from = self.shared.node();
        let asked: Vec<_> = wanted
            .lent
            .iter()
            .cloned()
            .map(|lent| {
                let peer = self.shared.parts.cluster.peer(&lent.by);
                let request = crate::proto::LendRequest {
                    machine: id.0.clone(),
                    from: from.0.clone(),
                    memory,
                    built: built.clone(),
                    room: lent.room,
                };
                tokio::spawn(asked_of(peer, lent, request).in_current_span())
            })
            .collect();
        let (mut lenders, mut not) = (Vec::new(), Vec::new());
        for asked in asked {
            match asked.await.context("asking a lender was cut short")? {
                Ok(lender) => lenders.push(lender),
                Err(error) => not.push(format!("{error:#}")),
            }
        }
        match not.is_empty() {
            true => Ok(lenders),
            false => Err(anyhow!("{}", not.join("; "))),
        }
    }
}

/// Their names, as "worker-1, worker-2".
fn names(lent: &[Lent]) -> String {
    let names: Vec<&str> = lent.iter().map(|lent| lent.by.0.as_str()).collect();
    names.join(", ")
}

/// A vmm of `lent.by` that waits for the machine's own.
async fn asked_of(
    peer: Option<crate::peers::Client>,
    lent: Lent,
    request: crate::proto::LendRequest,
) -> anyhow::Result<orders::HalvesLender> {
    let mut peer = peer.with_context(|| format!("it is not known where {} is reached", lent.by))?;
    let answer = tokio::time::timeout(ANSWERS_WITHIN, peer.lend(request))
        .await
        .map_err(|_| anyhow!("{} does not answer", lent.by))?
        .map_err(|status| {
            let why =
                super::cannot_run_there(&status).unwrap_or_else(|| status.message().to_owned());
            anyhow!("{} does not lend it processors: {why}", lent.by)
        })?
        .into_inner();
    Ok(orders::HalvesLender {
        with: format!("{}:{}", answer.at, answer.port),
        key: answer.key,
        most: lent.cpus,
        room: lent.room,
    })
}

impl<C: Cluster, P: Processes> Shared<C, P> {
    /// Has a spare vmm of this worker wait for the vmm of a machine that runs
    /// on another, to run some of its processors here: where it waits, and
    /// what it is shown to let the other in. The vmm is ended once the machine
    /// is whole or gone.
    pub(super) async fn lends(
        self: &Arc<Self>,
        machine: &MachineId,
        memory: u64,
        room: u64,
    ) -> anyhow::Result<crate::proto::LendAnswer> {
        if let Some(why) = self.parts.cluster.held() {
            bail!("it cannot follow the cluster: {why}");
        }
        let at = self
            .parts
            .cluster
            .worker_at(&self.node())
            .context("it does not know its own address")?;
        let (socket, mut lending) = self.spare().await?;
        let answer = lending
            .lend(orders::LendRequest {
                machine: machine.0.clone(),
                at: at.to_string(),
                memory,
                room,
            })
            .await;
        let shared = Arc::clone(self);
        let answer = match answer {
            Ok(answer) => answer.into_inner(),
            Err(status) => {
                tokio::spawn(async move { shared.ends_lending(&socket).await });
                return Err(anyhow!("{}", status.message()));
            }
        };
        tracing::info!(%machine, socket = %socket.display(), port = answer.port, "this worker lends processors to a machine of another");
        let id = machine.clone();
        tokio::spawn(async move {
            until_spare(&socket).await;
            tracing::info!(machine = %id, "this worker lends the machine no processors any more");
            shared.ends_lending(&socket).await;
        });
        Ok(crate::proto::LendAnswer {
            at: at.to_string(),
            port: answer.port,
            key: answer.key,
        })
    }

    async fn ends_lending(&self, socket: &Path) {
        if let Err(error) = self
            .parts
            .processes
            .end_as_asked(socket, crate::vmm::ENDING)
            .await
        {
            tracing::warn!(socket = %socket.display(), "a vmm that lent processors does not end: {error:#}");
        }
    }

    /// A vmm that lends to a machine was here before this worker started: it
    /// goes on, and is ended as it is done.
    pub(super) fn still_lends(self: &Arc<Self>, socket: PathBuf, machine: MachineId) {
        tracing::info!(%machine, socket = %socket.display(), "found a vmm that lends processors to a machine of another worker");
        let shared = Arc::clone(self);
        tokio::spawn(async move {
            until_spare(&socket).await;
            shared.ends_lending(&socket).await;
        });
    }
}

/// Waits until the vmm has no part in any machine, or is gone.
async fn until_spare(socket: &Path) {
    let mut orders = crate::vmm::orders(socket);
    let Ok(changes) = orders.changes(vmm::ChangesRequest {}).await else {
        return;
    };
    let mut changes = changes.into_inner();
    while let Ok(Some(change)) = changes.message().await {
        if matches!(
            change.holding,
            Some(vmm::proto::changes_answer::Holding::Spare(_))
        ) {
            return;
        }
    }
}
