//! How a machine begins to be on several workers, how it goes on without one of
//! them, and how it is gathered on its own.

use super::pages::Has;
use super::rooms::Rooms;
use super::sealed::Sealed;
use super::*;
use vm_memory::{GuestMemoryBackend as _, GuestMemoryRegion as _};

/// How often it is looked whether the machine's kernel has started, and what it
/// never writes may be sent.
const CODE_EVERY: Duration = Duration::from_millis(500);
/// How long a move of processors that is under way may take when a half is
/// lost, before the machine is given up.
const MOVES_WITHIN: Duration = Duration::from_secs(20);
/// And for a processor that is being read to leave.
const LEAVES_WITHIN: Duration = Duration::from_millis(500);

/// Says that a loss is seen to, for as long as it lives.
struct SeesTo<'a>(&'a AtomicBool);

impl<'a> SeesTo<'a> {
    fn takes(says: &'a AtomicBool) -> Self {
        says.store(true, Ordering::Release);
        Self(says)
    }
}

impl Drop for SeesTo<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}
/// How many pages are asked for at once as the machine is gathered.
const AT_ONCE: usize = 512;

/// How long a lender may take to answer that it is there.
const REACHED_WITHIN: Duration = Duration::from_secs(2);

/// What the home half is made of.
pub struct Home<'a> {
    pub vm: Arc<VmFd>,
    pub guest: &'a vm_memory::GuestMemoryMmap,
    pub memory: Arc<Memory>,
    pub present: Vec<bool>,
    pub possible: u8,
    /// The state of each processor present, read while the machine is held
    /// for a moment.
    pub processors: Vec<saved::Processor>,
    /// Where the machine's assets are, and their bytes.
    pub assets: Option<(u64, &'a [u8])>,
    pub time_offset: u64,
    /// What the kernel's half of the first processor's tables held then ([`kernel_of`]).
    pub kernel: Option<[u64; twins::ENTRIES / 2]>,
    /// The most of the memory that is to be at home, in bytes: 0 for all of it.
    pub room: u64,
    /// What this worker's host module keeps in memory before it puts away what is used least,
    /// in bytes, where its file has room for all that is beyond `room`: 0 where it has not.
    pub keep: u64,
    /// Where the memory of each of the machine's nodes begins, home's first:
    /// empty for a machine that is one.
    pub nodes: Vec<u64>,
}

/// Where each part of the memory has its house, for a machine that has nodes:
/// home's, and what each of the others is told.
fn houses(
    home: &Home<'_>,
    lenders: &[Lender],
    has_disk: bool,
) -> anyhow::Result<Option<(Rooms, Vec<proto::HalvesHouse>)>> {
    const PAGE: u64 = wire::PAGE as u64;
    let all = home.memory.size().0;
    let is_whole = |room: u64| room == 0 || room >= all;
    let whole = is_whole(home.room) && lenders.iter().all(|lender| is_whole(lender.room));
    let kept = whole || has_disk;
    let has_nodes = home.nodes.len() == lenders.len() + 1;
    if whole && !has_nodes {
        return Ok(None);
    }
    anyhow::ensure!(
        has_nodes,
        "a machine with {} nodes of its own has no place for its memory on {} workers",
        home.nodes.len(),
        lenders.len() + 1
    );
    let ends = home.nodes.iter().skip(1).copied().chain([all]);
    let rooms = std::iter::once(home.room).chain(lenders.iter().map(|lender| lender.room));
    let mut houses = Vec::new();
    for ((from, end), room) in home.nodes.iter().zip(ends).zip(rooms) {
        let bytes = end - from;
        let room = if room == 0 { all } else { room.min(all) };
        let others = room.saturating_sub(bytes);
        anyhow::ensure!(
            others >= (bytes / 8).min(all - bytes),
            "{room} bytes are too few for the {bytes} that have their place there"
        );
        houses.push(proto::HalvesHouse {
            from: *from,
            bytes,
            others,
            whole,
            kept,
        });
    }
    let part = |house: &proto::HalvesHouse| house.from / PAGE..(house.from + house.bytes) / PAGE;
    let own = houses.remove(0);
    let rooms = Rooms {
        own: part(&own),
        theirs: houses.iter().map(part).collect(),
        others: usize::try_from(own.others / PAGE).unwrap_or(usize::MAX),
        whole,
        kept,
    };
    Ok(Some((rooms, houses)))
}

