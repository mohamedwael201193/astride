//! `vx machine keep`: keeps a machine for as long as the command runs, or has the cluster keep it. What
//! that is, is in `virtax_keeper`.

use std::sync::Arc;
use std::time::{Duration, Instant};

use clap::Args;
use virtax::{Class as Refused, Client, Machine, MachineId, NodeName};
use virtax_keeper::{
    AT, BETWEEN, BY_CLUSTER, HELD, Hears, How, Keeper, LOOKS, OUTSIDE, REHEARSES, Seen, Stopped,
    WentOn, new_ones,
};

use crate::Ran;
use crate::completion::{self, Thing};
use crate::cx::Cx;
use crate::failure::{Class, Failure};
use crate::inside::INTERRUPTED;
use crate::json::Json;
use crate::making::filtered;
use crate::out::{Out, Status, View};
use crate::words::Filter;

/// How long the cluster may take until it keeps a machine that it was told to keep.
const TAKES_UP: Duration = Duration::from_secs(60);

#[derive(Args)]
pub struct Keep {
    #[arg(
        help = "the machine; or none, and --label, --tag or --name say which are kept, those made later too",
        add = completion::thing(Thing::Machine),
        required_unless_present_any = ["label", "tag", "name"],
        conflicts_with_all = ["label", "tag", "name"]
    )]
    pub machine: Option<String>,
    #[command(flatten)]
    pub which: Filter,
    #[arg(
        long,
        value_name = "SECONDS",
        value_parser = seconds,
        help = "how often a point of it is taken, 0 for one after another: so much is done again at the most, and what a point takes to be ready. 15 unless given, and 2 with --hold, where another server has every change in between"
    )]
    pub every: Option<f64>,
    #[arg(
        long,
        help = "end once it went on, rather than keep the machine that it is then"
    )]
    pub once: bool,
    #[arg(
        long,
        help = "hold back what it sends to other servers until one of them has written down what the machine was at then: connections live through the loss of its home, and each answer waits some milliseconds for that"
    )]
    pub hold: bool,
    #[arg(
        long,
        requires = "hold",
        help = "have the connections that it opens to the world from now on leave by the server that follows it: they live through the loss of its home too, and end if that other server is lost"
    )]
    pub outside: bool,
    #[arg(
        long,
        requires = "hold",
        conflicts_with_all = ["label", "tag", "name"],
        help = "try it: once another server follows the machine, take its home for dead, have the machine go on there, and end. The home loses nothing. Do not run it beside another that keeps the same machine"
    )]
    pub rehearse: bool,
    #[arg(
        long,
        requires = "hold",
        conflicts_with_all = ["label", "tag", "name", "every", "once", "rehearse"],
        help = "have the cluster itself keep it, and end: the control node that leads is its keeper from then on, and the next one that leads after it. Nothing has to run for it anywhere else"
    )]
    pub by_cluster: bool,
    #[arg(
        long,
        conflicts_with_all = ["label", "tag", "name", "every", "once", "rehearse", "hold", "outside", "by_cluster"],
        help = "have the cluster keep it no more"
    )]
    pub let_go: bool,
}

fn seconds(said: &str) -> Result<f64, String> {
    match said.parse::<f64>() {
        Ok(seconds) if (0.0..=86_400.0).contains(&seconds) => Ok(seconds),
        _ => Err("a number of seconds, from 0 to 86400".into()),
    }
}

impl From<Stopped> for Failure {
    fn from(why: Stopped) -> Self {
        match why {
            Stopped::Refused(why) => why.into(),
            Stopped::NoBootDisk => Self::invalid(Stopped::NoBootDisk.to_string()),
        }
    }
}

/// What the keeper does, as vx says it.
struct Says(Out);

impl Hears for Says {
    fn doing(&self, what: &str) {
        self.0.status(Status::Doing, what);
    }

    fn failed(&self, why: Stopped) {
        self.0.problem(&why.into());
    }

    /// One line, or one object with `--json`.
    fn went_on(&self, went: &WentOn) {
        let (after, back) = (went.after.as_secs_f64(), went.point_age.as_secs_f64());
        let on = went.on.as_ref().map_or("a worker", NodeName::as_str);
        let (why, so) = match went.is_rehearsed {
            true => ("was taken for dead to try it, and lost nothing", "that"),
            false => ("is dead", "the cluster said so"),
        };
        let text = format!(
            "Its home {} {why}. The machine {} went on as {} on {on}, {after:.1} s after {so}, from the point {}, taken {back:.1} s ago.",
            went.home, went.was, went.now, went.point
        );
        self.0.item(
            Json::from(serde_json::json!({
                "was": went.was.as_str(), "home": went.home.as_str(), "now": went.now.as_str(), "on": on,
                "point": went.point.as_str(), "point_age_s": back, "went_on_after_s": after,
            })),
            View::Text(text),
        );
    }
}

