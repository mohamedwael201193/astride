//! How a page of the machine goes from one half to the other. Who has it is
//! for [`super::pages`] to say, and the host module maps no page here that the
//! rules do not give this half: both change in one step.

use std::io::Read;
use std::time::Instant;

use super::ahead::{Around, Runs, Used};
use super::pages::{Has, Need, Page, Says};
use super::*;

/// The far half has one way, to home.
pub(super) const HOME: usize = 0;

impl From<Need> for Holds {
    fn from(need: Need) -> Self {
        match need {
            Need::Read => Self::Shared,
            Need::Write => Self::Sole,
        }
    }
}

fn need_of(code: u32) -> anyhow::Result<Need> {
    match Holds::of(code) {
        Some(Holds::Shared) => Ok(Need::Read),
        Some(Holds::Sole) => Ok(Need::Write),
        None => anyhow::bail!("a page passed on in no known way ({code})"),
    }
}

/// Said with a page that is given: the other half has its bytes already, and
/// gets the right to write them.
const AS_IT_IS: u64 = 1;
/// Said with a page that a far half gives: home has kept its bytes as they are.
const AS_KEPT: u64 = 2;
/// How long a processor that waited for a page is given for its first look at
/// it, before the page is taken as old.
const LOOKS_ONCE: Duration = Duration::from_micros(200);
/// How the host module says that a page came for a fault that has not used it
/// yet.
const WAITED_FOR: u32 = UNUSED | 16;
/// Nothing has used it since it came.
const UNUSED: u32 = 8;

/// What came of an ask of the other half's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Answer {
    Given,
    /// The page came a moment ago: it is left for what waits for it here.
    Fresh,
    /// The rules have an ask of this half's own answered first: with that it is
    /// seen to again.
    Held,
}

/// The pages that another half asked for and that were left for a moment, with
/// which one asked and until when.
#[derive(Default)]
pub(super) struct Left(Vec<(u64, usize, Instant)>);

impl Left {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Whether the time of one is up.
    pub fn is_due(&self) -> bool {
        !self.0.is_empty() && {
            let now = Instant::now();
            self.0.iter().any(|(_, _, until)| *until <= now)
        }
    }

    fn has(&self, page: u64, way: usize) -> bool {
        self.0
            .iter()
            .any(|(left, by, _)| (*left, *by) == (page, way))
    }
}

/// Room for one page each way.
pub(super) struct Room {
    pub came: Box<PageBuffer>,
    pub goes: Box<PageBuffer>,
}

/// How often it is said in the log what has crossed.
const COUNTS_EVERY: Duration = Duration::from_secs(2);

impl Room {
    pub fn new() -> Self {
        Self {
            came: Box::new(PageBuffer([0; wire::PAGE])),
            goes: Box::new(PageBuffer([0; wire::PAGE])),
        }
    }
}