/// A worker that lends processors: where its half waits, and the key that both
/// were given.
pub struct Lender {
    pub with: String,
    pub key: String,
    /// The most of the machine's memory that is to be there, in bytes: 0 for all
    /// of it.
    pub room: u64,
}

/// A connection to a lender, sealed with its key.
fn reaches(lender: &Lender, what: &str) -> anyhow::Result<Sealed> {
    use std::net::ToSocketAddrs;
    // One that has lost its power says nothing, and all other orders of the
    // machine wait for this one.
    let at = lender.with.to_socket_addrs()?.next();
    let at = at.with_context(|| format!("no address: {}", lender.with))?;
    let stream = TcpStream::connect_timeout(&at, REACHED_WITHIN)?;
    watch(&stream)?;
    stream.set_read_timeout(Some(PATIENCE))?;
    Sealed::greets(stream, lender.key.as_bytes(), what)
}

/// Has the half that waits at a lender make its part of the machine, of what
/// `setup` says and with these assets. With `is_kept` it is to tell home all that is
/// written there.
fn meets(
    lender: &Lender,
    (setup, is_kept): (&[u8], bool),
    assets: &[u8],
    time_offset: u64,
) -> anyhow::Result<(Sealed, Sealed)> {
    use std::io::Write;
    let mut line = reaches(lender, far::PAGES)?;
    wire::send(&mut line, Head::first(Kind::Machine), setup)?;
    line.write_all(assets)?;
    clock::says_time(reaches(lender, far::TIME)?, time_offset)?;
    let asks = reaches(lender, far::ASKS)?;
    let head = wire::receive(&mut line)?;
    match head.kind {
        Kind::Welcome => {
            head.is_understood()?;
            anyhow::ensure!(
                !is_kept || head.more == wire::KEEPS,
                "it runs another build, which does not tell home what home has no room for"
            );
            Ok((line, asks))
        }
        Kind::End => {
            let why = wire::body(&mut line, &head)?;
            anyhow::bail!("it refuses: {}", String::from_utf8_lossy(&why));
        }
        other => anyhow::bail!("{other:?} before a welcome"),
    }
}

/// The machine's memory as this vmm has it.
fn map_of(guest: &vm_memory::GuestMemoryMmap) -> twins::Map {
    let stretch = |region: &vm_memory::GuestRegionMmap| {
        let vm_memory::GuestAddress(at) = region.start_addr();
        twins::Stretch {
            at,
            size: region.len(),
            offset: region.file_offset().map_or(0, |file| file.start()),
            here: region.as_ptr().expose_provenance(),
        }
    };
    twins::Map(guest.iter().map(stretch).collect())
}

/// What the machine's kernel has in the tables that the processor in this state goes by:
/// asked while none of its processors runs.
pub fn kernel_of(
    guest: &vm_memory::GuestMemoryMmap,
    first: &saved::Processor,
) -> anyhow::Result<Option<[u64; twins::ENTRIES / 2]>> {
    let (top, levels) = arch::page_tables(first)?;
    Ok(twins::kernel_half(&map_of(guest), top, levels))
}

