//! Machines that go on from a point when this worker dies, with nothing taken back that anybody
//! has heard: what such a machine sends to other servers waits here until there is a point that
//! has it (`vx machine keep --hold`).
//!
//! Just before a point of the machine is taken a mark goes into the queue of what it sends. All
//! that came before the mark was sent before the point, so the point has it as sent. Once the
//! cluster says that the point can be gone on from, that goes out. If this worker dies in
//! between, nobody has heard it, and the machine says it again from the point.
//!
//! Whoever keeps the machine takes the points, on another server. If none comes any more, the
//! machine would never be heard again: then its frames go as those of any other, and that is
//! said. But only once the cluster's leader has said that the machine is still here. A worker that
//! is cut off cannot know: the machine may be on another by now, under the same address, and
//! nothing that it says here may be heard. What waits here of a machine that went on elsewhere
//! is dropped: its point has not said it.

use std::collections::{BTreeMap, BTreeSet};
use std::net::Ipv4Addr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use virtax_network::HeldBack;

use super::{Cluster, SeenFile, lock};
use crate::names::{MachineId, NodeName, PointId};
use crate::state::{Machine, Phase, Point};
use crate::waiting::{self, Source};

/// The label of a machine that is so.
pub(crate) const LABEL: &str = virtax_cluster::rules::HELD_BACK;
/// How often it is looked whether a point can be gone on from: all that waits, waits for this
/// as well.
const LOOKS: Duration = Duration::from_millis(10);
/// With no new point for so long nobody keeps the machine any more.
const NO_POINT: Duration = Duration::from_secs(60);
/// Why a machine that is held back is not started again here after its run ended unseen: its
/// server was reset, or its vmm killed. Whoever keeps it knows it by these words, and has it go on
/// from its last point (`cli/src/keep.rs`).
pub(crate) const GOES_ON: &str = "its run ended, and it goes on from its last point";
/// For how long it is left to them. With nobody there it is started from its disks, as any other.
const KEEPER_WITHIN: Duration = Duration::from_secs(90);
/// For how long nothing goes out of a machine that is not this worker's any more: its vmm may
/// run for a moment yet.
const LEAVES_WITHIN: Duration = Duration::from_secs(30);

#[derive(Debug, Clone)]
struct Queue {
    /// The point that has what came before the mark, until that has gone.
    point: Option<PointId>,
    /// When the last one was taken, or this began.
    last: Instant,
}

#[derive(Debug, Default)]
struct Held {
    queues: HeldBack,
    machines: BTreeMap<MachineId, Queue>,
    /// Those that nobody took points of any more: their frames go until the next one is taken.
    opened: BTreeSet<MachineId>,
    /// Those whose run ended unseen, and when that was found.
    ended: BTreeMap<MachineId, Instant>,
    /// The point of each that has what the machine is shown of its release beside it, and the
    /// name of that.
    shown: BTreeMap<MachineId, (PointId, String)>,
    /// What the worker before this one left behind is gone.
    is_swept: bool,
    /// When that was asked for the first time.
    began: Option<Instant>,
}

#[derive(Debug, Default)]
pub(crate) struct Unseen(Arc<Mutex<Held>>);

/// What is to be done about a machine whose frames are held back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Next {
    /// The point that is waited for has what came before the mark, and the cluster knows it.
    Goes,
    /// The point will never be one: the mark is the next one's.
    NoPoint,
    Waits,
    /// It is here, and is not to be held back any more.
    Opens,
    /// It is not this worker's any more.
    Leaves,
    /// Nobody takes points of it, as it seems from here.
    NobodyKeepsIt,
}

/// Whether the machine is this worker's, and is to run.
fn is_here(machine: Option<&Machine>, here: &NodeName) -> bool {
    machine.is_some_and(|one| one.on.as_ref() == Some(here) && one.wanted != Phase::Stopped)
}

/// `point`: the one that is waited for, if any is, as the cluster has it, if it does.
fn next(is_here: bool, is_held: bool, point: Option<Option<&Point>>, last: Duration) -> Next {
    match point {
        _ if !is_here => Next::Leaves,
        _ if !is_held => Next::Opens,
        Some(Some(point)) if point.ready => Next::Goes,
        Some(Some(point)) if point.failed => Next::NoPoint,
        Some(None) => Next::NoPoint,
        _ if last > NO_POINT => Next::NobodyKeepsIt,
        _ => Next::Waits,
    }
}

