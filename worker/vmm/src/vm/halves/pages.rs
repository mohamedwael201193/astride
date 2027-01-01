//! The rules by which the two halves pass a page, with nothing else in them:
//! no socket, no clock and no memory, so that every order in which things can
//! happen is gone through by the tests below.
//!
//! Of a page either one half may write it, or both may read it. A half that
//! needs more than it has asks, once, and every ask gets exactly one answer:
//! the page, or that it is gone already. Messages arrive in the order they
//! were sent. Far may also put a page back without being asked: that is no
//! answer, so an ask of home's that crossed it is answered still, and home
//! holds back far's next ask until it was. And home may send a page that it
//! alone has along with a processor that uses it, unasked as well: an ask of
//! far's that crossed it is answered too. Not one that far may have put back
//! while home said that it is old: home could not tell that word from one
//! about the page it sends. So far says now and then how many such words of
//! home's it heard, and until then home keeps those pages.
//!
//! Home writes a page that both read without waiting for far to give up its
//! copy: it says so, and writes. Far goes on reading what it has until it
//! hears that, and no longer: whatever it hears of home after the writing, it
//! hears after that the copy is old. So nothing at far can tell its last looks
//! at the old copy from looks before the writing, and the two halves are one
//! memory still, in which all happens in one order. Only one half may do so:
//! were far to as well, each could write and miss the other's writing. The
//! last test below goes through every short program of both halves for this.

/// How a half has a page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, PartialOrd, Ord)]
pub enum Has {
    #[default]
    Nothing,
    /// It may read it, as the other half may.
    Read,
    /// It alone has it.
    Write,
}

/// What a half needs a page for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Need {
    Read,
    Write,
}

impl Has {
    pub fn allows(self, need: Need) -> bool {
        matches!((self, need), (Self::Write, _) | (Self::Read, Need::Read))
    }
}

/// One page, as one half keeps it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Page {
    pub has: Has,
    /// What was asked of the other half and not answered yet.
    pub asked: Option<Need>,
    /// Needed for more while an ask was out: asked for with the answer, and not
    /// only once whoever waits has found that it came for less.
    pub again: Option<Need>,
    /// What the other half asked for and was not answered yet.
    pub owes: Option<Need>,
}

/// What one half says to the other of a page. The page's bytes go with a
/// `Give` and a `Back` unless the other half has them already (`bytes`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Says {
    Ask(Need),
    /// The answer: from now on the other half may do this with it.
    Give {
        need: Need,
        bytes: bool,
    },
    /// The answer: it went the other way already.
    Gone,
    /// Put back unasked: it is home's alone.
    Back {
        bytes: bool,
    },
    /// Sent along with a processor, unasked and with its bytes: far may do this
    /// with it.
    Along(Need),
    /// Home writes what both read, from now on: far's copy is old.
    Old,
}

/// What a half does on hearing something.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Does {
    pub says: Option<Says>,
    /// It has more of the page now: the bytes that came are laid, if any did,
    /// and whatever waits for the page here goes on.
    pub came: bool,
}

