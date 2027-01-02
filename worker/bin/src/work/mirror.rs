//! What changed of a machine that is held back goes to one other worker, save by save, and what it
//! says is let out as soon as that one has it ([`crate::followed`]).
//!
//! A point of it in the pool takes some tenths of a second. To take what it is at takes two
//! milliseconds of these, and only what changed since the last time has to go anywhere. So as soon as the
//! machine has sent something, it is held still for these two milliseconds, where it is, on however many
//! workers: what its vmm says, the pages written since the save before and what its disks
//! got are of one instant. It runs on, that goes to the worker that follows it, and with the
//! word that it is on the disk there, what the machine had sent before goes out.
//!
//! While nothing is sent nothing is saved, so a machine that only computes pays nothing.
//!
//! Points are taken still, now and then: each is where the saves after it begin. If the worker that
//! follows it says nothing for a while, what is sent waits for the points again, and a new
//! row of saves begins with one of them.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{Context as _, bail};
use prost::Message as _;
use tokio::sync::{mpsc, watch};

use super::{
    Cluster, HeldRegion, LayerName, MachineId, NodeName, Order, Processes, Shared, blocking, lock,
};
use crate::followed::rules::{Counts, counts, is_there};
use crate::followed::{Got, Place, Save, differs};
use crate::memory::PagesOut;
use crate::names::{PointId, RegionName, VolumeName};
use crate::state::{Disk, Machine, Phase};
use crate::vmm::Orders;

/// How often it is looked whether the machine has sent something.
const LOOKS: Duration = Duration::from_millis(1);
/// How often it is looked who follows it, and which points are ready.
const LOOKS_ROUND: Duration = Duration::from_millis(100);
/// After a save the machine runs for so many times as long as it was held still, at the least.
const RUNS_FOR: u32 = 1;
/// How long the worker that follows it may take to say that it has a save.
const SAYS_WITHIN: Duration = Duration::from_millis(400);
/// For how long a good instant for a save is looked for.
const SAVES_WITHIN: Duration = Duration::from_millis(400);
/// What a vmm says that is to hold a machine still on several workers and has all of it again, and
/// while it is being brought together (`worker/vmm/src/vm/mod.rs`, `halves/point.rs`).
const TOGETHER: &str = "the machine is on one worker";
const COMES_TOGETHER: &str = "its halves end";
/// How long it may take to write the journal there for the first time.
const BEGINS_WITHIN: Duration = Duration::from_secs(30);
/// How soon it is tried again after it failed.
const AGAIN: Duration = Duration::from_secs(2);
/// How soon after a save that came to nothing: the next point is to find it followed, as what it
/// sends waits for one after that.
const SOON: Duration = Duration::from_millis(100);
/// The most of its memory that one save carries. More goes with a point, and that is seconds: a
/// machine whose lent processors have all come home at once has that much to say.
const PAGES_MOST: u64 = 80 << 20;
/// Room for so many of them is kept for the next save.
const ROOM_KEPT: usize = 24 << 20;
const CHUNK: usize = 1 << 20;
/// The journal of a machine that is gone stays for this long at the least.
const KEPT_QUIET: Duration = Duration::from_secs(600);
const PAGE: usize = 4096;
/// So many pages that were not written since are read and compared at the most.
const IN_VAIN: usize = 1000;
/// How often it is looked for this long after a save: who talks with it may say more at once.
const LOOKS_CLOSELY: Duration = Duration::from_micros(100);
const CLOSELY_FOR: Duration = Duration::from_millis(20);
/// So many threads read the pages, from so many bytes on.
const READERS: usize = 4;
const READ_BY_MORE: usize = 1 << 19;
/// How many pages are known at the most: 128 MiB of them.
const KNOWN_MOST: usize = 1 << 15;
/// After so many saves it is said what they took.
const SAYS_EACH: u64 = 10_000;

/// How long the worker that follows it may take to say that it has a save of so many bytes: it
/// writes them to its disk first, at 64 MB in a second at the least.
fn says_within(bytes: u64) -> Duration {
    SAYS_WITHIN + Duration::from_micros(bytes / 64)
}

#[derive(Default)]
pub(crate) struct Mirrors(Mutex<BTreeMap<MachineId, Arc<Mirror>>>);

/// One machine whose saves go to another worker.
pub(crate) struct Mirror {
    /// Whoever holds the machine still has this: a save, or a hold for a point.
    pub(super) saves: Arc<tokio::sync::Mutex<Saves>>,
    /// What is sent waits for saves, and not for points.
    is_live: AtomicBool,
}

/// What its worker has to know of it for a save.
#[derive(Clone)]
struct Has {
    orders: Orders,
    /// Where the orders of its vmm come.
    at: PathBuf,
    regions: Vec<HeldRegion>,
    disks: Vec<Disk>,
    taps: Vec<String>,
    is_apart: bool,
}