impl Half {
    /// A thread of its own: asks the other half for each page this half's
    /// faults wait for, and for those that they will.
    pub(super) fn ask(&self) -> anyhow::Result<()> {
        let mut wants = [0u64; 64];
        let mut runs = Runs::default();
        let mut around = Around::default();
        let (mut beat, mut said) = (Instant::now(), Instant::now());
        let losses = virtax_host_module::losses(self.memory.file());
        let mut counted = Instant::now();
        while !self.is_done() {
            if counted.elapsed() >= COUNTS_EVERY {
                counted = Instant::now();
                tracing::debug!(counts = ?self.counts, "what has crossed");
            }
            if self.side == Side::Far && said.elapsed() >= SAYS {
                said = Instant::now();
                self.say_did()?;
            }
            if beat.elapsed() > BEATS {
                beat = Instant::now();
                self.beat()?;
                // The module gives a memory up by itself once nobody asked for its wants
                // for long, as after the whole worker stood still.
                anyhow::ensure!(
                    self.falling.load(Ordering::Acquire)
                        || virtax_host_module::losses(self.memory.file()) == losses,
                    "the host module counts what is not here of the memory as lost"
                );
            }
            let count = match self.memory.wants(&mut wants, SAYS / 4, self.awake_for()) {
                Ok(count) => count,
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(error).context("the host module gives no asks"),
            };
            if count == 0 {
                continue;
            }
            self.waits_for_room();
            let now = Instant::now();
            let mut chained = Vec::new();
            self.step(|talk| {
                for want in &wants[..count] {
                    let (page, mut need) = (
                        want >> 1,
                        if want & 1 == 1 {
                            Need::Write
                        } else {
                            Need::Read
                        },
                    );
                    // The ticks' pages are known to the rounds, which give them
                    // back.
                    if talk.during.is_none() {
                        let (whole, next) = talk.chains.after(page, need, now);
                        need = whole;
                        chained.extend(next);
                    }
                    self.need(talk, page, need)?;
                    if talk.pages.is_asked(page) {
                        talk.mine.insert(page);
                    }
                    match &mut talk.during {
                        Some(during) => during.push((page, need)),
                        None => talk.habit.stays(page),
                    }
                }
                // What is waited for is asked for first. And a guess takes nothing from whoever
                // reads the page with this half: that costs the other one a way there and back,
                // and as the page is here all along it never shows that the guess was wrong.
                for (page, need) in chained.drain(..) {
                    if !talk.twins.is_twin(page) && talk.pages.has(page)? == Has::Nothing {
                        self.counts.chained.fetch_add(1, Ordering::Relaxed);
                        self.need(talk, page, need)?;
                    }
                }
                for want in &wants[..count] {
                    let (page, need) = (
                        want >> 1,
                        if want & 1 == 1 {
                            Need::Write
                        } else {
                            Need::Read
                        },
                    );
                    let many = self.memory.size().0 >> 12;
                    self.counts.waits.fetch_add(1, Ordering::Relaxed);
                    if around.has_seen(page) {
                        self.counts.again.fetch_add(1, Ordering::Relaxed);
                    }
                    let mut next = runs.after(page, need, many);
                    if self.side == Side::Far {
                        next.extend(around.after(page, need, many));
                    }
                    for ahead in next {
                        if talk.pages.has(ahead)? == Has::Nothing {
                            self.need(talk, ahead, need)?;
                        }
                    }
                }
                Ok(())
            })?;
        }
        Ok(())
    }

    /// Something here needs the page: asks for it, unless it was already.
    pub(super) fn need(&self, talk: &mut Talk, page: u64, need: Need) -> anyhow::Result<()> {
        let mut said = Vec::new();
        match self.side {
            Side::Home => talk.pages.all(page, |each| {
                star::need(each, need, |way, says| said.push((way, says)));
            })?,
            // A page may have become a twin after a fault asked for it, which
            // has gone on.
            Side::Far if talk.twins.is_twin(page) => {}
            Side::Far => {
                let says = talk
                    .pages
                    .change(page, HOME, |page| page.need(need, false))?;
                said.extend(says.map(|says| (HOME, says)));
            }
        }
        self.says(talk, page, said)
    }

    /// Says what the rules have this half say of a page that it needs.
    fn says(&self, talk: &mut Talk, page: u64, said: Vec<(usize, Says)>) -> anyhow::Result<()> {
        let mut old = false;
        for (way, says) in said {
            let to = &mut talk.ways[way];
            match says {
                Says::Ask(need) => {
                    self.counts.asked.fetch_add(1, Ordering::Relaxed);
                    tracing::trace!(page, ?need, "asks");
                    talk.since.insert(page, Instant::now());
                    let head = Head {
                        how: Holds::from(need).code(),
                        at: page,
                        more: to.heard_made,
                        ..Head::new(Kind::Want)
                    };
                    to.asks(head);
                }
                // It is said before the page may be written here: this step
                // ends before anything else can be said.
                Says::Old => {
                    self.counts.old.fetch_add(1, Ordering::Relaxed);
                    old = true;
                    to.olds.says(page);
                    let head = Head {
                        at: page,
                        ..Head::new(Kind::Old)
                    };
                    to.say(head, &[]);
                }
                other => anyhow::bail!("{other:?} for a page that is needed"),
            }
        }
        if old && talk.pages.has(page)? == Has::Write {
            self.memory
                .come(page, Holds::Sole, &Came::AsItIs)
                .with_context(|| format!("page {page:#x} cannot be written here"))?;
        }
        Ok(())
    }

    /// Whether what `way` asked of the page may be answered now: at home, no
    /// other half has more of it than goes with that, or is asked to give it
    /// back first.
    fn may_answer(&self, talk: &mut Talk, page: u64, way: usize) -> anyhow::Result<bool> {
        if self.side == Side::Far {
            return Ok(talk
                .pages
                .change(page, way, |page| page.may_answer(false))?);
        }
        let mut said = Vec::new();
        let may = talk.pages.all(page, |each| {
            star::may_answer(each, way, |way, says| said.push((way, says)))
        })?;
        self.says(talk, page, said)?;
        Ok(may)
    }

