//! A machine that goes on without its home: `vx machine keep`.
//!
//! What a machine borrows of other workers may be lost with nothing. Its home may not: the
//! cluster leaves what was there assigned to it until somebody brings the server back. But a
//! point of a machine is all of it at one instant, on however many workers it is, and lies in
//! the pool, which outlives the server. So this takes points of it, one after another, and once
//! the cluster says that its home is dead, the machine goes on from the last of them where there
//! is room: with the same kernel and the same programs in the middle of what they did. Its public
//! ports and hosts are then sent to where it is, under the addresses that they had.
//!
//! What was done since that point is done again. What was sent to the world since is not taken
//! back, and connections end: they have to be made once more. So it is for what computes.
//!
//! With `--hold` nothing has to be taken back, and connections live: what the machine sends to
//! other servers waits at its home until one other worker has on its disk what the machine was at then
//! (`worker/bin/src/work/mirror.rs`), so nobody has heard what is known at its home only. It goes
//! on at that worker, under the address that it had, and whoever was connected to it says once
//! more what was not answered. What the home sends out by its own address, to somebody outside the
//! cluster, does not wait there: with `--outside` it leaves by that other worker, and waits too.
//!
//! With `--rehearse` a home is taken for dead that is not, and all of it is done once. It is what
//! happens as well if a home is only cut off for a moment, so it costs the machine no more than that.
//!
//! Nothing is kept here: whoever is told to keep the machine finds its points in the cluster. The
//! machine that was is told to stop before the other one begins, so that its server, once it is
//! back, does not run it again.

use std::collections::BTreeSet;
use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime};

use clap::Args;
use virtax::{
    Block, Class, Client, CreateFromPoint, Device, DiskId, Health, Host, HostTarget, Machine,
    MachineId, Member, Net, Node, NodeName, Phase, PointId, PointState, PublicPort, Target, Worker,
};

use crate::Ran;
use crate::completion::{self, Thing};
use crate::cx::Cx;
use crate::failure::Failure;
use crate::inside::INTERRUPTED;
use crate::json::Json;
use crate::making::filtered;
use crate::out::{Out, Status, View};
use crate::words::Filter;

/// How a point that was taken for this is told from others of the machine.
const NAME: &str = "kept";
/// The name is for people. By this label it is known, and removed once it is old: whoever takes
/// points of the same machine may call one as they like.
const MARK: &str = "kept-point";
/// On the one point of a machine that is held back which has all beside it that the machine is
/// shown of its release. The others have only the name of that, and somebody waits for each of
/// them, so this one stays (`virtax_cluster::rules::SHOWS_ALL`).
const FIRST: &str = "kept-first";
/// Which of its points it is. The clocks of two control nodes may differ by more than lies between two
/// points, and the one that says when a point was made may be another from one to the next.
const NUMBER: &str = "kept-number";
/// On a machine that went on: which one it was before.
const FROM: &str = "kept-from";
/// On a machine that is to go on, before anything is done to it: the home that died. Whoever keeps it may
/// end in the middle, and be started again: the machine is told to stop by then, and has to be told from one
/// that somebody stopped.
const GOES: &str = "kept-lost-home";
/// On a machine that is held back: the worker that follows it, save by save. What was answered
/// since its last point is there and nowhere else, so that is where it goes on
/// (`virtax_cluster::rules::FOLLOWED_BY`).
pub(crate) const AT: &str = "kept-at";
/// How often a point of it is taken then, unless it is said: saves come in between, and a point
/// is where the ones after it begin.
const BETWEEN: Duration = Duration::from_secs(2);
/// On a machine whose worker is to hold back what it sends until another server has what the
/// machine was at then.
const HELD: &str = "kept-held";
/// On one whose connections to the world leave by the worker that follows it
/// (`virtax_cluster::rules::LEAVES_BY_IT`).
const OUTSIDE: &str = "kept-outside";
/// What the worker of a machine that is held back says once its run has ended there, as when its
/// server was reset or its vmm was killed (`worker/bin/src/work/unseen.rs`): it does not start it
/// again from its disks.
const ENDED: &str = "its run ended, and it goes on from its last point";
/// And by these that nothing of what it sends waits there (`worker/bin/src/work/unseen.rs`).
const HEARD: &str = "what it sends does not wait";
/// How often it is asked whether the home is there. The cluster itself says so only once it has
/// heard nothing of it for `dead_after`.
const LOOKS: Duration = Duration::from_millis(500);
/// How soon what the cluster could not do is asked for again: there may be no leader yet, if a
/// control node was on that server too, or no worker with room.
const AGAIN: Duration = Duration::from_secs(1);
const AGAIN_FIRST: Duration = Duration::from_millis(25);
const IN_THE_WAY: Duration = Duration::from_secs(60);
/// How long a home may say nothing before a machine that is held back goes on elsewhere, and how
/// often it is knocked at. It does no harm to take one that is slow for gone: what the machine
/// does there is heard by nobody.
const SILENT: Duration = Duration::from_millis(100);
const KNOCKS: Duration = Duration::from_millis(20);
/// For how long points come one after another once another worker is to follow the machine: what
/// it sends waits for them until that one does.
const HURRIES: Duration = Duration::from_secs(6);
/// How long a machine is kept before its home is taken for dead to try it: points come one after another
/// for [`HURRIES`], and saves after them.
const REHEARSES: Duration = Duration::from_secs(10);
/// Where a worker listens for the others (`virtax_cluster::ports::WORKERS`).
const WORKERS: u16 = 7403;
/// So many points are left: the last one, and the one before it until the next is ready.
const LEFT: usize = 2;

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
}