/// How its vmm is told to hold it still: by a line for that ([`virtax_vmm::holds`]), or order by order if it is of a
/// build before.
enum Holds {
    Line(virtax_vmm::holds::Line),
    Orders(Orders),
}

impl Holds {
    fn of(has: &Has) -> Self {
        match virtax_vmm::holds::Line::to(&has.at) {
            Ok(line) => Self::Line(line),
            Err(error) => {
                tracing::info!(vmm = %has.at.display(), %error, "the vmm has no line for holds, and is given its orders one by one");
                Self::Orders(has.orders.clone())
            }
        }
    }

    /// The machine is held still as this returns, on all of its workers if `apart`. Refused, it runs.
    async fn holds(&mut self, apart: bool) -> anyhow::Result<()> {
        match self {
            Self::Line(line) => line.holds(apart).await,
            Self::Orders(orders) => {
                let request = virtax_vmm::PauseRequest { still: true, apart };
                let asked = orders.pause(request).await;
                asked
                    .map(drop)
                    .map_err(|status| anyhow::anyhow!("{}", status.message()))
            }
        }
    }

    /// What the machine is at that is held still, and how long it took to say.
    async fn is_at(&mut self) -> anyhow::Result<(Vec<u8>, Duration)> {
        let asked = Instant::now();
        let state = match self {
            Self::Line(line) => line.is_at().await,
            Self::Orders(orders) => {
                let saved = orders.save(virtax_vmm::SaveRequest::default()).await;
                saved
                    .map(|saved| saved.into_inner().bytes)
                    .map_err(|status| anyhow::anyhow!("{}", status.message()))
            }
        };
        let state = state.context("its state is not taken")?;
        Ok((state, asked.elapsed()))
    }

    /// Has it run on: [`Holds::went_on`] says whether it does.
    async fn goes_on(&mut self) -> anyhow::Result<()> {
        match self {
            Self::Line(line) => Ok(line.goes_on().await?),
            Self::Orders(orders) => {
                let asked = orders.resume(virtax_vmm::ResumeRequest {}).await;
                asked
                    .map(drop)
                    .map_err(|status| anyhow::anyhow!("it is not resumed: {}", status.message()))
            }
        }
    }

    async fn went_on(&mut self) -> anyhow::Result<()> {
        match self {
            Self::Line(line) => line.went_on().await.context("it is not resumed"),
            Self::Orders(_) => Ok(()),
        }
    }
}

/// The worker that follows it, as long as it does.
struct There {
    sends: mpsc::Sender<crate::proto::FollowChunk>,
    says: watch::Receiver<Option<Place>>,
}

/// What the worker that follows it has of its memory, as far as that is known here.
#[derive(Default)]
struct Known {
    /// The pages that it writes again and again, as whoever follows it has them: of such a one only
    /// what changed is sent.
    pages: HashMap<u64, Box<[u8]>>,
    /// The next save reads all that were written since they were protected last. Else they are
    /// protected with it, and only those are read after it that were written since.
    looks: bool,
    /// Where the pages are read to, again and again: fresh memory would cost more than they do.
    room: Vec<u8>,
}

pub(super) struct Saves {
    has: Has,
    /// What holds it still: none before the first save, and after one that failed.
    holds: Option<Holds>,
    there: Option<There>,
    /// Where the last save was, or the last point that counted as one.
    at: Place,
    /// A point was taken with the row, so that there is something to lay saves over.
    has_base: bool,
    /// The state as the last save had it.
    state: Vec<u8>,
    sends_whole: bool,
    /// Up to where the log of each disk's live layer is saved.
    ends: BTreeMap<VolumeName, (LayerName, u64)>,
    /// The points of this row, and at which save each was taken.
    points: VecDeque<(PointId, u64)>,
    reader: Option<Arc<dyn PagesOut>>,
    known: Known,
    /// What the saves took, for the log.
    took: Took,
}

/// What saves took since it was said last, in microseconds, and what they were.
#[derive(Default)]
struct Took {
    saves: u64,
    until_asked: u64,
    until_still: u64,
    held_still: u64,
    resumes: u64,
    state: u64,
    listed: u64,
    read: u64,
    compared: u64,
    disks: u64,
    until_sent: u64,
    until_said: u64,
    pages: u64,
    bytes: u64,
}