impl Half {
    /// Begins a half on each worker that lends: from now on each page is where
    /// it was last needed, all of them here at first.
    pub fn home(
        home: Home<'_>,
        lenders: &[Lender],
        run: impl Fn(&Access) -> Vec<u8> + Send + 'static,
        fallen: Box<dyn Fn(&str) + Send + Sync>,
    ) -> anyhow::Result<Arc<Self>> {
        use vm_memory::{GuestMemoryBackend, GuestMemoryRegion};
        anyhow::ensure!(
            (1..=pages::MOST).contains(&lenders.len()),
            "a machine is on {} other workers at the most",
            pages::MOST
        );
        let map = map_of(home.guest);
        let first = home
            .processors
            .first()
            .context("a machine without processors")?;
        let (_, levels) = arch::page_tables(first)?;
        let (tops, tables) = twins::kernel_tables(&map, home.kernel, levels);
        let disk = match home.keep {
            0 => None,
            keep => disk::Disk::new(keep)
                .inspect_err(|error| {
                    tracing::warn!("home keeps nothing on its disk: {error:#}");
                })
                .ok(),
        };
        let (rooms, houses) = houses(&home, lenders, disk.is_some())?.unzip();
        let disk = disk.filter(|_| rooms.as_ref().is_some_and(|rooms| !rooms.whole));
        let setup = proto::HalvesSetup {
            house: None,
            levels: u32::from(levels),
            // The second half after the first, of a kernel that has two tops for each program.
            kernel: tops.map_or_else(Vec::new, |tops| {
                let second = tops.second.into_iter().flatten();
                tops.kernel.into_iter().chain(second).collect()
            }),
            tables: tables
                .iter()
                .map(|(page, table)| proto::HalvesTable {
                    page: *page,
                    level: u32::from(table.level),
                    above: table.above,
                })
                .collect(),
            memory: home.memory.size().0,
            stretches: home
                .guest
                .iter()
                .map(|region| {
                    use vm_memory::GuestAddress;
                    let GuestAddress(at) = region.start_addr();
                    proto::HalvesStretch {
                        at,
                        size: region.len(),
                        offset: region.file_offset().map_or(0, |file| file.start()),
                    }
                })
                .collect(),
            present: home
                .present
                .iter()
                .enumerate()
                .filter(|(_, present)| **present)
                .filter_map(|(id, _)| u32::try_from(id).ok())
                .collect(),
            possible: u32::from(home.possible),
            processors: home.processors,
            assets_at: home.assets.map_or(0, |(at, _)| at),
            assets_bytes: home.assets.map_or(0, |(_, bytes)| bytes.len() as u64),
        };
        // All of them at once: each makes a machine for it, and finds out what
        // time it is here.
        let assets = home.assets.map_or(&[][..], |(_, bytes)| bytes);
        let lines: Vec<(Sealed, Sealed)> = std::thread::scope(|threads| {
            let met: Vec<_> = lenders
                .iter()
                .enumerate()
                .map(|(at, lender)| {
                    let setup = proto::HalvesSetup {
                        house: houses.as_ref().and_then(|houses| houses.get(at)).copied(),
                        ..setup.clone()
                    };
                    let is_kept = setup.house.is_some_and(|house| house.kept);
                    let setup = setup.encode_to_vec();
                    threads
                        .spawn(move || meets(lender, (&setup, is_kept), assets, home.time_offset))
                })
                .collect();
            met.into_iter()
                .zip(lenders)
                .map(|(met, lender)| {
                    met.join()
                        .unwrap_or_else(|_| Err(anyhow::anyhow!("its thread ended")))
                        .with_context(|| format!("no half at {}", lender.with))
                })
                .collect::<anyhow::Result<_>>()
        })?;
        let (mut ways, mut heard, mut asked) = (Vec::new(), Vec::new(), Vec::new());
        for (line, asks) in lines {
            asked.push(asks.parts().1);
            let stream = line.stream().try_clone()?;
            let (seals, hears) = line.parts();
            ways.push(Way::new(stream, seals));
            heard.push(hears);
        }
        let begun = Begun {
            side: Side::Home,
            vm: home.vm,
            memory: home.memory.clone(),
            present: &home.present,
            ways,
            twins: twins::Twins::new(map.clone(), tops, tables, heard.len()),
            map,
            mapped: Box::new(home.guest.clone()),
            time_offset: home.time_offset,
            rooms,
            disk,
            is_larger: home.nodes.len() > 1,
        };
        let half = Arc::new(Self::new(begun, fallen)?);
        half.serve(run)?;
        // What it gives up stays, for the day the half that has it is lost,
        // unless there is no room for all of it here, nor on the disk.
        match half.is_kept() {
            true => home.memory.part_and_keep(),
            false => home.memory.part(true),
        }
        .context("this worker's host module cannot keep a memory in halves")?;
        if let Err(error) = half.start(heard, asked) {
            // No page of it went anywhere: it is whole, and may be parted again.
            half.joined()?;
            return Err(error.into());
        }
        half.runs("virtax-code", |half| {
            // The machine's kernel may be starting still.
            while !half.is_done() && !half.sends_code()? {
                std::thread::sleep(CODE_EVERY);
            }
            Ok(())
        })?;
        Ok(half)
    }