fn seconds(said: &str) -> Result<f64, String> {
    match said.parse::<f64>() {
        Ok(seconds) if (0.0..=86_400.0).contains(&seconds) => Ok(seconds),
        _ => Err("a number of seconds, from 0 to 86400".into()),
    }
}

/// A point that was taken for this, as far as the choice of one goes.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Taken {
    id: PointId,
    /// One that says none is older than all that do.
    number: u64,
    made: Option<SystemTime>,
    /// It stays as long as the others need what is beside it ([`FIRST`]).
    stays: bool,
}

/// The newest of them.
fn newest(points: &[Taken]) -> Option<&Taken> {
    points.iter().max_by_key(|point| (point.number, point.made))
}

/// Those that no machine will go on from any more: all but the newest ones, and the newest of
/// those that stay.
fn spare(mut points: Vec<Taken>) -> Vec<PointId> {
    points.sort_by_key(|point| std::cmp::Reverse((point.number, point.made)));
    let stays = points
        .iter()
        .find(|point| point.stays)
        .map(|point| point.id.clone());
    points.drain(..LEFT.min(points.len()));
    let old = points.into_iter().map(|point| point.id);
    old.filter(|id| Some(id) != stays.as_ref()).collect()
}

/// A home that is gone, with the machine as it was there.
struct Gone {
    machine: Machine,
    home: NodeName,
    since: Instant,
}

/// Whether asking once more may help: what was wrong with the question stays wrong.
fn passes(failure: &virtax::Error) -> bool {
    matches!(
        failure.class(),
        None | Some(Class::Unavailable | Class::Exhausted | Class::Conflict)
    )
}

/// Asks until it is done, and says once why it is not. What is in the way of it for so long
/// ([`IN_THE_WAY`]) will not go by itself; no room and no leader may.
async fn until_done<T, F>(out: Out, what: &str, mut ask: impl FnMut() -> F) -> Result<T, Failure>
where
    F: Future<Output = Result<T, virtax::Error>>,
{
    let (mut said, began, mut again) = (String::new(), Instant::now(), AGAIN_FIRST);
    loop {
        match ask().await {
            Ok(done) => return Ok(done),
            Err(failure)
                if failure.class() == Some(Class::Conflict) && began.elapsed() > IN_THE_WAY =>
            {
                return Err(failure.into());
            }
            Err(failure) if passes(&failure) => {
                let why = failure.to_string();
                if why != said {
                    out.status(Status::Doing, &format!("{what}, still: {why}"));
                    said = why;
                }
                // Most of what is in the way is gone in a moment, and somebody waits for an answer.
                tokio::time::sleep(again).await;
                again = AGAIN.min(again * 2);
            }
            Err(failure) => return Err(failure.into()),
        }
    }
}

/// Which home answered last, and when.
type Heard = (NodeName, Instant);

struct Keeper {
    client: Client,
    out: Out,
    every: Duration,
    hold: bool,
    outside: bool,
    /// When its home is taken for dead though it is not, from the moment that the machine is kept.
    rehearse: Option<Duration>,
    once: bool,
    /// The machine that is kept now: another one each time that it went on.
    now: Mutex<MachineId>,
}

/// What found a machine from outside: it is written down before the machine is removed, as the
/// cluster forgets it with it.
struct Ways {
    ports: Vec<PublicPort>,
    hosts: Vec<Host>,
}

/// The points of the machine that it could go on from now.
async fn ready(client: &Client, machine: &MachineId) -> Result<Vec<Taken>, virtax::Error> {
    let points = client.points().list().of(machine.clone()).await?;
    Ok(points
        .into_iter()
        .filter(|point| {
            point.labels.contains_key(MARK)
                && point.doubtful.is_none()
                && matches!(point.state, PointState::Ready)
        })
        .map(|point| Taken {
            stays: point.labels.contains_key(FIRST),
            number: number(&point.labels),
            id: point.id,
            made: point.made,
        })
        .collect())
}

fn number(labels: &std::collections::BTreeMap<String, String>) -> u64 {
    let said = labels.get(NUMBER);
    said.and_then(|number| number.parse().ok()).unwrap_or(0)
}

/// The number of the machine's next point: after all there are, those too that are not ready yet.
async fn next_number(client: &Client, machine: &MachineId) -> Result<u64, virtax::Error> {
    let points = client.points().list().of(machine.clone()).await?;
    let last = points.iter().map(|point| number(&point.labels)).max();
    Ok(last.unwrap_or(0) + 1)
}

/// Whether the machine has a point that has beside it what its points all need ([`FIRST`]).
async fn has_first(client: &Client, machine: &MachineId) -> Result<bool, virtax::Error> {
    let points = client.points().list().of(machine.clone()).await?;
    Ok(points
        .iter()
        .any(|point| point.labels.contains_key(FIRST) && matches!(point.state, PointState::Ready)))
}

