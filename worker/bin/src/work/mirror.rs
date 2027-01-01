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
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{Context as _, bail};
use prost::Message as _;
use tokio::sync::{mpsc, watch};

use super::{
    Cluster, HeldRegion, LayerName, MachineId, NodeName, Order, Processes, Shared, blocking, lock,
};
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
const RUNS_FOR: u32 = 2;
/// How long the worker that follows it may take to say that it has a save.
const SAYS_WITHIN: Duration = Duration::from_millis(400);
/// For how long a good instant for a save is looked for.
const SAVES_WITHIN: Duration = Duration::from_millis(400);
/// How long it may take to write the journal there for the first time.
const BEGINS_WITHIN: Duration = Duration::from_secs(30);
/// How soon it is tried again after it failed.
const AGAIN: Duration = Duration::from_secs(2);
/// The most of its memory that one save carries. More goes with a point.
const PAGES_MOST: u64 = 24 << 20;
const CHUNK: usize = 1 << 20;
const PAGE: usize = 4096;
/// What the host module has one word of marks for.
const WORD: u64 = 64 * 4096;
/// How many saves a word is looked at in vain.
const IN_VAIN: u32 = 4;
/// How many pages are known at the most: 128 MiB of them.
const KNOWN_MOST: usize = 1 << 15;
/// After so many saves it is said what they took.
const SAYS_EACH: u64 = 100;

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
    regions: Vec<HeldRegion>,
    disks: Vec<Disk>,
    taps: Vec<String>,
    is_apart: bool,
}

/// The worker that follows it, as long as it does.
struct There {
    sends: mpsc::Sender<crate::proto::FollowChunk>,
    says: watch::Receiver<Option<Place>>,
}

pub(super) struct Saves {
    has: Has,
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
    /// The pages that it writes again and again, as whoever follows it has them: of such a one only
    /// what changed is sent.
    known: HashMap<u64, Box<[u8]>>,
    /// For how many saves nothing in each word of sixty-four pages changed, though it is looked at.
    vain: HashMap<u64, u32>,
    /// The words that are looked at no more after the next save: a write to them is told again.
    cold: Vec<u64>,
    /// Where the pages are read to, again and again: fresh memory would cost more than they do.
    room: Vec<u8>,
    /// What the saves took, for the log.
    took: Took,
}

/// What saves took since it was said last, in microseconds, and what they were.
#[derive(Default)]
struct Took {
    saves: u64,
    until_still: u64,
    held_still: u64,
    state: u64,
    listed: u64,
    read: u64,
    disks: u64,
    until_sent: u64,
    until_said: u64,
    pages: u64,
    bytes: u64,
}

/// Where each run of pages lies in the machine's memory, how long it is, and all of them one after
/// another in what they were read to.
struct Pages {
    runs: Vec<(u64, usize)>,
    room: Vec<u8>,
}

fn us(took: Duration) -> u64 {
    u64::try_from(took.as_micros()).unwrap_or(u64::MAX)
}

/// What changed, taken while the machine was held still.
struct Changed {
    state: Vec<u8>,
    pages: Pages,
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

impl Saves {
    /// The row ends: what is saved next is laid over a new point.
    fn breaks(&mut self) {
        self.there = None;
        self.has_base = false;
        self.points.clear();
        self.known.clear();
        self.vain.clear();
        self.cold.clear();
    }

