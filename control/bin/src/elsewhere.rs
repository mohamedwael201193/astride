//! Keeps the lead of the cluster away from the home of a machine that is kept with `--hold`.
//!
//! Such a machine goes on at another server some tenths of a second after its home fell silent,
//! and the cluster has to agree to it. If the control node that leads was on that same server,
//! another one has to be chosen first, which takes more than a second of silence. So a control
//! node that leads hands the lead to one that no such machine depends on, while nothing is wrong.
//!
//! Nothing rests on this but time. Who leads, and that there is one of them, is Raft's own matter:
//! the lead is only offered, the other one is chosen as ever, and if it is not, the one
//! that offered it is chosen again.
//!
//! A control node and a worker are taken for one server if the cluster's configuration gives both
//! the same address.

use std::collections::BTreeMap;
use std::time::Duration;

use tokio::time::Instant;
use tokio_util::sync::CancellationToken;
use virtax_cluster::proto::learner;
use virtax_cluster::rules::{FOLLOWED_BY, HELD_BACK};
use virtax_cluster::state::{Machines, Members, State};
use virtax_machine::proto::Phase;

use crate::api::Api;

const EVERY: Duration = Duration::from_secs(1);

/// How long after the lead was offered it is offered again, at first and at last: twice as long
/// each time. One that comes back at once is not to go to and fro.
const FIRST_PAUSE: Duration = Duration::from_secs(10);
const LAST_PAUSE: Duration = Duration::from_secs(600);

/// What a server is to the machines that are kept so: the more it is, the less the lead belongs
/// there.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Is {
    Nothing,
    /// It follows one of them. Its loss is no haste: the home goes on.
    Follower,
    Home,
}

/// What the servers are of which kept machines need anything, by their addresses.
fn needed(state: &State) -> BTreeMap<&str, Is> {
    let mut workers = BTreeMap::new();
    for machine in state.table::<Machines>().in_order() {
        if machine.labels.contains_key(HELD_BACK) && machine.wanted() == Phase::Running {
            let home = machine.on.as_deref().map(|name| (name, Is::Home));
            let follower = machine.labels.get(FOLLOWED_BY);
            let follower = follower.map(|name| (name.as_str(), Is::Follower));
            for (name, is) in home.into_iter().chain(follower) {
                let known = workers.entry(name).or_insert(is);
                *known = is.max(*known);
            }
        }
    }
    if workers.is_empty() {
        return BTreeMap::new();
    }
    state
        .table::<Members>()
        .in_order()
        .filter_map(|member| match member.node.as_ref()?.kind.as_ref()? {
            learner::Kind::Worker(worker) => {
                Some((worker.at.as_str(), *workers.get(worker.name.as_str())?))
            }
            learner::Kind::Ingress(_) => None,
        })
        .collect()
}

/// The one of `others` that is to lead in place of the control node at `own`: the first of those
/// whose server is needed least, and none if that is no better.
fn better<'a>(
    state: &State,
    own: &str,
    others: impl IntoIterator<Item = (u64, &'a str)>,
) -> Option<u64> {
    let needed = needed(state);
    let is = |at: &str| needed.get(at).copied().unwrap_or(Is::Nothing);
    let (least, to) = others
        .into_iter()
        .map(|(id, at)| (is(at), id))
        .min_by_key(|(is, _)| *is)?;
    (least < is(own)).then_some(to)
}

/// When the lead may be offered.
#[derive(Default)]
struct Offers {
    last: Option<(Instant, Duration)>,
}

impl Offers {
    fn may(&self, now: Instant) -> bool {
        self.last.is_none_or(|(at, pause)| now >= at + pause)
    }

    fn made(&mut self, now: Instant) {
        // One that was long ago says nothing of now.
        let pause = match self.last {
            Some((at, pause)) if now < at + 3 * pause => (2 * pause).min(LAST_PAUSE),
            _ => FIRST_PAUSE,
        };
        self.last = Some((now, pause));
    }
}

/// Offers the lead to another control node whenever this one leads and stands on a server that
/// a kept machine needs more.
pub async fn lead(api: Api, stop: CancellationToken) {
    let mut offers = Offers::default();
    loop {
        tokio::select! {
            () = stop.cancelled() => return,
            () = tokio::time::sleep(EVERY) => {}
        }
        let cluster = &api.cluster;
        let now = Instant::now();
        if !cluster.is_leader() || !offers.may(now) {
            continue;
        }
        let Some(own) = cluster
            .controls()
            .iter()
            .find(|control| control.name == *cluster.node().name())
        else {
            continue;
        };
        let others = cluster.could_lead();
        let others = others
            .iter()
            .filter_map(|id| Some((*id, cluster.control_of(*id)?.at.as_str())));
        let Some(to) = better(&api.state(), own.at.as_str(), others) else {
            continue;
        };
        offers.made(now);
        let name = cluster.control_of(to).map(|control| control.name.as_str());
        tracing::info!(
            to = name,
            "the lead is offered to another control node: a machine that is kept with its connections has its home on this server"
        );
        if let Err(error) = cluster.offers_the_lead(to).await {
            tracing::warn!(to = name, "the lead was not offered: {error}");
        }
    }
}

#[cfg(test)]
#[path = "elsewhere_tests.rs"]
mod tests;