/// Removes those that no machine will go on from. Their layers go once nothing needs them. One
/// that cannot go now does the next time.
async fn tidies_up(client: Client, machine: MachineId) {
    for old in spare(ready(&client, &machine).await.unwrap_or_default()) {
        let _ = client.point(old).remove().await;
    }
}

/// Whether a worker answers at its address within [`SILENT`].
async fn answers(at: &str) -> bool {
    let at = at
        .parse::<SocketAddr>()
        .map(|at| at.ip())
        .or_else(|_| at.parse::<IpAddr>());
    let Ok(at) = at else { return true };
    let knock = tokio::net::TcpStream::connect((at, WORKERS));
    matches!(tokio::time::timeout(SILENT, knock).await, Ok(Ok(_)))
}

impl Keeper {
    /// Takes one point after another, for ever. One that cannot be taken now, as while the
    /// machine moves, is left out.
    async fn takes(&self, machine: &MachineId) -> Failure {
        let (mut said, mut tidies) = (String::new(), None::<tokio::task::JoinHandle<()>>);
        // Whoever kept it before may have left one.
        let mut has_first =
            !self.hold || has_first(&self.client, machine).await.unwrap_or_default();
        // Whoever follows it has begun by then: it writes its journal once.
        let mut hurries = Instant::now() + HURRIES;
        let mut number = None;
        loop {
            let began = Instant::now();
            let taken = self.take(machine, !has_first, &mut hurries, &mut number);
            match taken.await {
                Ok(is_ready) => {
                    said.clear();
                    has_first |= is_ready;
                    // Nobody waits for the old ones to go.
                    if tidies
                        .as_ref()
                        .is_none_or(tokio::task::JoinHandle::is_finished)
                    {
                        tidies = Some(tokio::spawn(tidies_up(
                            self.client.clone(),
                            machine.clone(),
                        )));
                    }
                }
                Err(failure) if passes(&failure) => {
                    let why = failure.to_string();
                    if why != said {
                        self.out
                            .status(Status::Doing, &format!("No point was taken: {why}"));
                        said = why;
                    }
                }
                Err(failure) => return failure.into(),
            }
            let rests = match Instant::now() < hurries {
                true => Duration::ZERO,
                false => self.every.saturating_sub(began.elapsed()),
            };
            // While it is held back somebody waits for the next one.
            tokio::time::sleep(if self.hold && said.is_empty() {
                rests
            } else {
                rests.max(AGAIN)
            })
            .await;
        }
    }

    /// The first point of a machine has all of its memory and takes as long as that. So it is taken
    /// before anything that the machine sends waits, and it is none to go on from: what was sent
    /// after it is not in it. Those after it have only what changed.
    async fn takes_first(&self, machine: &MachineId) -> Result<(), virtax::Error> {
        let handle = self.client.machine(machine.clone());
        let now = handle.get().await?;
        if now.phase != Phase::Running
            || now.labels.contains_key(HELD)
            || has_first(&self.client, machine).await?
        {
            return Ok(());
        }
        let first = handle.capture().name(NAME).label(FIRST, "yes").await?;
        self.client.point(first.id).ready().await.map(drop)
    }

    /// Takes one, and waits until it is ready.
    async fn take(
        &self,
        machine: &MachineId,
        is_first: bool,
        hurries: &mut Instant,
        number: &mut Option<u64>,
    ) -> Result<bool, virtax::Error> {
        let handle = self.client.machine(machine.clone());
        let now = handle.get().await?;
        if now.phase != Phase::Running {
            return Ok(false);
        }
        if self.hold && self.waits_for_points(&now).await? {
            *hurries = Instant::now() + HURRIES;
        }
        let this = match *number {
            Some(number) => number,
            None => next_number(&self.client, machine).await?,
        };
        // Also if nobody says whether it was taken: a number that is left out does no harm.
        *number = Some(this + 1);
        let point = handle.capture().name(NAME).label(MARK, "yes");
        let mut point = point.label(NUMBER, this.to_string());
        if is_first {
            point = point.label(FIRST, "yes");
        }
        let point = self.client.point(point.await?.id).ready().await?;
        Ok(matches!(point.state, PointState::Ready))
    }

    /// Has another worker follow the machine: the first that lends to it, as that has its memory
    /// too, or whichever has most room. It stays the same one for as long as that lives: what
    /// was answered may be there alone. Whether what it sends waits for points for now: that one
    /// has to begin, or there is none.
    async fn waits_for_points(&self, machine: &Machine) -> Result<bool, virtax::Error> {
        let Some(home) = machine.on.clone() else {
            return Ok(false);
        };
        let others = self.others(machine, &home).await?;
        let by = machine.labels.get(AT);
        if let Some((_, at)) = others
            .iter()
            .find(|(name, _)| by == Some(&name.to_string()))
        {
            return Ok(!answers(at).await);
        }
        // The cluster takes one that died a moment ago for alive still, and it may be the very home
        // that this machine had before.
        let mut to = None;
        for (name, at) in &others {
            if answers(at).await {
                to = Some(name);
                break;
            }
        }
        let Some(to) = to else {
            return Ok(true);
        };
        let mut update = self.client.machine(machine.id.clone()).update();
        for (key, value) in machine.labels.iter().filter(|(key, _)| *key != AT) {
            update = update.label(key, value);
        }
        update.label(AT, to.as_str()).await.map(|_| true)
    }