/// Reads these runs one after another into `room`, by more than one thread if it is much: the
/// machine waits for it.
fn reads(reader: &dyn PagesOut, runs: &[(u64, usize)], room: &mut [u8]) -> anyhow::Result<()> {
    let one = |runs: &[(u64, usize)], mut room: &mut [u8]| {
        for (at, len) in runs {
            let into;
            (into, room) = room.split_at_mut(*len);
            reader.read(*at, into)?;
        }
        anyhow::Ok(())
    };
    if room.len() < READ_BY_MORE {
        return one(runs, room);
    }
    let share = room.len().div_ceil(READERS);
    std::thread::scope(|threads| {
        let (mut runs, mut room, mut all) = (runs, room, Vec::new());
        while !runs.is_empty() {
            let (mut count, mut bytes) = (0, 0);
            while count < runs.len() && bytes < share {
                bytes += runs[count].1;
                count += 1;
            }
            let (now, into);
            (now, runs) = runs.split_at(count);
            (into, room) = room.split_at_mut(bytes);
            if runs.is_empty() {
                one(now, into)?;
            } else {
                all.push(threads.spawn(move || one(now, into)));
            }
        }
        all.into_iter().try_for_each(|thread| {
            let read = thread.join();
            read.map_err(|_| anyhow::anyhow!("a thread that read pages ended"))?
        })
    })
}

fn us(took: Duration) -> u64 {
    u64::try_from(took.as_micros()).unwrap_or(u64::MAX)
}

/// What changed, taken while the machine was held still.
struct Changed {
    state: Vec<u8>,
    pages: Vec<virtax_storage::Written>,
    disks: Vec<Got>,
    ends: BTreeMap<VolumeName, (LayerName, u64)>,
}

impl Mirrors {
    fn of(&self, id: &MachineId) -> Option<Arc<Mirror>> {
        lock(&self.0).get(id).cloned()
    }

    /// Whether what the machine sends waits for saves.
    pub(super) fn is_live(&self, id: &MachineId) -> bool {
        self.of(id)
            .is_some_and(|mirror| mirror.is_live.load(Ordering::Acquire))
    }
}

impl Known {
    /// What is sent of these pages: what changed of those that are known there, and the others
    /// whole.
    fn differ(&mut self, runs: &[(u64, usize)]) -> Vec<virtax_storage::Written> {
        let mut all = Vec::new();
        let (mut changed, mut vain) = (0usize, 0usize);
        let Self { pages, room, looks } = self;
        let mut rest = room.as_slice();
        for (from, len) in runs.iter().copied() {
            let run;
            (run, rest) = rest.split_at(len);
            for (number, page) in run.chunks(PAGE).enumerate() {
                let at = from + (number * PAGE) as u64;
                if let Some(known) = pages.get_mut(&at) {
                    if known[..] == *page {
                        vain += 1;
                        continue;
                    }
                    changed += 1;
                    all.extend(differs(known, page).into_iter().map(|mut piece| {
                        piece.at += at;
                        piece
                    }));
                    known.copy_from_slice(page);
                    continue;
                }
                changed += 1;
                all.push(virtax_storage::Written {
                    at,
                    data: page.to_vec(),
                    zeros: 0,
                });
                // Which are written again shows by itself: it begins anew when there are many.
                if pages.len() >= KNOWN_MOST {
                    pages.clear();
                }
                pages.insert(at, page.into());
            }
        }
        // To protect pages takes longer than to read them, and the next write to each is a fault. They
        // are read while the vmm says what it is at: as long as that is through first, nobody waits
        // for them. So they are protected again only once there are many that nobody writes.
        *looks = vain <= IN_VAIN.max(changed);
        all
    }
}

impl Saves {
    /// The row ends: what is saved next is laid over a new point.
    fn breaks(&mut self) {
        self.holds = None;
        self.there = None;
        self.has_base = false;
        self.points.clear();
        self.known = Known::default();
    }

    /// The first save that somebody may need still, by the points that are ready.
    fn needed(&self, is_ready: impl Fn(&PointId) -> bool) -> Option<u64> {
        // Whoever has it go on may not have heard of the last one yet.
        let mut ready = self
            .points
            .iter()
            .rev()
            .filter(|(point, _)| is_ready(point));
        let last = ready.next()?;
        Some(ready.next().unwrap_or(last).1 + 1)
    }
}

/// How many frames the machine sent so far, by what its taps got.
fn sent(taps: &[String]) -> u64 {
    let counted = taps.iter().filter_map(|tap| {
        let counted = format!("/sys/class/net/{tap}/statistics/rx_packets");
        let counted = std::fs::read_to_string(counted).ok()?;
        counted.trim().parse::<u64>().ok()
    });
    counted.sum()
}