    /// Answers what the half at the other end of `way` asked of the page, if
    /// the rules have that be now and, with `patient`, what waits for the page
    /// here has had it.
    pub(super) fn answer(
        &self,
        talk: &mut Talk,
        page: u64,
        way: usize,
        patient: bool,
        room: &mut PageBuffer,
    ) -> anyhow::Result<Answer> {
        let kept = talk.pages.with(page, way)?;
        let Some(need) = kept.owes else {
            return Ok(Answer::Given);
        };
        if !talk.ways[way].is_there() {
            talk.pages.change(page, way, |page| page.owes = None)?;
            return Ok(Answer::Given);
        }
        if kept.has != Has::Nothing
            && let Some(answer) = self.answers_with_table(talk, page, way)?
        {
            return Ok(answer);
        }
        if !self.may_answer(talk, page, way)? {
            return Ok(Answer::Held);
        }
        let mut patient = patient;
        if patient
            && self.side == Side::Far
            && kept.has == Has::Write
            && talk.quiet.is_some_and(|until| Instant::now() < until)
            // One that is as home was told goes with no lot, and holds up nobody here.
            // Most are that home gives out anew after a program here let go of them.
            && !(talk.is_kept && self.is_as_told(talk, page)?)
        {
            return Ok(Answer::Fresh);
        }
        if patient
            && kept.has != Has::Nothing
            && talk.held.is_some_and(|until| Instant::now() < until)
        {
            return Ok(Answer::Fresh);
        }
        if kept.has != Has::Nothing && need == Need::Write && talk.twins.is_hot(page, way) {
            // From now on both may write it.
            if self.makes_twin(talk, page, way)? {
                return Ok(Answer::Given);
            }
            patient = false;
        }
        if patient && let Some(until) = talk.kept.get(&page) {
            if Instant::now() < *until {
                return Ok(Answer::Fresh);
            }
            talk.kept.remove(&page);
        }
        if kept.has != Has::Nothing {
            if need == Need::Write || kept.has == Has::Write {
                self.was_guess(talk, page, room)?;
            }
            let lent = self
                .memory
                .lend(page, need.into(), patient, room)
                .with_context(|| format!("the host module does not lend page {page:#x}"))?;
            match lent {
                Lent::Bytes | Lent::Zeros => {}
                Lent::Fresh => return Ok(Answer::Fresh),
                Lent::NotHere => {
                    anyhow::bail!("page {page:#x} is here by the rules and not in the host module")
                }
            }
            self.gives(talk, page, way, need, lent, room)?;
            if lent == Lent::Zeros && self.side == Side::Far {
                self.gives_those_around(talk, page)?;
            }
            return Ok(Answer::Given);
        }
        let says = talk.pages.change(page, way, Page::answer)??;
        anyhow::ensure!(
            says == Says::Gone,
            "page {page:#x} is given and is not here"
        );
        // It tells of nothing but the page's own ways, and nobody has to wait
        // for it: a processor here may ask for the page again, and home sees to
        // that only after this.
        let head = Head {
            at: page,
            ..Head::new(Kind::Gone)
        };
        talk.ways[way].say(head, &[]);
        Ok(Answer::Given)
    }

    /// At home: what `way` asks for is a table that this half keeps with
    /// another one already. Then it keeps it with this one too, and the tables
    /// above it first: a table is a twin only under one that is. None when it
    /// is a page as any other.
    fn answers_with_table(
        &self,
        talk: &mut Talk,
        page: u64,
        way: usize,
    ) -> anyhow::Result<Option<Answer>> {
        if !talk.twins.is_twin(page) {
            return Ok(None);
        }
        // It may have been let go of here, with nothing said since.
        talk.twins.look();
        let mut tables = Vec::new();
        let mut next = Some(page);
        while let Some(at) = next.filter(|at| !talk.twins.is_with(*at, way)) {
            let Some(table) = talk.twins.table(at).filter(|_| talk.twins.is_twin(at)) else {
                return Ok(None);
            };
            if !talk.twins.is_named(at, &table) {
                // The one that keeps it with this half is to say that it let
                // go of it. Or this half did, a moment ago, and the next look
                // finds it: nobody would say anything of it then.
                return Ok(Some(Answer::Fresh));
            }
            tables.push(at);
            next = table.above;
        }
        for at in tables.into_iter().rev() {
            // An answer that is on its way still would come for a page that
            // both have by then.
            if talk.pages.with(at, way)?.asked.is_some() || !self.makes_twin(talk, at, way)? {
                return Ok(Some(Answer::Fresh));
            }
        }
        Ok(Some(Answer::Given))
    }