    /// Waits until the machine is to go on elsewhere: the cluster says that its home is dead, or,
    /// if nobody hears what it does there, that home says nothing any more.
    async fn dies(&self, machine: &MachineId) -> Result<Gone, Failure> {
        let mut heard: Option<Heard> = None;
        let began = Instant::now();
        loop {
            match self.home_of(machine).await {
                Ok(Some((gone, worker))) => {
                    // As with a home that is only cut off: what the machine does there from now on is heard by nobody.
                    if self.rehearse.is_some_and(|after| began.elapsed() > after)
                        && gone.machine.labels.contains_key(AT)
                        && newest(&ready(&self.client, machine).await?).is_some()
                    {
                        return Ok(gone);
                    }
                    let is_told = gone.machine.labels.contains_key(GOES);
                    let has_ended = self.hold
                        && (gone.machine.waiting.as_deref()).is_some_and(|why| why.contains(ENDED));
                    if is_told || has_ended || worker.health == Health::Dead {
                        return Ok(gone);
                    }
                    // What it says is heard where its worker cannot hold it back, and then a home
                    // that is only silent is not to be left: the cluster has to be sure.
                    let waits = |why: &str| !why.contains(HEARD);
                    let waits = gone.machine.waiting.as_deref().is_none_or(waits);
                    if self.hold
                        && waits
                        && self.is_silent(&gone.home, &worker.at, &mut heard).await
                    {
                        return Ok(gone);
                    }
                }
                Ok(None) => heard = None,
                // The cluster may have no leader for a moment, if that was there too. Or it is this
                // one that nobody reaches, and the knocks say so.
                Err(failure) if passes(&failure) => {}
                Err(failure) => return Err(failure.into()),
            }
            tokio::time::sleep(if self.hold { KNOCKS } else { LOOKS }).await;
        }
    }

    /// Whether `home`, which was heard before, has not been for [`SILENT`]. It may be alive all the same:
    /// what the machine does there is heard by nobody, so it does no harm if it goes on elsewhere
    /// too soon. Without that only the cluster can say so. While it says nothing it is knocked at
    /// again and again, and the cluster is asked nothing meanwhile.
    async fn is_silent(&self, home: &NodeName, at: &str, heard: &mut Option<Heard>) -> bool {
        let at = at
            .parse::<SocketAddr>()
            .map(|at| at.ip())
            .or_else(|_| at.parse::<IpAddr>());
        let Ok(at) = at else { return false };
        loop {
            let began = Instant::now();
            let knock = tokio::net::TcpStream::connect((at, WORKERS));
            let answers = match tokio::time::timeout(KNOCKS, knock).await {
                Ok(Ok(_)) => true,
                // Its kernel says that nobody listens: a worker that is being replaced.
                Ok(Err(error)) => error.kind() == std::io::ErrorKind::ConnectionRefused,
                Err(_) => false,
            };
            if answers {
                *heard = Some((home.clone(), Instant::now()));
                return false;
            }
            match heard {
                Some((known, last)) if known == home && last.elapsed() > SILENT => return true,
                Some((known, _)) if known == home => {
                    tokio::time::sleep(KNOCKS.saturating_sub(began.elapsed())).await;
                }
                _ => return false,
            }
        }
    }

    /// Whether the machine's home is dead, as the cluster says.
    async fn is_dead(&self, machine: &MachineId) -> Result<bool, virtax::Error> {
        Ok((self.home_of(machine).await?).is_some_and(|(_, worker)| worker.health == Health::Dead))
    }

    /// The machine with its home, as if that were gone; none while it has none, or is not to run.
    async fn home_of(
        &self,
        machine: &MachineId,
    ) -> Result<Option<(Gone, Box<Worker>)>, virtax::Error> {
        let machine = self.client.machine(machine.clone()).get().await?;
        let told = machine
            .labels
            .get(GOES)
            .map(|home| NodeName::from(home.as_str()));
        // One that somebody stopped is not to run again by this.
        if told.is_none() && !matches!(machine.wanted, Phase::Running | Phase::Paused) {
            return Ok(None);
        }
        let Some(home) = told.or_else(|| machine.on.clone()) else {
            return Ok(None);
        };
        let Node::Member(Member::Worker(worker)) = self.client.node(home.clone()).get().await?
        else {
            return Ok(None);
        };
        let since = Instant::now();
        let gone = Gone {
            machine,
            home,
            since,
        };
        Ok(Some((gone, worker)))
    }

    /// The one that goes on from it already, if whoever kept it before got so far.
    async fn begun(&self, was: &MachineId) -> Result<Option<Machine>, virtax::Error> {
        let all = self
            .client
            .machines()
            .list()
            .label(FROM, was.as_str())
            .await?;
        Ok(all.into_iter().next())
    }