impl Unseen {
    /// It runs here again.
    pub(super) fn runs(&self, id: &MachineId) {
        lock(&self.0).ended.remove(id);
    }

    /// Whether the machine is not to be started here: its run `has_ended` unseen,
    /// and nobody has heard of it what its last point does not know.
    /// Started from its disks it would be another machine, and say so to all that are
    /// connected to it.
    pub(super) fn is_left<C: Cluster>(
        &self,
        cluster: &Arc<C>,
        id: &MachineId,
        has_ended: bool,
    ) -> bool {
        let mut held = lock(&self.0);
        if !cluster.is_held_back(id) {
            held.ended.remove(id);
            return false;
        }
        // It stays known once the time is over: else that would begin again.
        has_ended
            && (held.ended.entry(id.clone()))
                .or_insert_with(Instant::now)
                .elapsed()
                < KEEPER_WITHIN
    }

    /// What is to be kept beside `point`, whose machine is shown `seen`. That is twelve megabytes
    /// of the release, the same each time, and somebody waits for the point: one point of the
    /// machine has them, which stays ([`Cluster::stays`]), and the others have their name.
    /// Whoever goes on from one of these and has another release finds them there.
    pub(super) fn beside<C: Cluster>(
        &self,
        cluster: &Arc<C>,
        point: &PointId,
        seen: Option<SeenFile>,
    ) -> Option<SeenFile> {
        let seen = seen?;
        let agreed = cluster.agreed();
        let Some(of) = agreed.points.get(point).map(|point| point.of.clone()) else {
            return Some(seen);
        };
        let mut held = lock(&self.0);
        if cluster.stays(point) {
            held.shown.insert(of, (point.clone(), seen.assets.clone()));
            return Some(seen);
        }
        let is_there = held.shown.get(&of).is_some_and(|(first, assets)| {
            *assets == seen.assets && agreed.points.get(first).is_some_and(|first| first.ready)
        });
        if !is_there {
            held.shown.remove(&of);
        }
        (!is_there).then_some(seen)
    }

    /// From now on nobody hears anything of the machine that no point has, if it is one of
    /// those: before it starts here, and at each pass.
    pub(super) async fn begins<C: Cluster>(
        &self,
        cluster: &Arc<C>,
        here: NodeName,
        id: &MachineId,
        machine: &Machine,
    ) {
        let nets = machine.shape.nets.iter();
        let addresses: Vec<Ipv4Addr> = nets.filter_map(|net| net.address.parse().ok()).collect();
        self.gives_way(cluster, &here, id, &addresses).await;
        if !cluster.is_held_back(id) {
            lock(&self.0).opened.remove(id);
            self.sweeps(cluster, &here).await;
            return;
        }
        let goes_by = |held: &Held| held.machines.contains_key(id) || held.opened.contains(id);
        if goes_by(&lock(&self.0)) {
            return;
        }
        let (held, of) = (Arc::clone(&self.0), id.clone());
        let begun = tokio::task::spawn_blocking(move || {
            let mut held = lock(&held);
            held.queues.begins(&of.0, &addresses)?;
            let queue = Queue {
                point: None,
                last: Instant::now(),
            };
            Ok::<_, virtax_network::Error>(held.machines.insert(of, queue).is_none())
        });
        match begun.await {
            Ok(Ok(is_new)) => {
                waiting::over(id, Source::HeldBack);
                if is_new {
                    tracing::info!(%id, "what the machine sends waits for its points from now on");
                    let (held, cluster) = (Arc::clone(&self.0), Arc::clone(cluster));
                    tokio::spawn(follows(held, cluster, here, id.clone()));
                }
            }
            Ok(Err(error)) => {
                let why = format!("what it sends does not wait for its points: {error}");
                if waiting::reason(id, Source::HeldBack).as_ref() != Some(&why) {
                    tracing::warn!(%id, "{why}");
                }
                waiting::says(id, Source::HeldBack, why);
            }
            Err(error) => tracing::warn!(%id, "what the machine sends is not held back: {error}"),
        }
    }