/// Whether asking once more may help.
fn passes(failure: &virtax::Error) -> bool {
    matches!(
        failure.class(),
        None | Some(Refused::Unavailable | Refused::Exhausted | Refused::Conflict)
    )
}

/// The labels of a machine that the cluster is told to keep as `said` says, or not to keep any more. What
/// it sends is not held back any more then either: the control node that leads may be another one by now than the
/// one that kept it, and knows nothing of that.
fn labels<'a>(
    now: impl Iterator<Item = (&'a String, &'a String)>,
    said: Option<&str>,
) -> Vec<(String, String)> {
    let is_over =
        |key: &str| key == BY_CLUSTER || (said.is_none() && [HELD, OUTSIDE].contains(&key));
    let stay = now.filter(|(key, _)| !is_over(key));
    let stay = stay.map(|(key, value)| (key.clone(), value.clone()));
    stay.chain(said.map(|said| (BY_CLUSTER.to_owned(), said.to_owned())))
        .collect()
}

/// Tells the cluster to keep the machine as `said` says, or not to keep it any more. The control node that leads may be another one
/// in the middle of that, so it is asked again for a while: it does no harm to say it twice.
async fn tells(
    client: &Client,
    machine: &MachineId,
    said: Option<&str>,
) -> Result<(), virtax::Error> {
    let began = Instant::now();
    loop {
        let told = async {
            let handle = client.machine(machine.clone());
            let now = handle.get().await?;
            let mut update = handle.update();
            for (key, value) in labels(now.labels.iter(), said) {
                update = update.label(key, value);
            }
            update.await.map(drop)
        };
        match told.await {
            Err(failure) if passes(&failure) && began.elapsed() < TAKES_UP => {
                tokio::time::sleep(LOOKS).await;
            }
            told => return told,
        }
    }
}

/// Has the cluster keep it, and waits until another server follows the machine.
async fn hands_over(client: &Client, out: Out, machine: &Machine, outside: bool) -> Ran {
    tells(client, &machine.id, Some(How::said(outside))).await?;
    out.status(
        Status::Doing,
        &format!("The cluster is told to keep machine {}", machine.id),
    );
    let began = Instant::now();
    while began.elapsed() < TAKES_UP {
        let now = match client.machine(machine.id.clone()).get().await {
            Err(failure) if passes(&failure) => {
                tokio::time::sleep(LOOKS).await;
                continue;
            }
            now => now?,
        };
        if let Some(by) = now.labels.get(AT) {
            out.item(
                Json::from(serde_json::json!({ "machine": now.id.as_str(), "kept_by": "the cluster", "followed_by": by })),
                View::Text(format!(
                    "The cluster keeps machine {}. Server {by} follows it, and it goes on there if its home dies.",
                    now.id
                )),
            );
            return Ok(0);
        }
        tokio::time::sleep(LOOKS).await;
    }
    Err(Failure::unavailable(format!(
        "no server follows the machine after {} s. The cluster goes on trying: see whether another worker has room for the machine, and whether every control node runs this build",
        TAKES_UP.as_secs()
    )))
}

impl Keep {
    fn keeper(&self, client: Client, out: Out, machine: MachineId) -> Keeper {
        let how = How {
            every: Duration::from_secs_f64(self.every()),
            hold: self.hold,
            outside: self.outside,
            rehearse: self.rehearse.then_some(REHEARSES),
            once: self.once || self.rehearse,
        };
        Keeper::new(client, Arc::new(Says(out)), how, machine)
    }

    fn every(&self) -> f64 {
        self.every.unwrap_or(match self.hold {
            true => BETWEEN.as_secs_f64(),
            false => 15.0,
        })
    }

    /// What is said of a machine as it begins to be kept.
    fn says(&self, out: Out, machine: &MachineId) {
        let every = match self.every() {
            0.0 => "after another".to_owned(),
            every => format!("every {every} s"),
        };
        let holds = match self.hold {
            true => "; what it sends waits until another server has what it was at",
            false => "",
        };
        out.status(
            Status::Doing,
            &format!("Keeping machine {machine}: a point of it {every}, and it goes on from the last one if its home dies{holds}"),
        );
    }