impl<C: Cluster, P: Processes> Shared<C, P> {
    /// At each pass of the machine here: if another worker is to follow it, one thread of work
    /// sees to that from now on, and knows what the machine has.
    pub(super) async fn mirrors(
        self: &Arc<Self>,
        id: &MachineId,
        wanted: &Machine,
        orders: (&Orders, &Path),
        is_apart: bool,
        held: Option<&mut Saves>,
    ) {
        if !self.parts.cluster.is_held_back(id)
            || self.parts.cluster.follower(id).is_none()
            || wanted.wanted != Phase::Running
        {
            return;
        }
        let regions = lock(&self.held).0.get(id).map(|held| held.regions.clone());
        let Some(regions) = regions.filter(|regions| !regions.is_empty()) else {
            return;
        };
        let taps = wanted.shape.nets.iter();
        let has = Has {
            orders: orders.0.clone(),
            at: orders.1.to_owned(),
            regions,
            disks: wanted.disks.clone(),
            taps: taps
                .map(|net| crate::vmm::tap_name(&self.parts.paths.taps, &id.0, &net.name.0))
                .collect(),
            is_apart,
        };
        if let Some(saves) = held {
            if saves.has.regions.len() != has.regions.len()
                || saves.has.disks != has.disks
                || saves
                    .has
                    .regions
                    .iter()
                    .zip(&has.regions)
                    .any(|(one, two)| one.name != two.name)
            {
                saves.reader = None;
                saves.breaks();
            }
            if saves.has.at != has.at {
                saves.holds = None;
            }
            saves.has = has;
            return;
        }
        if self.mirrors.of(id).is_some() {
            return;
        }
        let epoch = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(1, |since| u64::try_from(since.as_micros()).unwrap_or(1));
        let mirror = Arc::new(Mirror {
            saves: Arc::new(tokio::sync::Mutex::new(Saves {
                has,
                holds: None,
                there: None,
                at: Place { epoch, seq: 0 },
                has_base: false,
                state: Vec::new(),
                sends_whole: true,
                ends: BTreeMap::new(),
                points: VecDeque::new(),
                reader: None,
                known: Known::default(),
                took: Took::default(),
            })),
            is_live: AtomicBool::new(false),
        });
        lock(&self.mirrors.0).insert(id.clone(), Arc::clone(&mirror));
        let (shared, id) = (Arc::clone(self), id.clone());
        tokio::spawn(async move {
            shared.saves_on(&id, &mirror).await;
            mirror.is_live.store(false, Ordering::Release);
            lock(&shared.mirrors.0).remove(&id);
            tracing::info!(%id, "no saves of the machine go to another worker any more");
        });
    }

    /// Sees to one machine for as long as it is here and another worker is to follow it.
    async fn saves_on(self: &Arc<Self>, id: &MachineId, mirror: &Arc<Mirror>) {
        let (mut looked, mut waits_until) = (None::<Instant>, Instant::now());
        let (mut counted, mut rests_until, mut saved) = (0, Instant::now(), Instant::now());
        loop {
            // Whoever talks with it asks again as soon as it has an answer: that is looked for at once.
            let is_talking =
                mirror.is_live.load(Ordering::Acquire) && saved.elapsed() < CLOSELY_FOR;
            if !is_talking {
                tokio::time::sleep(LOOKS).await;
            }
            if looked.is_none_or(|last| last.elapsed() >= LOOKS_ROUND) {
                looked = Some(Instant::now());
                let Some(to) = self.follower_of(id) else {
                    return;
                };
                if Instant::now() < waits_until {
                    continue;
                }
                let begun = self.looks_round(id, mirror, &to).await;
                if let Err(error) = begun {
                    self.saves_no_more(id, mirror, &error).await;
                    waits_until = Instant::now() + AGAIN;
                }
            }
            if !mirror.is_live.load(Ordering::Acquire) {
                continue;
            }
            let taps = mirror.saves.lock().await.has.taps.clone();
            let waits = blocking(move || {
                let until = rests_until.max(saved + CLOSELY_FOR);
                loop {
                    std::thread::sleep(rests_until.saturating_duration_since(Instant::now()));
                    let now = sent(&taps);
                    if now != counted || Instant::now() >= until {
                        return anyhow::Ok(now);
                    }
                    std::thread::sleep(LOOKS_CLOSELY);
                }
            });
            let Ok(now) = waits.await else { continue };
            if now == counted {
                continue;
            }
            saved = Instant::now();
            match self.saves_once(id, mirror).await {
                Ok(until) => {
                    counted = now;
                    rests_until = until;
                }
                Err(error) => {
                    self.saves_no_more(id, mirror, &error).await;
                    waits_until = Instant::now() + SOON;
                }
            }
        }
    }

