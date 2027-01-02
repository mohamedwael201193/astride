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
//! ones is brought together and parted anew: with those that have answered, and
//! only once these are more than it is on, so that one that does not answer
//! costs the machine none of the others.
//!
//! So a machine heals that lost one and goes on with the rest. While that one is
//! down it keeps those that it has, and is lent processors by them again after
//! whatever it had to be whole for. As soon as the lost one is back, or the
//! record names another in its place, and that one answers, it is parted with
//! all. Nothing that comes to nothing here ends the machine or holds it up: the
//! processors that nobody runs elsewhere run at home.
//!
//! A machine may have more memory than this worker is to hold of it. It is
//! never brought together: nothing is asked of it for which it has to be, as the
//! record refuses that before, and one that lost a lender goes on without if it
//! can at all. It is not made here before every lender answers, and its command
//! begins only once each has its part, so that this worker never has to hold
//! all that the machine writes. Where this worker puts memory away and its file has
//! room for the rest ([`keeps_the_rest`]), its vmm keeps what is elsewhere all the
//! same, and goes on without any lender.

use std::collections::BTreeMap;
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
use crate::state::{Change, Lent, Machine, Phase};
use crate::vmm::Processes;
use crate::waiting::{self, Source};

/// How long an order of one processor, or the gathering, may take.
const PATIENCE: Duration = Duration::from_secs(30);

/// How long the kernel of a machine of which this worker holds only a part is
/// given to start all of its processors, before anything else is done to it.
const STARTS_WITHIN: Duration = Duration::from_secs(20);

/// How long a lender has to answer that a vmm of its own waits. The ones that
/// answered first wait for the machine meanwhile, for longer than this.
const ANSWERS_WITHIN: Duration = Duration::from_secs(10);

/// How soon a lender is asked again after it did not answer or refused. One that
/// the cluster has found dead is asked as soon as it is back, and not before.
const ASKED_AGAIN: Duration = Duration::from_secs(5);

/// How often that time is doubled at the most for a lender that answers, and
/// whose vmm the machine's own does not reach: to try it the machine has to be
/// brought together, so it is tried less and less.
const DOUBLED_AT_MOST: u32 = 6;

/// How long a machine is tried at once to be brought together that refuses: one
/// of its lenders may have been lost this very moment, and what was there is
/// seen to within some milliseconds, or two seconds at the most.
const TOGETHER_WITHIN: Duration = Duration::from_secs(3);

/// How long after so many times in a row that it came to nothing something is
/// tried again.
pub(super) fn less_and_less(times: u32) -> Duration {
    ASKED_AGAIN * 2_u32.pow(times.min(DOUBLED_AT_MOST))
}

/// Who runs processors of a machine that is here, as its vmm was last asked.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) enum Lenders {
    #[default]
    Nobody,
    /// These, in this order, each with room for so much of its memory. Some of
    /// them may be lost since.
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

    /// Whether one that is there still is none of the machine's lenders any
    /// more, as its vmm answers `now`. The vmm of an older build does not say which
    /// are lost: they are taken for those that the record does not name any more,
    /// as it names others in the place of the dead.
    fn has_one_too_many(&self, lent: &[Lent], now: Option<&orders::HalvesAnswer>) -> bool {
        match self {
            Self::Nobody => false,
            Self::By(by) => {
                let there = now.map_or(0, |now| now.lenders as usize);
                let lost = by.len().saturating_sub(there);
                let is_named = |name: &NodeName| lent.iter().any(|lent| lent.by == *name);
                let said = now.map_or(&[][..], |now| now.lost.as_slice());
                if said.len() == lost {
                    let is_lost = |at: usize| said.iter().any(|lost| *lost as usize == at);
                    let mut each = by.iter().enumerate();
                    return each.any(|(at, (name, _))| !is_lost(at) && !is_named(name));
                }
                by.iter().filter(|(name, _)| !is_named(name)).count() > lost
            }
            Self::NotKnown => true,
        }
    }
}

/// A lender of a machine that did not have a vmm for it when it was last asked,
/// or whose vmm the machine's own did not reach.
#[derive(Debug, Clone)]
pub(super) struct NotLent {
    /// It is not asked again before.
    until: Instant,
    why: String,
    /// How many times in a row its vmm was not reached.
    unreached: u32,
    /// How many times in a row it lent nothing, for whichever reason.
    times: u32,
}