    /// The machine from its newest point, on whichever worker has room; none if there is no such
    /// point: it is its home's then, as ever.
    async fn goes_on(&self, gone: &Gone) -> Result<Option<(Machine, Taken)>, Failure> {
        let (was, out) = (&gone.machine, self.out);
        // Somebody waits for an answer: what does not need another is asked for beside it.
        let (points, begun, ways) = tokio::join!(
            until_done(out, "Its points are looked for", || ready(
                &self.client,
                &was.id
            )),
            until_done(out, "Whether it goes on already", || self.begun(&was.id)),
            self.ways(was),
        );
        let (begun, ways) = (begun?, ways?);
        let Some(mut point) = newest(&points?).cloned() else {
            return Ok(None);
        };
        let is_told = until_done(out, "It is written down that it goes on", || {
            let mut update = self
                .client
                .machine(was.id.clone())
                .update()
                .label(GOES, gone.home.as_str());
            for (key, value) in was.labels.iter().filter(|(key, _)| *key != GOES) {
                update = update.label(key, value);
            }
            async { update.await }
        });
        // From here on its server does not run it, should it come back.
        let stops = until_done(out, "The machine that was is told to stop", || {
            let stop = self.client.machine(was.id.clone()).stop().force();
            async { stop.await }
        });
        let copies = async {
            match begun {
                Some(_) => Ok(Vec::new()),
                None => self.copies(&point).await,
            }
        };
        let (is_told, stops, copies) = tokio::join!(is_told, stops, copies);
        is_told?;
        stops?;
        let mut copies = copies?;
        let machine = match begun {
            Some(machine) => machine,
            None => {
                if self.hold {
                    // Its address is free once it is gone. Its disks stay, and its points.
                    until_done(out, "The machine that was is removed", || {
                        let was = self.client.machine(was.id.clone());
                        async move {
                            match was.remove().await {
                                // The answer to the ask before was lost, and it was done.
                                Err(failure) if failure.class() == Some(Class::Missing) => Ok(()),
                                done => done.map(drop),
                            }
                        }
                    })
                    .await?;
                    // That home may live, and only be slow to answer: another point may have got ready
                    // since these were looked for, and let something out. None does after this.
                    let points = until_done(out, "Its points are looked for", || {
                        ready(&self.client, &was.id)
                    })
                    .await?;
                    if let Some(newer) = newest(&points).filter(|newer| newer.id != point.id) {
                        point = newer.clone();
                        copies = self.copies(&point).await?;
                    }
                }
                self.begins(gone, &point, copies).await?
            }
        };
        let lends = async {
            if let Some(cpus) = was.lend.filter(|cpus| *cpus > 0) {
                // It goes on without them, if nobody has any to lend.
                let _ = self.client.machine(machine.id.clone()).lend(cpus).await;
            }
        };
        let starts = until_done(out, "It starts", || {
            let machine = self.client.machine(machine.id.clone());
            async move { machine.until(Phase::Running).await }
        });
        let ((), machine) = tokio::join!(lends, starts);
        let machine = machine?;
        if let Err(failure) = self.sends_there(was, &machine, ways).await {
            // It runs, and is kept: what finds it from outside is for whoever reads this.
            out.problem(&failure);
        }
        Ok(Some((machine, point)))
    }

    /// Copies of the disks that the point has, by their names in the machine.
    async fn copies(&self, point: &Taken) -> Result<Vec<(String, DiskId)>, Failure> {
        let out = self.out;
        let held = until_done(out, "Its point is read", || {
            let point = self.client.point(point.id.clone());
            async move { point.get().await }
        })
        .await?;
        let mut disks = Vec::new();
        for disk in &held.disks {
            let copy = until_done(out, "Its disks are copied", || {
                let disk = self.client.disk(disk.disk.clone());
                async move { disk.copy().wait().await }
            })
            .await?;
            disks.push((disk.name.clone(), copy.id));
        }
        Ok(disks)
    }

    /// A new machine from the point, with these copies of its disks, like the one that was.
    async fn begins(
        &self,
        gone: &Gone,
        point: &Taken,
        disks: Vec<(String, DiskId)>,
    ) -> Result<Machine, Failure> {
        let (was, out) = (&gone.machine, self.out);
        let boot = disks
            .iter()
            .find_map(|(name, disk)| (name == "boot").then(|| disk.clone()))
            .ok_or_else(|| Failure::invalid("the point has no boot disk"))?;
        let is_asked = std::sync::atomic::AtomicBool::new(false);
        until_done(out, "It is placed", || async {
            // The answer to the ask before may have been lost, and the machine be there.
            if is_asked.swap(true, std::sync::atomic::Ordering::Relaxed)
                && let Some(machine) = self.begun(&was.id).await?
            {
                return Ok(machine);
            }
            if !self.hold {
                return self.like(was, point, &boot, &disks).await;
            }
            if let Some(at) = was.labels.get(AT).filter(|at| **at != gone.home.as_str()) {
                let on = NodeName::from(at.as_str());
                return self.like(was, point, &boot, &disks).on(on).await;
            }
            // The cluster may take the one that is gone for alive still.
            let mut refused = None;
            for (on, _) in self.others(was, &gone.home).await? {
                match self.like(was, point, &boot, &disks).on(on).await {
                    Err(failure) if failure.class() == Some(Class::Exhausted) => {
                        refused = Some(failure);
                    }
                    done => return done,
                }
            }
            match refused {
                Some(failure) => Err(failure),
                None => self.like(was, point, &boot, &disks).await,
            }
        })
        .await
    }