    /// The journals of machines that this worker followed go once the machine and all of its points
    /// are gone: another machine that goes on from one of them may need them till then.
    pub(super) fn clears_followed(self: &Arc<Self>) {
        let Some(followed) = self.followed.clone() else {
            return;
        };
        if !lock(&self.in_background).insert(super::Background::ClearFollowed) {
            return;
        }
        let shared = Arc::clone(self);
        tokio::spawn(async move {
            let clears = async {
                let looks = followed.clone();
                let quiet = blocking(move || anyhow::Ok(looks.quiet_for(KEPT_QUIET))).await?;
                // A view that is behind may not know a machine yet.
                if quiet.is_empty() || !shared.parts.cluster.is_sure().await {
                    return anyhow::Ok(());
                }
                let state = shared.parts.cluster.state();
                let is_needed: std::collections::BTreeSet<String> = (state.machines.keys())
                    .chain(state.points.values().map(|point| &point.of))
                    .map(|machine| machine.0.clone())
                    .collect();
                blocking(move || {
                    followed.tidies_up(quiet, |machine| !is_needed.contains(machine));
                    Ok(())
                })
                .await
            };
            if let Err(error) = clears.await {
                tracing::warn!("the journals of machines that are gone stay: {error:#}");
            }
            lock(&shared.in_background).remove(&super::Background::ClearFollowed);
        });
    }

    /// The worker that is to follow the machine, while it runs here and is held back.
    fn follower_of(&self, id: &MachineId) -> Option<NodeName> {
        let (state, here) = (self.parts.cluster.state(), self.node());
        let machine = state.machines.get(id)?;
        let is_here = machine.on.as_ref() == Some(&here)
            && machine.wanted == Phase::Running
            && machine.moving.is_none();
        let to = self.parts.cluster.follower(id).filter(|to| *to != here);
        to.filter(|_| is_here && self.parts.cluster.is_held_back(id))
    }

    async fn saves_no_more(&self, id: &MachineId, mirror: &Mirror, why: &anyhow::Error) {
        mirror.is_live.store(false, Ordering::Release);
        mirror.saves.lock().await.breaks();
        tracing::warn!(%id, "what the machine sends waits for its points again: {why:#}");
    }

    /// Reaches the worker that follows the machine if it is not reached, and has what is sent wait
    /// for saves once there is a point that they can be laid over.
    async fn looks_round(
        self: &Arc<Self>,
        id: &MachineId,
        mirror: &Mirror,
        to: &NodeName,
    ) -> anyhow::Result<()> {
        let is_reached = mirror.saves.lock().await.there.is_some();
        if !is_reached {
            let (there, highest) = self.reaches(id, to).await?;
            let mut saves = mirror.saves.lock().await;
            if highest > saves.at.epoch {
                saves.at.epoch = highest + 1;
            }
            saves.there = Some(there);
            tracing::info!(%id, %to, "a worker follows the machine from its next point on");
            return Ok(());
        }
        if mirror.is_live.load(Ordering::Acquire) {
            return Ok(());
        }
        let saves = mirror.saves.lock().await;
        let agreed = self.parts.cluster.agreed();
        let is_ready = |point: &PointId| agreed.points.get(point).is_some_and(|point| point.ready);
        if saves.has_base && saves.needed(is_ready).is_some() {
            mirror.is_live.store(true, Ordering::Release);
            tracing::info!(%id, %to, "what the machine sends waits for its saves from now on");
        }
        Ok(())
    }

    async fn reaches(&self, id: &MachineId, to: &NodeName) -> anyhow::Result<(There, u64)> {
        let mut peer = self
            .parts
            .cluster
            .peer(to)
            .with_context(|| format!("no client reaches {to}"))?;
        let (sends, chunks) = mpsc::channel(64);
        let first = crate::proto::FollowChunk {
            machine: id.0.clone(),
            from: self.node().0,
            ..Default::default()
        };
        sends.send(first).await.context("nobody takes it")?;
        let chunks = tokio_stream::wrappers::ReceiverStream::new(chunks);
        let answers = tokio::time::timeout(BEGINS_WITHIN, peer.follow(chunks));
        let mut answers = answers.await.context("it does not answer")??.into_inner();
        let ready = tokio::time::timeout(BEGINS_WITHIN, answers.message());
        let begun = ready
            .await
            .context("its journal is not made in time")??
            .context("it ended")?;
        let (heard, says) = watch::channel(None);
        tokio::spawn(async move {
            while let Ok(Some(said)) = answers.message().await {
                heard.send_replace(Some(Place {
                    epoch: said.epoch,
                    seq: said.seq,
                }));
            }
        });
        Ok((There { sends, says }, begun.epoch))
    }

