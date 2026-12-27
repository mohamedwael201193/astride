//! Processors that one worker lends to a machine of another.
//!
//! The machine stays on its own worker, its home, with its devices and its
//! disks, and some of its processors run on the lender, in a vmm that has
//! nothing else ([`virtax_vmm::vm::halves`]). The cluster's record says who
//! lends how many; each pass over the machine at home brings what is there to
//! what the record says, one processor after another, while the machine runs.
//!
//! What a machine is asked besides, it is asked whole: before its vmm pauses
//! it, saves it, sizes it or changes its devices, it is brought together at
//! home, which takes some milliseconds, and the first pass after has it lent
//! its processors again. So a machine with processors lent is captured,
//! hibernated, moved and changed as any other.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, anyhow};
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

async fn halves(orders: &mut Orders, order: Order) -> anyhow::Result<orders::HalvesAnswer> {
    let asked = orders.halves(orders::HalvesRequest { order: Some(order) });
    let answer = tokio::time::timeout(PATIENCE, asked)
        .await
        .context("the vmm does not answer")?;
    Ok(answer
        .map_err(refused("have its processors run on two workers"))?
        .into_inner())
}

fn look() -> Order {
    Order::Look(orders::HalvesLook::default())
}

/// Brings a machine together on this worker, whoever runs its processors. One
/// that is whole stays so.
pub async fn gather(orders: &mut Orders) -> anyhow::Result<()> {
    halves(orders, Order::Gather(orders::HalvesGather {}))
        .await
        .map(drop)
}

/// The processors that a lender runs: the machine's last ones. The first stays
/// at home always, where the kernel boots and keeps the time.
fn last_of(present: &[u32], cpus: u32) -> Vec<u32> {
    let kept = present.len().saturating_sub(cpus as usize).max(1);
    present.get(kept..).unwrap_or_default().to_vec()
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
            || wanted.lent.is_none() && running.lender == Lender::Nobody
        {
            return Ok(());
        }
        let now = halves(&mut running.orders, look()).await?;
        if !now.parted {
            running.lender = Lender::Nobody;
        }
        let Some(lent) = &wanted.lent else {
            running.together(id).await?;
            return self.tell_lent(id, &[]).await;
        };
        // After a restart of this worker it is not known who lends: the
        // machine is brought together, and lent its processors anew.
        if now.parted && running.lender != Lender::By(lent.by.clone()) {
            running.together(id).await?;
        }
        if running.lender == Lender::Nobody {
            self.part(id, wanted, lent).await?;
        }
        let running = self
            .running
            .as_mut()
            .ok_or_else(|| anyhow!("it has no vmm on this worker"))?;
        let present = present(&mut running.orders).await?;
        let away = halves(&mut running.orders, look()).await?.away;
        let should = last_of(&present, lent.cpus);
        if away == should {
            return Ok(());
        }
        for cpu in away.iter().filter(|cpu| !should.contains(cpu)) {
            halves(&mut running.orders, Order::Fetch(*cpu))
                .await
                .with_context(|| format!("processor {cpu} does not come back"))?;
        }
        // The kernel's own work leaves the processors before they do.
        self.tell_lent(id, &should).await?;
        let running = self
            .running
            .as_mut()
            .ok_or_else(|| anyhow!("it has no vmm on this worker"))?;
        for cpu in should.iter().filter(|cpu| !away.contains(cpu)) {
            let sent = halves(&mut running.orders, Order::Send(*cpu))
                .await
                .with_context(|| format!("processor {cpu} does not go to {}", lent.by))?;
            tracing::info!(%id, cpu, to = %lent.by, took_us = sent.took_us, "a processor of the machine runs on another worker");
        }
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
                memory: built
                    .as_ref()
                    .map_or(wanted.shape.memory, |built| built.memory.max(wanted.shape.memory)),
                built,
            })
            .await
            .map_err(|status| {
                let why = super::cannot_run_there(&status)
                    .unwrap_or_else(|| status.message().to_owned());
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
                with: format!("{}:{}", answer.at, answer.port),
                key: answer.key,
            }),
        )
        .await
        .with_context(|| format!("its vmm does not reach the one on {}", lent.by))?;
        running.lender = Lender::By(lent.by.clone());
        tracing::info!(%id, by = %lent.by, "the machine is on two workers");
        Ok(())
    }

    /// Tells the machine's init which processors are lent, so that what the
    /// kernel does for the whole machine is kept off them. A machine with no
    /// init of virtax, or one of a build before this, runs on all the same,
    /// slower.
    async fn tell_lent(&mut self, id: &MachineId, processors: &[u32]) -> anyhow::Result<()> {
        let Some(running) = self.running.as_ref() else {
            return Ok(());
        };
        if let Err(error) = crate::inside::lent(&running.socket, processors.to_vec()).await {
            tracing::debug!(%id, "the machine's init keeps nothing off the lent processors: {error:#}");
        }
        Ok(())
    }
}

/// The machine's processors that are there, by their numbers.
async fn present(orders: &mut Orders) -> anyhow::Result<Vec<u32>> {
    let answer = orders
        .holding(vmm::HoldingRequest { msrs: false })
        .await
        .map_err(refused("say what it holds"))?
        .into_inner();
    match answer.holding {
        Some(vmm::holding_answer::Holding::Busy(busy)) => Ok(busy
            .built
            .map(|built| built.present.clone())
            .unwrap_or_default()),
        _ => anyhow::bail!("its vmm has no machine"),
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
    ) -> anyhow::Result<crate::proto::LendAnswer> {
        if let Some(why) = self.parts.cluster.held() {
            anyhow::bail!("it cannot follow the cluster: {why}");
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

#[cfg(test)]
mod tests {
    use super::last_of;

    #[test]
    fn the_last_processors_are_lent_and_the_first_never() {
        assert_eq!(last_of(&[0, 1, 2, 3], 2), [2, 3]);
        assert_eq!(last_of(&[0, 2, 5], 1), [5]);
        assert_eq!(last_of(&[0, 1, 2, 3], 9), [1, 2, 3]);
        assert_eq!(last_of(&[0], 1), [0; 0]);
        assert_eq!(last_of(&[], 1), [0; 0]);
        assert_eq!(last_of(&[0, 1], 0), [0; 0]);
    }
}
