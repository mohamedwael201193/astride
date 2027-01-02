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
//! The cluster does not know which control node and which worker are on one server, as each has an
//! address of its own. But a control node can tell whether an address is its own server's. So the one
//! that leads asks that of itself alone, and offers the lead to the next one, which asks itself the same.

use std::collections::BTreeSet;
use std::time::Duration;

use tokio::time::Instant;
use tokio_util::sync::CancellationToken;
use virtax_cluster::proto::learner;
use virtax_cluster::rules::HELD_BACK;
use virtax_cluster::state::{Machines, Members, State};
use virtax_machine::proto::Phase;

use crate::api::Api;

const EVERY: Duration = Duration::from_secs(1);

/// How long after the lead was offered it is offered again, at first and at last: twice as long
/// each time. Where every control node is beside such a home it is not to go round and round.
const FIRST_PAUSE: Duration = Duration::from_secs(10);
const LAST_PAUSE: Duration = Duration::from_secs(600);

/// The addresses of the workers that are the home of a machine which is kept so.
fn homes(state: &State) -> BTreeSet<&str> {
    let workers: BTreeSet<&str> = state
        .table::<Machines>()
        .in_order()
        .filter(|machine| machine.labels.contains_key(HELD_BACK))
        .filter(|machine| machine.wanted() == Phase::Running)
        .filter_map(|machine| machine.on.as_deref())
        .collect();
    if workers.is_empty() {
        return BTreeSet::new();
    }
    let members = state.table::<Members>().in_order();
    members
        .filter_map(|member| match member.node.as_ref()?.kind.as_ref()? {
            learner::Kind::Worker(worker) if workers.contains(worker.name.as_str()) => {
                Some(worker.at.as_str())
            }
            learner::Kind::Worker(_) | learner::Kind::Ingress(_) => None,
        })
        .collect()
}

/// Whether `at` is an address of this server: only then can something here have it for its own.
async fn is_here(at: &str) -> bool {
    tokio::net::UdpSocket::bind((at, 0)).await.is_ok()
}

/// The one of `others` that the lead is offered to by `own`: the next one by its id, so that it comes
/// by all of them, whoever offers it.
fn next(own: u64, others: &[u64]) -> Option<u64> {
    let after = others.iter().filter(|id| **id > own).min();
    after.or_else(|| others.iter().min()).copied()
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

/// Offers the lead to another control node whenever this one leads and is on the server of such a
/// home.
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
        let state = api.state();
        let mut is_home = false;
        for at in homes(&state) {
            is_home = is_home || is_here(at).await;
        }
        if !is_home {
            continue;
        }
        let Some(to) = next(cluster.own_id(), &cluster.could_lead()) else {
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