    /// One save, and what waited for it goes. Until when the machine is to run now.
    async fn saves_once(
        self: &Arc<Self>,
        id: &MachineId,
        mirror: &Mirror,
    ) -> anyhow::Result<Instant> {
        let began = Instant::now();
        let mut saves = mirror.saves.lock().await;
        if !mirror.is_live.load(Ordering::Acquire) || !saves.has_base {
            return Ok(Instant::now());
        }
        // What is sent from here on waits for the save after this one.
        self.unseen.marks_a_save(id).await?;
        let until = Instant::now() + SAVES_WITHIN;
        // If this fails on the way, nobody has it any more, and the vmm has the machine run on.
        let mut holds = (saves.holds.take()).unwrap_or_else(|| Holds::of(&saves.has));
        saves.took.until_asked += us(began.elapsed());
        while let Err(error) = holds.holds(saves.has.is_apart).await {
            let said = format!("{error:#}");
            // It was brought together since the last pass looked: it is held as one that is here alone.
            if saves.has.is_apart && said.contains(TOGETHER) {
                saves.has.is_apart = false;
                continue;
            }
            // One of its processors was on its way just then, or all of them come home.
            let more = match said.contains(COMES_TOGETHER) {
                true => 3 * SAVES_WITHIN,
                false => Duration::ZERO,
            };
            if Instant::now() >= until + more {
                return Err(error.context("it is not held still"));
            }
            tokio::time::sleep(LOOKS).await;
        }
        saves.took.until_still += us(began.elapsed());
        let still_since = Instant::now();
        let (state, rest) = tokio::join!(holds.is_at(), self.changes(id, &mut saves));
        let (held, resumes) = (still_since.elapsed(), Instant::now());
        holds.goes_on().await?;
        let (runs_since, resumes) = (Instant::now(), resumes.elapsed());
        let ((state, took), (pages, disks, ends)) = (state?, rest?);
        saves.took.state += us(took);
        let changed = Changed {
            state,
            pages,
            disks,
            ends,
        };
        let (place, mut says, bytes) = self.sends(id, &mut saves, changed).await?;
        let until_sent = began.elapsed();
        // Whoever holds it still next has to find it running.
        holds.went_on().await?;
        saves.holds = Some(holds);
        drop(saves);
        let said = says.wait_for(|said| is_there(*said, place));
        match tokio::time::timeout(says_within(bytes), said).await {
            Ok(Ok(_)) => {}
            Ok(Err(_)) => bail!("the worker that follows it takes no save any more"),
            Err(_) => bail!("the worker that follows it does not say that it has a save"),
        }
        self.unseen.lets_go(id).await?;
        let mut saves = mirror.saves.lock().await;
        let took = &mut saves.took;
        took.saves += 1;
        took.held_still += us(held);
        took.resumes += us(resumes);
        took.until_sent += us(until_sent);
        took.until_said += us(began.elapsed());
        if took.saves >= SAYS_EACH {
            let Took {
                saves,
                until_asked,
                until_still,
                held_still,
                resumes,
                state,
                listed,
                read,
                compared,
                disks,
                until_sent,
                until_said,
                pages,
                bytes,
            } = std::mem::take(took);
            let each = |all: u64| all / saves;
            tracing::info!(%id, saves, asked_us = each(until_asked), still_us = each(until_still), held_us = each(held_still), resumes_us = each(resumes), state_us = each(state), listed_us = each(listed), read_us = each(read), compared_us = each(compared), disks_us = each(disks), sent_us = each(until_sent), said_us = each(until_said), pages = each(pages), bytes = each(bytes), "what a save of the machine took, at the mean");
        }
        Ok(runs_since + held * RUNS_FOR)
    }

