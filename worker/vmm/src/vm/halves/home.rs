//! How a machine begins to be on two workers, and how it is gathered on one.

use super::pages::Has;
use super::*;

/// How often it is looked whether the machine's kernel has started, and what it
/// never writes may be sent.
const CODE_EVERY: Duration = Duration::from_millis(500);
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
    /// Where the memory of the lent processors' node begins, if they are one.
    pub node: Option<u64>,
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
        let mut stream =
            TcpStream::connect(with).with_context(|| format!("cannot reach {with}"))?;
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
            kernel: tops.map_or_else(Vec::new, |tops| tops.kernel.to_vec()),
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
        wire::send(&mut stream, Head::new(Kind::Hello), key.as_bytes())?;
        wire::send(
            &mut stream,
            Head::new(Kind::Machine),
            &setup.encode_to_vec(),
        )?;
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
                    anyhow::bail!(
                        "the other worker refuses: {}",
                        String::from_utf8_lossy(&why)
                    );
                }
                other => anyhow::bail!("{other:?} before a welcome"),
            }
        }
        let begun = Begun {
            side: Side::Home,
            vm: home.vm,
            memory: home.memory.clone(),
            present: &home.present,
            stream: stream.try_clone()?,
            twins: twins::Twins::new(map, tops, tables),
            time_offset: home.time_offset,
            node: home.node,
        };
        let half = Arc::new(Self::new(begun, fallen)?);
        half.serve(run)?;
        home.memory
            .part(true)
            .context("this worker's host module cannot keep a memory in two halves")?;
        half.start(stream)?;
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
            if let Some(why) = self.fallen() {
                anyhow::bail!("{why}");
            }
            std::thread::sleep(Duration::from_micros(50));
        }
        Ok(())
    }

    /// The other half is gone, for `why`. Whether the machine loses nothing by
    /// it, and goes on here: no processor of it was there or on its way, and
    /// of every page this half has at least what both had to read. The far half
    /// gives home what it alone has as soon as no processor is left there, so
    /// that this holds whenever the machine does not use what it is lent.
    pub(super) fn goes_on_alone(self: &Arc<Self>, why: &str) -> bool {
        if self.side != Side::Home {
            return false;
        }
        if self.alone.load(Ordering::Acquire) {
            return true;
        }
        let Ok(moving) = self.moving.try_lock() else {
            return false;
        };
        let mut talk = self.line.lock();
        let many = self.memory.size().0 >> 12;
        let has = |page| {
            talk.pages
                .get(page)
                .is_ok_and(|page| page.has != Has::Nothing)
        };
        if self.is_done() || !self.away().is_empty() || !(0..many).all(has) {
            return false;
        }
        self.alone.store(true, Ordering::Release);
        // From here on nothing that is said goes anywhere.
        talk.leave();
        drop((talk, moving));
        tracing::warn!(
            why,
            "the other half is gone and had nothing of the machine: it goes on here"
        );
        let half = self.clone();
        let joins = move || {
            if let Err(error) = half.join_alone() {
                tracing::error!("the memory cannot be made whole: {error:#}");
                half.alone.store(false, Ordering::Release);
                half.fall(&format!("{error:#}"));
            }
        };
        if let Err(error) = std::thread::Builder::new()
            .name("virtax-alone".into())
            .spawn(joins)
        {
            tracing::error!(%error, "no thread to make the memory whole on");
            self.alone.store(false, Ordering::Release);
            return false;
        }
        true
    }

    /// Whether the other half was lost and the machine goes on without.
    pub fn is_alone(&self) -> bool {
        self.alone.load(Ordering::Acquire)
    }

    /// What both had to read is this half's alone from now on.
    fn join_alone(&self) -> anyhow::Result<()> {
        let _moving = lock(&self.moving);
        loop {
            let (mut from, mut left) = (0, false);
            while let Some(page) = self.memory.next_not_sole(from)? {
                from = page + 1;
                left = true;
                self.line.step(|talk| {
                    talk.pages
                        .change(page, |page| *page = pages::Page::home())?;
                    self.memory.come(page, Holds::Sole, &Came::AsItIs)?;
                    Ok(())
                })?;
            }
            if !left {
                break;
            }
        }
        self.joined()
    }

    /// At home: one machine on one worker again. Every processor comes back,
    /// then every page that is not here alone.
    pub fn gather(self: &Arc<Self>) -> anyhow::Result<u64> {
        while self.is_alone() && !self.is_done() {
            std::thread::sleep(Duration::from_millis(1));
        }
        if self.is_alone() && self.is_over() {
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
        self.joined()?;
        self.say(Head::new(Kind::End), &[]);
        self.line.lock().close();
        Ok(brought)
    }

    /// Every page is here alone: the memory is whole.
    fn joined(&self) -> anyhow::Result<()> {
        self.memory.join()?;
        self.over.store(true, Ordering::Release);
        self.serves_no_more();
        // No stand-in runs any more: their slot goes.
        let slot = lock(&self.slot).take();
        slot.map_or(Ok(()), |slot| slot.close(&self.vm))
    }
}