    /// The workers that may take the machine that `was`, in the place of `home`. Those that lend
    /// to it are asked first: the first of them has its memory already
    /// (`worker/bin/src/work/ahead.rs`). Then those with the most memory left.
    async fn others(
        &self,
        was: &Machine,
        home: &NodeName,
    ) -> Result<Vec<(NodeName, String)>, virtax::Error> {
        let nodes = self.client.nodes().await?;
        let mut others: Vec<_> = nodes
            .members
            .into_iter()
            .filter_map(|member| match member {
                Member::Worker(worker) => Some(worker),
                _ => None,
            })
            .filter(|worker| worker.name != *home && worker.health != Health::Dead)
            .collect();
        others.sort_by_key(|worker| {
            let bytes = |of: Option<virtax::Bytes>| of.map_or(0, u64::from);
            let left = bytes(worker.memory_total).saturating_sub(bytes(worker.memory_in_use));
            let lends = was.lent.iter().position(|lent| lent.by == worker.name);
            (lends.unwrap_or(usize::MAX), std::cmp::Reverse(left))
        });
        Ok(others
            .into_iter()
            .map(|worker| (worker.name, worker.at))
            .collect())
    }

    /// What to ask for: a machine from the point, like the one that was.
    fn like(
        &self,
        was: &Machine,
        point: &Taken,
        boot: &DiskId,
        disks: &[(String, DiskId)],
    ) -> CreateFromPoint {
        let mut new = self
            .client
            .machines()
            .create_from_point(point.id.clone(), boot.clone())
            .name(was.name.clone())
            .label(FROM, was.id.as_str());
        for (key, value) in was
            .labels
            .iter()
            .filter(|(key, _)| ![FROM, GOES, AT].contains(&key.as_str()))
            // Nobody takes points of it after this: nothing is to wait for one.
            .filter(|(key, _)| !(self.once && [HELD, OUTSIDE].contains(&key.as_str())))
        {
            new = new.label(key, value);
        }
        for tag in &was.tags {
            new = new.tag(tag);
        }
        for device in &was.shape.devices {
            match device {
                Device::Net(net) => {
                    let same = Net::new(&net.name, net.network.clone());
                    // Whoever is connected to it knows it by its address.
                    let address = net.address.as_ref().filter(|_| self.hold);
                    new = new.net(match address {
                        Some(address) => same.address(address.clone()),
                        None => same,
                    });
                }
                Device::Block(block) => {
                    let copy = disks.iter().find(|(name, _)| *name == block.name);
                    if let Some((name, disk)) = copy.filter(|(name, _)| name != "boot") {
                        let mut block_ = Block::new(name, disk.clone());
                        block_.mount_at.clone_from(&block.mount_at);
                        new = new.block(block_);
                    }
                }
            }
        }
        new
    }

    async fn ways(&self, was: &Machine) -> Result<Ways, Failure> {
        let (client, out) = (&self.client, self.out);
        let ports = until_done(out, "Its ports are looked for", || {
            let list = client.ports().list().machine(was.id.clone());
            async { list.await }
        })
        .await?;
        let hosts = until_done(out, "Its hosts are looked for", || {
            let list = client.hosts().list().machine(was.id.clone());
            async { list.await }
        })
        .await?;
        Ok(Ways { ports, hosts })
    }

    /// Has its worker hold back what the machine sends, or not any more.
    async fn holds(&self, machine: MachineId, hold: bool) -> Result<(), virtax::Error> {
        let handle = self.client.machine(machine);
        let labels = handle.get().await?.labels;
        let outside = hold && self.outside;
        if labels.contains_key(HELD) == hold && labels.contains_key(OUTSIDE) == outside {
            return Ok(());
        }
        let mut update = handle.update();
        for (key, value) in labels
            .iter()
            .filter(|(key, _)| ![HELD, OUTSIDE].contains(&key.as_str()))
        {
            update = update.label(key, value);
        }
        if hold {
            update = update.label(HELD, "yes");
        }
        if outside {
            update = update.label(OUTSIDE, "yes");
        }
        update.await.map(drop)
    }

    /// Whatever found the machine from outside finds it where it is now: its ports, its hosts, and
    /// the names it has for others on its networks.
    async fn sends_there(&self, was: &Machine, now: &Machine, ways: Ways) -> Result<(), Failure> {
        let (client, out) = (&self.client, self.out);
        for device in &was.shape.devices {
            if let Device::Net(net) = device
                && !net.names.is_empty()
            {
                until_done(out, "Its names go over", || async {
                    if !self.hold {
                        let none: [String; 0] = [];
                        client
                            .machine(was.id.clone())
                            .names(&net.name, none)
                            .await?;
                    }
                    client
                        .machine(now.id.clone())
                        .names(&net.name, net.names.clone())
                        .await
                })
                .await?;
            }
        }
        for port in ways.ports {
            if let Some(to) = port.to {
                let to = Target::new(now.id.clone(), to.net, to.port);
                until_done(out, "A port is sent there", || async {
                    client.port(port.id.clone()).point(Some(to.clone())).await
                })
                .await?;
            }
        }
        for host in ways.hosts {
            if let Some(to) = host.to {
                let to = HostTarget::new(now.id.clone(), to.port);
                until_done(out, "A host is sent there", || async {
                    client.host(host.id.clone()).point(to.clone()).await
                })
                .await?;
            }
        }
        Ok(())
    }