    /// Has the half at the other end of `way` keep the table in `page` as well:
    /// false when it is no table any more. Nothing but tables is kept with any
    /// other half meanwhile: what is kept with one is this half's to write.
    /// The other half may not have asked for it, or its ask may be on its way
    /// still: it asks no more once it hears this, and says how many of these
    /// words it heard.
    fn makes_twin(&self, talk: &mut Talk, page: u64, way: usize) -> anyhow::Result<bool> {
        // It is this half's alone before its entries are read and marked, and
        // what was said before it was a twin goes before it.
        self.memory.come(page, Holds::Sole, &Came::AsItIs)?;
        talk.told.leaves(page);
        // Home may have shared it, and writes it from here on: should it be no
        // table any more, what it writes has to go with it.
        talk.pages.change(page, way, Page::is_alone)?;
        talk.settle(way);
        let Some((table, entries)) = talk.twins.twin(page, way) else {
            return Ok(false);
        };
        talk.pages.change(page, way, |page| *page = Page::home())?;
        talk.since.remove(&page);
        self.counts.twins.fetch_add(1, Ordering::Relaxed);
        let body: Vec<u8> = entries
            .iter()
            .flat_map(|entry| entry.to_le_bytes())
            .collect();
        let head = Head {
            at: page,
            how: table.code(),
            more: table.above.map_or(0, |above| above + 1),
            ..Head::new(Kind::Twin)
        };
        let to = &mut talk.ways[way];
        to.made.says(page);
        to.alone.says(page);
        to.heeds.drops(page);
        to.at_hand.leaves(page);
        talk.ways[way].shows(head, &body);
        // What changed since its entries were taken down is said after it: with
        // a look here it would be found, go ahead, and be lost.
        talk.places(way);
        Ok(true)
    }

    /// Says that the page, which the host module has just given up, is given.
    fn gives(
        &self,
        talk: &mut Talk,
        page: u64,
        way: usize,
        need: Need,
        lent: Lent,
        room: &PageBuffer,
    ) -> anyhow::Result<()> {
        let is_known = self.leaves_as_known(talk, page, lent, room);
        let says = talk.pages.change(page, way, Page::answer)??;
        let Says::Give { bytes, .. } = says else {
            anyhow::bail!("page {page:#x} is here and is not given");
        };
        self.counts.lent.fetch_add(1, Ordering::Relaxed);
        tracing::trace!(page, way, ?need, is_known, "gives");
        // Somebody waits for it. Home may have these bytes on its disk alone, and the line is
        // quicker than that.
        let is_at_hand = is_known && !self.is_housed();
        let body: &[u8] = match lent {
            Lent::Bytes if bytes && !is_at_hand => &room.0,
            _ => &[],
        };
        if need == Need::Write && lent == Lent::Bytes {
            talk.twins.seen(page, &room.0);
        }
        let head = Head {
            how: Holds::from(need).code(),
            at: page,
            more: match (bytes, is_at_hand) {
                (true, true) => AS_KEPT,
                (true, false) => 0,
                (false, _) => AS_IT_IS,
            },
            ..Head::new(Kind::Give)
        };
        match is_known {
            true => talk.ways[way].tells_again(head, body),
            false => talk.ways[way].tell(head, body),
        }
        Ok(())
    }

    /// On the far side, of a page that has just been given up, with `holds` if there
    /// is more in it than zeros: whether home has these bytes, as they were in the last
    /// lot or before. However it goes, what home was told of it is forgotten: home may
    /// have others in its place from now on, and this half the same as before again.
    fn leaves_as_known(&self, talk: &mut Talk, page: u64, lent: Lent, holds: &PageBuffer) -> bool {
        let is_known = lent == Lent::Bytes && talk.is_kept && talk.told.has(page, holds);
        talk.told.leaves(page);
        self.counts
            .known
            .fetch_add(u64::from(is_known), Ordering::Relaxed);
        is_known
    }