    fn wait_for(&self, what: impl Fn(&Talk) -> bool) -> anyhow::Result<()> {
        while !what(&self.line.lock()) {
            self.are_all_there()?;
            std::thread::sleep(Duration::from_micros(50));
        }
        Ok(())
    }

    /// Whether each half that something is asked of can answer still. Whoever
    /// gathers gives up else, and lets it be seen whether the machine goes on.
    fn are_all_there(&self) -> anyhow::Result<()> {
        if let Some(why) = self.fallen() {
            anyhow::bail!("{why}");
        }
        let talk = self.line.lock();
        let waits = talk.pages.asked() > 0;
        // One that was lost before, and that the machine goes on without, has
        // nothing of it.
        let answers = |way: &Way| way.is_there() || way.is_seen_to;
        anyhow::ensure!(
            !waits || talk.ways.iter().all(answers),
            "a half was lost while the machine was brought together"
        );
        Ok(())
    }

    /// The half at the other end of `way` is gone, for `why`: the machine goes on
    /// without ([`lost`]), and ends if home has not all that it needs for that.
    pub(super) fn loses(self: &Arc<Self>, way: usize, why: &anyhow::Error) {
        let found = self.line.lock().ways[way].why.take();
        let why = match found {
            Some(found) => format!("the other half is gone: {found}"),
            None => format!("the other half is gone: {why:#}"),
        };
        match self.goes_on_without(way, &why) {
            Ok(true) => {}
            Ok(false) => self.fall(&why),
            Err(error) => self.fall(&format!(
                "{why}; and its memory is not made whole: {error:#}"
            )),
        }
    }