    /// Once in this worker's life: the queues of the one before it go, if no machine here is
    /// held back. One that is makes them anew itself, and nothing of it may go out before.
    async fn sweeps<C: Cluster>(&self, cluster: &Arc<C>, here: &NodeName) {
        {
            let mut held = lock(&self.0);
            // The vmm of one that went on elsewhere may run here for a moment yet.
            let began = *held.began.get_or_insert_with(Instant::now);
            if held.is_swept || began.elapsed() < LEAVES_WITHIN {
                return;
            }
        }
        let state = cluster.state();
        let is_one_held = |(id, machine)| is_here(Some(machine), here) && cluster.is_held_back(id);
        if state.machines.iter().any(is_one_held) {
            return;
        }
        let held = Arc::clone(&self.0);
        let swept = tokio::task::spawn_blocking(move || {
            let mut held = lock(&held);
            held.queues.sweeps();
            held.is_swept = true;
        });
        if let Err(error) = swept.await {
            tracing::warn!("the queues of the worker before this one stay: {error}");
        }
    }

    /// A machine that is gone from here leaves its queue for a while, and its address to the
    /// next one. What that one sends would come into the queue of the one before it, which no
    /// point opens any more: so that queue goes now, with what is in it.
    async fn gives_way<C: Cluster>(
        &self,
        cluster: &Arc<C>,
        here: &NodeName,
        id: &MachineId,
        addresses: &[Ipv4Addr],
    ) {
        let mut before = lock(&self.0).queues.in_the_way(&id.0, addresses);
        if before.is_empty() {
            return;
        }
        let state = cluster.state();
        before.retain(|one| !is_here(state.machines.get(&MachineId(one.clone())), here));
        let held = Arc::clone(&self.0);
        let gone = tokio::task::spawn_blocking(move || {
            let mut held = lock(&held);
            for one in before {
                held.queues.ends(&one, false);
                held.machines.remove(&MachineId(one));
            }
        });
        if let Err(error) = gone.await {
            tracing::warn!(%id, "the queue of the machine before it is in its way: {error}");
        }
    }

    /// A save of the machine is about to be taken: a mark goes into what it sends.
    pub(super) async fn marks_a_save(&self, id: &MachineId) -> anyhow::Result<()> {
        let mut held = lock(&self.0);
        held.queues.marks(&id.0)?;
        if let Some(queue) = held.machines.get_mut(id) {
            (queue.point, queue.last) = (None, Instant::now());
        }
        Ok(())
    }

    /// Whoever follows the machine has the save: what came before the mark goes.
    pub(super) async fn lets_go(&self, id: &MachineId) -> anyhow::Result<()> {
        lock(&self.0).queues.goes(&id.0)?;
        Ok(())
    }

    /// A point of the machine is about to be taken, and what it sends waits for saves.
    pub(super) fn is_followed(&self, id: &MachineId) {
        if let Some(queue) = lock(&self.0).machines.get_mut(id) {
            queue.last = Instant::now();
        }
    }

    /// A point of the machine is about to be taken: whoever takes it keeps the machine.
    pub(super) fn is_kept(&self, id: &MachineId) {
        lock(&self.0).opened.remove(id);
    }

    /// A point of the machine is about to be taken: a mark goes into what it sends, and what
    /// came before goes once the point is ready.
    pub(super) async fn marks(&self, id: &MachineId, point: &PointId) {
        let (held, of, point) = (Arc::clone(&self.0), id.clone(), point.clone());
        if !lock(&held).machines.contains_key(id) {
            return;
        }
        let marked = tokio::task::spawn_blocking(move || {
            let mut held = lock(&held);
            // One that waits still, as its point came to nothing, is this one's: what came before
            // it came before this point too.
            held.queues.marks(&of.0)?;
            if let Some(queue) = held.machines.get_mut(&of) {
                (queue.point, queue.last) = (Some(point), Instant::now());
            }
            Ok::<_, virtax_network::Error>(())
        });
        if let Ok(Err(error)) = marked.await {
            tracing::warn!(%id, "what the machine sent waits for the point after this one: {error}");
        }
    }
}