    /// On the far side: gives the page back before home asks for it. Whether
    /// anything here used it since it came.
    pub(super) fn put_back(
        &self,
        talk: &mut Talk,
        page: u64,
        room: &mut PageBuffer,
    ) -> anyhow::Result<Option<Used>> {
        if talk.twins.is_twin(page) {
            return Ok(None);
        }
        if talk.pages.with(page, HOME)?.owes.is_some() {
            self.answer(talk, page, HOME, false, room)?;
            return Ok(None);
        }
        let Some(says) = talk.pages.change(page, HOME, Page::put_back)? else {
            return Ok(None);
        };
        let used = self.memory.look(page, room)? & UNUSED == 0;
        talk.chains.was(page, used);
        let lent = self.memory.lend(page, Holds::Sole, false, room)?;
        let is_known = self.leaves_as_known(talk, page, lent, room);
        talk.kept.remove(&page);
        let (how, body): (_, &[u8]) = match (says, lent) {
            (Says::Back { bytes: false }, _) => (Holds::Shared, &[]),
            (_, Lent::Bytes) if is_known => (Holds::Sole, &[]),
            (_, Lent::Bytes) => (Holds::Sole, &room.0),
            (_, Lent::Zeros) => (Holds::Sole, &[]),
            (_, other) => anyhow::bail!(
                "page {page:#x} is here by the rules and not in the host module ({other:?})"
            ),
        };
        let head = Head {
            how: how.code(),
            at: page,
            more: if is_known { AS_KEPT } else { 0 },
            ..Head::new(Kind::Back)
        };
        match is_known {
            true => talk.ways[HOME].tells_again(head, body),
            false => talk.ways[HOME].tell(head, body),
        }
        // What is sent as home has it already was not written.
        Ok(Some(match (used, how, is_known) {
            (false, ..) => Used::Not,
            (true, Holds::Sole, false) => Used::Wrote,
            (true, ..) => Used::Read,
        }))
    }

    /// The page goes from here. If it came for a guess, that was right if
    /// anything used it.
    fn was_guess(&self, talk: &mut Talk, page: u64, room: &mut PageBuffer) -> anyhow::Result<()> {
        if talk.chains.is_guess(page) {
            let used = self.memory.look(page, room)? & UNUSED == 0;
            self.counts
                .in_vain
                .fetch_add(u64::from(!used), Ordering::Relaxed);
            talk.chains.was(page, used);
        }
        Ok(())
    }

    /// Answers the pages that were left for a moment, those whose time it is.
    pub(super) fn answer_left(
        &self,
        talk: &mut Talk,
        left: &mut Left,
        room: &mut Room,
    ) -> anyhow::Result<()> {
        let mut at = 0;
        let mut next = Vec::new();
        let held = talk.held.is_some_and(|until| Instant::now() < until);
        while !held && at < left.0.len() {
            let (page, way, until) = left.0[at];
            match self.answer(talk, page, way, Instant::now() < until, &mut room.goes)? {
                Answer::Fresh => at += 1,
                Answer::Given | Answer::Held => {
                    left.0.swap_remove(at);
                    next.push(page);
                }
            }
        }
        // Another one may wait for it as well.
        next.into_iter()
            .try_for_each(|page| self.owes(talk, page, left, room))
    }

    /// Something of the page changed: those who asked for it are answered, the
    /// first one first, as far as they can be.
    pub(super) fn owes(
        &self,
        talk: &mut Talk,
        page: u64,
        left: &mut Left,
        room: &mut Room,
    ) -> anyhow::Result<()> {
        let mut at = 0;
        while let Some(way) = talk
            .waits
            .get(&page)
            .and_then(|waits| waits.get(at))
            .copied()
        {
            match self.answer(talk, page, way, true, &mut room.goes)? {
                Answer::Fresh if left.has(page, way) => {}
                Answer::Fresh => {
                    let until = Instant::now() + LEFT_FOR;
                    let until = talk.quiet.map_or(until, |quiet| quiet.max(until));
                    left.0.push((page, way, until));
                }
                Answer::Given | Answer::Held => {}
            }
            if talk.pages.with(page, way)?.owes.is_some() {
                // What the others want comes after what this one does.
                break;
            }
            if let Some(waits) = talk.waits.get_mut(&page) {
                waits.retain(|waits| *waits != way);
                at = 0;
                if waits.is_empty() {
                    talk.waits.remove(&page);
                }
            }
        }
        Ok(())
    }

