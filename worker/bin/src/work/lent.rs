//! Processors that one worker lends to a machine of another.
//!
//! The machine stays on its own worker, its home, with its devices and its
//! disks, and some of its processors run on the lender, in a vmm that has
//! nothing else ([`virtax_vmm::vm::halves`]). The cluster's record says who
//! lends how many; each pass over the machine at home sees that its vmm has
//! the lender's, and as many as the record says. Which processors are there
//! then, and when, the vmm judges by what they do.
//!
//! What a machine is asked besides, it is asked whole: before its vmm pauses
//! it, saves it, sizes it or changes its devices, it is brought together at
//! home, which takes some milliseconds, and the first pass after has it lent
//! its processors again. So a machine with processors lent is captured,
//! hibernated, moved and changed as any other.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, anyhow, bail};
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

/// Who runs processors of a machine that is here, as its vmm was last asked.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) enum Lender {
    #[default]
    Nobody,
    By(NodeName),
    /// The vmm was found running by a worker started since: it is asked.
    NotKnown,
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
        Err(status) => Err(refused("have its processors run on two workers")(status)),
    }
}

/// How many of a machine's processors each worker is to run, for a machine that
/// has more than this one: none for any other, whose processors may all run
/// here.
pub(super) fn nodes(wanted: &Machine) -> Vec<orders::Node> {
    let here = std::thread::available_parallelism().map_or(usize::MAX, usize::from);
    match wanted.lent.first() {
        Some(lent) if wanted.shape.cpus as usize > here => {
            let own = wanted.shape.cpus.saturating_sub(lent.cpus);
            [own, lent.cpus]
                .map(|cpus| orders::Node { cpus, memory: 0 })
                .into()
        }
        _ => Vec::new(),
    }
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
        if self.lender == Lender::Nobody {
            return Ok(());
        }
        let began = std::time::Instant::now();
        gather(&mut self.orders)
            .await
            .context("it cannot be brought together on its own worker")?;
        self.lender = Lender::Nobody;
        tracing::info!(%id, took = ?began.elapsed(), "the machine is together on its own worker");
        Ok(())
    }
}

impl<C: Cluster, P: Processes> Hand<C, P> {
    /// Has another worker run as many of the machine's processors as the
    /// record says, or none.
    pub(super) async fn lend(&mut self, id: &MachineId, wanted: &Machine) {
        match self.lent(id, wanted).await {
            Ok(()) => waiting::over(id, Source::Lent),
            Err(error) if error.is::<Starting>() => {
                waiting::says(id, Source::Lent, error.to_string());
            }
            Err(error) => {
                tracing::warn!(%id, "another worker does not run the machine's processors yet: {error:#}");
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
            || wanted.lent.is_empty() && running.lender == Lender::Nobody
        {
            return Ok(());
        }
        let now = halves(&mut running.orders, look()).await?;
        let parted = now.as_ref().is_some_and(|now| now.parted);
        if !parted {
            running.lender = Lender::Nobody;
        }
        if now.as_ref().is_some_and(|now| now.starting) && !wanted.lent.is_empty() {
            return Err(Starting.into());
        }
        let Some(lent) = wanted.lent.first() else {
            return running.together(id).await;
        };
        if now.is_none() {
            bail!(
                "its vmm is of a build that lends none: it is once it has moved or started again"
            );
        }
        // After a restart of this worker it is not known who lends: the
        // machine is brought together, and lent its processors anew.
        if parted && running.lender != Lender::By(lent.by.clone()) {
            running.together(id).await?;
        }
        if running.lender == Lender::Nobody {
            self.part(id, wanted, lent).await?;
        }
        let running = self
            .running
            .as_mut()
            .ok_or_else(|| anyhow!("it has no vmm on this worker"))?;
        halves(
            &mut running.orders,
            Order::Most(orders::HalvesMost {
                each: vec![lent.cpus],
            }),
        )
        .await?;
        Ok(())
    }

    /// Asks the lender for a vmm that waits for the machine, and has the
    /// machine's own vmm reach it.
    async fn part(&mut self, id: &MachineId, wanted: &Machine, lent: &Lent) -> anyhow::Result<()> {
        let mut peer = self
            .shared
            .parts
            .cluster
            .peer(&lent.by)
            .with_context(|| format!("it is not known where {} is reached", lent.by))?;
        let from = self.shared.node();
        let (built, _) = self.asked_built(true).await;
        let answer = peer
            .lend(crate::proto::LendRequest {
                machine: id.0.clone(),
                from: from.0.clone(),
                // With what it may grow to: its memory is made for that.
                memory: built.as_ref().map_or(wanted.shape.memory, |built| {
                    built.memory.saturating_add(built.room_memory)
                }),
                built,
                room: lent.room,
            })
            .await
            .map_err(|status| {
                let why =
                    super::cannot_run_there(&status).unwrap_or_else(|| status.message().to_owned());
                anyhow!("{} does not lend it processors: {why}", lent.by)
            })?
            .into_inner();
        let running = self
            .running
            .as_mut()
            .ok_or_else(|| anyhow!("it has no vmm on this worker"))?;
        halves(
            &mut running.orders,
            Order::Part(orders::HalvesPart {
                lenders: vec![orders::HalvesLender {
                    with: format!("{}:{}", answer.at, answer.port),
                    key: answer.key,
                    most: lent.cpus,
                    room: lent.room,
                }],
                room: wanted.kept,
            }),
        )
        .await
        .with_context(|| format!("its vmm does not reach the one on {}", lent.by))?;
        running.lender = Lender::By(lent.by.clone());
        tracing::info!(%id, by = %lent.by, "the machine is on two workers");
        Ok(())
    }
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