    /// Says that it went on: one line, or one object with `--json`.
    fn says(&self, gone: &Gone, now: &Machine, point: &Taken) {
        let after = gone.since.elapsed().as_secs_f64();
        let back = point
            .made
            .and_then(|made| SystemTime::now().duration_since(made).ok())
            .map_or(0.0, |since| since.as_secs_f64());
        let on = now.on.as_ref().map_or("a worker", NodeName::as_str);
        let (why, so) = match self.rehearse {
            Some(_) => ("was taken for dead to try it, and lost nothing", "that"),
            None => ("is dead", "the cluster said so"),
        };
        let text = format!(
            "Its home {} {why}. The machine {} went on as {} on {on}, {after:.1} s after {so}, from the point {}, taken {back:.1} s ago.",
            gone.home, gone.machine.id, now.id, point.id
        );
        self.out.item(
            Json::from(serde_json::json!({
                "was": gone.machine.id.as_str(), "home": gone.home.as_str(), "now": now.id.as_str(), "on": on,
                "point": point.id.as_str(), "point_age_s": back, "went_on_after_s": after,
            })),
            View::Text(text),
        );
    }

    fn is_now(&self) -> MachineId {
        self.now
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Nobody takes points of it any more: what it sends goes out again.
    async fn lets_go(&self, out: Out) {
        if self.hold
            && let Err(failure) = self.holds(self.is_now(), false).await
        {
            out.problem(&failure.into());
        }
    }

    async fn keeps(&self, machine: MachineId, once: bool) -> Result<u8, Failure> {
        let mut machine = machine;
        if self.hold
            && let Err(failure) = self.takes_first(&machine).await
        {
            self.out
                .status(Status::Doing, &format!("No point was taken: {failure}"));
        }
        until_done(
            self.out,
            "Its worker is told whether to hold it back",
            || self.holds(machine.clone(), self.hold),
        )
        .await?;
        loop {
            self.now
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clone_from(&machine);
            let gone = tokio::select! {
                gone = self.dies(&machine) => gone?,
                failure = self.takes(&machine) => return Err(failure),
            };
            match self.goes_on(&gone).await? {
                Some((now, point)) => {
                    self.says(&gone, &now, &point);
                    if once {
                        return Ok(0);
                    }
                    machine = now.id;
                }
                None => {
                    self.out.status(
                        Status::Doing,
                        &format!("Its home {} is dead, and no point of it is ready: it runs again once that is back", gone.home),
                    );
                    while self.is_dead(&machine).await.unwrap_or(false) {
                        tokio::time::sleep(LOOKS).await;
                    }
                }
            }
        }
    }
}

impl Keep {
    fn keeper(&self, client: Client, out: Out, machine: MachineId) -> Keeper {
        Keeper {
            client,
            out,
            every: Duration::from_secs_f64(self.every()),
            hold: self.hold,
            outside: self.outside,
            rehearse: self.rehearse.then_some(REHEARSES),
            once: self.once || self.rehearse,
            now: Mutex::new(machine),
        }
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
        let keeper = self.keeper(client, cx.out, machine.id.clone());
        self.says(cx.out, &machine.id);
        tokio::select! {
            ended = keeper.keeps(machine.id, self.once || self.rehearse) => ended,
            _ = tokio::signal::ctrl_c() => {
                keeper.lets_go(cx.out).await;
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
                    let Ok((keeper, ended)): Result<(Arc<Keeper>, Ran), _> = ended else {
                        continue;
                    };
                    kept.retain(|one| !Arc::ptr_eq(one, &keeper));
                    if let Err(failure) = ended {
                        out.problem(&failure);
                    }
                }
                let asked = filtered!(client.machines().list(), &self.which).await;
                let machines = match asked {
                    Ok(machines) => machines,
                    Err(failure) if passes(&failure) => Vec::new(),
                    Err(failure) => return Err(failure.into()),
                };
                let seen: Vec<Seen> = machines.into_iter().map(Seen::from).collect();
                let now = kept.iter().map(|one| one.is_now()).collect();
                for machine in new_ones(&seen, &now) {
                    let keeper = Arc::new(self.keeper(client.clone(), out, machine.clone()));
                    self.says(out, &machine);
                    kept.push(Arc::clone(&keeper));
                    let once = self.once;
                    work.spawn(async move {
                        let ended = keeper.keeps(machine, once).await;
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
                    keeper.lets_go(out).await;
                }
                Ok(INTERRUPTED)
            }
        }
    }
}

/// What whoever keeps many has to know of one.
struct Seen {
    id: MachineId,
    runs: bool,
    /// The one that it was before.
    was: Option<String>,
    /// Its home died, and it was told to stop for that.
    goes: bool,
}

impl From<Machine> for Seen {
    fn from(mut machine: Machine) -> Self {
        Self {
            id: machine.id,
            runs: matches!(machine.wanted, Phase::Running | Phase::Paused),
            was: machine.labels.remove(FROM),
            goes: machine.labels.contains_key(GOES),
        }
    }
}

/// Those that nobody keeps here yet, and never both a machine and the one that it became: without
/// `--hold` the one that was stays, and says for ever that its home died.
fn new_ones(all: &[Seen], kept: &BTreeSet<MachineId>) -> Vec<MachineId> {
    let was = |one: &Seen, other: &Seen| one.was.as_deref() == Some(other.id.as_str());
    let is_new = |one: &&Seen| {
        let is_kept = kept.contains(&one.id)
            || kept
                .iter()
                .any(|kept| one.was.as_deref() == Some(kept.as_str()));
        // Whoever was at it may have ended in the middle: it is taken up where that was left.
        let goes_on = match all.iter().find(|next| was(next, one)) {
            Some(next) => one.goes && !next.runs && !next.goes && !kept.contains(&next.id),
            None => one.runs || one.goes,
        };
        let is_half_made = !one.runs && all.iter().any(|before| was(one, before));
        !is_kept && goes_on && !is_half_made
    };
    let new = all.iter().filter(is_new);
    new.map(|one| one.id.clone()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn taken(id: &str, seconds: Option<u64>) -> Taken {
        Taken {
            id: id.parse().expect("an id"),
            number: 0,
            made: seconds.map(|seconds| SystemTime::UNIX_EPOCH + Duration::from_secs(seconds)),
            stays: false,
        }
    }

    #[test]
    fn it_goes_on_from_the_newest_point_in_whatever_order_they_are_said() {
        let points = [
            taken("b", Some(2)),
            taken("c", Some(3)),
            taken("a", Some(1)),
        ];
        assert_eq!(newest(&points).map(|point| point.id.as_str()), Some("c"));
        assert_eq!(newest(&[]), None);
        assert_eq!(
            newest(&[taken("no-time", None), taken("a", Some(1))]).map(|point| point.id.as_str()),
            Some("a"),
            "one that says no time is the oldest"
        );
    }

    #[test]
    fn of_a_machine_and_the_one_that_it_became_one_is_kept() {
        let id = |id: &str| -> MachineId { id.parse().expect("an id") };
        let seen = |name: &str, runs, was: Option<&str>, goes| Seen {
            id: id(name),
            runs,
            was: was.map(str::to_owned),
            goes,
        };
        let new = |all: &[Seen], kept: &[&str]| {
            let kept = kept.iter().map(|one| id(one)).collect();
            let new = new_ones(all, &kept).into_iter();
            new.map(|one| one.as_str().to_owned()).collect::<Vec<_>>()
        };
        let (runs, stopped) = (seen("a", true, None, false), seen("b", false, None, false));
        assert_eq!(new(&[runs, stopped], &[]), ["a"]);
        // It went on, and the one that was is there still.
        let both = [
            seen("a", false, None, true),
            seen("b", true, Some("a"), false),
        ];
        assert_eq!(new(&both, &["b"]), [""; 0]);
        assert_eq!(new(&both, &["a"]), [""; 0], "it is being done just now");
        assert_eq!(new(&both, &[]), ["b"], "whoever keeps them began again");
        // Whoever was at it ended before the other one ran, or before it was made.
        let half = [
            seen("a", false, None, true),
            seen("b", false, Some("a"), false),
        ];
        assert_eq!(new(&half, &[]), ["a"]);
        assert_eq!(new(&half[..1], &[]), ["a"]);
        assert_eq!(new(&half, &["a"]), [""; 0]);
        // It went on twice, and both that were are there.
        let twice = [
            seen("a", false, None, true),
            seen("b", false, Some("a"), true),
            seen("c", true, Some("b"), false),
        ];
        assert_eq!(new(&twice, &[]), ["c"]);
        // The one that was has been removed since.
        assert_eq!(new(&both[1..], &[]), ["b"]);
    }

    #[test]
    fn the_one_that_has_what_the_others_need_stays_and_an_older_one_such_does_not() {
        let stays = |id, seconds| Taken {
            stays: true,
            ..taken(id, Some(seconds))
        };
        let points = || {
            vec![
                taken("d", Some(4)),
                taken("c", Some(3)),
                taken("b", Some(2)),
            ]
        };
        let gone = |more: Vec<Taken>| {
            let all = points().into_iter().chain(more).collect();
            let spare = spare(all).into_iter();
            spare.map(|id| id.as_str().to_owned()).collect::<Vec<_>>()
        };
        assert_eq!(gone(vec![stays("a", 1)]), ["b"]);
        assert_eq!(gone(vec![stays("a", 1), stays("0", 0)]), ["b", "0"]);
    }

    #[test]
    fn the_last_point_is_the_last_that_was_taken_whatever_the_clocks_say() {
        let one = |id, number, seconds| Taken {
            number,
            ..taken(id, Some(seconds))
        };
        // Another control node, whose clock is nine seconds behind, made the last two.
        let points = vec![
            one("a", 1, 100),
            one("b", 2, 102),
            one("c", 3, 95),
            one("d", 4, 97),
        ];
        assert_eq!(newest(&points).map(|point| point.id.as_str()), Some("d"));
        let gone: Vec<_> = spare(points)
            .iter()
            .map(|id| id.as_str().to_owned())
            .collect();
        assert_eq!(gone, ["b", "a"]);
    }

    #[test]
    fn the_last_point_and_the_one_before_it_stay() {
        let points = vec![
            taken("d", Some(4)),
            taken("a", Some(1)),
            taken("c", Some(3)),
            taken("b", Some(2)),
        ];
        let gone: Vec<_> = spare(points)
            .iter()
            .map(|id| id.as_str().to_owned())
            .collect();
        assert_eq!(gone, ["b", "a"]);
        assert!(spare(vec![taken("a", Some(1)), taken("b", Some(2))]).is_empty());
        assert!(spare(Vec::new()).is_empty());
    }
}