/// A machine that could not be brought together for its lenders.
#[derive(Debug, Clone)]
pub(super) struct StaysApart {
    /// It is not tried again before, nor is anyone asked for a vmm.
    until: Instant,
    why: String,
    times: u32,
}

/// What came of asking a lender.
#[derive(Debug, Clone, Copy)]
enum Came<'a> {
    Answered,
    Refused(&'a anyhow::Error),
    NotReached(&'a anyhow::Error),
    Reached,
}

/// By machine, its lenders that had none.
pub(super) type NotLentBy = BTreeMap<MachineId, BTreeMap<NodeName, NotLent>>;

/// For how long a machine that went on here after its home was lost is on this worker alone. To be
/// parted stops it for some tenths of a second, and whoever is connected to it has just
/// waited.
pub(super) const RESTS: Duration = Duration::from_secs(4);

/// It is lent processors a moment after it went on here.
#[derive(Debug, thiserror::Error)]
#[error("it went on here a moment ago, and answers those who waited for it first")]
struct WentOn;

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

/// How many of a machine's processors each worker is to run, and how much of its
/// memory has its place there, this one first and then its lenders in their
/// order: for a machine that has more processors than this one, or some of whose
/// memory has its place elsewhere. None for any other, which may be here whole.
pub(super) fn nodes(wanted: &Machine) -> Vec<orders::Node> {
    let here = std::thread::available_parallelism().map_or(usize::MAX, usize::from);
    let away: u64 = wanted.lent.iter().map(|lent| lent.memory).sum();
    if wanted.lent.is_empty() || (wanted.shape.cpus as usize <= here && away == 0) {
        return Vec::new();
    }
    let lent: u32 = wanted.lent.iter().map(|lent| lent.cpus).sum();
    let own = orders::Node {
        cpus: wanted.shape.cpus.saturating_sub(lent),
        memory: match away {
            0 => 0,
            away => wanted.shape.memory.saturating_sub(away),
        },
    };
    let others = wanted.lent.iter().map(|lent| orders::Node {
        cpus: lent.cpus,
        memory: lent.memory,
    });
    std::iter::once(own).chain(others).collect()
}

/// The most of the machine's memory that a lender's vmm holds, as the vmms are
/// told it: 0 while no memory has its place there, for as much as there is. A
/// room of any other size tells them that the memory is shared out.
fn room_of(lent: &Lent) -> u64 {
    match lent.memory {
        0 => 0,
        _ => lent.room,
    }
}

/// Whether each of its lenders has its part of a machine that this worker is to
/// hold only a part of; true for any other machine.
pub(super) fn is_laid_out(running: &super::Running, wanted: &Machine) -> bool {
    wanted.kept.is_none() || running.lenders == Lenders::of(&wanted.lent)
}

/// What is left free of the file that memory is put away in: what is written to it goes in
/// batches, and its size is given in round numbers.
const FREE_IN_FILE: u64 = 128 << 20;

/// What `node`'s host module keeps of machines' memory before it puts some away, where all of
/// the memory of each machine that is on it, and what it may hold of others', has room there
/// and in the file together; and the file alone for what those have that are larger than
/// this worker. A machine with more memory than this worker is to hold then has its vmm keep
/// all that is elsewhere, and loses nothing with a lender. 0 where it has not as much room or
/// puts nothing away: a part of the machine is nowhere else then, and it ends with that.
pub(super) fn keeps_the_rest<'a>(
    machines: impl Iterator<Item = &'a Machine>,
    node: &NodeName,
    held: Option<crate::memory::PutAwayHeld>,
) -> u64 {
    let Some(held) = held else {
        return 0;
    };
    let file = (held.put_away.saturating_add(held.room)).saturating_sub(FREE_IN_FILE);
    let (mut all, mut beyond) = (0u64, 0u64);
    for machine in machines {
        let memory = machine.most().memory;
        if machine.on.as_ref() == Some(node) {
            all = all.saturating_add(memory);
            beyond =
                beyond.saturating_add(machine.kept.map_or(0, |kept| memory - memory.min(kept)));
        }
        let lent = machine.lent.iter().filter(|lent| lent.by == *node);
        all = lent.fold(all, |all, lent| all.saturating_add(lent.room));
    }
    match beyond <= file && all <= held.keep.saturating_add(file) {
        true => held.keep,
        false => 0,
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
    /// Whether others run processors of it, as far as is known here.
    pub(super) fn is_apart(&self) -> bool {
        self.lenders != Lenders::Nobody
    }

    /// Has the machine held still for a point where it is, on several workers, if it is on
    /// several: what is saved of it then is what its home has, which is all of it. False if
    /// it is to be brought together for that first.
    pub(super) async fn stands_apart(&mut self, id: &MachineId) -> bool {
        if self.lenders == Lenders::Nobody {
            return false;
        }
        let asked = self.orders.pause(vmm::PauseRequest {
            still: true,
            apart: true,
        });
        match asked.await {
            Ok(_) => true,
            Err(status) => {
                tracing::info!(%id, why = status.message(), "the machine is brought together for its point");
                false
            }
        }
    }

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
        self.stays_apart = None;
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
            Err(error) if error.is::<Starting>() || error.is::<WentOn>() => {
                waiting::says(id, Source::Lent, error.to_string());
            }
            Err(error) => {
                let why = format!("{error:#}");
                // Once for each reason: it is tried again for as long as one of
                // them is down.
                if waiting::reason(id, Source::Lent).as_ref() != Some(&why) {
                    tracing::warn!(%id, "other workers do not run all of the processors they are to yet: {why}");
                }
                waiting::says(id, Source::Lent, why);
            }
        }
    }

    /// Whether the machine may be brought together on this worker, for what its
    /// vmm is asked next: not while the record has it hold only a part.
    pub(super) fn may_be_whole(&self, id: &MachineId) -> anyhow::Result<()> {
        let state = self.shared.parts.cluster.state();
        match state.machines.get(id).and_then(|machine| machine.kept) {
            None => Ok(()),
            Some(kept) => bail!(
                "this worker holds {} GiB of its memory at most, and all of it would have to be here",
                crate::fits::gib(kept)
            ),
        }
    }

    /// The first look at the machine's halves; for one that is here only in
    /// part, once its kernel has started all of its processors.
    async fn looked(
        &mut self,
        id: &MachineId,
        wanted: &Machine,
    ) -> anyhow::Result<Option<orders::HalvesAnswer>> {
        let since = Instant::now();
        loop {
            let running = self
                .running
                .as_mut()
                .ok_or_else(|| anyhow!("it has no vmm on this worker"))?;
            let now = halves(&mut running.orders, look()).await?;
            let starts = now.as_ref().is_some_and(|now| now.starting);
            if !starts || wanted.kept.is_none() || since.elapsed() > STARTS_WITHIN {
                return Ok(now);
            }
            // What it is wanted to be by now does not wait for this.
            let state = self.shared.parts.cluster.state();
            let still = state.machines.get(id).map(|machine| machine.wanted);
            if still != Some(wanted.wanted) {
                return Ok(now);
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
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
        let now = self.looked(id, wanted).await?;
        let running = self
            .running
            .as_mut()
            .ok_or_else(|| anyhow!("it has no vmm on this worker"))?;
        let there = now
            .as_ref()
            .filter(|now| now.parted)
            .map(|now| now.lenders as usize);
        if there.is_none() {
            running.lenders = Lenders::Nobody;
            running.stays_apart = None;
        }
        if now.as_ref().is_some_and(|now| now.starting) && !wanted.lent.is_empty() {
            return Err(Starting.into());
        }
        if wanted.kept.is_some()
            && let Some(there) = there
        {
            // Who has a part of it is as the record says for as long as it
            // runs, before a restart of this worker too.
            running.lenders = Lenders::of(&wanted.lent);
            if there < wanted.lent.len() {
                bail!(
                    "{} of the {} workers that have a part of it are lost: it goes on without, and cannot be brought together for others",
                    wanted.lent.len() - there,
                    wanted.lent.len()
                );
            }
            return Ok(());
        }
        // Whoever is to lend no more is let go before any other is asked. So is
        // each after a restart of this worker, which does not know who lends.
        if running
            .lenders
            .has_one_too_many(&wanted.lent, now.as_ref().filter(|now| now.parted))
        {
            running.together(id).await?;
        }
        if wanted.lent.is_empty() {
            return running.together(id).await;
        }
        if now.is_none() {
            bail!(
                "its vmm is of a build that lends none: it is once it has moved or started again"
            );
        }
        let there = match &running.lenders {
            Lenders::Nobody => 0,
            _ => there.unwrap_or(0),
        };
        let done = running.lenders == Lenders::of(&wanted.lent) && there == wanted.lent.len();
        let went_on = super::lock(&self.shared.went_on).get(id).copied();
        let healed = match done {
            true => Ok(()),
            // One of which only a part is here has no choice.
            false
                if there == 0
                    && wanted.kept.is_none()
                    && went_on.is_some_and(|at| at.elapsed() < RESTS) =>
            {
                return Err(WentOn.into());
            }
            false => self.part(id, wanted, there).await,
        };
        self.shares(wanted).await?;
        healed
    }

    /// Says how many processors each of the workers it is on may run: none one
    /// that the record does not name any more.
    async fn shares(&mut self, wanted: &Machine) -> anyhow::Result<()> {
        let Some(running) = self.running.as_mut() else {
            return Ok(());
        };
        let Lenders::By(by) = &running.lenders else {
            return Ok(());
        };
        let share = |name: &NodeName| {
            let lent = wanted.lent.iter().find(|lent| lent.by == *name);
            lent.map_or(0, |lent| lent.cpus)
        };
        let each = by.iter().map(|(name, _)| share(name)).collect();
        halves(
            &mut running.orders,
            Order::Most(orders::HalvesMost { each }),
        )
        .await
        .map(drop)
    }

    /// Has the machine, which is on `there` other workers now, be on all of its
    /// lenders: or on as many as have a vmm for it, when these are more. Why not
    /// on all, when one has none.
    async fn part(&mut self, id: &MachineId, wanted: &Machine, there: usize) -> anyhow::Result<()> {
        // One of which only a part is here is on all or on none.
        let mut least = match wanted.kept {
            Some(_) => wanted.lent.len(),
            None => (there + 1).min(wanted.lent.len()),
        };
        let apart = self.running.as_ref();
        if let Some(apart) = apart.and_then(|running| running.stays_apart.as_ref())
            && apart.until > Instant::now()
        {
            bail!("{}", apart.why);
        }
        loop {
            let (lenders, not) = self.asked_for(id, wanted, least).await?;
            if lenders.len() >= least {
                let of = lenders.len();
                let Err(error) = self.parted(id, wanted, lenders).await else {
                    break match not.is_empty() {
                        true => Ok(()),
                        false => Err(anyhow!("{}", not.join("; "))),
                    };
                };
                // Whole now, for the sake of one that is not reached: the others
                // are asked at once whether they have a vmm once more.
                let apart = self.running.as_ref();
                let apart = apart.is_none_or(|running| running.stays_apart.is_some());
                if wanted.kept.is_some() || of < 2 || apart {
                    return Err(error);
                }
                least = 1;
                continue;
            }
            break Err(anyhow!("{}", not.join("; ")));
        }
    }

    /// Whether each lender has a vmm that waits for the machine: why not, when
    /// one has none.
    pub(super) async fn each_has_one(
        &mut self,
        id: &MachineId,
        wanted: &Machine,
    ) -> anyhow::Result<()> {
        let (_, not) = self.asked_for(id, wanted, wanted.lent.len()).await?;
        match not.is_empty() {
            true => Ok(()),
            false => bail!("{}", not.join("; ")),
        }
    }

    /// The vmms that lenders have for the machine, in the order of the record,
    /// and why others have none. Nobody is asked who cannot make them `least`
    /// or more, as what waits in vain waits for half a minute: so those that had
    /// none the last time are asked before the others.
    async fn asked_for(
        &mut self,
        id: &MachineId,
        wanted: &Machine,
        least: usize,
    ) -> anyhow::Result<(Vec<(Lent, orders::HalvesLender)>, Vec<String>)> {
        let before = super::lock(&self.shared.not_lent)
            .get(id)
            .cloned()
            .unwrap_or_default();
        let mut not: BTreeMap<NodeName, String> = BTreeMap::new();
        let (mut again, mut others) = (Vec::new(), Vec::new());
        for lent in &wanted.lent {
            let last = before.get(&lent.by);
            if self.shared.parts.cluster.is_down(&lent.by) {
                not.insert(lent.by.clone(), format!("{} is down", lent.by));
            } else if let Some(last) = last.filter(|last| last.until > Instant::now()) {
                not.insert(lent.by.clone(), last.why.clone());
            } else {
                match last {
                    Some(_) => again.push(lent.clone()),
                    None => others.push(lent.clone()),
                }
            }
        }
        let mut lenders: BTreeMap<NodeName, orders::HalvesLender> = BTreeMap::new();
        let mut waves = vec![again, others];
        if waves[1].len() >= least {
            waves = vec![waves.concat()];
        }
        while !waves.is_empty() {
            let left: usize = waves.iter().map(Vec::len).sum();
            if lenders.len() + left < least {
                break;
            }
            for (by, asked) in self.asked_at_once(id, wanted, waves.remove(0)).await? {
                match asked {
                    Ok(lender) => {
                        lenders.insert(by, lender);
                    }
                    Err(error) => {
                        not.insert(by, format!("{error:#}"));
                    }
                }
            }
        }
        let answered: Vec<_> = wanted
            .lent
            .iter()
            .filter_map(|lent| Some((lent.clone(), lenders.remove(&lent.by)?)))
            .collect();
        let not = wanted
            .lent
            .iter()
            .filter_map(|lent| not.remove(&lent.by))
            .collect();
        Ok((answered, not))
    }

    /// Keeps in mind what came of asking `by` for the machine.
    fn remembers(&self, id: &MachineId, by: &NodeName, came: Came<'_>) {
        let now = Instant::now();
        let mut all = super::lock(&self.shared.not_lent);
        // What is long over is of a machine or a lender that is no more.
        all.retain(|_, lenders| {
            lenders.retain(|_, not| not.until + 20 * ASKED_AGAIN > now);
            !lenders.is_empty()
        });
        let lenders = all.entry(id.clone()).or_default();
        let before = lenders.get(by).map_or(0, |not| not.unreached);
        let times = lenders.get(by).map_or(0, |not| not.times) + 1;
        let (error, after, unreached) = match came {
            Came::Reached => {
                lenders.remove(by);
                return;
            }
            Came::Answered => {
                if before == 0 {
                    lenders.remove(by);
                }
                return;
            }
            Came::Refused(error) => (error, ASKED_AGAIN, before),
            Came::NotReached(error) => (error, less_and_less(before + 1), before + 1),
        };
        let not = NotLent {
            until: now + after,
            why: format!("{error:#}"),
            unreached,
            times,
        };
        lenders.insert(by.clone(), not);
        // The cluster may have another lend. It hears of it less and less often, as
        // there may be none.
        if times.is_power_of_two() {
            self.shared.parts.cluster.register(Change::NotLent {
                machine: id.clone(),
                by: by.clone(),
            });
        }
    }

    /// Has the machine's vmm reach these, which wait for it, and be on no other.
    async fn parted(
        &mut self,
        id: &MachineId,
        wanted: &Machine,
        lenders: Vec<(Lent, orders::HalvesLender)>,
    ) -> anyhow::Result<()> {
        let running = self
            .running
            .as_mut()
            .ok_or_else(|| anyhow!("it has no vmm on this worker"))?;
        let since = Instant::now();
        let mut together = running.together(id).await;
        while together.is_err() && since.elapsed() < TOGETHER_WITHIN {
            tokio::time::sleep(Duration::from_millis(100)).await;
            together = running.together(id).await;
        }
        if let Err(error) = together {
            let times = running.stays_apart.as_ref().map_or(0, |apart| apart.times) + 1;
            running.stays_apart = Some(StaysApart {
                until: Instant::now() + less_and_less(times),
                why: format!("{error:#}"),
                times,
            });
            return Err(error);
        }
        let keep = match wanted.kept {
            None => 0,
            Some(_) => {
                let state = self.shared.parts.cluster.state();
                let held = self.shared.parts.memory.put_away_held();
                let keep = keeps_the_rest(state.machines.values(), &self.shared.node(), held);
                tracing::info!(%id, keeps = keep > 0, "whether this worker keeps what the others have of the machine's memory, on its disk what it has no room for");
                keep
            }
        };
        let (lent, waits): (Vec<Lent>, Vec<_>) = lenders.into_iter().unzip();
        let parted = halves(
            &mut running.orders,
            Order::Part(orders::HalvesPart {
                lenders: waits.clone(),
                room: wanted.kept.unwrap_or(0),
                keep,
            }),
        )
        .await;
        if let Err(error) = parted {
            // It may be done all the same, after this stopped waiting for it.
            running.lenders = Lenders::NotKnown;
            // It names the one that it does not reach. When it names none, it is
            // not for the sake of any of them.
            let said = format!("{error:#}");
            let named = |waits: &orders::HalvesLender| said.contains(&waits.with);
            let one = waits.iter().any(named);
            for (lent, waits) in lent.iter().zip(&waits) {
                match (one, named(waits)) {
                    (true, true) => self.remembers(id, &lent.by, Came::NotReached(&error)),
                    (true, false) => {}
                    (false, _) => self.remembers(id, &lent.by, Came::Refused(&error)),
                }
            }
            return Err(error.context(format!("its vmm does not reach those of {}", names(&lent))));
        }
        for lent in &lent {
            self.remembers(id, &lent.by, Came::Reached);
        }
        let running = self
            .running
            .as_mut()
            .ok_or_else(|| anyhow!("it has no vmm on this worker"))?;
        running.lenders = Lenders::of(&lent);
        tracing::info!(%id, by = %names(&lent), of = wanted.lent.len(), "the machine is on other workers too");
        Ok(())
    }

    /// What each of `lent` has for the machine, all asked at once.
    async fn asked_at_once(
        &mut self,
        id: &MachineId,
        wanted: &Machine,
        lent: Vec<Lent>,
    ) -> anyhow::Result<Vec<(NodeName, anyhow::Result<orders::HalvesLender>)>> {
        if lent.is_empty() {
            return Ok(Vec::new());
        }
        let (built, _) = self.asked_built(true).await;
        // With what it may grow to: its memory is made for that.
        let memory = built.as_ref().map_or(wanted.most().memory, |built| {
            built.memory.saturating_add(built.room_memory)
        });
        let from = self.shared.node();
        let asked: Vec<_> = lent
            .into_iter()
            .map(|lent| {
                let by = lent.by.clone();
                let peer = self.shared.parts.cluster.peer(&by);
                let request = crate::proto::LendRequest {
                    machine: id.0.clone(),
                    from: from.0.clone(),
                    memory,
                    built: built.clone(),
                    room: room_of(&lent),
                };
                let asked = asked_of(peer, lent, request).in_current_span();
                (by, tokio::spawn(asked))
            })
            .collect();
        let mut answers = Vec::new();
        for (by, asked) in asked {
            let answer = asked.await.context("asking a lender was cut short")?;
            let came = answer
                .as_ref()
                .map_or_else(Came::Refused, |_| Came::Answered);
            self.remembers(id, &by, came);
            answers.push((by, answer));
        }
        Ok(answers)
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
        room: room_of(&lent),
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
                // One that has a machine is that machine's, and is left alone.
                let occupied = super::OCCUPIED;
                let other = virtax_program::failure_detail::<vmm::Occupied>(&status, occupied);
                if other.is_none() {
                    tokio::spawn(async move { shared.ends_lending(&socket).await });
                }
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

/// How often a vmm that does not say what it has is asked again before it is taken
/// for gone, and how soon.
const ASKED_SPARE: u32 = 10;
const ASKED_SPARE_EVERY: Duration = Duration::from_millis(300);

/// Waits until the vmm has no part in any machine, or is gone. That it cannot be
/// asked for a moment is neither: it may run processors of a machine.
async fn until_spare(socket: &Path) {
    let mut failed = 0;
    while failed < ASKED_SPARE {
        match is_spare(socket).await {
            Some(true) => return,
            Some(false) => failed = 0,
            None => failed += 1,
        }
        tokio::time::sleep(ASKED_SPARE_EVERY).await;
    }
}

/// Whether it says so before the line to it breaks: none if it said nothing at all.
async fn is_spare(socket: &Path) -> Option<bool> {
    let mut orders = crate::vmm::orders(socket);
    let changes = orders.changes(vmm::ChangesRequest {}).await.ok()?;
    let mut changes = changes.into_inner();
    let mut said = None;
    while let Ok(Some(change)) = changes.message().await {
        if matches!(
            change.holding,
            Some(vmm::proto::changes_answer::Holding::Spare(_))
        ) {
            return Some(true);
        }
        said = Some(false);
    }
    said
}
