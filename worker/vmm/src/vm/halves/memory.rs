//! How a page of the machine goes from one half to the other. Who has it is
//! for [`super::pages`] to say, and the host module maps no page here that the
//! rules do not give this half: both change in one step.

use std::io::Read;
use std::time::Instant;

use super::ahead::{Around, Runs};
use super::pages::{Has, Need, Page, Says};
use super::*;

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
/// How the host module says that a page came for a fault that has not used it
/// yet.
const WAITED_FOR: u32 = 8 | 16;
const UNUSED: u32 = 8;

/// What came of an ask of the other half's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Answer {
    Given,
    /// The page came a moment ago: it is left for what waits for it here.
    Fresh,
    /// The rules have this half's own ask answered first.
    Held,
}

/// The pages that the other half asked for and that were left for a moment,
/// with until when.
#[derive(Default)]
pub(super) struct Left(Vec<(u64, Instant)>);

impl Left {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// Room for one page each way.
pub(super) struct Room {
    pub came: Box<PageBuffer>,
    pub goes: Box<PageBuffer>,
}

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
        let mut room = Room::new();
        let (mut beat, mut said) = (Instant::now(), Instant::now());
        while !self.is_done() {
            if self.side == Side::Far && said.elapsed() >= SAYS {
                said = Instant::now();
                self.say_did()?;
            }
            if beat.elapsed() > BEATS {
                beat = Instant::now();
                self.beat()?;
            }
            let feeds = self.side == Side::Home && self.sends_fed(&mut room)?;
            let wait = if feeds { feeds::AFTER } else { SAYS / 4 };
            let count = match self.memory.wants(&mut wants, wait, self.awake_for()) {
                Ok(count) => count,
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(error).context("the host module gives no asks"),
            };
            if count == 0 {
                continue;
            }
            self.line.step(|talk| {
                for want in &wants[..count] {
                    let (page, need) = (
                        want >> 1,
                        if want & 1 == 1 {
                            Need::Write
                        } else {
                            Need::Read
                        },
                    );
                    self.need(talk, page, need)?;
                    match &mut talk.during {
                        Some(during) => during.push((page, need)),
                        None => talk.habit.stays(page),
                    }
                }
                // What is waited for is asked for first.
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
                    let mut next = runs.after(page, need, many);
                    if self.side == Side::Far {
                        next.extend(around.after(page, need, many));
                    }
                    for ahead in next {
                        if talk.pages.get(ahead)?.has == Has::Nothing {
                            self.need(talk, ahead, need)?;
                        }
                    }
                }
                Ok(())
            })?;
        }
        Ok(())
    }

    /// At home: sends the pages that were written a moment ago and that the
    /// far side is known to read next. Whether more are to go in a moment.
    fn sends_fed(&self, room: &mut Room) -> anyhow::Result<bool> {
        if !self.line.lock().feeds.is_waiting() {
            return Ok(false);
        }
        self.line.step(|talk| {
            // On a full line it is no sooner there than asked for.
            let has_room = talk.has_room(follows::ON_ITS_WAY);
            for page in talk.feeds.take(Instant::now()) {
                if has_room {
                    self.sends(talk, page, Need::Read, &mut room.goes)?;
                }
            }
            Ok(talk.feeds.is_waiting())
        })
    }

    /// Something here needs the page: asks for it, unless it was already.
    pub(super) fn need(&self, talk: &mut Talk, page: u64, need: Need) -> anyhow::Result<()> {
        // A page may have become a twin after a fault asked for it, which has
        // gone on.
        if !talk.twins.is_twin(page) {
            let home = self.side == Side::Home;
            let says = talk.pages.change(page, |page| page.need(need, home))?;
            self.says(talk, page, says)?;
        }
        Ok(())
    }

    fn says(&self, talk: &mut Talk, page: u64, says: Option<Says>) -> anyhow::Result<()> {
        match says {
            None => Ok(()),
            Some(Says::Ask(need)) => {
                self.counts.asked.fetch_add(1, Ordering::Relaxed);
                talk.since.insert(page, Instant::now());
                let head = Head {
                    how: Holds::from(need).code(),
                    at: page,
                    ..Head::new(Kind::Want)
                };
                talk.say(head, &[]);
                Ok(())
            }
            // It is said before the page may be written here: this step ends
            // before anything else can be said.
            Some(Says::Old) => {
                self.counts.old.fetch_add(1, Ordering::Relaxed);
                talk.olds.says(page);
                talk.feeds.wrote(page, Instant::now());
                talk.say(
                    Head {
                        at: page,
                        ..Head::new(Kind::Old)
                    },
                    &[],
                );
                self.memory
                    .come(page, Holds::Sole, &Came::AsItIs)
                    .with_context(|| format!("page {page:#x} cannot be written here"))
            }
            Some(other) => anyhow::bail!("{other:?} for a page that is needed"),
        }
    }

    /// Answers what the other half asked of the page, if the rules have that
    /// be now and, with `patient`, what waits for the page here has had it.
    pub(super) fn answer(
        &self,
        talk: &mut Talk,
        page: u64,
        patient: bool,
        room: &mut PageBuffer,
    ) -> anyhow::Result<Answer> {
        let kept = talk.pages.get(page)?;
        let Some(need) = kept.owes else {
            return Ok(Answer::Given);
        };
        if !kept.may_answer(self.side == Side::Home) {
            return Ok(Answer::Held);
        }
        let mut patient = patient;
        if patient
            && kept.has != Has::Nothing
            && talk.held.is_some_and(|until| Instant::now() < until)
        {
            return Ok(Answer::Fresh);
        }
        if kept.has != Has::Nothing && need == Need::Write && talk.twins.is_hot(page) {
            // From now on both may write it. It is this half's alone before
            // its entries are read and marked, and what was said before it
            // was a twin goes before it.
            self.memory.come(page, Holds::Sole, &Came::AsItIs)?;
            // Home may have shared it, and writes it from here on: should it
            // be no table any more, what it writes has to go with it.
            talk.pages.change(page, Page::is_alone)?;
            talk.settle();
            if let Some((table, entries)) = talk.twins.twin(page) {
                talk.pages.change(page, |page| *page = Page::home())?;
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
                talk.say(head, &body);
                // Whatever changes in it from here on is said after it.
                talk.compose();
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
            self.gives(talk, page, need, lent, room)?;
            return Ok(Answer::Given);
        }
        let says = talk.pages.change(page, Page::answer)??;
        anyhow::ensure!(
            says == Says::Gone,
            "page {page:#x} is given and is not here"
        );
        talk.tell(
            Head {
                at: page,
                ..Head::new(Kind::Gone)
            },
            &[],
        );
        Ok(Answer::Given)
    }

    /// Says that the page, which the host module has just given up, is given.
    fn gives(
        &self,
        talk: &mut Talk,
        page: u64,
        need: Need,
        lent: Lent,
        room: &PageBuffer,
    ) -> anyhow::Result<()> {
        let says = talk.pages.change(page, Page::answer)??;
        let Says::Give { bytes, .. } = says else {
            anyhow::bail!("page {page:#x} is here and is not given");
        };
        self.counts.lent.fetch_add(1, Ordering::Relaxed);
        let body: &[u8] = match lent {
            Lent::Bytes if bytes => &room.0,
            _ => &[],
        };
        if need == Need::Write && lent == Lent::Bytes {
            talk.twins.seen(page, &room.0);
        }
        let head = Head {
            how: Holds::from(need).code(),
            at: page,
            more: if bytes { 0 } else { AS_IT_IS },
            ..Head::new(Kind::Give)
        };
        talk.tell(head, body);
        Ok(())
    }

    /// On the far side: gives the page back before home asks for it. Whether
    /// anything here used it since it came.
    pub(super) fn put_back(
        &self,
        talk: &mut Talk,
        page: u64,
        room: &mut PageBuffer,
    ) -> anyhow::Result<Option<bool>> {
        if talk.twins.is_twin(page) {
            return Ok(None);
        }
        if talk.pages.get(page)?.owes.is_some() {
            self.answer(talk, page, false, room)?;
            return Ok(None);
        }
        let Some(says) = talk.pages.change(page, Page::put_back)? else {
            return Ok(None);
        };
        let used = self.memory.state(page)? & UNUSED == 0;
        let lent = self.memory.lend(page, Holds::Sole, false, room)?;
        talk.kept.remove(&page);
        let (how, body): (_, &[u8]) = match (says, lent) {
            (Says::Back { bytes: false }, _) => (Holds::Shared, &[]),
            (_, Lent::Bytes) => (Holds::Sole, &room.0),
            (_, Lent::Zeros) => (Holds::Sole, &[]),
            (_, other) => anyhow::bail!(
                "page {page:#x} is here by the rules and not in the host module ({other:?})"
            ),
        };
        let head = Head {
            how: how.code(),
            at: page,
            more: talk.heard_olds,
            ..Head::new(Kind::Back)
        };
        talk.tell(head, body);
        Ok(Some(used))
    }

    /// Answers the pages that were left for a moment, those whose time it is.
    pub(super) fn answer_left(
        &self,
        talk: &mut Talk,
        left: &mut Left,
        room: &mut Room,
    ) -> anyhow::Result<()> {
        let mut at = 0;
        let held = talk.held.is_some_and(|until| Instant::now() < until);
        while !held && at < left.0.len() {
            let (page, until) = left.0[at];
            match self.answer(talk, page, Instant::now() < until, &mut room.goes)? {
                Answer::Fresh => at += 1,
                Answer::Given | Answer::Held => {
                    left.0.swap_remove(at);
                }
            }
        }
        Ok(())
    }

    fn owes(
        &self,
        talk: &mut Talk,
        page: u64,
        left: &mut Left,
        room: &mut Room,
    ) -> anyhow::Result<()> {
        if self.answer(talk, page, true, &mut room.goes)? == Answer::Fresh {
            left.0.push((page, Instant::now() + LEFT_FOR));
        }
        Ok(())
    }

    /// The other half says something of one page.
    pub(super) fn hear_of_page(
        &self,
        talk: &mut Talk,
        head: &Head,
        from: &mut impl Read,
        left: &mut Left,
        room: &mut Room,
    ) -> anyhow::Result<()> {
        let page = head.at;
        match head.kind {
            Kind::Want => {
                if talk.twins.is_twin(page) {
                    // Asked for before the other half had its own.
                    return Ok(());
                }
                let need = need_of(head.how)?;
                if self.side == Side::Far {
                    talk.habit.wanted(page);
                }
                talk.pages.change(page, |page| {
                    page.hears(Says::Ask(need), self.side == Side::Home, false)
                })??;
                if self.side == Side::Home {
                    talk.feeds.asked(page, need, Instant::now());
                }
                self.owes(talk, page, left, room)
            }
            Kind::Give | Kind::Back | Kind::Along => {
                let need = need_of(head.how)?;
                let had = talk.pages.get(page)?.has;
                let (says, holds) = match head.kind {
                    Kind::Give => (
                        Says::Give {
                            need,
                            bytes: head.more != AS_IT_IS,
                        },
                        need.into(),
                    ),
                    Kind::Along => (Says::Along(need), need.into()),
                    // Given back unasked, it is home's alone: with its bytes,
                    // unless both had it to read.
                    _ => (
                        Says::Back {
                            bytes: need == Need::Write,
                        },
                        Holds::Sole,
                    ),
                };
                let what = match (head.bytes as usize, says) {
                    (0, Says::Back { bytes: false } | Says::Give { bytes: false, .. }) => {
                        Came::AsItIs
                    }
                    (0, _) => Came::Zeros,
                    (wire::PAGE, _) => {
                        from.read_exact(&mut room.came.0)?;
                        Came::Bytes(&room.came)
                    }
                    (other, _) => anyhow::bail!("a page of {other} bytes"),
                };
                if head.kind == Kind::Back {
                    talk.olds.heard(head.more);
                }
                let crossed = head.kind == Kind::Back && talk.olds.crossed(page);
                let does = talk.pages.change(page, |page| {
                    page.hears(says, self.side == Side::Home, crossed)
                })??;
                if !does.came && head.kind == Kind::Back {
                    return self.owes(talk, page, left, room);
                }
                anyhow::ensure!(does.came, "page {page:#x} came and is not had ({had:?})");
                self.memory
                    .come(page, holds, &what)
                    .with_context(|| format!("page {page:#x} cannot be laid"))?;
                if head.kind == Kind::Give {
                    self.came(talk, page, need);
                }
                self.says(talk, page, does.says)?;
                self.owes(talk, page, left, room)
            }
            Kind::Old => {
                talk.heard_olds += 1;
                if talk.twins.is_twin(page) {
                    return Ok(());
                }
                // What came for a processor that waits for it is left until
                // it had one look: this half hears nothing meanwhile, so it
                // is a look before the writing.
                let until = Instant::now() + LEFT_FOR;
                while !self.is_still()
                    && talk.pages.get(page)?.has == Has::Read
                    && self.memory.look(page, &mut room.goes)? & WAITED_FOR == WAITED_FOR
                    && Instant::now() < until
                {
                    std::hint::spin_loop();
                }
                let had = talk.pages.get(page)?.has;
                talk.pages.change(page, |page| {
                    page.hears(Says::Old, self.side == Side::Home, false)
                })??;
                if had != Has::Nothing {
                    let used = self.memory.state(page)? & UNUSED == 0;
                    if talk.fed.went(page, used) {
                        let head = Head {
                            at: page,
                            ..Head::new(Kind::Unused)
                        };
                        talk.say(head, &[]);
                    }
                    self.memory.lend(page, Holds::Sole, false, &mut room.goes)?;
                }
                Ok(())
            }
            Kind::Unused => {
                talk.feeds.unused(page);
                Ok(())
            }
            Kind::Gone => {
                let does = talk
                    .pages
                    .change(page, |page| page.hears(Says::Gone, self.side == Side::Home, false))??;
                talk.since.remove(&page);
                self.arrived(talk, page);
                self.says(talk, page, does.says)?;
                self.owes(talk, page, left, room)
            }
            Kind::Twin => self.hear_of_twin(talk, head, from, room),
            Kind::Untwin => {
                if self.side == Side::Home && !talk.twins.is_twin(page) {
                    // Both let go of it: it is home's.
                    return Ok(());
                }
                talk.twins.untwinned(page);
                // It is the other half's alone from now on.
                self.gone(talk, page, &mut room.goes)
            }
            Kind::Alone => {
                talk.twins.untwinned(page);
                Ok(())
            }
            Kind::Changed => {
                let body = wire::body(from, head)?;
                if !talk.twins.is_twin(page) {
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
                talk.twins.changed(page, &entries)
            }
            other => anyhow::bail!("{other:?} of a page"),
        }
    }

    /// A page asked for is here.
    fn came(&self, talk: &mut Talk, page: u64, need: Need) {
        let now = Instant::now();
        if let Some(since) = talk.since.remove(&page) {
            let took = u64::try_from((now - since).as_micros()).unwrap_or(u64::MAX);
            self.counts.came.fetch_add(1, Ordering::Relaxed);
            self.counts.came_us.fetch_add(took, Ordering::Relaxed);
        }
        if need == Need::Write {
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
    fn gone(&self, talk: &mut Talk, page: u64, room: &mut PageBuffer) -> anyhow::Result<()> {
        talk.pages.change(page, |page| *page = Page::far())?;
        talk.since.remove(&page);
        self.memory.lend(page, Holds::Sole, false, room)?;
        Ok(())
    }

    /// The other half made a table a twin: this half has it too from now on.
    fn hear_of_twin(
        &self,
        talk: &mut Talk,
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
        anyhow::ensure!(
            talk.pages.get(page)?.asked.is_some(),
            "page {page:#x} is made a twin and was not asked for"
        );
        self.arrived(talk, page);
        let table = twins::Table::of(head.how, head.more.checked_sub(1));
        if !talk.twins.is_named(page, &table) {
            // It was let go of here meanwhile: it is the other half's alone,
            // and asked for as any page is.
            self.gone(talk, page, &mut room.goes)?;
            talk.tell(
                Head {
                    at: page,
                    ..Head::new(Kind::Alone)
                },
                &[],
            );
            return self.need(talk, page, Need::Write);
        }
        talk.pages.change(page, |page| *page = Page::home())?;
        talk.since.remove(&page);
        self.memory
            .come(page, Holds::Sole, &Came::Bytes(&room.came))?;
        talk.twins.twinned(page, table, &entries);
        self.counts.twins.fetch_add(1, Ordering::Relaxed);
        Ok(())
    }
}