    /// The half at the other end of `way` says something of one page.
    pub(super) fn hear_of_page(
        &self,
        talk: &mut Talk,
        way: usize,
        head: &Head,
        from: &mut impl Read,
        left: &mut Left,
        room: &mut Room,
    ) -> anyhow::Result<()> {
        // It is somebody else who says so: nothing is kept for a page that is none.
        anyhow::ensure!(
            head.at < self.memory.size().0 / wire::PAGE as u64,
            "{:?} of page {:#x}, which the machine does not have",
            head.kind,
            head.at
        );
        if head.kind == Kind::Want {
            let from = &mut talk.ways[way];
            from.made.heard(head.more);
            if from.made.crossed(head.at) || from.heeds.is_void(head) {
                // Asked for before the other half had its own.
                return Ok(());
            }
            if self.side == Side::Home && !from.heeds.is_in_turn(head) {
                anyhow::ensure!(!from.heeds.is_wrong, "it asks for one page again and again");
                return Ok(());
            }
        }
        self.hear_one(talk, way, head, from, left, room)?;
        if self.side == Side::Far {
            return Ok(());
        }
        // The asks that came by their own line before this.
        for ask in talk.ways[way].heeds.hears(head) {
            self.hear_one(talk, way, &ask, &mut std::io::empty(), left, room)?;
        }
        Ok(())
    }

