//! Keeps the machines that the cluster itself is told to keep (`virtax_keeper::BY_CLUSTER`, which
//! `vx machine keep --hold --by-cluster` sets).
//!
//! The control node that leads is their keeper, so there is one as long as there is a cluster, and
//! never two: whoever does not lead lets go of them without a word, and what it still asks for is
//! agreed by nobody. It writes nothing down here. All that the next keeper has to know is in the
//! cluster, and a machine that was in the middle of going on is taken up where that was left.
//!
//! It asks this very node, over its own API, as `vx machine keep` would from anywhere, with a key
//! that only this node knows ([`OwnKey`]).

use std::collections::{BTreeMap, BTreeSet};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::sync::Arc;
use std::time::Duration;

use tokio::task::JoinHandle;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;
use virtax::{Api as At, ApiKey, Client, MachineId};
use virtax_cluster::state::{Machines, State};
use virtax_keeper::{BY_CLUSTER, FROM, GOES, Hears, How, Keeper, Seen, Stopped, WentOn, new_ones};
use virtax_machine::proto::Phase;

use crate::api::Api;
use crate::gate::OwnKey;

const EVERY: Duration = Duration::from_millis(250);

/// How long a machine that could not be kept is left before it is tried again.
const RESTS: Duration = Duration::from_secs(5);

/// What the keeper of a machine does goes into this node's log.
struct Logs(MachineId);

impl Hears for Logs {
    fn doing(&self, what: &str) {
        tracing::info!(machine = self.0.as_str(), "{what}");
    }

    fn failed(&self, why: Stopped) {
        tracing::warn!(machine = self.0.as_str(), "{why}");
    }

    fn went_on(&self, went: &WentOn) {
        tracing::info!(
            was = went.was.as_str(),
            now = went.now.as_str(),
            home = went.home.as_str(),
            on = went.on.as_ref().map(virtax::NodeName::as_str),
            point = went.point.as_str(),
            after_ms = u64::try_from(went.after.as_millis()).unwrap_or(u64::MAX),
            "the home of a kept machine is dead, and the machine went on"
        );
    }
}

/// Those that the cluster is told to keep, and how.
fn told(state: &State) -> Vec<(Seen, How)> {
    let machines = state.table::<Machines>().in_order();
    machines
        .filter_map(|machine| {
            let how = How::by_cluster(machine.labels.get(BY_CLUSTER)?)?;
            let seen = Seen {
                id: machine.id.parse().ok()?,
                runs: matches!(machine.wanted(), Phase::Running | Phase::Paused),
                was: machine.labels.get(FROM).cloned(),
                goes: machine.labels.contains_key(GOES),
            };
            Some((seen, how))
        })
        .collect()
}

/// A machine that is kept here, by whoever does it.
struct One {
    keeper: Arc<Keeper>,
    how: How,
    work: JoinHandle<Result<(), Stopped>>,
}

/// Whether the one that is kept is to be kept so no longer. One that is not there is going on just now, or was
/// removed, and then its keeper ends by itself. Nor is one left that is told to go on.
fn is_over(now: &MachineId, how: How, told: &[(Seen, How)], state: &State) -> bool {
    match told.iter().find(|(seen, _)| seen.id == *now) {
        Some((seen, wanted)) => !seen.goes && *wanted != how,
        None => state
            .table::<Machines>()
            .get(&String::from(now.as_str()))
            .is_some_and(|machine| !machine.labels.contains_key(GOES)),
    }
}

/// An address at which this node hears itself.
fn here(listen: IpAddr) -> IpAddr {
    match listen {
        IpAddr::V4(at) if at.is_unspecified() => Ipv4Addr::LOCALHOST.into(),
        IpAddr::V6(at) if at.is_unspecified() => Ipv6Addr::LOCALHOST.into(),
        at => at,
    }
}

async fn client(listen: IpAddr, key: &OwnKey) -> anyhow::Result<Client> {
    let at: At = here(listen).to_string().parse()?;
    let key: ApiKey = key.secret().parse()?;
    Ok(Client::connect(&at, key).await?)
}

#[derive(Default)]
struct Kept {
    all: Vec<One>,
    rest: BTreeMap<MachineId, Instant>,
}

impl Kept {
    /// Another node leads, or this one stops: its work is the next one's.
    fn drops_all(&mut self) {
        for one in self.all.drain(..) {
            one.work.abort();
        }
        self.rest.clear();
    }

    /// Leaves those that ended, and lets go of those that are to be kept no more, or in another way.
    async fn lets_go(&mut self, told: &[(Seen, How)], state: &State) {
        for one in std::mem::take(&mut self.all) {
            let now = one.keeper.is_now();
            if one.work.is_finished() {
                if let Ok(Err(why)) = one.work.await {
                    tracing::warn!(machine = now.as_str(), "the machine is not kept: {why}");
                }
                self.rest.insert(now, Instant::now() + RESTS);
            } else if is_over(&now, one.how, told, state) {
                one.work.abort();
                let _ = one.work.await;
                // One that is to be kept in another way is held back all the while.
                if !told.iter().any(|(seen, _)| seen.id == now) {
                    one.keeper.lets_go().await;
                    tracing::info!(machine = now.as_str(), "the machine is kept no more");
                }
            } else {
                self.all.push(one);
            }
        }
    }

    fn begins(&mut self, client: &Client, told: Vec<(Seen, How)>) {
        let hows: BTreeMap<MachineId, How> = told
            .iter()
            .map(|(seen, how)| (seen.id.clone(), *how))
            .collect();
        let seen: Vec<Seen> = told.into_iter().map(|(seen, _)| seen).collect();
        let kept: BTreeSet<MachineId> = self.all.iter().map(|one| one.keeper.is_now()).collect();
        let now = Instant::now();
        self.rest.retain(|_, until| *until > now);
        for machine in new_ones(&seen, &kept) {
            let Some(how) = hows.get(&machine).copied() else {
                continue;
            };
            if self.rest.contains_key(&machine) {
                continue;
            }
            tracing::info!(machine = machine.as_str(), "the cluster keeps the machine");
            let hears = Arc::new(Logs(machine.clone()));
            let keeper = Arc::new(Keeper::new(client.clone(), hears, how, machine));
            let work = tokio::spawn({
                let keeper = Arc::clone(&keeper);
                async move { keeper.keeps().await }
            });
            self.all.push(One { keeper, how, work });
        }
    }
}

/// Keeps them for as long as this node leads.
pub async fn keep(api: Api, listen: IpAddr, key: OwnKey, stop: CancellationToken) {
    let (mut kept, mut by) = (Kept::default(), None::<Client>);
    loop {
        tokio::select! {
            () = stop.cancelled() => {
                kept.drops_all();
                return;
            }
            () = tokio::time::sleep(EVERY) => {}
        }
        if !api.cluster.is_leader() {
            kept.drops_all();
            by = None;
            continue;
        }
        let state = api.state();
        let told = told(&state);
        if told.is_empty() && kept.all.is_empty() {
            continue;
        }
        if by.is_none() {
            match client(listen, &key).await {
                Ok(client) => by = Some(client),
                Err(why) => {
                    tracing::warn!(
                        "no machine is kept, as this node does not reach itself: {why:#}"
                    );
                    continue;
                }
            }
        }
        kept.lets_go(&told, &state).await;
        if let Some(client) = &by {
            kept.begins(client, told);
        }
    }
}

#[cfg(test)]
#[path = "kept_tests.rs"]
mod tests;
