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
//! machine would never be heard again: then its frames go as those of any other, and that is said.

use std::collections::BTreeMap;
use std::net::Ipv4Addr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use virtax_network::HeldBack;

use super::{Cluster, lock};
use crate::names::{MachineId, NodeName, PointId};
use crate::state::{Machine, Phase};

/// The label of a machine that is so.
pub(crate) const LABEL: &str = "kept-held";
/// How often it is looked whether a point can be gone on from: all that waits, waits for this
/// as well.
const LOOKS: Duration = Duration::from_millis(10);
/// With no new point for so long nobody keeps the machine any more.
const NO_POINT: Duration = Duration::from_secs(60);

#[derive(Debug, Default)]
struct Held {
    queues: HeldBack,
    /// By machine, the point that has what came before the mark, until that has gone; and when
    /// the last one was taken.
    points: BTreeMap<MachineId, (Option<PointId>, Instant)>,
}

#[derive(Debug, Default)]
pub(crate) struct Unseen(Arc<Mutex<Held>>);

/// What is to be done about a machine whose frames are held back.
#[derive(Debug, PartialEq, Eq)]
enum Next {
    /// The point that is waited for has what came before the mark.
    Goes,
    /// The point will never be one: the mark is the next one's.
    NoPoint,
    Waits,
    /// It is not here, or not to be held back any more.
    Ends,
    /// Nobody takes points of it.
    NobodyKeepsIt,
}

fn next(
    is_held: bool,
    waits_for: Option<Option<&crate::state::Point>>,
    since_the_last: Duration,
) -> Next {
    match waits_for {
        _ if !is_held => Next::Ends,
        Some(Some(point)) if point.ready => Next::Goes,
        Some(Some(point)) if point.failed => Next::NoPoint,
        Some(None) => Next::NoPoint,
        _ if since_the_last > NO_POINT => Next::NobodyKeepsIt,
        _ => Next::Waits,
    }
}

impl Unseen {
    /// A point of the machine is about to be taken: a mark goes into what it sends, and what
    /// came before goes once the point is ready. From its first point on it is held back.
    pub(super) async fn marks<C: Cluster>(
        &self,
        cluster: &Arc<C>,
        here: NodeName,
        id: &MachineId,
        machine: &Machine,
        point: &PointId,
    ) {
        if !cluster.is_held_back(id) {
            return;
        }
        let nets = machine.shape.nets.iter();
        let addresses: Vec<Ipv4Addr> = nets.filter_map(|net| net.address.parse().ok()).collect();
        let (held, of, point) = (Arc::clone(&self.0), id.clone(), point.clone());
        let marked = tokio::task::spawn_blocking(move || {
            let mut held = lock(&held);
            held.queues.begins(&of.0, &addresses)?;
            // One that waits still, as its point came to nothing, is this one's: what came before
            // it came before this point too.
            held.queues.marks(&of.0)?;
            let before = held.points.insert(of, (Some(point), Instant::now()));
            Ok::<_, virtax_network::Error>(before.is_none())
        });
        match marked.await {
            Ok(Ok(false)) => {}
            Ok(Ok(true)) => {
                tracing::info!(%id, "what the machine sends waits for its points from now on");
                let (held, cluster) = (Arc::clone(&self.0), Arc::clone(cluster));
                tokio::spawn(follows(held, cluster, here, id.clone()));
            }
            Ok(Err(error)) => {
                tracing::warn!(%id, "what the machine sends does not wait for its points: {error}");
            }
            Err(error) => tracing::warn!(%id, "what the machine sends is not marked: {error}"),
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
    loop {
        tokio::time::sleep(LOOKS).await;
        let Some((point, last)) = lock(&held).points.get(&id).cloned() else {
            return;
        };
        let state = cluster.state();
        let is_held = cluster.is_held_back(&id)
            && (state.machines.get(&id)).is_some_and(|machine| {
                machine.on.as_ref() == Some(&here) && machine.wanted == Phase::Running
            });
        let found = point.as_ref().map(|point| state.points.get(point));
        let does = next(is_held, found, last.elapsed());
        if does == Next::Waits {
            continue;
        }
        if does == Next::NobodyKeepsIt {
            tracing::warn!(
                %id,
                "no point of the machine was taken for {} s: what it sends goes out at once, and is taken back if this worker dies",
                NO_POINT.as_secs()
            );
        }
        let (held, of) = (Arc::clone(&held), id.clone());
        let ends = matches!(does, Next::Ends | Next::NobodyKeepsIt);
        let done = tokio::task::spawn_blocking(move || {
            let mut held = lock(&held);
            if ends {
                held.queues.ends(&of.0);
                held.points.remove(&of);
                return;
            }
            if let Some(waits) = held.points.get_mut(&of)
                // Another point may have been taken since it was looked: the mark is that one's.
                && waits.0 == point
            {
                waits.0 = None;
                if does == Next::Goes
                    && let Err(error) = held.queues.goes(&of.0)
                {
                    tracing::warn!(id = %of, "what the machine sent waits still: {error}");
                }
            }
        });
        if done.await.is_err() || ends {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_ends_with_the_label_and_opens_when_nobody_takes_points() {
        let soon = Duration::from_secs(1);
        assert_eq!(next(false, None, soon), Next::Ends);
        assert_eq!(next(true, None, soon), Next::Waits);
        assert_eq!(next(true, Some(None), soon), Next::NoPoint, "it was removed");
        assert_eq!(next(true, None, NO_POINT + soon), Next::NobodyKeepsIt);
    }
}