    /// While the machine is held still: the pages written and what its disks got since this was
    /// asked last, and how far that is.
    #[allow(clippy::type_complexity)]
    async fn changes(
        &self,
        id: &MachineId,
        saves: &mut Saves,
    ) -> anyhow::Result<(
        Vec<virtax_storage::Written>,
        Vec<Got>,
        BTreeMap<VolumeName, (LayerName, u64)>,
    )> {
        let placed: Vec<(RegionName, u64, u64)> = (saves.has.regions.iter())
            .map(|region| (region.name.clone(), region.at, region.size))
            .collect();
        let reader = match &saves.reader {
            Some(reader) => Arc::clone(reader),
            None => {
                let (memory, name) = (Arc::clone(&self.parts.memory), super::memory_name(id));
                let regions = placed.clone();
                let made = blocking(move || memory.reading_here(&name, &regions)).await?;
                saves.reader = Some(Arc::clone(&made));
                made
            }
        };
        let memory = Arc::clone(&self.parts.memory);
        let has_base = saves.has_base;
        // If this fails the row ends, and nothing is known any more.
        let mut known = std::mem::take(&mut saves.known);
        let asked = Instant::now();
        let pages = blocking(move || {
            let (mut runs, mut bytes) = (Vec::new(), 0);
            let (mut listed, mut read) = (Duration::ZERO, Duration::ZERO);
            for (region, at, size) in &placed {
                if !has_base {
                    // All that was written so far is in the point.
                    memory.written_again(region, *size)?;
                    continue;
                }
                let began = Instant::now();
                let found = match known.looks {
                    true => memory.looked(region, *size)?,
                    false => memory.written_again(region, *size)?,
                };
                listed += began.elapsed();
                let began = Instant::now();
                let first = runs.len();
                let start = usize::try_from(bytes)?;
                for (from, len) in found {
                    bytes += len;
                    anyhow::ensure!(
                        bytes <= PAGES_MOST,
                        "it wrote more of its memory than a save carries"
                    );
                    runs.push((at + from, usize::try_from(len)?));
                }
                let until = usize::try_from(bytes)?;
                if known.room.len() < until {
                    known.room.resize(until.next_multiple_of(CHUNK), 0);
                }
                reads(
                    reader.as_ref(),
                    &runs[first..],
                    &mut known.room[start..until],
                )?;
                read += began.elapsed();
            }
            // The vmm says meanwhile what it is at, and that takes longer.
            let began = Instant::now();
            let pages = known.differ(&runs);
            if known.room.len() > ROOM_KEPT {
                known.room = Vec::new();
            }
            Ok((pages, known, bytes, listed, read, began.elapsed()))
        });
        let volumes: Vec<_> = saves
            .has
            .disks
            .iter()
            .map(|disk| disk.volume.clone())
            .collect();
        for volume in &volumes {
            let (live, from) = match saves.ends.get(volume).filter(|_| has_base) {
                Some((live, from)) => (live.clone(), *from),
                // Nothing of it is asked for, only how far it is.
                None => (LayerName("none".into()), u64::MAX),
            };
            self.parts.link.order(Order::Holds {
                volume: volume.clone(),
                live,
                from,
            });
        }
        let disks = self.until_heard(
            SAYS_WITHIN,
            "what its disks got",
            |order| matches!(order, Order::Holds { volume, .. } if volumes.contains(volume)),
            |heard| volumes.iter().all(|volume| heard.got.contains_key(volume)),
        );
        let disks = async { disks.await.map(|()| asked.elapsed()) };
        let (pages, disks) = tokio::join!(pages, disks);
        let (pages, known, bytes, listed, read, compared) = pages?;
        saves.known = known;
        saves.took.pages += bytes / PAGE as u64;
        saves.took.compared += us(compared);
        saves.took.disks += us(disks?);
        saves.took.listed += us(listed);
        saves.took.read += us(read);
        let (mut got, mut ends) = (Vec::new(), BTreeMap::new());
        for disk in &saves.has.disks {
            let (live, end, writes) = (self.parts.link.heard)
                .takes_got(&disk.volume)
                .context("what a disk got is not said")?;
            ends.insert(disk.volume.clone(), (live, end));
            if !writes.is_empty() {
                got.push(Got {
                    name: disk.name.0.clone(),
                    writes: writes.into_iter().map(Into::into).collect(),
                });
            }
        }
        Ok((pages, got, ends))
    }

    /// Sends what changed as the next save: where that is, where it is said to be there, and how
    /// many bytes it has.
    async fn sends(
        &self,
        id: &MachineId,
        saves: &mut Saves,
        changed: Changed,
    ) -> anyhow::Result<(Place, watch::Receiver<Option<Place>>, u64)> {
        let agreed = self.parts.cluster.agreed();
        let needed = saves.needed(|point| agreed.points.get(point).is_some_and(|one| one.ready));
        let is_whole = std::mem::take(&mut saves.sends_whole);
        let was: &[u8] = if is_whole { &[] } else { &saves.state };
        let save = Save {
            state: differs(was, &changed.state),
            length: changed.state.len() as u64,
            is_whole,
            pages: changed.pages,
            disks: changed.disks,
        };
        (saves.state, saves.ends) = (changed.state, changed.ends);
        saves.at.seq += 1;
        let place = saves.at;
        let there = saves.there.as_ref().context("nobody follows it")?;
        let bytes = save.encode_to_vec();
        saves.took.bytes += bytes.len() as u64;
        let pieces = bytes.chunks(CHUNK).count();
        for (number, part) in bytes.chunks(CHUNK).enumerate() {
            let chunk = crate::proto::FollowChunk {
                machine: id.0.clone(),
                from: String::new(),
                epoch: place.epoch,
                seq: place.seq,
                needed: needed.unwrap_or_default(),
                part: part.to_vec(),
                last: number + 1 == pieces,
            };
            let within = says_within(bytes.len() as u64);
            let sent = tokio::time::timeout(within, there.sends.send(chunk)).await;
            sent.context("the worker that follows it takes nothing")?
                .ok()
                .context("the worker that follows it takes no save any more")?;
        }
        Ok((place, there.says.clone(), bytes.len() as u64))
    }

    /// What is saved of the machine, if it is followed: as long as somebody has this, no save
    /// holds it still.
    pub(super) async fn saves_of(
        &self,
        id: &MachineId,
    ) -> Option<tokio::sync::OwnedMutexGuard<Saves>> {
        let mirror = self.mirrors.of(id)?;
        Some(Arc::clone(&mirror.saves).lock_owned().await)
    }