/// The rules were broken: a page would be in two hands, or in none.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("a half of the machine broke the rules of its pages: {0}")]
pub struct Broken(pub &'static str);

impl Page {
    pub fn home() -> Self {
        Self::with(Has::Write)
    }

    pub fn far() -> Self {
        Self::with(Has::Nothing)
    }

    fn with(has: Has) -> Self {
        Self {
            has,
            asked: None,
            again: None,
            owes: None,
        }
    }

    /// Something here needs the page: what to say, if anything. After an
    /// [`Says::Old`] home has it already.
    pub fn need(&mut self, need: Need, home: bool) -> Option<Says> {
        if self.has.allows(need) {
            return None;
        }
        if home && self.has == Has::Read {
            self.has = Has::Write;
            return Some(Says::Old);
        }
        if self.asked.is_some() {
            self.again = self.again.max(Some(need));
            return None;
        }
        self.asked = Some(need);
        Some(Says::Ask(need))
    }

    /// This half writes what both read, while it has not answered yet that the
    /// other half asked to write it: the answer brings the bytes.
    pub fn is_alone(&mut self) {
        if self.has == Has::Read {
            self.has = Has::Write;
        }
    }

    /// Whether what the other half asked for may be answered now. Home that
    /// asked to write what it reads goes first.
    pub fn may_answer(&self, home: bool) -> bool {
        self.owes.is_some() && !(home && self.asked.is_some())
    }

    /// Answers the ask of the other half: this one gives up what it must.
    pub fn answer(&mut self) -> Result<Says, Broken> {
        let need = self.owes.take().ok_or(Broken("an answer without an ask"))?;
        let had = self.has;
        Ok(match (had, need) {
            (Has::Nothing, _) => Says::Gone,
            (_, Need::Read) => {
                self.has = Has::Read;
                Says::Give {
                    need,
                    bytes: had == Has::Write,
                }
            }
            (_, Need::Write) => {
                self.has = Has::Nothing;
                Says::Give {
                    need,
                    bytes: had == Has::Write,
                }
            }
        })
    }

    /// Far has no more use for the page and gives it back before it is asked.
    pub fn put_back(&mut self) -> Option<Says> {
        if self.has == Has::Nothing || self.asked.is_some() || self.owes.is_some() {
            return None;
        }
        let bytes = self.has == Has::Write;
        self.has = Has::Nothing;
        Some(Says::Back { bytes })
    }

    /// Home sends the page along with a processor that is to go on over there,
    /// before far asks for it. `crossed`: far has not said yet that it heard
    /// that its copy was old.
    pub fn goes_along(&mut self, need: Need, crossed: bool) -> Option<Says> {
        if crossed || self.has != Has::Write || self.asked.is_some() || self.owes.is_some() {
            return None;
        }
        self.has = match need {
            Need::Read => Has::Read,
            Need::Write => Has::Nothing,
        };
        Some(Says::Along(need))
    }

    /// The other half said this. What to do at once; an ask of its is owed an
    /// answer, given when [`Page::may_answer`] and the half sees fit.
    pub fn hears(&mut self, says: Says, home: bool) -> Result<Does, Broken> {
        match says {
            Says::Ask(need) => {
                if self.owes.replace(need).is_some() {
                    return Err(Broken("two asks at once"));
                }
                Ok(Does::default())
            }
            Says::Give { need, bytes } => {
                if self.asked.take().is_none() {
                    return Err(Broken("an answer to nothing"));
                }
                if !bytes && self.has == Has::Nothing {
                    return Err(Broken("no bytes for a page that is not here"));
                }
                self.has = match need {
                    Need::Read if self.has == Has::Write => return Err(Broken("in two hands")),
                    Need::Read => Has::Read,
                    Need::Write => Has::Write,
                };
                Ok(self.answered(true, home))
            }
            Says::Gone => {
                if self.asked.take().is_none() {
                    return Err(Broken("an answer to nothing"));
                }
                Ok(self.answered(false, home))
            }
            // It crossed the word that the copy put back is old.
            Says::Back { bytes: false } if self.has == Has::Write => Ok(Does::default()),
            Says::Back { bytes } => {
                if self.has == Has::Write || (!bytes && self.has == Has::Nothing) {
                    return Err(Broken("put back what was never taken"));
                }
                self.has = Has::Write;
                Ok(Does {
                    says: None,
                    came: true,
                })
            }
            Says::Along(need) => {
                if home || self.has != Has::Nothing {
                    return Err(Broken("a page went along that was here"));
                }
                self.has = match need {
                    Need::Read => Has::Read,
                    Need::Write => Has::Write,
                };
                Ok(Does {
                    says: None,
                    came: true,
                })
            }
            Says::Old => {
                if home || self.has == Has::Write {
                    return Err(Broken("far's own page is said to be old"));
                }
                // Put back already, if it has none.
                self.has = Has::Nothing;
                Ok(Does::default())
            }
        }
    }

    /// Its ask was answered: what was needed since is asked for now.
    fn answered(&mut self, came: bool, home: bool) -> Does {
        let says = self.again.take().and_then(|need| self.need(need, home));
        Does { says, came }
    }
}

/// The pages of which home said that far's copy is old, until far says that it
/// heard: words are heard in the order they were said, so far says how many.
#[derive(Default)]
pub struct Olds {
    said: u64,
    left: std::collections::VecDeque<(u64, u64)>,
    last: std::collections::HashMap<u64, u64>,
}

impl Olds {
    pub fn says(&mut self, page: u64) {
        self.said += 1;
        self.left.push_back((self.said, page));
        self.last.insert(page, self.said);
    }

    /// Far heard this many in all.
    pub fn heard(&mut self, many: u64) {
        while let Some((number, page)) = self
            .left
            .front()
            .copied()
            .filter(|(number, _)| *number <= many)
        {
            self.left.pop_front();
            // It may have been said of the page again since.
            if self.last.get(&page) == Some(&number) {
                self.last.remove(&page);
            }
        }
    }

    /// Whether far may have put the page back before it heard.
    pub fn crossed(&self, page: u64) -> bool {
        self.last.contains_key(&page)
    }
}

/// The most halves that one can be joined with.
pub const MOST: usize = 15;

/// Every page of the machine as one half keeps it with each other half that it
/// speaks to, a byte each: with one, a machine of 32 GiB takes 8 MiB.
pub struct Pages {
    each: Vec<u8>,
    /// How many there are: the bytes of one page lie together.
    ways: usize,
    /// How many have an ask out.
    asked: usize,
}

pub(super) fn packed(page: Page) -> u8 {
    let need = |need: Option<Need>| match need {
        None => 0,
        Some(Need::Read) => 1,
        Some(Need::Write) => 2,
    };
    let has = match page.has {
        Has::Nothing => 0,
        Has::Read => 1,
        Has::Write => 2,
    };
    has | need(page.asked) << 2 | need(page.again) << 4 | need(page.owes) << 6
}

pub(super) fn unpacked(byte: u8) -> Page {
    let need = |at: u8| match byte >> at & 3 {
        0 => None,
        1 => Some(Need::Read),
        _ => Some(Need::Write),
    };
    Page {
        has: match byte & 3 {
            0 => Has::Nothing,
            1 => Has::Read,
            _ => Has::Write,
        },
        asked: need(2),
        again: need(4),
        owes: need(6),
    }
}

impl Pages {
    /// Of `many` pages, each kept so with each of as many as `ways`.
    pub fn new(many: u64, ways: usize, each: Page) -> Self {
        Self {
            each: vec![packed(each); usize::try_from(many).unwrap_or(0) * ways],
            ways,
            asked: 0,
        }
    }

    fn place(&self, page: u64) -> Result<std::ops::Range<usize>, Broken> {
        usize::try_from(page)
            .ok()
            .and_then(|page| page.checked_mul(self.ways))
            .and_then(|from| Some(from..from.checked_add(self.ways)?))
            .filter(|place| place.end <= self.each.len())
            .ok_or(Broken("no page of the machine's"))
    }

    /// The page as it is kept with one; none past the machine's memory, which
    /// only another half can name.
    pub fn with(&self, page: u64, way: usize) -> Result<Page, Broken> {
        self.each[self.place(page)?]
            .get(way)
            .map(|byte| unpacked(*byte))
            .ok_or(Broken("no half of the machine's"))
    }

    /// What this half itself may do with the page: the least of what it may by
    /// any.
    pub fn has(&self, page: u64) -> Result<Has, Broken> {
        let kept = self.each[self.place(page)?].iter();
        Ok(kept
            .map(|byte| unpacked(*byte).has)
            .min()
            .unwrap_or(Has::Write))
    }

    /// The next page from `from` on that this half has alone: for one that
    /// speaks to one other.
    pub fn next_alone(&self, from: u64) -> Option<u64> {
        const EACH: u64 = 0x0101_0101_0101_0101;
        debug_assert_eq!(self.ways, 1);
        let mut at = usize::try_from(from).ok()?;
        while at < self.each.len() {
            // Eight at a time, while none of them is.
            if let Some(eight) = self.each[at..].first_chunk::<8>() {
                let differ = u64::from_le_bytes(*eight) & (3 * EACH) ^ (2 * EACH);
                let none = differ.wrapping_sub(EACH) & !differ & (0x80 * EACH) == 0;
                if none {
                    at += 8;
                    continue;
                }
            }
            if self.each[at] & 3 == 2 {
                return Some(at as u64);
            }
            at += 1;
        }
        None
    }

    /// The pages that one of the others may have alone: of which this half has
    /// nothing by what it keeps with that one.
    pub fn not_here(&self, way: usize) -> Vec<u64> {
        self.held_so(way, Has::Nothing)
    }

    /// The pages that one of the others has to read beside this half.
    pub fn read_there(&self, way: usize) -> Vec<u64> {
        self.held_so(way, Has::Read)
    }

    /// The pages that this half has so by what it keeps with that one.
    fn held_so(&self, way: usize, has: Has) -> Vec<u64> {
        let code = packed(Page::with(has));
        let each = self.each.iter().skip(way).step_by(self.ways);
        each.enumerate()
            .filter(|(_, byte)| **byte & 3 == code)
            .map(|(page, _)| page as u64)
            .collect()
    }

    /// Whether any has been asked for the page and has not answered yet.
    pub fn is_asked(&self, page: u64) -> bool {
        self.place(page).is_ok_and(|place| {
            self.each[place]
                .iter()
                .any(|byte| unpacked(*byte).asked.is_some())
        })
    }

    /// Has `step`, one of the rules above, change how the page is kept with
    /// one.
    pub fn change<R>(
        &mut self,
        page: u64,
        way: usize,
        step: impl FnOnce(&mut Page) -> R,
    ) -> Result<R, Broken> {
        self.with(page, way)?;
        self.all(page, |each| step(&mut each[way]))
    }

    /// As [`Pages::change`], with all of them at once.
    pub fn all<R>(&mut self, page: u64, step: impl FnOnce(&mut [Page]) -> R) -> Result<R, Broken> {
        let place = self.place(page)?;
        let mut kept = [Page::home(); MOST];
        let kept = &mut kept[..self.ways];
        let bytes = &mut self.each[place];
        let asked = |kept: &[Page]| kept.iter().filter(|page| page.asked.is_some()).count();
        for (page, byte) in kept.iter_mut().zip(bytes.iter()) {
            *page = unpacked(*byte);
        }
        let before = asked(kept);
        let done = step(kept);
        self.asked = self.asked + asked(kept) - before;
        for (page, byte) in kept.iter().zip(bytes) {
            *byte = packed(*page);
        }
        Ok(done)
    }

    /// How many pages were asked for and have no answer yet, of any.
    pub fn asked(&self) -> usize {
        self.asked
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{HashMap, HashSet, VecDeque};

    use super::*;

    /// Two halves, what is on its way between them, and the page itself: each
    /// writing makes it another, and the bytes that go with a message are
    /// those the page had when it was sent.
    #[derive(Debug, Clone, PartialEq, Eq, Hash)]
    struct World {
        pages: [Page; 2],
        /// What each half still needs the page for.
        needs: [Option<Need>; 2],
        /// The host module has said what is needed, and says no more of the page
        /// until something of it comes: whoever waits is not heard again.
        told: [bool; 2],
        /// Whether the page was written since each half's bytes were what it
        /// is. That is all there is to know of them, however often it was.
        old: [bool; 2],
        /// With each word that carries the page, 1 if its bytes are old by now.
        /// One with no `Says` is far's: how many times it heard that its copy
        /// was old, since it said so last.
        wires: [VecDeque<(Option<Says>, u8)>; 2],
        /// How often home said that far's copy is old and does not know yet
        /// that far heard it, and how many far heard and has not said.
        olds: u8,
        heard: u8,
    }

    /// What a half sends by itself, asked by nobody, it sends while less than
    /// this is on its way, either way: it could be sent again and again. All
    /// that is an answer is always sent.
    const SENDS: usize = 3;

    /// Far says how often it heard so at the latest after this many.
    const OLDS: u8 = 2;

    fn carries(says: Option<Says>) -> bool {
        matches!(
            says,
            Some(Says::Give { bytes: true, .. } | Says::Back { bytes: true } | Says::Along(_))
        )
    }

    impl World {
        fn new() -> Self {
            Self {
                pages: [Page::home(), Page::far()],
                needs: [None; 2],
                told: [false; 2],
                old: [false; 2],
                wires: [VecDeque::new(), VecDeque::new()],
                olds: 0,
                heard: 0,
            }
        }

        fn say(&mut self, side: usize, says: Says) {
            self.olds += u8::from(says == Says::Old);
            let old = carries(Some(says)) && self.old[side];
            self.wires[side].push_back((Some(says), u8::from(old)));
        }

        /// A fault of this side finds the page not here as it needs it.
        fn tells(&mut self, side: usize, need: Need) {
            self.told[side] = true;
            if let Some(says) = self.pages[side].need(need, side == 0) {
                self.say(side, says);
            }
            // Home writes what both read at once.
            self.told[side] &= !self.pages[side].has.allows(need);
        }

        fn check(&self) {
            let has = [self.pages[0].has, self.pages[1].has];
            // Far reads on what it has until it hears that it is old.
            let unheard = self.wires[0]
                .iter()
                .any(|(says, _)| *says == Some(Says::Old));
            assert!(
                match has {
                    [Has::Write, Has::Read] => unheard,
                    [Has::Write, Has::Write] | [Has::Read, Has::Write] => false,
                    _ => true,
                },
                "in two hands: {self:?}"
            );
            for side in 0..2 {
                if has[side] != Has::Nothing && !(side == 1 && unheard) {
                    assert!(!self.old[side], "an old page is read: {self:?}");
                }
            }
            let coming = self.wires.iter().flatten().any(|(says, _)| {
                matches!(
                    says,
                    Some(
                        Says::Give {
                            need: Need::Write,
                            ..
                        } | Says::Back { .. }
                            | Says::Along(Need::Write)
                    )
                )
            });
            assert!(has != [Has::Nothing; 2] || coming, "in no hand: {self:?}");
            assert!(
                self.wires.iter().all(|wire| wire.len() <= 6),
                "words pile up: {self:?}"
            );
        }

        /// Everything that can happen next, each by itself.
        fn next(&self) -> Vec<(String, Self)> {
            let mut all = Vec::new();
            for side in 0..2 {
                for need in [Need::Read, Need::Write] {
                    if self.needs[side].is_none() {
                        let mut world = self.clone();
                        world.needs[side] = Some(need);
                        if !world.told[side] && !world.pages[side].has.allows(need) {
                            world.tells(side, need);
                        }
                        all.push((format!("{side} needs it to {need:?}"), world));
                    }
                }
                if let Some(need) = self.needs[side]
                    && self.pages[side].has.allows(need)
                {
                    let mut world = self.clone();
                    world.needs[side] = None;
                    if need == Need::Write {
                        // Every other copy is old from now on, for ever.
                        world.old = [side != 0, side != 1];
                        for (says, old) in world.wires.iter_mut().flatten() {
                            *old |= u8::from(carries(*says));
                        }
                    }
                    all.push((format!("{side} uses it"), world));
                }
                // It came for less, or went before what needs it used it.
                if let Some(need) = self.needs[side]
                    && !self.told[side]
                    && !self.pages[side].has.allows(need)
                {
                    let mut world = self.clone();
                    world.tells(side, need);
                    all.push((format!("{side} asks again"), world));
                }
                // The half looks ahead: it asks for what nobody waits for.
                if self.pages[side].has == Has::Nothing && self.pages[side].asked.is_none() {
                    let mut world = self.clone();
                    if let Some(says) = world.pages[side].need(Need::Read, side == 0) {
                        world.say(side, says);
                        all.push((format!("{side} asks ahead"), world));
                    }
                }
                if self.pages[side].may_answer(side == 0) {
                    let mut world = self.clone();
                    let says = world.pages[side].answer().expect("owed");
                    world.say(side, says);
                    all.push((format!("{side} answers"), world));
                }
                if let Some((says, bytes)) = self.wires[1 - side].front().copied() {
                    let mut world = self.clone();
                    world.wires[1 - side].pop_front();
                    let Some(says) = says else {
                        world.olds -= bytes;
                        all.push((format!("home hears that far heard it {bytes} times"), world));
                        continue;
                    };
                    world.heard += u8::from(says == Says::Old);
                    let does = world.pages[side]
                        .hears(says, side == 0)
                        .expect("by the rules");
                    if carries(Some(says)) {
                        world.old[side] = bytes == 1;
                    }
                    world.told[side] &= !does.came;
                    if world.heard >= OLDS {
                        world.wires[1].push_back((None, std::mem::take(&mut world.heard)));
                    }
                    if let Some(says) = does.says {
                        world.say(side, says);
                    }
                    all.push((format!("{side} hears {says:?}"), world));
                }
            }
            let mut world = self.clone();
            let sends = self.wires.iter().all(|wire| wire.len() < SENDS);
            if sends && let Some(says) = world.pages[1].put_back() {
                world.say(1, says);
                all.push(("far puts it back".into(), world));
            }
            if sends && self.heard > 0 {
                let mut world = self.clone();
                world.wires[1].push_back((None, std::mem::take(&mut world.heard)));
                all.push(("far says what it heard".into(), world));
            }
            for need in [Need::Read, Need::Write].into_iter().filter(|_| sends) {
                let mut world = self.clone();
                if let Some(says) = world.pages[0].goes_along(need, world.olds > 0) {
                    world.say(0, says);
                    all.push((format!("home sends it along to {need:?}"), world));
                }
            }
            all
        }
    }

    /// None of these can come from a half that keeps the rules: whoever says one is not gone on with.
    #[test]
    fn what_no_half_could_say_is_refused() {
        let page = |has, asked| Page {
            has,
            asked,
            ..Page::home()
        };
        let give = |need, bytes| Says::Give { need, bytes };
        for (mut page, says, why) in [
            (
                page(Has::Write, Some(Need::Write)),
                give(Need::Read, true),
                "in two hands",
            ),
            (
                page(Has::Nothing, Some(Need::Read)),
                give(Need::Read, false),
                "no bytes for a page that is not here",
            ),
            (
                page(Has::Read, None),
                give(Need::Write, true),
                "an answer to nothing",
            ),
            (
                page(Has::Write, None),
                Says::Back { bytes: true },
                "put back what was never taken",
            ),
            (
                page(Has::Nothing, None),
                Says::Back { bytes: false },
                "put back what was never taken",
            ),
        ] {
            assert_eq!(
                page.hears(says, true).err().map(|broken| broken.0),
                Some(why)
            );
        }
        for (has, home) in [(Has::Read, false), (Has::Nothing, true)] {
            assert!(
                page(has, None)
                    .hears(Says::Along(Need::Read), home)
                    .is_err()
            );
        }
        for (has, home) in [(Has::Write, false), (Has::Read, true)] {
            assert!(page(has, None).hears(Says::Old, home).is_err());
        }
        let mut read = page(Has::Read, None);
        assert!(
            read.hears(Says::Back { bytes: false }, true)
                .expect("it is")
                .came
        );
        assert_eq!(read.has, Has::Write);
    }

    #[test]
    fn what_both_read_becomes_one_halfs_alone_and_what_is_elsewhere_does_not() {
        for (had, has) in [
            (Has::Read, Has::Write),
            (Has::Write, Has::Write),
            (Has::Nothing, Has::Nothing),
        ] {
            let mut page = Page {
                has: had,
                ..Page::home()
            };
            page.is_alone();
            assert_eq!(page.has, has);
        }
    }

    #[test]
    fn in_every_order_a_page_is_in_one_hand_and_never_old_and_whoever_waits_gets_it() {
        let first = World::new();
        let mut seen: HashMap<World, usize> = HashMap::from([(first.clone(), 0)]);
        let mut worlds = vec![first];
        let mut before: Vec<Vec<usize>> = vec![Vec::new()];
        // How each was come to first, for the words of a failure.
        let mut how: Vec<(usize, String)> = vec![(0, String::new())];
        let mut at = 0;
        while at < worlds.len() {
            let world = worlds[at].clone();
            world.check();
            let next = world.next();
            assert!(!next.is_empty(), "nothing can happen: {world:?}");
            for (what, world) in next {
                let to = *seen.entry(world.clone()).or_insert_with(|| {
                    worlds.push(world);
                    before.push(Vec::new());
                    how.push((at, what));
                    worlds.len() - 1
                });
                before[to].push(at);
            }
            at += 1;
            assert!(worlds.len() < 3_000_000, "too many to go through");
        }
        // From wherever it is, a half that waits can still be served.
        for side in 0..2 {
            let mut good: VecDeque<usize> = (0..worlds.len())
                .filter(|at| worlds[*at].needs[side].is_none())
                .collect();
            let mut reach: HashSet<usize> = good.iter().copied().collect();
            while let Some(at) = good.pop_front() {
                for from in &before[at] {
                    if reach.insert(*from) {
                        good.push_back(*from);
                    }
                }
            }
            if let Some(mut at) = (0..worlds.len()).find(|at| !reach.contains(at)) {
                let end = &worlds[at];
                let mut steps = Vec::new();
                while at != 0 {
                    steps.push(how[at].1.as_str());
                    at = how[at].0;
                }
                steps.reverse();
                panic!(
                    "{side} may wait for ever once {}: {end:?}",
                    steps.join(", ")
                );
            }
        }
        println!("{} states, every one gone through", worlds.len());
    }

    #[test]
    fn what_is_needed_while_an_ask_is_out_is_asked_for_once_it_is_answered() {
        let mut page = Page::far();
        assert_eq!(page.need(Need::Read, false), Some(Says::Ask(Need::Read)));
        assert_eq!(page.need(Need::Write, false), None);
        let give = Says::Give {
            need: Need::Read,
            bytes: true,
        };
        let does = page.hears(give, false).expect("an answer");
        assert_eq!(does.says, Some(Says::Ask(Need::Write)));
    }

    #[test]
    fn the_pages_that_a_half_has_alone_are_found_among_the_others() {
        let mut pages = Pages::new(100, 1, Page::far());
        let alone = [0, 7, 8, 31, 40, 41, 99];
        for page in alone {
            pages
                .change(page, 0, |page| page.has = Has::Write)
                .expect("a page");
        }
        for page in [1, 9, 98] {
            pages
                .change(page, 0, |page| page.has = Has::Read)
                .expect("a page");
            pages
                .change(page, 0, |page| page.asked = Some(Need::Write))
                .expect("a page");
        }
        let found: Vec<u64> =
            std::iter::successors(pages.next_alone(0), |page| pages.next_alone(page + 1)).collect();
        assert_eq!(found, alone);
        let mut pages = Pages::new(10, 3, Page::home());
        for page in [2, 9] {
            pages
                .change(page, 1, |page| page.has = Has::Nothing)
                .expect("a page");
        }
        assert_eq!(pages.not_here(1), [2, 9]);
        assert!(pages.not_here(0).is_empty() && pages.not_here(2).is_empty());
        pages
            .change(4, 1, |page| page.has = Has::Read)
            .expect("a page");
        assert_eq!(
            (pages.read_there(1), pages.not_here(1)),
            (vec![4], vec![2, 9])
        );
        assert!(pages.read_there(0).is_empty());
    }

    #[test]
    fn a_word_crosses_until_far_heard_the_last_of_its_page() {
        let mut olds = Olds::default();
        olds.says(7);
        olds.says(8);
        olds.says(7);
        olds.heard(2);
        assert_eq!(
            (olds.crossed(7), olds.crossed(8), olds.crossed(9)),
            (true, false, false)
        );
        olds.heard(2);
        olds.heard(3);
        assert!(!olds.crossed(7) && olds.left.is_empty() && olds.last.is_empty());
    }

    #[test]
    fn a_page_kept_in_a_byte_is_the_same_page() {
        let needs = [None, Some(Need::Read), Some(Need::Write)];
        let mut pages = Pages::new(4, 2, Page::home());
        let mut seen = HashSet::new();
        for has in [Has::Nothing, Has::Read, Has::Write] {
            for asked in needs {
                for again in needs {
                    for owes in needs {
                        let page = Page {
                            has,
                            asked,
                            again,
                            owes,
                        };
                        pages.change(2, 1, |kept| *kept = page).expect("a page");
                        assert_eq!(pages.with(2, 1).expect("a page"), page);
                        assert_eq!(pages.has(2).expect("a page"), has, "the least");
                        assert_eq!(pages.is_asked(2), asked.is_some());
                        assert_eq!(pages.asked(), usize::from(asked.is_some()));
                        assert!(seen.insert(packed(page)));
                    }
                }
            }
        }
        for (page, way) in [(1, 1), (2, 0), (3, 0)] {
            assert_eq!(pages.with(page, way).expect("a page"), Page::home());
        }
        assert!(pages.with(4, 0).is_err() && pages.with(0, 2).is_err());
        assert!(pages.change(u64::MAX, 0, |_| ()).is_err() && pages.has(4).is_err());
    }

    /// One thing a short program does with one of two pages.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
    enum Op {
        Write(usize),
        Read(usize),
    }

    /// Both halves with two pages between them, each running a program: what
    /// each page holds on each side, and what each read has found.
    #[derive(Debug, Clone, PartialEq, Eq, Hash)]
    struct Two {
        pages: [[Page; 2]; 2],
        holds: [[u8; 2]; 2],
        wires: [VecDeque<(usize, Option<Says>, u8)>; 2],
        /// What far asked for on the line that is for that alone, each with how much it
        /// had said of the page before; and how much home has heard of each.
        asks: VecDeque<(usize, Need, u8)>,
        before: [u8; 2],
        turn: [u8; 2],
        /// It waits for that: were it not to, an ask could overtake its own page.
        heeds: bool,
        olds: [u8; 2],
        heard: [u8; 2],
        /// How many times a page may still go over unasked: each is one more
        /// thing that can happen at every step.
        unasked: u8,
        at: [usize; 2],
        found: [Vec<u8>; 2],
    }

    /// What a write writes: another number for each.
    fn written(side: usize, at: usize) -> u8 {
        (side * 4 + at + 1) as u8
    }

    impl Two {
        fn say(&mut self, side: usize, page: usize, says: Says) {
            self.olds[page] += u8::from(says == Says::Old);
            match says {
                Says::Ask(need) if side == 1 => {
                    self.asks.push_back((page, need, self.before[page]));
                }
                _ => {
                    self.before[page] += u8::from(side == 1);
                    self.wires[side].push_back((page, Some(says), self.holds[page][side]));
                }
            }
        }

        /// Home hears one of the asks: the first, or one that was early and is in turn now.
        fn is_asked(&self) -> Vec<Self> {
            let in_turn =
                |(page, _, before): &(usize, Need, u8)| !self.heeds || *before <= self.turn[*page];
            // Those that are early wait on their own; those behind them do not.
            let at = (0..self.asks.len()).filter(|at| in_turn(&self.asks[*at]));
            at.map(|at| {
                let mut world = self.clone();
                let (page, need, _) = world.asks.remove(at).expect("an ask");
                let does = world.pages[page][0]
                    .hears(Says::Ask(need), true)
                    .expect("by the rules");
                if let Some(says) = does.says {
                    world.say(0, page, says);
                }
                world
            })
            .collect()
        }

        fn next(&self, programs: [&[Op]; 2]) -> Vec<Self> {
            let mut all = Vec::new();
            for side in 0..2 {
                if let Some(op) = programs[side].get(self.at[side]) {
                    let (page, need) = match op {
                        Op::Write(page) => (*page, Need::Write),
                        Op::Read(page) => (*page, Need::Read),
                    };
                    let mut world = self.clone();
                    if world.pages[page][side].has.allows(need) {
                        match need {
                            Need::Write => world.holds[page][side] = written(side, self.at[side]),
                            Need::Read => world.found[side].push(world.holds[page][side]),
                        }
                        world.at[side] += 1;
                        all.push(world);
                    } else if let Some(says) = world.pages[page][side].need(need, side == 0) {
                        world.say(side, page, says);
                        all.push(world);
                    }
                }
                for page in 0..2 {
                    // Unasked: far puts back what it has, and home sends along
                    // what it alone has.
                    for need in [Need::Read, Need::Write] {
                        let mut world = self.clone();
                        let crossed = world.olds[page] > 0;
                        let says = match side {
                            0 => world.pages[page][side].goes_along(need, crossed),
                            _ => world.pages[page][side].put_back(),
                        };
                        if let Some(says) = says.filter(|_| self.unasked > 0) {
                            world.unasked -= 1;
                            world.say(side, page, says);
                            all.push(world);
                        }
                    }
                    if side == 1 && self.heard[page] > 0 {
                        let mut world = self.clone();
                        let heard = std::mem::take(&mut world.heard[page]);
                        world.wires[1].push_back((page, None, heard));
                        all.push(world);
                    }
                    if self.pages[page][side].may_answer(side == 0) {
                        let mut world = self.clone();
                        let says = world.pages[page][side].answer().expect("owed");
                        world.say(side, page, says);
                        all.push(world);
                    }
                }
                if let Some((page, says, holds)) = self.wires[1 - side].front().copied() {
                    let mut world = self.clone();
                    world.wires[1 - side].pop_front();
                    let Some(says) = says else {
                        world.olds[page] -= holds;
                        all.push(world);
                        continue;
                    };
                    world.heard[page] += u8::from(says == Says::Old);
                    world.turn[page] += u8::from(side == 0);
                    let does = world.pages[page][side]
                        .hears(says, side == 0)
                        .expect("by the rules");
                    if matches!(
                        says,
                        Says::Give { bytes: true, .. }
                            | Says::Back { bytes: true }
                            | Says::Along(_)
                    ) {
                        world.holds[page][side] = holds;
                    }
                    if let Some(says) = does.says {
                        world.say(side, page, says);
                    }
                    all.push(world);
                }
            }
            all.extend(self.is_asked());
            all.retain(|world| world.olds.iter().all(|olds| *olds <= OLDS));
            // What was heard of each page is all that counts, not how much it was.
            for world in &mut all {
                for page in 0..2 {
                    let least = world.turn[page];
                    world.turn[page] -= least;
                    world.before[page] -= least;
                    for ask in world.asks.iter_mut().filter(|ask| ask.0 == page) {
                        ask.2 = ask.2.saturating_sub(least);
                    }
                }
            }
            all
        }

        /// What both programs may find, in any order in which things happen.
        fn found(self, programs: [&[Op]; 2]) -> HashSet<[Vec<u8>; 2]> {
            let mut found = HashSet::new();
            let mut seen = HashSet::from([self.clone()]);
            let mut left = vec![self];
            while let Some(world) = left.pop() {
                if (0..2).all(|side| world.at[side] == programs[side].len()) {
                    found.insert(world.found.clone());
                    continue;
                }
                let next = world.next(programs);
                assert!(!next.is_empty(), "both wait for ever: {world:?}");
                for world in next {
                    if seen.insert(world.clone()) {
                        left.push(world);
                    }
                }
            }
            found
        }
    }

    /// What they may find in one memory, where one thing happens after another.
    fn in_one_memory(programs: [&[Op]; 2]) -> HashSet<[Vec<u8>; 2]> {
        let mut found = HashSet::new();
        let mut left = vec![([0u8; 2], [0usize; 2], [Vec::new(), Vec::new()])];
        while let Some((memory, at, seen)) = left.pop() {
            let mut ended = true;
            for side in 0..2 {
                let Some(op) = programs[side].get(at[side]) else {
                    continue;
                };
                ended = false;
                let (mut memory, mut at, mut seen) = (memory, at, seen.clone());
                match op {
                    Op::Write(page) => memory[*page] = written(side, at[side]),
                    Op::Read(page) => seen[side].push(memory[*page]),
                }
                at[side] += 1;
                left.push((memory, at, seen));
            }
            if ended {
                found.insert(seen);
            }
        }
        found
    }

    /// Every program of `length` steps with two pages.
    fn programs(length: usize) -> Vec<Vec<Op>> {
        const OPS: [Op; 4] = [Op::Write(0), Op::Write(1), Op::Read(0), Op::Read(1)];
        (0..length).fold(vec![Vec::new()], |all, _| {
            all.iter()
                .flat_map(|program: &Vec<Op>| {
                    OPS.map(|op| program.iter().copied().chain([op]).collect())
                })
                .collect()
        })
    }

    /// Each pair of programs, from each way the two pages may lie at first:
    /// what they find is what they could in one memory, and nothing that they
    /// could there is out of reach.
    fn are_one_memory(length: usize, unasked: u8, some: impl Fn(usize) -> bool) -> usize {
        are_as_one(length, unasked, some, true)
    }

    fn are_as_one(length: usize, unasked: u8, some: impl Fn(usize) -> bool, heeds: bool) -> usize {
        let at_first = [
            [Has::Write, Has::Nothing],
            [Has::Read, Has::Read],
            [Has::Nothing, Has::Write],
        ];
        let programs = programs(length);
        let mut pairs = 0;
        for (_, (home, far)) in programs
            .iter()
            .flat_map(|home| programs.iter().map(move |far| (home, far)))
            .enumerate()
            .filter(|(number, _)| some(*number))
        {
            let both = [home.as_slice(), far.as_slice()];
            let one = in_one_memory(both);
            for lies in 0..at_first.len() * at_first.len() {
                let page = |lies: usize| at_first[lies].map(Page::with);
                let first = Two {
                    pages: [page(lies % at_first.len()), page(lies / at_first.len())],
                    holds: [[0; 2]; 2],
                    wires: [VecDeque::new(), VecDeque::new()],
                    asks: VecDeque::new(),
                    before: [0; 2],
                    turn: [0; 2],
                    heeds,
                    olds: [0; 2],
                    heard: [0; 2],
                    unasked,
                    at: [0; 2],
                    found: [Vec::new(), Vec::new()],
                };
                let found = first.found(both);
                assert!(
                    found.is_subset(&one),
                    "home {home:?} and far {far:?} found {:?}, which one memory never shows",
                    found.difference(&one).collect::<Vec<_>>()
                );
                pairs += 1;
            }
        }
        pairs
    }

    #[test]
    fn every_short_program_of_both_halves_finds_what_it_could_in_one_memory() {
        let two = are_one_memory(2, 1, |number| number % 3 == 0);
        let three = are_one_memory(3, 0, |number| number % 40 == 0);
        println!("{two} pairs of two steps, {three} of three, every order of each");
    }

    /// An ask that is acted on before what its half had said of the page is no rule's: a
    /// half is given what it has, or asked for what it gave.
    #[test]
    fn were_an_ask_to_overtake_what_was_said_of_its_page_the_rules_would_break() {
        let goes = || are_as_one(2, 1, |number| number % 3 == 0, false);
        assert!(std::panic::catch_unwind(goes).is_err());
    }

    /// The same check sees it when the rule is broken: were far to write what
    /// both read without waiting as well, each could miss the other's writing.
    #[test]
    fn were_both_halves_to_write_without_waiting_it_would_not_be_one_memory() {
        let programs: [&[Op]; 2] = [&[Op::Write(0), Op::Read(1)], &[Op::Write(1), Op::Read(0)]];
        let one = in_one_memory(programs);
        let neither_sees = [vec![0], vec![0]];
        assert!(!one.contains(&neither_sees));
        // Both have both pages to read, and each writes one: had far the same
        // right, both would read on before either heard.
        let both = |side: usize| {
            let mut page = Page::with(Has::Read);
            assert!(page.need(Need::Write, side == 0).is_some());
            page.has
        };
        assert_eq!(
            (both(0), both(1)),
            (Has::Write, Has::Read),
            "home may, far asks"
        );
    }

    #[test]
    fn home_writes_at_once_what_both_read_and_far_is_answered_after() {
        let mut home = Page::with(Has::Read);
        let mut far = Page::with(Has::Read);
        let far_asks = far.need(Need::Write, false).expect("an ask");
        assert_eq!(home.need(Need::Write, true), Some(Says::Old));
        assert_eq!(home.has, Has::Write);
        home.hears(far_asks, true).expect("an ask");
        far.hears(Says::Old, false).expect("a word");
        assert_eq!((far.has, far.asked), (Has::Nothing, Some(Need::Write)));
        let given = home.answer().expect("owed");
        assert_eq!(
            given,
            Says::Give {
                need: Need::Write,
                bytes: true
            }
        );
        far.hears(given, false).expect("an answer");
        assert_eq!((home.has, far.has), (Has::Nothing, Has::Write));
    }
}