    fn hear_one(
        &self,
        talk: &mut Talk,
        way: usize,
        head: &Head,
        from: &mut impl Read,
        left: &mut Left,
        room: &mut Room,
    ) -> anyhow::Result<()> {
        let page = head.at;
        let home = self.side == Side::Home;
        if home
            && !matches!(
                head.kind,
                // This one names the first page of a stretch, and that need not be one of
                // those that it is about: they are gone through as it is heard.
                Kind::Want | Kind::Kept | Kind::Part | Kind::Changed | Kind::Untouched
            )
        {
            talk.ways[way].at_hand.leaves(page);
        }
        match head.kind {
            Kind::Want => {
                if talk.twins.is_with(page, way) {
                    // Asked for before the other half had its own.
                    return Ok(());
                }
                let need = need_of(head.how)?;
                tracing::trace!(page, way, ?need, "is asked");
                if !home {
                    talk.habit.wanted(page);
                }
                talk.pages
                    .change(page, way, |page| page.hears(Says::Ask(need), home))??;
                talk.waits.entry(page).or_default().push(way);
                self.owes(talk, page, left, room)
            }
            Kind::Give | Kind::Back | Kind::Along => {
                let need = need_of(head.how)?;
                let had = talk.pages.has(page)?;
                let says = match head.kind {
                    Kind::Give => Says::Give {
                        need,
                        bytes: head.more != AS_IT_IS,
                    },
                    Kind::Along => Says::Along(need),
                    // Given back unasked, it is home's alone: with its bytes,
                    // unless both had it to read.
                    _ => Says::Back {
                        bytes: need == Need::Write,
                    },
                };
                let what = match (head.bytes as usize, says) {
                    (0, Says::Back { bytes: false } | Says::Give { bytes: false, .. }) => {
                        Came::AsItIs
                    }
                    (0, _) if head.more == AS_KEPT => {
                        anyhow::ensure!(home, "home keeps nothing on the far side");
                        Came::AsItIs
                    }
                    (0, _) => Came::Zeros,
                    (wire::PAGE, _) => {
                        from.read_exact(&mut room.came.0)?;
                        Came::Bytes(&room.came)
                    }
                    (other, _) => anyhow::bail!("a page of {other} bytes"),
                };
                let does = talk
                    .pages
                    .change(page, way, |page| page.hears(says, home))??;
                if !does.came && head.kind == Kind::Back {
                    return self.owes(talk, page, left, room);
                }
                anyhow::ensure!(does.came, "page {page:#x} came and is not had ({had:?})");
                if head.kind == Kind::Along && head.cpu != 0 {
                    self.came_after(head.cpu, page);
                }
                // What this half may do with it now is not all that this one
                // gave, when others have it to read as well.
                let has = talk.pages.has(page)?;
                if has != had || !matches!(what, Came::AsItIs) {
                    let holds = match has {
                        Has::Write => Holds::Sole,
                        Has::Read => Holds::Shared,
                        Has::Nothing => anyhow::bail!("page {page:#x} came from two halves"),
                    };
                    self.memory
                        .come(page, holds, &what)
                        .with_context(|| format!("page {page:#x} cannot be laid"))?;
                    // Whoever waits for it maps it, and of a guess it is to show whether
                    // anything uses it.
                    if !talk.mine.contains(&page) && !talk.chains.is_guess(page) {
                        self.sight.came(page);
                    }
                }
                if had == Has::Nothing {
                    self.lodges(talk, page);
                }
                if need == Need::Write
                    && talk.is_kept
                    && let Came::Bytes(holds) = &what
                {
                    talk.told.comes(page, holds);
                }
                if head.kind == Kind::Give {
                    self.came(talk, page, need);
                }
                self.says(
                    talk,
                    page,
                    does.says.map(|says| (way, says)).into_iter().collect(),
                )?;
                self.owes(talk, page, left, room)
            }
            Kind::Old => {
                talk.ways[way].heard_olds += 1;
                if talk.twins.is_twin(page) {
                    return Ok(());
                }
                // What came for a processor that waits for it is left until
                // it had one look: this half hears nothing meanwhile, so it
                // is a look before the writing. That is as long as a thread
                // takes to wake, or never: all others here wait for it too.
                let until = Instant::now() + LOOKS_ONCE;
                while !self.is_still()
                    && talk.pages.has(page)? == Has::Read
                    && self.memory.look(page, &mut room.goes)? & WAITED_FOR == WAITED_FOR
                    && Instant::now() < until
                {
                    std::hint::spin_loop();
                }
                let had = talk.pages.has(page)?;
                if had != Has::Nothing {
                    self.was_guess(talk, page, &mut room.goes)?;
                }
                talk.pages
                    .change(page, way, |page| page.hears(Says::Old, home))??;
                if had != Has::Nothing {
                    self.memory.lend(page, Holds::Sole, false, &mut room.goes)?;
                }
                Ok(())
            }
            Kind::Gone => {
                let does = talk
                    .pages
                    .change(page, way, |page| page.hears(Says::Gone, home))??;
                talk.since.remove(&page);
                talk.mine.remove(&page);
                self.arrived(talk, page);
                self.says(
                    talk,
                    page,
                    does.says.map(|says| (way, says)).into_iter().collect(),
                )?;
                self.owes(talk, page, left, room)
            }
            Kind::Twin => {
                self.hear_of_twin(talk, way, head, from, room)?;
                if talk.twins.is_twin(page) {
                    self.lodges(talk, page);
                }
                self.owes(talk, page, left, room)
            }
            Kind::Untwin => {
                if !talk.twins.is_with(page, way)
                    && (home || talk.pages.with(page, way)?.has == Has::Nothing)
                {
                    // Both let go of it: it is home's. Or this half has said
                    // that it did, and asks for it since as for any page.
                    return Ok(());
                }
                talk.twins.untwinned(page, way);
                // It is the other half's alone from now on.
                self.gone(talk, page, way, &mut room.goes)?;
                self.owes(talk, page, left, room)
            }
            Kind::Alone => {
                // That one half keeps it no more: that it was let go of was
                // said before, by the table above, and it may be a table again
                // that others keep. And it answers the last word that made it
                // one, or an older.
                let made = &mut talk.ways[way].alone;
                made.heard(head.more);
                if !made.crossed(page) {
                    talk.twins.parts(page, way);
                }
                self.owes(talk, page, left, room)
            }
            Kind::Kept => {
                anyhow::ensure!(home, "home keeps nothing on the far side");
                let holds = match head.bytes as usize {
                    0 => {
                        room.came.0.fill(0);
                        Came::Zeros
                    }
                    wire::PAGE => {
                        from.read_exact(&mut room.came.0)?;
                        Came::Bytes(&room.came)
                    }
                    other => anyhow::bail!("a page of {other} bytes"),
                };
                talk.ways[way].at_hand.is_whole(page, head.how, &room.came);
                if talk.pages.with(page, way)?.has != Has::Nothing {
                    // A table that both let go of: it is home's.
                    return Ok(());
                }
                self.memory
                    .keep(page, &holds)
                    .with_context(|| format!("page {page:#x} cannot be kept"))?;
                Ok(())
            }
            Kind::Part => {
                let body = wire::body(from, head)?;
                anyhow::ensure!(home, "home keeps nothing on the far side");
                let holds = talk.ways[way].at_hand.changes(page, &body)?;
                room.came.0.copy_from_slice(&holds.0);
                if talk.pages.with(page, way)?.has != Has::Nothing {
                    return Ok(());
                }
                self.memory
                    .keep(page, &Came::Bytes(&room.came))
                    .with_context(|| format!("page {page:#x} cannot be kept"))?;
                Ok(())
            }
            Kind::Untouched => {
                let body = wire::body(from, head)?;
                self.hear_of_untouched(talk, way, page, &body)?;
                // Somebody may have asked for one of them meanwhile.
                let end = page.saturating_add(virtax_host_module::Untouched::MANY);
                let waits = talk
                    .waits
                    .keys()
                    .filter(|waits| (page..end).contains(waits));
                let waits: Vec<u64> = waits.copied().collect();
                waits
                    .into_iter()
                    .try_for_each(|page| self.owes(talk, page, left, room))
            }
            Kind::Changed => {
                let body = wire::body(from, head)?;
                if !talk.twins.is_with(page, way) {
                    // This half let go of it, and the other had not heard so.
                    // Either the other has the page alone, with this in it, or
                    // it was this half's to let go of, and then the machine's
                    // kernel had taken the table out of use before: all that
                    // counts was heard before that.
                    return Ok(());
                }
                let entries: Vec<(u16, u64)> = body
                    .as_chunks::<10>()
                    .0
                    .iter()
                    .map(|bytes| {
                        let mut entry = [0; 8];
                        entry.copy_from_slice(&bytes[2..]);
                        (
                            u16::from_le_bytes([bytes[0], bytes[1]]),
                            u64::from_le_bytes(entry),
                        )
                    })
                    .collect();
                talk.twins.changed(page, &entries, way)
            }
            other => anyhow::bail!("{other:?} of a page"),
        }
    }