    /// Whether the machine loses nothing by that half, and goes on: no processor
    /// of it was there or on its way, and of every page this half or a third
    /// has at least what both had to read. A far half gives home what it alone
    /// has as soon as no processor is left there, so that this holds whenever
    /// the machine does not use what it is lent.
    fn goes_on_without(self: &Arc<Self>, way: usize, why: &str) -> anyhow::Result<bool> {
        if self.side != Side::Home {
            return Ok(false);
        }
        // From here on nothing that is said goes there, and a move to it ends.
        self.line.lock().ways[way].leave();
        let mut until = Instant::now() + MOVES_WITHIN;
        let moving = loop {
            match self.moving.try_lock() {
                Ok(moving) => break moving,
                Err(std::sync::TryLockError::WouldBlock) if Instant::now() < until => {
                    std::thread::sleep(NUDGE);
                }
                Err(_) => return Ok(false),
            }
            // A move ends by itself, soon. Another loss takes as long as the machine's memory
            // is large, and this one waits for its turn. Nor does anything move while the machine is
            // held still for a point, however long that is.
            if self.sees_to_a_loss.load(Ordering::Acquire)
                || self.held.load(Ordering::Acquire)
                || self.gate.is_shut()
            {
                until = Instant::now() + MOVES_WITHIN;
            }
            if self.is_done() {
                return Ok(false);
            }
        };
        // A point that is being taken is of the machine with that half.
        self.gate.waits();
        let turn = SeesTo::takes(&self.sees_to_a_loss);
        // One that is leaving for it at this moment has left, or stays, after this. It
        // may need a page of that half's for it, which would only come later.
        for seat in self.seats.iter().flatten().filter(|seat| seat.way() == way) {
            let until = Instant::now() + LEAVES_WITHIN;
            while matches!(
                seat.own_state.try_lock(),
                Err(std::sync::TryLockError::WouldBlock)
            ) && Instant::now() < until
            {
                std::thread::sleep(NUDGE);
            }
        }
        let many = self.memory.size().0 >> 12;
        let there = |seat: &Seat| !seat.here.load(Ordering::Acquire) && seat.way() == way;
        let loses = |talk: &Talk| {
            self.seats.iter().flatten().any(there) || !talk.pages.not_here(way).is_empty()
        };
        let talk = self.line.lock();
        let some = loses(&talk);
        drop(talk);
        if self.is_done() || some && !self.contains(way)? {
            return Ok(false);
        }
        let mut talk = self.line.lock();
        if self.is_done() || loses(&talk) {
            return Ok(false);
        }
        talk.twins.loses(way);
        for page in 0..many {
            talk.pages.change(page, way, |page| {
                (page.asked, page.again, page.owes) = (None, None, None);
            })?;
        }
        let mut waits: Vec<u64> = talk.waits.keys().copied().collect();
        talk.waits
            .values_mut()
            .for_each(|waits| waits.retain(|waits| *waits != way));
        talk.waits.retain(|_, waits| !waits.is_empty());
        talk.ways[way].is_seen_to = true;
        // Another may be lost as well, and wait for its turn.
        let last = talk.ways.iter().all(|way| way.is_seen_to);
        self.alone.store(last, Ordering::Release);
        drop(talk);
        tracing::warn!(
            why,
            last,
            "a half is gone and had nothing of the machine: it goes on without"
        );
        // What it had to read as well is no longer its to hear of.
        let is_home_s = |page: u64| {
            self.step(|talk| {
                let had = talk.pages.has(page)?;
                talk.pages
                    .change(page, way, |page| *page = pages::Page::home())?;
                if had != Has::Write && talk.pages.has(page)? == Has::Write {
                    self.memory.come(page, Holds::Sole, &Came::AsItIs)?;
                }
                Ok(())
            })
        };
        if self.is_housed() {
            // Most of such a memory is with the others, and is not gone through for this one.
            let read = self.line.lock().pages.read_there(way);
            read.into_iter().try_for_each(is_home_s)?;
        } else {
            let mut from = 0;
            while let Some(page) = self.memory.next_not_sole(from)? {
                from = page + 1;
                is_home_s(page)?;
            }
        }
        if last {
            self.joined()?;
            return Ok(true);
        }
        // Another that is lost by now may owe what is waited for here: it has its turn.
        drop(turn);
        drop(moving);
        // The others may have asked for what it was to give first.
        let (mut left, mut room) = (memory::Left::default(), memory::Room::new());
        while !waits.is_empty() || !left.is_empty() {
            self.step(|talk| {
                std::mem::take(&mut waits)
                    .into_iter()
                    .try_for_each(|page| self.owes(talk, page, &mut left, &mut room))?;
                self.answer_left(talk, &mut left, &mut room)
            })?;
            if left.is_empty() {
                break;
            }
            if self.is_done() {
                return Ok(false);
            }
            std::thread::sleep(NUDGE);
        }
        Ok(true)
    }

    /// Whether every other half was lost and the machine goes on without.
    pub fn is_alone(&self) -> bool {
        self.alone.load(Ordering::Acquire)
    }