    /// What is sent of these pages: what changed of those that are known there, and the others
    /// whole.
    fn differ(&mut self, pages: Pages) -> Vec<virtax_storage::Written> {
        let mut all = Vec::new();
        // To look at a page costs less than a microsecond, and to have a write to it told costs
        // the machine a fault of some: so those that are written again and again are looked at.
        let mut changed = HashMap::<u64, bool>::new();
        let Pages { runs, room } = pages;
        let mut rest = room.as_slice();
        for (from, len) in runs {
            let run;
            (run, rest) = rest.split_at(len);
            for (number, page) in run.chunks(PAGE).enumerate() {
                let at = from + (number * PAGE) as u64;
                let word = changed.entry(at / WORD).or_default();
                self.took.pages += 1;
                if let Some(known) = self.known.get_mut(&at) {
                    if known[..] == *page {
                        continue;
                    }
                    *word = true;
                    all.extend(differs(known, page).into_iter().map(|mut piece| {
                        piece.at += at;
                        piece
                    }));
                    known.copy_from_slice(page);
                    continue;
                }
                *word = true;
                all.push(virtax_storage::Written {
                    at,
                    data: page.to_vec(),
                    zeros: 0,
                });
                // Which are written again shows by itself: it begins anew when there are many.
                if self.known.len() >= KNOWN_MOST {
                    self.known.clear();
                }
                self.known.insert(at, page.into());
            }
        }
        let mut vain = HashMap::with_capacity(changed.len());
        for (word, changed) in changed {
            let times = self.vain.get(&word).copied().unwrap_or_default() + 1;
            match changed {
                true => drop(vain.insert(word, 0)),
                false if times < IN_VAIN => drop(vain.insert(word, times)),
                false => self.cold.push(word),
            }
        }
        self.vain = vain;
        self.room = room;
        all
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
        orders: &Orders,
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
            orders: orders.clone(),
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
                there: None,
                at: Place { epoch, seq: 0 },
                has_base: false,
                state: Vec::new(),
                sends_whole: true,
                ends: BTreeMap::new(),
                points: VecDeque::new(),
                reader: None,
                known: HashMap::new(),
                vain: HashMap::new(),
                cold: Vec::new(),
                room: Vec::new(),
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
        let (mut looked, mut failed) = (None::<Instant>, None::<Instant>);
        let (mut counted, mut rests_until) = (0, Instant::now());
        loop {
            tokio::time::sleep(LOOKS).await;
            if looked.is_none_or(|last| last.elapsed() >= LOOKS_ROUND) {
                looked = Some(Instant::now());
                let Some(to) = self.follower_of(id) else {
                    return;
                };
                if failed.is_some_and(|since| since.elapsed() < AGAIN) {
                    continue;
                }
                let begun = self.looks_round(id, mirror, &to).await;
                if let Err(error) = begun {
                    self.saves_no_more(id, mirror, &error).await;
                    failed = Some(Instant::now());
                }
            }
            if !mirror.is_live.load(Ordering::Acquire) || Instant::now() < rests_until {
                continue;
            }
            let taps = mirror.saves.lock().await.has.taps.clone();
            let now = sent(&taps);
            if now == counted {
                continue;
            }
            match self.saves_once(id, mirror).await {
                Ok(held) => {
                    counted = now;
                    rests_until = Instant::now() + held * RUNS_FOR;
                }
                Err(error) => {
                    self.saves_no_more(id, mirror, &error).await;
                    failed = Some(Instant::now());
                }
            }
        }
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
            let there = self.reaches(id, to).await?;
            mirror.saves.lock().await.there = Some(there);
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

    async fn reaches(&self, id: &MachineId, to: &NodeName) -> anyhow::Result<There> {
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
        ready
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
        Ok(There { sends, says })
    }

    /// Has the machine held still, where it is, for what `takes` does.
    async fn stands<T>(
        has: &mut Has,
        takes: impl Future<Output = anyhow::Result<T>>,
    ) -> anyhow::Result<(T, Duration)> {
        let request = virtax_vmm::PauseRequest {
            apart: has.is_apart,
        };
        has.orders
            .pause(request)
            .await
            .map_err(|status| anyhow::anyhow!("it is not held still: {}", status.message()))?;
        let began = Instant::now();
        let taken = takes.await;
        has.orders
            .resume(virtax_vmm::ResumeRequest {})
            .await
            .map_err(|status| anyhow::anyhow!("it is not resumed: {}", status.message()))?;
        Ok((taken?, began.elapsed()))
    }

    /// One save, and what waited for it goes. How long the machine was held still.
    async fn saves_once(
        self: &Arc<Self>,
        id: &MachineId,
        mirror: &Mirror,
    ) -> anyhow::Result<Duration> {
        let began = Instant::now();
        let mut saves = mirror.saves.lock().await;
        if !mirror.is_live.load(Ordering::Acquire) || !saves.has_base {
            return Ok(Duration::ZERO);
        }
        // What is sent from here on waits for the save after this one.
        self.unseen.marks_a_save(id).await?;
        let mut has = saves.has.clone();
        let until = Instant::now() + SAVES_WITHIN;
        let (changed, held) = loop {
            let mut orders = has.orders.clone();
            let takes = async {
                saves.took.until_still += us(began.elapsed());
                let asked = Instant::now();
                let state = async {
                    let saved = orders.save(virtax_vmm::SaveRequest {}).await;
                    let saved = saved.map_err(|status| {
                        anyhow::anyhow!("its state is not taken: {}", status.message())
                    })?;
                    anyhow::Ok((saved.into_inner().bytes, asked.elapsed()))
                };
                let (state, rest) = tokio::join!(state, self.changes(id, &mut saves));
                let (pages, disks, ends) = rest?;
                let (state, took) = state?;
                saves.took.state += us(took);
                anyhow::Ok(Changed {
                    state,
                    pages,
                    disks,
                    ends,
                })
            };
            match Self::stands(&mut has, takes).await {
                Ok(taken) => break taken,
                // One of its processors was on its way just then.
                Err(error)
                    if Instant::now() < until
                        && format!("{error:#}").starts_with("it is not held still") =>
                {
                    tokio::time::sleep(LOOKS).await;
                }
                Err(error) => return Err(error),
            }
        };
        let (place, mut says) = self.sends(id, &mut saves, changed).await?;
        let until_sent = began.elapsed();
        drop(saves);
        let said = says.wait_for(|said| said.is_some_and(|said| said >= place));
        match tokio::time::timeout(SAYS_WITHIN, said).await {
            Ok(Ok(_)) => {}
            Ok(Err(_)) => bail!("the worker that follows it takes no save any more"),
            Err(_) => bail!("the worker that follows it does not say that it has a save"),
        }
        self.unseen.lets_go(id).await?;
        let mut saves = mirror.saves.lock().await;
        let took = &mut saves.took;
        took.saves += 1;
        took.held_still += us(held);
        took.until_sent += us(until_sent);
        took.until_said += us(began.elapsed());
        if took.saves >= SAYS_EACH {
            let Took {
                saves,
                until_still,
                held_still,
                state,
                listed,
                read,
                disks,
                until_sent,
                until_said,
                pages,
                bytes,
            } = std::mem::take(took);
            let each = |all: u64| all / saves;
            tracing::info!(%id, saves, still_us = each(until_still), held_us = each(held_still), state_us = each(state), listed_us = each(listed), read_us = each(read), disks_us = each(disks), sent_us = each(until_sent), said_us = each(until_said), pages = each(pages), bytes = each(bytes), "what a save of the machine took, at the mean");
        }
        Ok(held)
    }

    /// While the machine is held still: the pages written and what its disks got since this was
    /// asked last, and how far that is.
    #[allow(clippy::type_complexity)]
    async fn changes(
        &self,
        id: &MachineId,
        saves: &mut Saves,
    ) -> anyhow::Result<(Pages, Vec<Got>, BTreeMap<VolumeName, (LayerName, u64)>)> {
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
        let cold = std::mem::take(&mut saves.cold);
        let mut room = std::mem::take(&mut saves.room);
        let asked = Instant::now();
        let pages = blocking(move || {
            let (mut runs, mut bytes) = (Vec::new(), 0);
            let (mut listed, mut read) = (Duration::ZERO, Duration::ZERO);
            for (region, at, size) in &placed {
                if !has_base {
                    // All that was written so far is in the point.
                    memory.written(region, *size)?;
                    continue;
                }
                let began = Instant::now();
                let found = memory.looked(region, *size)?;
                listed += began.elapsed();
                let began = Instant::now();
                for (from, len) in found {
                    bytes += len;
                    anyhow::ensure!(
                        bytes <= PAGES_MOST,
                        "it wrote more of its memory than a save carries"
                    );
                    let (len, until) = (usize::try_from(len)?, usize::try_from(bytes)?);
                    if room.len() < until {
                        room.resize(until.next_multiple_of(CHUNK), 0);
                    }
                    reader.read(at + from, &mut room[until - len..until])?;
                    runs.push((at + from, len));
                }
                read += began.elapsed();
                // The machine stands still, so they are as they were read just now.
                for word in &cold {
                    if let Some(from) = (word * WORD).checked_sub(*at).filter(|from| from < size) {
                        memory.protects(region, from, (from + WORD).min(*size))?;
                    }
                }
            }
            Ok((Pages { runs, room }, listed, read))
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
        let (pages, listed, read) = pages?;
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

    /// Sends what changed as the next save: where that is, and where it is said to be there.
    async fn sends(
        &self,
        id: &MachineId,
        saves: &mut Saves,
        changed: Changed,
    ) -> anyhow::Result<(Place, watch::Receiver<Option<Place>>)> {
        let agreed = self.parts.cluster.agreed();
        let needed = saves.needed(|point| agreed.points.get(point).is_some_and(|one| one.ready));
        let pages = saves.differ(changed.pages);
        let is_whole = std::mem::take(&mut saves.sends_whole);
        let was: &[u8] = if is_whole { &[] } else { &saves.state };
        let save = Save {
            state: differs(was, &changed.state),
            length: changed.state.len() as u64,
            is_whole,
            pages,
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
            let sent = tokio::time::timeout(SAYS_WITHIN, there.sends.send(chunk)).await;
            sent.context("the worker that follows it takes nothing")?
                .ok()
                .context("the worker that follows it takes no save any more")?;
        }
        Ok((place, there.says.clone()))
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
        let had_base = saves.has_base;
        let changes = self.changes(id, saves).await;
        let taken = match changes {
            Ok((pages, disks, ends)) if had_base => {
                let changed = Changed {
                    state: state.to_vec(),
                    pages,
                    disks,
                    ends,
                };
                self.sends(id, saves, changed).await.map(drop)
            }
            Ok((_, _, ends)) => {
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
            return None;
        }
        saves.points.push_back((point.clone(), saves.at.seq));
        while saves.points.len() > 64 {
            saves.points.pop_front();
        }
        Some(saves.at)
    }
}