/// Sees to one machine for as long as it is held back here.
async fn follows<C: Cluster>(
    held: Arc<Mutex<Held>>,
    cluster: Arc<C>,
    here: NodeName,
    id: MachineId,
) {
    let (mut leaves, mut is_cut_off) = (None::<Instant>, false);
    loop {
        tokio::time::sleep(LOOKS).await;
        let Some(queue) = lock(&held).machines.get(&id).cloned() else {
            return;
        };
        let looks = || {
            let state = cluster.state();
            let is_here = is_here(state.machines.get(&id), &here);
            // As the cluster has agreed it, and not as this worker has just reported it: whoever has
            // the machine go on knows no more than that. Were it let go by a report that is
            // lost with this worker, a client would have heard what the last point has not.
            let agreed = cluster.agreed();
            let point = queue.point.as_ref().map(|point| agreed.points.get(point));
            next(
                is_here,
                cluster.is_held_back(&id),
                point,
                queue.last.elapsed(),
            )
        };
        let mut does = looks();
        if does != Next::Leaves {
            leaves = None;
        }
        if does == Next::NobodyKeepsIt {
            // What this worker has seen may be old: whoever leads the cluster knows.
            if !cluster.is_sure().await {
                if !std::mem::replace(&mut is_cut_off, true) {
                    tracing::warn!(%id, "no point of the machine is taken, and nobody says that it is still this worker's: what it sends waits");
                }
                tokio::time::sleep(LOOKS * 50).await;
                continue;
            }
            does = looks();
        }
        is_cut_off = false;
        let ends = match does {
            Next::Waits => continue,
            Next::Goes | Next::NoPoint => None,
            Next::Opens => Some(true),
            Next::NobodyKeepsIt => {
                tracing::warn!(
                    %id,
                    "no point of the machine was taken for {} s: what it sends goes out at once, and connections end if this worker dies",
                    NO_POINT.as_secs()
                );
                Some(true)
            }
            Next::Leaves if leaves.get_or_insert_with(Instant::now).elapsed() < LEAVES_WITHIN => {
                continue;
            }
            Next::Leaves => Some(false),
        };
        let (of_all, of) = (Arc::clone(&held), id.clone());
        let done = tokio::task::spawn_blocking(move || {
            let mut held = lock(&of_all);
            if let Some(goes) = ends {
                held.queues.ends(&of.0, goes);
                held.machines.remove(&of);
                if does == Next::NobodyKeepsIt {
                    held.opened.insert(of);
                }
                return;
            }
            // Another point may have been taken since it was looked: the mark is that one's then.
            let Some(waits) = held.machines.get_mut(&of) else {
                return;
            };
            if waits.point != queue.point {
                return;
            }
            waits.point = None;
            if does == Next::Goes
                && let Err(error) = held.queues.goes(&of.0)
            {
                tracing::warn!(id = %of, "what the machine sent waits for the next point: {error}");
            }
        });
        if done.await.is_err() || ends.is_some() {
            tracing::info!(%id, "what the machine sends waits for no point any more");
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SOON: Duration = Duration::from_secs(1);

    #[test]
    fn it_opens_with_the_label_gone_and_drops_what_waits_once_it_is_elsewhere() {
        assert_eq!(next(true, false, None, SOON), Next::Opens);
        assert_eq!(next(false, false, None, SOON), Next::Leaves);
        assert_eq!(next(false, true, Some(None), SOON), Next::Leaves);
    }

    #[test]
    fn a_point_that_was_removed_leaves_its_mark_to_the_next() {
        assert_eq!(next(true, true, Some(None), SOON), Next::NoPoint);
        assert_eq!(next(true, true, None, SOON), Next::Waits);
    }

    #[test]
    fn with_no_point_for_a_minute_it_is_asked_whether_it_is_this_workers_still() {
        let long = NO_POINT + SOON;
        assert_eq!(next(true, true, None, long), Next::NobodyKeepsIt);
        assert_eq!(next(false, true, None, long), Next::Leaves);
    }
}
