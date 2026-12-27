//! How a machine begins to be on two workers, and how it is gathered on one.

use super::*;

/// How many pages are asked for at once as the machine is gathered.
const AT_ONCE: usize = 512;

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
}

impl Half {
    /// Begins the second half on the worker that waits at `with`: from now on
    /// each page is where it was last needed, all of them here at first.
    pub fn home(
        home: Home<'_>,
        with: &str,
        key: &str,
        run: impl Fn(&Access) -> Vec<u8> + Send + 'static,
        fallen: Box<dyn Fn(&str) + Send + Sync>,
    ) -> anyhow::Result<Arc<Self>> {
        use vm_memory::{GuestMemoryBackend, GuestMemoryRegion};
        let mut stream = TcpStream::connect(with).with_context(|| format!("cannot reach {with}"))?;
        watch(&stream)?;
        stream.set_read_timeout(Some(PATIENCE))?;
        let map = twins::Map(
            home.guest
                .iter()
                .map(|region| {
                    let vm_memory::GuestAddress(at) = region.start_addr();
                    twins::Stretch {
                        at,
                        size: region.len(),
                        offset: region.file_offset().map_or(0, |file| file.start()),
                        here: region.as_ptr().expose_provenance(),
                    }
                })
                .collect(),
        );
        let first = home
            .processors
            .first()
            .context("a machine without processors")?;
        let (top, levels) = arch::page_tables(first)?;
        let (tops, tables) = twins::kernel_tables(&map, top, levels);
        let setup = proto::HalvesSetup {
            levels: u32::from(levels),
            clock: home.vm.get_clock()?.clock,
            clock_at: arch::time_here().wrapping_add(home.time_offset),
            kernel: tops.map_or_else(Vec::new, |tops| tops.kernel.to_vec()),
            tables: tables
                .iter()
                .map(|(page, table)| proto::HalvesTable {
                    page: *page,
                    level: u32::from(table.level),
                    above: table.above,
                })
                .collect(),
            key: key.to_owned(),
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
        wire::send(&mut stream, Head::new(Kind::Hello), &setup.encode_to_vec())?;
        if let Some((_, bytes)) = home.assets {
            use std::io::Write;
            stream.write_all(bytes)?;
        }
        // The far half asks what time it is here until it knows it well.
        loop {
            let head = wire::receive(&mut stream)?;
            match head.kind {
                Kind::Time => wire::send(
                    &mut stream,
                    Head {
                        at: arch::time_here().wrapping_add(home.time_offset),
                        ..Head::new(Kind::Time)
                    },
                    &[],
                )?,
                Kind::Welcome => break,
                Kind::End => {
                    let why = wire::body(&mut stream, &head)?;
                    anyhow::bail!("the other worker refuses: {}", String::from_utf8_lossy(&why));
                }
                other => anyhow::bail!("{other:?} before a welcome"),
            }
        }
        let half = Arc::new(Self::new(
            Side::Home,
            home.vm,
            home.memory.clone(),
            &home.present,
            stream.try_clone()?,
            twins::Twins::new(map, tops, tables),
            home.time_offset,
            fallen,
        )?);
        half.serve(run)?;
        home.memory
            .part(true)
            .context("this worker's host module cannot keep a memory in two halves")?;
        half.start(stream)?;
        Ok(half)
    }

    fn wait_for(&self, what: impl Fn(&Talk) -> bool) -> anyhow::Result<()> {
        while !what(&self.line.lock()) {
            if let Some(why) = self.fallen() {
                anyhow::bail!("{why}");
            }
            std::thread::sleep(Duration::from_micros(50));
        }
        Ok(())
    }

    /// At home: one machine on one worker again. Every processor comes back,
    /// then every page that is not here alone.
    pub fn gather(self: &Arc<Self>) -> anyhow::Result<u64> {
        let _moving = lock(&self.moving);
        for cpu in self.away() {
            self.fetched(cpu as usize)?;
        }
        let mut brought = 0;
        loop {
            let mut from = 0;
            let mut asked = 0u64;
            while let Some(page) = self.memory.next_not_sole(from)? {
                if let Some(why) = self.fallen() {
                    anyhow::bail!("{why}");
                }
                from = page + 1;
                let waits = self.line.step(|talk| {
                    if talk.pages.get(page)?.asked.is_none() {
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
        self.memory.join()?;
        self.over.store(true, Ordering::Release);
        self.serves_no_more();
        self.say(Head::new(Kind::End), &[]);
        self.line.lock().close();
        // No stand-in runs any more: their slot goes.
        if let Some(slot) = lock(&self.slot).take() {
            slot.close(&self.vm)?;
        }
        Ok(brought)
    }
}