    /// A point of the machine is being taken, and its vmm says it is at `state`: that counts as a
    /// save, and is one for whoever follows it from an earlier point. Where it is in the row, for the point to say.
    pub(super) async fn takes_point(
        &self,
        id: &MachineId,
        saves: &mut Saves,
        point: &PointId,
        state: &[u8],
    ) -> Option<Place> {
        saves.there.as_ref()?;
        let agreed = self.parts.cluster.agreed();
        let is_ready = |point: &PointId| agreed.points.get(point).is_some_and(|one| one.ready);
        let counts = counts(saves.has_base && saves.needed(is_ready).is_some());
        drop(agreed);
        let changes = self.changes(id, saves).await;
        let taken = match changes {
            Ok((pages, disks, ends)) if counts == Counts::AsASave => {
                let changed = Changed {
                    state: state.to_vec(),
                    pages,
                    disks,
                    ends,
                };
                self.sends(id, saves, changed).await.map(drop)
            }
            Ok((_, _, ends)) => {
                // Those before it have no save after them that is there.
                saves.points.clear();
                // Until it is ready nothing goes by a save.
                if let Some(mirror) = self.mirrors.of(id)
                    && mirror.is_live.swap(false, Ordering::AcqRel)
                {
                    self.unseen.marks(id, point).await;
                }
                saves.at.seq += 1;
                (saves.ends, saves.state) = (ends, state.to_vec());
                (saves.has_base, saves.sends_whole) = (true, true);
                Ok(())
            }
            Err(error) => Err(error),
        };
        if let Err(error) = taken {
            // The pages that were told as written are in this point alone.
            tracing::warn!(%id, %point, "the saves of the machine begin anew after its point: {error:#}");
            if let Some(mirror) = self.mirrors.of(id) {
                mirror.is_live.store(false, Ordering::Release);
            }
            saves.breaks();
            // It is held still: all that it sent so far is from before this point, and goes with it.
            self.unseen.marks(id, point).await;
            return None;
        }
        saves.points.push_back((point.clone(), saves.at.seq));
        while saves.points.len() > 64 {
            saves.points.pop_front();
        }
        Some(saves.at)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the worker that follows the machine has of its memory after these saves.
    fn lays(memory: &mut [u8], pieces: Vec<virtax_storage::Written>) {
        for piece in pieces {
            let at = usize::try_from(piece.at).expect("it lies in the memory");
            memory[at..at + piece.data.len()].copy_from_slice(&piece.data);
        }
    }

    #[test]
    fn whoever_follows_a_machine_has_its_memory_after_each_save() {
        let (mut here, mut there) = (vec![0u8; 64 * PAGE], vec![0u8; 64 * PAGE]);
        let mut known = Known::default();
        for save in 0..40usize {
            // One page is written again and again, one each time anew, and two are read in vain.
            here[3 * PAGE + save * 7] = 1;
            here[(8 + save) * PAGE..(9 + save) * PAGE].fill(save as u8 + 1);
            let runs = [(3, 1), (5, 2), (8 + save as u64, 1)]
                .map(|(page, pages): (u64, usize)| (page * PAGE as u64, pages * PAGE));
            known.room.clear();
            for (at, len) in runs {
                let at = usize::try_from(at).expect("it lies in the memory");
                known.room.extend_from_slice(&here[at..at + len]);
            }
            let sent = known.differ(&runs);
            let bytes: usize = sent.iter().map(|piece| piece.data.len()).sum();
            if save > 0 {
                assert_eq!(bytes, 64 + PAGE, "only what changed goes");
            }
            lays(&mut there, sent);
            assert!(here == there, "after save {save}");
        }
    }

    #[test]
    fn pages_that_nobody_writes_are_read_for_a_while_only() {
        let mut known = Known::default();
        let all = [(0, (IN_VAIN + 2) * PAGE)];
        known.room = vec![1; all[0].1];
        known.differ(&all);
        assert!(known.looks, "all of them changed");
        assert!(known.differ(&all).is_empty());
        assert!(!known.looks, "none of them did, and they are many");
    }

    struct Numbered;

    impl PagesOut for Numbered {
        fn read(&self, at: u64, into: &mut [u8]) -> anyhow::Result<()> {
            for (number, page) in into.chunks_mut(PAGE).enumerate() {
                page.fill((at / PAGE as u64) as u8 + number as u8);
            }
            Ok(())
        }
    }

    #[test]
    fn much_is_read_by_more_than_one_thread_and_lies_in_its_order() {
        let runs: Vec<(u64, usize)> = (0..90)
            .map(|run| (run * 2 * PAGE as u64, 2 * PAGE))
            .collect();
        let mut room = vec![0; 180 * PAGE];
        assert!(room.len() > READ_BY_MORE);
        reads(&Numbered, &runs, &mut room).expect("they are read");
        for (number, page) in room.chunks(PAGE).enumerate() {
            assert!(
                page.iter().all(|byte| *byte == number as u8),
                "page {number}"
            );
        }
    }
}