    /// A page asked for is here.
    fn came(&self, talk: &mut Talk, page: u64, need: Need) {
        let now = Instant::now();
        if let Some(since) = talk.since.remove(&page) {
            let took = u64::try_from((now - since).as_micros()).unwrap_or(u64::MAX);
            tracing::trace!(page, ?need, took, "came");
            self.counts.came.fetch_add(1, Ordering::Relaxed);
            self.counts.came_us.fetch_add(took, Ordering::Relaxed);
        }
        if talk.mine.remove(&page) && need == Need::Write {
            if talk.kept.len() > 4096 {
                talk.kept.retain(|_, until| *until > now);
            }
            talk.kept.insert(page, now + KEPT_FOR);
        }
        self.arrived(talk, page);
    }

    fn arrived(&self, talk: &mut Talk, page: u64) {
        if talk.awaited.remove(&page) && talk.awaited.is_empty() {
            self.all_came.notify_all();
        }
    }

    /// This half has nothing of the page any more, nor asks for it.
    fn gone(
        &self,
        talk: &mut Talk,
        page: u64,
        way: usize,
        room: &mut PageBuffer,
    ) -> anyhow::Result<()> {
        talk.told.leaves(page);
        // What was asked for of a twin was asked for before it was one.
        talk.pages.change(page, way, |page| *page = Page::far())?;
        talk.since.remove(&page);
        self.memory.lend(page, Holds::Sole, false, room)?;
        Ok(())
    }

    /// The other half made a table a twin: this half has it too from now on.
    fn hear_of_twin(
        &self,
        talk: &mut Talk,
        way: usize,
        head: &Head,
        from: &mut impl Read,
        room: &mut Room,
    ) -> anyhow::Result<()> {
        let page = head.at;
        anyhow::ensure!(
            head.bytes as usize == wire::PAGE,
            "a table of {} bytes",
            head.bytes
        );
        from.read_exact(&mut room.came.0)?;
        let mut entries = Box::new([0u64; 512]);
        for (entry, bytes) in entries.iter_mut().zip(room.came.0.as_chunks::<8>().0) {
            *entry = u64::from_le_bytes(*bytes);
        }
        // Home sends the tables above one that was asked for as well.
        anyhow::ensure!(
            talk.pages.has(page)? != Has::Write || talk.pages.with(page, way)?.asked.is_some(),
            "page {page:#x} is made a twin and is this half's alone"
        );
        talk.ways[way].heard_made += 1;
        talk.mine.remove(&page);
        self.arrived(talk, page);
        let table = twins::Table::of(head.how, head.more.checked_sub(1));
        if !talk.twins.was_named(page, &table) {
            // It was let go of here meanwhile, or named again with nothing
            // said of it: it is the other half's alone, and asked for as any
            // page is.
            self.gone(talk, page, way, &mut room.goes)?;
            let head = Head {
                at: page,
                more: talk.ways[way].heard_made,
                ..Head::new(Kind::Alone)
            };
            talk.ways[way].tell(head, &[]);
            return self.need(talk, page, Need::Write);
        }
        talk.pages.change(page, way, |page| *page = Page::home())?;
        talk.since.remove(&page);
        self.memory
            .come(page, Holds::Sole, &Came::Bytes(&room.came))?;
        talk.twins.twinned(page, table, &entries, way);
        self.counts.twins.fetch_add(1, Ordering::Relaxed);
        Ok(())
    }
}