    /// At home: one machine on one worker again. Every processor comes back,
    /// then every page that is not here alone.
    pub fn gather(self: &Arc<Self>) -> anyhow::Result<u64> {
        anyhow::ensure!(
            self.is_kept(),
            "the machine has more memory than this worker has room for"
        );
        while self.is_alone() && !self.is_done() {
            std::thread::sleep(Duration::from_millis(1));
        }
        if self.is_alone() && self.is_over() {
            return Ok(0);
        }
        if self.lets_go() {
            return Ok(0);
        }
        let _moving = lock(&self.moving);
        let back: Vec<_> = self
            .away()
            .into_iter()
            .map(|cpu| need::Move::Fetch(cpu as usize))
            .collect();
        for (_, made) in self.moved(&back) {
            made?;
        }
        self.empties_houses()?;
        let mut brought = 0;
        loop {
            let mut from = 0;
            let mut asked = 0u64;
            while let Some(page) = self.memory.next_not_sole(from)? {
                self.are_all_there()?;
                from = page + 1;
                let waits = self.step(|talk| {
                    if !talk.pages.is_asked(page) {
                        self.need(talk, page, pages::Need::Write)?;
                        asked += 1;
                    }
                    Ok(talk.pages.asked() >= AT_ONCE)
                })?;
                if waits {
                    self.wait_for(|talk| talk.pages.asked() < AT_ONCE / 2)?;
                }
            }
            if asked == 0 && self.line.lock().pages.asked() == 0 {
                break;
            }
            brought += asked;
            self.wait_for(|talk| talk.pages.asked() == 0)?;
        }
        self.joined()?;
        for way in 0..self.ways {
            self.say(way, Head::new(Kind::End), &[]);
            self.line.lock().ways[way].close();
        }
        Ok(brought)
    }

    /// At home, which has all that it needs to go on without any of the others: they
    /// are let go as if they were lost ([`lost`]), and what their processors did since they
    /// last said what they are is done once more here. So nobody waits while the
    /// pages come one by one: a machine of 4 GiB stood still for three seconds by that,
    /// each time that a server came back to it. False, and nothing is done, while one of
    /// them has something that home has not, or home could not make to its end what they
    /// asked of its devices.
    ///
    /// Here the line to each of them is cut, and no more. That they are lost is seen where
    /// it always is, by the thread that hears from that half: it has acted on all that it
    /// had taken in by then, and takes in nothing after. One that were given up by
    /// somebody else, while that thread gives its last page a place, would end the machine.
    fn lets_go(self: &Arc<Self>) -> bool {
        // What moves now ends first: a loss would not wait for it as long.
        drop(lock(&self.moving));
        let costs = self.if_lost().iter().any(Option::is_some);
        if costs || !self.reaches_devices() {
            return false;
        }
        let since = Instant::now();
        {
            let mut talk = self.line.lock();
            if !talk.ways.iter().any(talk::Way::is_there) {
                return false;
            }
            for way in talk.ways.iter_mut().filter(|way| way.is_there()) {
                way.is_lost("it is let go");
            }
        }
        while !self.is_done() && since.elapsed() < PATIENCE {
            std::thread::sleep(Duration::from_micros(100));
        }
        let is_whole = self.is_alone() && self.is_over();
        tracing::info!(is_whole, took = ?since.elapsed(), "the other halves are let go");
        is_whole
    }

    /// Has what nothing has written of the memory come home from where it has
    /// its place, all at once: most of it, perhaps.
    fn empties_houses(&self) -> anyhow::Result<()> {
        if self.rooms.is_none() {
            return Ok(());
        }
        let mut talk = self.line.lock();
        for way in &mut talk.ways {
            way.moved_out = false;
            way.say(Head::new(Kind::MoveOut), &[]);
        }
        self.ends(talk);
        let since = Instant::now();
        let waits = |way: &Way| way.is_there() && !way.moved_out;
        while self.line.lock().ways.iter().any(waits) {
            anyhow::ensure!(
                since.elapsed() < PATIENCE,
                "a half does not give back what nothing has written"
            );
            if let Some(why) = self.fallen() {
                anyhow::bail!("{why}");
            }
            std::thread::sleep(Duration::from_micros(100));
        }
        Ok(())
    }

    /// Every page is here alone: the memory is whole.
    fn joined(&self) -> anyhow::Result<()> {
        self.memory.join()?;
        self.over.store(true, Ordering::Release);
        self.serves_no_more();
        self.sight.ends();
        // No stand-in runs any more: their slot goes.
        let slot = lock(&self.slot).take();
        slot.map_or(Ok(()), |slot| slot.close(&self.vm))
    }
}