    pub async fn run(self, cx: &mut Cx) -> Ran {
        // All servers may be lost at once, the cluster's own record with them: it goes on once that is back.
        virtax_client::hurries();
        let client = cx.client().await?.clone();
        let Some(machine) = self.machine.clone() else {
            return self.keeps_all(client, cx.out).await;
        };
        let machine = client.machine(machine).get().await?;
        if self.let_go {
            tells(&client, &machine.id, None).await?;
            cx.out.status(
                Status::Done,
                &format!("The cluster keeps machine {} no more", machine.id),
            );
            return Ok(0);
        }
        if self.by_cluster {
            return hands_over(&client, cx.out, &machine, self.outside).await;
        }
        // Two that keep the same machine would make two of it.
        if machine.labels.contains_key(BY_CLUSTER) {
            return Err(Failure::new(
                Class::Conflict,
                format!(
                    "the cluster keeps machine {0} already; `vx machine keep {0} --let-go` ends that",
                    machine.id
                ),
            ));
        }
        let keeper = self.keeper(client, cx.out, machine.id.clone());
        self.says(cx.out, &machine.id);
        tokio::select! {
            ended = keeper.keeps() => ended.map(|()| 0).map_err(Failure::from),
            _ = tokio::signal::ctrl_c() => {
                keeper.lets_go().await;
                Ok(INTERRUPTED)
            }
        }
    }

    /// Keeps every machine that is meant, and looks for new ones: for a service that runs beside
    /// the cluster. One that cannot be kept any more, as it was removed, is let go.
    async fn keeps_all(self, client: Client, out: Out) -> Ran {
        let mut kept: Vec<Arc<Keeper>> = Vec::new();
        let mut work = tokio::task::JoinSet::new();
        let ended = async {
            loop {
                while let Some(ended) = work.try_join_next() {
                    let Ok((keeper, ended)): Result<(Arc<Keeper>, Result<(), Stopped>), _> = ended
                    else {
                        continue;
                    };
                    kept.retain(|one| !Arc::ptr_eq(one, &keeper));
                    if let Err(failure) = ended {
                        out.problem(&failure.into());
                    }
                }
                let asked = filtered!(client.machines().list(), &self.which).await;
                let machines = match asked {
                    Ok(machines) => machines,
                    Err(failure) if passes(&failure) => Vec::new(),
                    Err(failure) => return Err(failure.into()),
                };
                let seen: Vec<Seen> = machines
                    .into_iter()
                    .filter(|machine| !machine.labels.contains_key(BY_CLUSTER))
                    .map(Seen::from)
                    .collect();
                let now = kept.iter().map(|one| one.is_now()).collect();
                for machine in new_ones(&seen, &now) {
                    let keeper = Arc::new(self.keeper(client.clone(), out, machine.clone()));
                    self.says(out, &machine);
                    kept.push(Arc::clone(&keeper));
                    work.spawn(async move {
                        let ended = keeper.keeps().await;
                        (keeper, ended)
                    });
                }
                tokio::time::sleep(LOOKS * 4).await;
            }
        };
        tokio::select! {
            ended = ended => ended,
            _ = tokio::signal::ctrl_c() => {
                for keeper in &kept {
                    keeper.lets_go().await;
                }
                Ok(INTERRUPTED)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_machine_that_is_let_go_is_held_back_no_more_and_has_its_own_labels_still() {
        let has = |keys: &[&str]| -> std::collections::BTreeMap<String, String> {
            let all = keys.iter().map(|key| ((*key).to_owned(), "yes".to_owned()));
            all.collect()
        };
        let keys = |now: &[&str], said| -> Vec<String> {
            let labels = labels(has(now).iter(), said);
            labels.into_iter().map(|(key, _)| key).collect()
        };
        assert_eq!(keys(&["app", BY_CLUSTER, HELD, OUTSIDE], None), ["app"]);
        assert_eq!(keys(&["app"], Some("hold")), ["app", BY_CLUSTER]);
        let again = keys(&["app", BY_CLUSTER, HELD], Some("hold"));
        assert_eq!(
            again,
            ["app", HELD, BY_CLUSTER],
            "it is held back all the while"
        );
    }
}
