//! Page tables that several halves keep at once, gone through in every order.
//!
//! The tests of [`super::star`] leave out the page tables that home and any
//! number of far halves each keep one of their own of ([`super::twins`]). Here
//! is one page that the machine's kernel uses as such a table, lets go of, uses
//! as data and makes a table again, on home and up to two far halves, with all
//! the words that go between them of it. A [`Step`] does what `memory.rs` and
//! `talk.rs` do, by the same names and in the same order; [`Keeps`] is what
//! [`super::twins::Twins`] has of the page, and a test below gives both the
//! same orders. Every world that can come to be is gone through, and in each:
//!
//! - no word breaks the rules, and the rules and the host module have the page
//!   the same way;
//! - the lock of the machine's kernel comes with the table and the entry above
//!   it as whoever had it before left them, and data is in one hand to write or
//!   in several to read, never old;
//! - no two sides think that the page is theirs alone;
//! - whoever waits for the page gets it by what is on its way already.
//!
//! Any far half may be lost at any moment, and both may, one while home sees to
//! the other. Then the machine ends, or home and the other one go on by the same
//! rules, step by step as in `home.rs` (`goes_on_without`), and where home takes
//! itself for the whole machine it has all of it.
//!
//! What the machine's kernel does and what it does not: it changes a table and
//! the entry that names it with a lock, which is one word that goes from side
//! to side as any page would. A page that was let go of is something else only
//! once each side that walked it has had the lock since: the kernel interrupts
//! them for that.
//!
//! Left out are:
//!
//! - More than one lock. Two halves that change two entries of one table at
//!   once are for the tests of `twins.rs`, as the marks are that processors set.
//! - More than one table. The one above is always kept by all, and of one below
//!   there is only that a far half may ask for it, which has home make this one
//!   a twin with it first. No address space ends, and no table moves.
//! - What a memory of parts does: it asks for pages and sends them along as
//!   here.
//! - Of a half that is lost, how home knows whether what it had alone was more
//!   than programs' memory (`lost.rs`), and what the kernel does for that. Here
//!   data that was there alone may have been either.
//! - Time. What is left for a moment is seen to at any time later, and whether
//!   a table was asked for often enough goes both ways.
//! - Processors that do more than one thing in the middle of a step, or
//!   anything while the look goes from one table to the next.
//! - The counts of `Twin` and `Old`: with one page, a count comes to whether the
//!   last of these words was heard when something was said. That is kept with
//!   the word itself, and a test below holds it against the real counts.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::atomic::{AtomicU32, AtomicU64, AtomicUsize, Ordering};

use super::pages::{Broken, Has, Need, Page, Says, packed, unpacked};
use super::{star, twins};

/// Home, which is side 0, and the far halves: so many sides at the most.
const SIDES: usize = 3;
/// The one way of a far half.
const HOME: usize = 0;
/// So many words are on one wire at the most.
const LONG: usize = 10;

/// What [`super::twins::Twins`] has of the page, and of the entry above that
/// names it: a bit for each way where there is one thing for each.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, PartialOrd, Ord)]
struct Keeps {
    with: u8,
    known: bool,
    /// The entry above names the page: now, and at the last look.
    named: bool,
    agreed: bool,
    /// Its own entries are not what they were at the last look.
    changed: bool,
    /// Not told yet: that it ended, that the entry above changed, and that its
    /// own did.
    ended: u8,
    above: u8,
    inside: u8,
}

/// [`super::twins::News`] for one way, in the order in which it is said.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct News {
    ended: bool,
    above: Option<bool>,
    inside: bool,
}

impl Keeps {
    fn is_twin(&self) -> bool {
        self.with != 0
    }

    fn is_with(&self, way: usize) -> bool {
        self.with >> way & 1 == 1
    }

    fn end(&mut self, keep: u8) {
        let told = self.with & !keep;
        self.ended |= told;
        self.inside &= !told;
        self.with &= keep;
        self.changed &= self.is_twin();
        self.known = false;
    }

    /// `all`: the bits of all ways, since all keep the table above.
    fn look(&mut self, all: u8) {
        let above = self.named != self.agreed;
        if above {
            if self.agreed {
                self.end(0);
            }
            self.agreed = self.named;
            self.above |= all;
        }
        if self.changed && self.named {
            self.changed = false;
            self.inside |= self.with;
        }
        self.known |= above && self.named;
    }

    fn news(&mut self, way: usize) -> News {
        let take = |of: &mut u8| {
            let was = *of >> way & 1 == 1;
            *of &= !(1 << way);
            was
        };
        News {
            ended: take(&mut self.ended),
            above: take(&mut self.above).then_some(self.agreed),
            inside: take(&mut self.inside),
        }
    }

    /// Whether it is a table still, and so a twin with this way from now on.
    fn twin(&mut self, way: usize) -> bool {
        let is_table = self.is_twin() || self.known;
        self.with |= u8::from(is_table) << way;
        is_table
    }

    fn twinned(&mut self, way: usize) -> Result<(), Broken> {
        if self.is_twin() {
            return Err(Broken("one page is two twins"));
        }
        self.known = true;
        self.with = 1 << way;
        self.changed = false;
        Ok(())
    }

    fn parts(&mut self, way: usize) {
        self.inside &= !(1 << way);
        self.with &= !(1 << way);
        self.changed &= self.is_twin();
    }

    fn untwinned(&mut self, way: usize) {
        self.parts(way);
        self.end(1 << way);
    }

    /// `Twins::changed` for the table above. The lock keeps two from changing
    /// one thing at once: `crossed` counts that, and here it must not be.
    fn hears_above(&mut self, named: bool, way: usize, all: u8) -> Result<(), Broken> {
        if self.named != self.agreed || self.above >> way & 1 == 1 {
            return Err(Broken("two changed the entry above"));
        }
        let was = std::mem::replace(&mut self.agreed, named);
        self.named = named;
        self.above |= all & !(1 << way);
        if was && !named && (self.known || self.is_twin()) {
            self.end(1 << way);
        }
        self.known |= named;
        Ok(())
    }

    /// `Twins::changed` for the table itself.
    fn hears_inside(&mut self, way: usize) -> Result<(), Broken> {
        if self.changed || self.inside >> way & 1 == 1 {
            return Err(Broken("two changed the table"));
        }
        self.inside |= self.with & !(1 << way);
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Word {
    Says(Says),
    /// An ask that its half made before it heard the last `Twin`.
    Void(Need),
    Twin,
    Untwin,
    /// Whether it answers the last `Twin`, and not one before it.
    Alone(bool),
    /// `Changed`, of the table itself, and of the one above: whether that names
    /// the page now.
    Inside,
    Above(bool),
    /// Far says that it heard the last `Old`.
    Heard,
    /// The lock of the machine's kernel.
    Lock,
}

/// The words with which the page's bytes go have the first numbers.
const WITH_BYTES: std::ops::RangeInclusive<u8> = 1..=7;

impl Word {
    fn code(self) -> u8 {
        match self {
            Self::Says(Says::Give { need, bytes: true }) => 1 + need as u8,
            Self::Says(Says::Along(need)) => 3 + need as u8,
            Self::Says(Says::Back { bytes: true }) => 5,
            Self::Twin => 6,
            Self::Inside => 7,
            Self::Says(Says::Give { need, bytes: false }) => 8 + need as u8,
            Self::Says(Says::Ask(need)) => 10 + need as u8,
            Self::Void(need) => 12 + need as u8,
            Self::Says(Says::Back { bytes: false }) => 14,
            Self::Says(Says::Gone) => 15,
            Self::Says(Says::Old) => 16,
            Self::Untwin => 17,
            Self::Alone(last) => 18 + u8::from(last),
            Self::Above(named) => 20 + u8::from(named),
            Self::Heard => 22,
            Self::Lock => 23,
        }
    }

    fn of(code: u8) -> Self {
        let bytes = WITH_BYTES.contains(&code);
        let give = |need| Self::Says(Says::Give { need, bytes });
        match code {
            1 | 8 => give(Need::Read),
            2 | 9 => give(Need::Write),
            3 => Self::Says(Says::Along(Need::Read)),
            4 => Self::Says(Says::Along(Need::Write)),
            5 | 14 => Self::Says(Says::Back { bytes }),
            6 => Self::Twin,
            7 => Self::Inside,
            10 => Self::Says(Says::Ask(Need::Read)),
            11 => Self::Says(Says::Ask(Need::Write)),
            12 => Self::Void(Need::Read),
            13 => Self::Void(Need::Write),
            15 => Self::Says(Says::Gone),
            16 => Self::Says(Says::Old),
            17 => Self::Untwin,
            18 | 19 => Self::Alone(code == 19),
            20 | 21 => Self::Above(code == 21),
            22 => Self::Heard,
            _ => Self::Lock,
        }
    }
}

/// Words on their way, each in a byte: which, and whether the bytes that go with
/// it are old by now. 0 is none.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Default, PartialOrd, Ord)]
struct Wire([u8; LONG]);

impl std::fmt::Debug for Wire {
    fn fmt(&self, to: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut list = to.debug_list();
        for word in self.all() {
            match word & 1 {
                0 => list.entry(&Word::of(word >> 1)),
                _ => list.entry(&format_args!("old {:?}", Word::of(word >> 1))),
            };
        }
        list.finish()
    }
}

impl Wire {
    fn many(&self) -> usize {
        self.0.iter().position(|word| *word == 0).unwrap_or(LONG)
    }

    fn all(&self) -> &[u8] {
        &self.0[..self.many()]
    }

    fn has(&self, word: Word) -> bool {
        let code = word.code();
        self.0.iter().any(|other| other >> 1 == code)
    }

    fn push(&mut self, word: u8) -> Result<(), Broken> {
        let end = self.many();
        *self.0.get_mut(end).ok_or(Broken("words pile up"))? = word;
        Ok(())
    }

    fn pop(&mut self) -> Option<u8> {
        let first = std::mem::take(&mut self.0[0]);
        self.0.rotate_left(1);
        (first != 0).then_some(first)
    }

    fn takes(&mut self, at: usize) -> Option<u8> {
        let word = std::mem::take(&mut self.0[at]);
        self.0[at..].rotate_left(1);
        (word != 0).then_some(word)
    }

    /// The page is written: its bytes that are on their way are old.
    fn ages(&mut self) {
        for word in &mut self.0 {
            *word |= u8::from(WITH_BYTES.contains(&(*word >> 1)));
        }
    }

    /// A `Twin` is said to whoever said these words, and none of them was said
    /// after it was heard.
    fn is_before_a_twin(&mut self) {
        for word in &mut self.0 {
            let now = match Word::of(*word >> 1) {
                Word::Says(Says::Ask(need)) => Word::Void(need),
                Word::Alone(_) => Word::Alone(false),
                _ => continue,
            };
            *word = now.code() << 1;
        }
    }

    /// This word says nothing any more, and nobody can tell that it goes.
    fn drops(&mut self, word: Word) {
        let code = word.code();
        if let Some(at) = self.0.iter().position(|other| other >> 1 == code) {
            self.0[at..].rotate_left(1);
            self.0[LONG - 1] = 0;
        }
    }
}

/// What the page is to the machine's kernel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
enum Stage {
    Table,
    /// It was let go of, and some that walked it have not heard so.
    Going,
    Data,
}

/// How far home is with a far half that is lost (`home.rs`, `goes_on_without`).
/// One half is seen to at a time ([`super::Half::moving`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, PartialOrd, Ord)]
enum Loss {
    #[default]
    There,
    /// The connection ended. Nothing that is said goes there any more; what had
    /// come from there is heard still, up to any word of it.
    Cut,
    /// The machine goes on without: what was asked of it and by it is dropped,
    /// and no table is kept with it. Whether it is the last one.
    Dropped { last: bool },
    /// What it had to read as well is home's.
    Gone,
}

/// The lock of the machine's kernel is on its way.
const NOBODY: u8 = SIDES as u8;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
struct World<const FAR: usize> {
    /// The page as home keeps it with each far half, and as that one does.
    home: [u8; FAR],
    far: [u8; FAR],
    /// To each far half, and from each.
    wires: [[Wire; 2]; FAR],
    keeps: [Keeps; SIDES],
    /// A bit for each side: whether the page was written since its bytes were
    /// what it is, or it has none.
    old: u8,
    /// And whether it uses the page as data, or walked the table and has not
    /// had the lock since that was let go of.
    uses: u8,
    stage: Stage,
    /// The side that has the lock.
    lock: u8,
    /// A bit for each far half: home does not know that its last `Old` was
    /// heard.
    olds: u8,
    /// A bit for each way of each side ([`Step::left`]): what was asked for was
    /// left for a moment.
    left: u8,
    /// Which far half asked first, when home owes both an answer.
    first: u8,
    /// Which side has a processor that waits for the page, for what, and
    /// whether its host module has said so.
    waits: Option<(u8, Need, bool)>,
    loss: [Loss; FAR],
    /// Home dropped a lost half, and is yet to see to what the other one asked
    /// for: that may have been held for it.
    owed: bool,
}

/// What may be wrong with what a half does, one thing at a time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mistake {
    /// An ask is acted on before what its half had said of who has the page.
    ActsOnAnAskTooSoon,
    /// One is acted on that was made before its half kept the page as a table, or let go
    /// of it, and that comes after the word of that.
    ActsOnAnAskTooLate,
    /// An ask that crossed a `Twin` is answered.
    AnswersAVoidAsk,
    /// What a far half asks for is taken for a table without a look.
    AnswersWithoutALook,
    /// A table is made a twin without a look.
    MakesATwinWithoutALook,
    /// A half that let go of a table before it heard that it is a twin does not
    /// say so.
    LetsGoInSilence,
    /// Home does not tell the second far half that a table ended.
    TellsNotTheSecond,
    /// What changed in the table while it was made a twin is said before that.
    SaysNewsBeforeTheTwin,
    /// A table is taken as a twin by an entry above that no look has seen yet.
    GoesByWhatNoLookHasSeen,
    /// A far half forgets what it asked for after an `Alone` when an `Untwin`
    /// comes that crossed it.
    ForgetsItsAsk,
    /// `Alone` of one far half ends the table with the other one too.
    EndsItForAll,
    /// `Alone` counts for the last `Twin`, whichever it answers.
    TakesAnyAloneForTheLast,
    /// An ask for a table that the entry above does not name any more is held
    /// until something is heard of the page.
    HoldsWhatNobodySpeaksOf,
    /// Home goes on without a half that had the page alone.
    LooksNotForWhatIsLost,
    /// What was asked of a lost half and by it stands.
    KeepsItsAsks,
    /// Tables are kept with a lost half on.
    KeepsItsTwins,
    /// Of what was held for a lost half, or left for a moment by the thread that
    /// heard it, nothing is seen to again.
    ForgetsWhatOthersAsked,
    /// The lost half is the last one once no connection is there any more,
    /// though another lost one is yet to be seen to.
    TakesACutForSeenTo,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Unasked {
    /// Far puts the page back.
    Back,
    /// Home sends it along with a processor.
    Along,
    /// Home makes the table a twin with a far half that asked for one below it.
    Table,
    /// A half says something of another page, or an interrupt: what changed in
    /// the tables goes ahead of that.
    More,
}

/// How much may happen, for a model that ends.
#[derive(Debug, Clone, Copy)]
struct Free {
    /// What a processor waits for, one at a time.
    waits: &'static [Need],
    /// What each half asks for, at any time, though nobody waits for it.
    ahead: &'static [Need],
    /// What goes though nobody asked for it, and that it does while less than
    /// so many words are on their way between the two.
    unasked: &'static [Unasked],
    sends: usize,
    /// The processors may do something in the middle of a step.
    meanwhile: bool,
    /// So many words may be heard in one step, and what was left for a moment
    /// answered in between.
    at_once: usize,
    /// So many of the far halves may be lost.
    lost: usize,
}

#[derive(Debug, Clone, Copy)]
struct How {
    free: Free,
    wrong: Option<Mistake>,
}

/// Where a step may go one way or another, it is taken again for each.
#[derive(Default)]
struct Luck {
    /// Which way was taken at each place, of how many.
    taken: Vec<(u8, u8)>,
    at: usize,
}

impl Luck {
    fn pick(&mut self, many: usize) -> usize {
        if self.at == self.taken.len() {
            self.taken.push((0, many as u8));
        }
        self.at += 1;
        usize::from(self.taken[self.at - 1].0)
    }

    /// Whether there is another way to take the same step.
    fn again(&mut self) -> bool {
        self.at = 0;
        while let Some((taken, many)) = self.taken.last_mut() {
            *taken += 1;
            if taken < many {
                return true;
            }
            self.taken.pop();
        }
        false
    }
}

/// What the machine's kernel does of itself on one side.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Act {
    /// Write into the page, as a table or as data.
    Writes,
    /// Take out the entry that names the table: the sides of these bits walked
    /// it.
    LetsGo(u8),
    MakesTable,
    /// Begin to use it as data, and end; or hear that the table was let go of.
    Uses,
    Leaves,
}

/// What came of an ask, as in `memory.rs`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Answer {
    Given,
    Fresh,
    Held,
}

impl<const FAR: usize> World<FAR> {
    const ALL: usize = FAR + 1;
    /// The bits of all sides.
    const SIDES: u8 = (1 << Self::ALL) - 1;

    /// Home has all of it, and the page is a table that no other keeps yet.
    fn new() -> Self {
        let keeps = Keeps {
            known: true,
            named: true,
            agreed: true,
            ..Keeps::default()
        };
        Self {
            home: [packed(Page::home()); FAR],
            far: [packed(Page::far()); FAR],
            wires: [[Wire::default(); 2]; FAR],
            keeps: [keeps; SIDES],
            old: Self::SIDES & !1,
            uses: 0,
            stage: Stage::Table,
            lock: 0,
            olds: 0,
            left: 0,
            first: 0,
            waits: None,
            loss: [Loss::There; FAR],
            owed: false,
        }
    }

    fn has(&self, side: usize) -> Has {
        match side {
            0 => star::has(&self.home.map(unpacked)),
            far => unpacked(self.far[far - 1]).has,
        }
    }

    /// What the side has of the page as it is now. Far reads on what it has
    /// until it hears that home writes it, as data or as a table of both.
    fn has_now(&self, side: usize) -> Has {
        let is_old = side > 0 && {
            let to = &self.wires[side - 1][0];
            to.has(Word::Says(Says::Old)) || to.has(Word::Twin)
        };
        match is_old {
            true => Has::Nothing,
            false => self.has(side),
        }
    }

    fn is_there(&self, far: usize) -> bool {
        self.loss[far] == Loss::There
    }

    /// Once all have heard that the table was let go of, the page may be
    /// anything.
    fn goes_to_data(&mut self) {
        if self.stage == Stage::Going && self.uses == 0 {
            self.stage = Stage::Data;
        }
    }

    /// Whether some processor of the machine's was at this far half, which is
    /// lost, and in its kernel: the machine ends.
    fn is_lost_with(&self, far: usize) -> bool {
        usize::from(self.lock) == far + 1 || self.wires[far][1].has(Word::Lock)
    }

    /// Home may see to a lost half now: it has not begun with the other one.
    fn may_see_to(&self, far: usize) -> bool {
        let is_at_it = |loss: &Loss| matches!(loss, Loss::Dropped { .. });
        self.loss[far] == Loss::Cut && !self.owed && !self.loss.iter().any(is_at_it)
    }

    fn check(&self) -> Result<(), Broken> {
        let bit = |bits: u8, side: usize| bits >> side & 1 == 1;
        let has: [Has; SIDES] = std::array::from_fn(|side| match side < Self::ALL {
            true => self.has_now(side),
            false => Has::Nothing,
        });
        for side in 0..Self::ALL {
            if side > 0 && !self.is_there(side - 1) {
                continue;
            }
            let locks = usize::from(self.lock) == side;
            if locks && self.keeps[side].named != (self.stage == Stage::Table) {
                return Err(Broken("the entry above is not as it was left"));
            }
            let reads = match self.stage {
                Stage::Table => locks,
                Stage::Going => false,
                Stage::Data => bit(self.uses, side),
            };
            if reads && has[side] != Has::Nothing && bit(self.old, side) {
                return Err(Broken("an old page is read"));
            }
            if has[side] != Has::Write {
                continue;
            }
            for other in (0..Self::ALL).filter(|other| *other != side) {
                if has[other] == Has::Nothing {
                    continue;
                }
                if reads && self.stage == Stage::Data && bit(self.uses, other) {
                    return Err(Broken("data is in two hands"));
                }
                if !self.keeps[side].is_twin() && !self.keeps[other].is_twin() {
                    return Err(Broken("two think that it is theirs alone"));
                }
            }
        }
        let is_there =
            (0..Self::ALL).any(|side| self.has(side) != Has::Nothing && !bit(self.old, side));
        let comes = |word: &u8| word & 1 == 0 && WITH_BYTES.contains(&(word >> 1));
        let mut wires = self.wires.iter().flatten();
        // What a lost half had alone may be lost: the machine is to end, or to
        // go on without the programs that it was theirs.
        let may_be_lost = (0..FAR).any(|far| {
            self.loss[far] == Loss::Cut
                && (self.is_lost_with(far) || unpacked(self.home[far]).has == Has::Nothing)
        });
        if !is_there && !may_be_lost && !wires.any(|wire| wire.all().iter().any(comes)) {
            return Err(Broken("what was written last is lost"));
        }
        Ok(())
    }

    /// The far halves are alike: of two worlds in which they have changed
    /// places, one stands for both.
    fn as_one_of_two(self) -> Self {
        if FAR != 2 {
            return self;
        }
        let ways = |bits: u8| bits >> 1 & 1 | (bits & 1) << 1;
        let sides = |bits: u8| bits & 1 | ways(bits >> 1) << 1;
        let side = |side: u8| match side {
            1 | 2 => 3 - side,
            other => other,
        };
        let mut other = self;
        other.home.reverse();
        other.far.reverse();
        other.wires.reverse();
        other.loss.reverse();
        other.keeps.swap(1, 2);
        let home = &mut other.keeps[0];
        for bits in [
            &mut home.with,
            &mut home.ended,
            &mut home.above,
            &mut home.inside,
        ] {
            *bits = ways(*bits);
        }
        other.old = sides(self.old);
        other.uses = sides(self.uses);
        other.lock = side(self.lock);
        other.olds = ways(self.olds);
        // Two of home, and then the first of two of each far half.
        other.left = ways(self.left) | (self.left & 0b1_0000) >> 2 | (self.left & 0b100) << 2;
        if self.home.iter().all(|page| unpacked(*page).owes.is_some()) {
            other.first = 1 - self.first;
        }
        other.waits = self.waits.map(|(at, need, said)| (side(at), need, said));
        self.min(other)
    }
}

/// A half as it takes one step, with the lock of its line held until it ends.
struct Step<'a, const FAR: usize> {
    world: World<FAR>,
    how: &'a How,
    luck: &'a mut Luck,
    at: usize,
    /// What the host module lets the processors here do with the page.
    maps: Has,
    /// For each way, what was said in this step and has no place yet, and in
    /// which it may be told of a change (`Way::tells`).
    said: [Wire; 2],
    tells: u8,
    /// The processors did something in the middle of this step.
    acted: bool,
}

impl<'a, const FAR: usize> Step<'a, FAR> {
    fn new(world: World<FAR>, at: usize, how: &'a How, luck: &'a mut Luck) -> Self {
        Self {
            maps: world.has(at),
            world,
            how,
            luck,
            at,
            said: Default::default(),
            tells: 0,
            acted: false,
        }
    }

    fn is(&self, wrong: Mistake) -> bool {
        self.how.wrong == Some(wrong)
    }

    fn is_home(&self) -> bool {
        self.at == 0
    }

    /// How many ways this half has, and the bits of all of them.
    fn ways(&self) -> usize {
        if self.is_home() { FAR } else { 1 }
    }

    /// Of the ways of home those to a half that was dropped are none.
    fn all(&self) -> u8 {
        let is_way = |way: &usize| {
            !self.is_home() || matches!(self.world.loss[*way], Loss::There | Loss::Cut)
        };
        let ways = (0..self.ways()).filter(is_way);
        ways.fold(0, |all, way| all | 1 << way)
    }

    /// `Way::is_there`. A far half that is lost does nothing any more.
    fn is_there(&self, way: usize) -> bool {
        !self.is_home() || self.world.is_there(way)
    }

    /// This side among all sides.
    fn mine(&self) -> u8 {
        1 << self.at
    }

    /// The bit that says that what this way asked for was left for a moment.
    fn left(&self, way: usize) -> u8 {
        1 << (2 * self.at + way)
    }

    fn keeps(&mut self) -> &mut Keeps {
        &mut self.world.keeps[self.at]
    }

    /// The wires of a way: out and in.
    fn wires(&mut self, way: usize) -> (&mut Wire, &mut Wire) {
        let far = if self.is_home() { way } else { self.at - 1 };
        let is_home = self.is_home();
        let [to, from] = &mut self.world.wires[far];
        if is_home { (to, from) } else { (from, to) }
    }

    fn page(&self, way: usize) -> Page {
        unpacked(match self.at {
            0 => self.world.home[way],
            far => self.world.far[far - 1],
        })
    }

    fn change<R>(&mut self, way: usize, rule: impl FnOnce(&mut Page) -> R) -> R {
        let mut page = self.page(way);
        let done = rule(&mut page);
        match self.at {
            0 => self.world.home[way] = packed(page),
            far => self.world.far[far - 1] = packed(page),
        }
        done
    }

    /// Home goes by a rule for all far halves, and says what it says to do.
    fn at_home<R>(
        &mut self,
        rule: impl FnOnce(&mut [Page], &mut dyn FnMut(usize, Says)) -> R,
    ) -> Result<R, Broken> {
        let mut each = self.world.home.map(unpacked);
        let mut said = [None; SIDES];
        let done = rule(&mut each, &mut |way, says| said[way] = Some((way, says)));
        self.world.home = each.map(packed);
        self.says(said.into_iter().flatten())?;
        Ok(done)
    }

    fn has(&self) -> Has {
        self.world.has(self.at)
    }

    /// The page's bytes here are these from now on: old ones or not.
    fn lays(&mut self, old: bool) {
        self.world.old = self.world.old & !self.mine() | u8::from(old) << self.at;
    }

    /// `Way::say`.
    fn say(&mut self, way: usize, word: Word) -> Result<(), Broken> {
        if !self.is_there(way) {
            return Ok(());
        }
        let word = self.as_said(way, word);
        self.said[way].push(word)
    }

    /// The word as it goes on the wire, with what the counts say of it, and
    /// whether its bytes are old.
    fn as_said(&mut self, way: usize, word: Word) -> u8 {
        let hears_of_twin = self.wires(way).1.has(Word::Twin);
        let word = match word {
            Word::Says(Says::Ask(need)) if hears_of_twin => Word::Void(need),
            Word::Alone(_) => Word::Alone(!hears_of_twin),
            Word::Twin => {
                self.wires(way).1.is_before_a_twin();
                word
            }
            Word::Says(Says::Old) => {
                self.world.olds |= 1 << way;
                self.wires(way).1.drops(Word::Heard);
                word
            }
            _ => word,
        };
        // Of a table goes what was there at the last look.
        let is_told = matches!(word, Word::Twin | Word::Inside) && self.keeps().changed;
        let is_old = self.world.old & self.mine() != 0 || is_told;
        let old = is_old && WITH_BYTES.contains(&word.code());
        word.code() << 1 | u8::from(old)
    }

    /// `Way::tell`.
    fn tell(&mut self, way: usize, word: Word) -> Result<(), Broken> {
        self.tells |= 1 << way;
        self.say(way, word)
    }

    /// `Way::compose`: the news goes ahead of what was said so far.
    fn compose(&mut self, way: usize, news: News) -> Result<(), Broken> {
        let ended = news.ended && !(way == 1 && self.is(Mistake::TellsNotTheSecond));
        let news = [
            ended.then_some(Word::Untwin),
            news.above.map(Word::Above),
            news.inside.then_some(Word::Inside),
        ];
        let is_there = self.is_there(way);
        for word in news.into_iter().flatten().filter(|_| is_there) {
            let word = self.as_said(way, word);
            self.wires(way).0.push(word)?;
        }
        self.tells &= !(1 << way);
        let said = std::mem::take(&mut self.said[way]);
        let to = self.wires(way).0;
        said.all().iter().try_for_each(|word| to.push(*word))
    }

    /// `Twins::look`: the processors go on until it is made, and after it.
    fn look(&mut self) {
        self.meanwhile();
        let all = self.all();
        self.keeps().look(all);
        self.meanwhile();
    }

    /// `Talk::settle`.
    fn settle(&mut self, way: usize) -> Result<(), Broken> {
        self.look();
        let news = self.keeps().news(way);
        self.compose(way, news)
    }

    /// `Talk::ends`: the world as it is after the step.
    fn ends(mut self) -> Result<World<FAR>, Broken> {
        if self.tells != 0 {
            self.look();
        }
        for way in 0..self.ways() {
            let news = match self.tells >> way & 1 {
                0 => News::default(),
                _ => self.keeps().news(way),
            };
            self.compose(way, news)?;
            if self.page(way).owes.is_none() {
                self.world.left &= !self.left(way);
                if self.is_home() {
                    self.world.first = 0;
                }
            }
        }
        if self.maps != self.has() {
            return Err(Broken("the host module has it another way"));
        }
        if self.maps == Has::Nothing {
            self.lays(true);
        }
        match self.world.waits {
            Some((side, need, true)) if usize::from(side) == self.at && self.maps.allows(need) => {
                Err(Broken("one waits for what is here"))
            }
            _ => Ok(self.world),
        }
    }

    /// The processors here go on in the middle of the step: they may do one
    /// thing.
    fn meanwhile(&mut self) {
        let idle = usize::from(self.world.lock) != self.at && self.maps != Has::Write;
        if !self.how.free.meanwhile || self.acted || idle {
            return;
        }
        let acts: Vec<Act> = Act::ALL
            .into_iter()
            .filter(|act| !matches!(act, Act::Uses | Act::Leaves) && self.may(*act))
            .collect();
        let picked = self.luck.pick(acts.len() + 1);
        if let Some(act) = picked.checked_sub(1).and_then(|at| acts.get(at)) {
            self.acted = true;
            self.act(*act);
        }
    }

    fn may(&self, act: Act) -> bool {
        let locks = usize::from(self.world.lock) == self.at;
        let mine = self.mine();
        // A half that was dropped has no processors.
        let has_processors = |far: &usize| matches!(self.world.loss[*far], Loss::There | Loss::Cut);
        let others = (0..FAR).filter(has_processors);
        let others = others.fold(1, |all, far| all | 2 << far) & !mine;
        let uses = self.world.uses & mine != 0;
        match (act, self.world.stage) {
            (Act::Writes, Stage::Table) => locks && self.maps == Has::Write,
            (Act::Writes, Stage::Data) => uses && self.maps == Has::Write,
            (Act::LetsGo(walked), Stage::Table) => locks && walked & !others == 0,
            (Act::MakesTable, Stage::Data) => locks && self.world.uses & !mine == 0,
            (Act::Uses, Stage::Data) => locks && !uses,
            (Act::Leaves, _) => locks && uses,
            _ => false,
        }
    }

    fn act(&mut self, act: Act) {
        match act {
            Act::Writes => {
                // Every other copy is old from now on, for ever.
                self.world.old = World::<FAR>::SIDES & !self.mine();
                let wires = self.world.wires.iter_mut().flatten();
                wires.chain(&mut self.said).for_each(Wire::ages);
                self.keeps().changed = self.keeps().is_twin();
            }
            Act::LetsGo(walked) => {
                self.keeps().named = false;
                self.world.uses = walked;
                self.world.stage = Stage::Going;
            }
            Act::MakesTable => {
                self.keeps().named = true;
                self.world.uses = 0;
                self.world.stage = Stage::Table;
            }
            Act::Uses => self.world.uses |= self.mine(),
            Act::Leaves => self.world.uses &= !self.mine(),
        }
        self.world.goes_to_data();
    }
}

impl Act {
    /// All of them, with each set of up to three sides.
    const ALL: [Self; 12] = {
        let mut all = [Self::Writes; 12];
        [all[1], all[2], all[3]] = [Self::MakesTable, Self::Uses, Self::Leaves];
        let mut walked = 0;
        while walked < 1 << SIDES {
            all[4 + walked] = Self::LetsGo(walked as u8);
            walked += 1;
        }
        all
    };
}

/// What `memory.rs` does with the page, function by function.
impl<const FAR: usize> Step<'_, FAR> {
    fn need(&mut self, need: Need) -> Result<(), Broken> {
        if self.is_home() {
            return self.at_home(|each, says| star::need(each, need, says));
        }
        if self.keeps().is_twin() {
            return Ok(());
        }
        let says = self.change(HOME, |page| page.need(need, false));
        self.says(says.map(|says| (HOME, says)))
    }

    fn says(&mut self, said: impl IntoIterator<Item = (usize, Says)>) -> Result<(), Broken> {
        let mut old = false;
        for (way, says) in said {
            old |= says == Says::Old;
            self.say(way, Word::Says(says))?;
        }
        if old && self.has() == Has::Write {
            self.come(Has::Write, None);
        }
        Ok(())
    }

    /// The host module: the page is here from now on, with these bytes, old
    /// ones or not, or with those that are here.
    fn come(&mut self, holds: Has, brings: Option<bool>) {
        match brings {
            Some(old) => self.lays(old),
            None if self.maps == Has::Nothing => self.lays(true),
            None => {}
        }
        self.maps = holds;
        if let Some((side, _, said)) = &mut self.world.waits {
            *said &= usize::from(*side) != self.at;
        }
    }

    fn lend(&mut self, need: Need) -> Result<(), Broken> {
        if self.maps == Has::Nothing {
            return Err(Broken("here by the rules and not in the host module"));
        }
        self.maps = match need {
            Need::Read => Has::Read,
            Need::Write => Has::Nothing,
        };
        Ok(())
    }

    fn may_answer(&mut self, way: usize) -> Result<bool, Broken> {
        if self.is_home() {
            return self.at_home(|each, says| star::may_answer(each, way, says));
        }
        Ok(self.page(way).may_answer(false))
    }

    fn answer(&mut self, way: usize, patient: bool) -> Result<Answer, Broken> {
        let kept = self.page(way);
        let Some(need) = kept.owes else {
            return Ok(Answer::Given);
        };
        if !self.is_there(way) {
            self.change(way, |page| page.owes = None);
            return Ok(Answer::Given);
        }
        if kept.has != Has::Nothing
            && let Some(answer) = self.answers_with_table(way)?
        {
            return Ok(answer);
        }
        if !self.may_answer(way)? {
            return Ok(Answer::Held);
        }
        if kept.has != Has::Nothing {
            // For a tick, for what waits for the page here, or since it came a
            // moment ago.
            if patient && self.luck.pick(2) == 1 {
                return Ok(Answer::Fresh);
            }
            if need == Need::Write && self.is_hot() && self.makes_twin(way)? {
                return Ok(Answer::Given);
            }
            self.lend(need)?;
        }
        let says = self.change(way, Page::answer)?;
        self.tell(way, Word::Says(says))?;
        Ok(Answer::Given)
    }

    /// `Twins::is_hot`, which may be so or not for a table that is known.
    fn is_hot(&mut self) -> bool {
        if !self.keeps().known || self.luck.pick(2) == 0 {
            return false;
        }
        if !self.keeps().named {
            self.keeps().end(0);
        }
        self.keeps().named
    }

    fn answers_with_table(&mut self, way: usize) -> Result<Option<Answer>, Broken> {
        if !self.keeps().is_twin() {
            return Ok(None);
        }
        if !self.is(Mistake::AnswersWithoutALook) {
            self.look();
        }
        if self.keeps().is_with(way) {
            return Ok(Some(Answer::Given));
        }
        if !self.keeps().is_twin() {
            return Ok(None);
        }
        if !self.keeps().named {
            return Ok(Some(match self.is(Mistake::HoldsWhatNobodySpeaksOf) {
                true => Answer::Held,
                false => Answer::Fresh,
            }));
        }
        if self.page(way).asked.is_some() || !self.makes_twin(way)? {
            return Ok(Some(Answer::Fresh));
        }
        Ok(Some(Answer::Given))
    }

    fn makes_twin(&mut self, way: usize) -> Result<bool, Broken> {
        if self.maps == Has::Nothing {
            return Err(Broken("a table that is not here is made a twin"));
        }
        self.come(Has::Write, None);
        self.change(way, Page::is_alone);
        if !self.is(Mistake::MakesATwinWithoutALook) {
            self.settle(way)?;
        }
        if !self.keeps().twin(way) {
            return Ok(false);
        }
        // What is there goes, and what is written into it from here on is
        // found by a look.
        self.meanwhile();
        self.change(way, |page| *page = Page::home());
        self.say(way, Word::Twin)?;
        match self.is(Mistake::SaysNewsBeforeTheTwin) {
            true => self.settle(way)?,
            false => self.compose(way, News::default())?,
        }
        Ok(true)
    }

    fn put_back(&mut self) -> Result<(), Broken> {
        if self.keeps().is_twin() {
            return Ok(());
        }
        if self.page(HOME).owes.is_some() {
            return self.answer(HOME, false).map(|_| ());
        }
        if let Some(says) = self.change(HOME, Page::put_back) {
            self.lend(Need::Write)?;
            self.tell(HOME, Word::Says(says))?;
        }
        Ok(())
    }

    /// As `along.rs` does.
    fn sends(&mut self, way: usize, need: Need) -> Result<(), Broken> {
        let crossed = self.world.olds >> way & 1 == 1;
        if self.keeps().is_twin() {
            return Ok(());
        }
        let goes = self.at_home(|each, _| {
            star::may_go_along(each, way, need)
                .then(|| each[way].goes_along(need, crossed))
                .flatten()
        })?;
        if let Some(says) = goes {
            self.lend(need)?;
            self.tell(way, Word::Says(says))?;
        }
        Ok(())
    }

    fn answer_left(&mut self, way: usize) -> Result<(), Broken> {
        if self.answer(way, false)? != Answer::Fresh {
            self.world.left &= !self.left(way);
            self.owes()?;
        }
        Ok(())
    }

    /// While more words come in one step, what is due of what was left is seen
    /// to: any of it may be.
    fn answers_what_is_due(&mut self) -> Result<(), Broken> {
        if self.how.free.at_once < 2 {
            return Ok(());
        }
        (0..self.ways()).try_for_each(|way| {
            let is_left = self.world.left & self.left(way) != 0;
            match is_left && self.luck.pick(2) == 1 {
                true => self.answer_left(way),
                false => Ok(()),
            }
        })
    }

    fn owes(&mut self) -> Result<(), Broken> {
        let first = if self.is_home() { self.world.first } else { 0 };
        for way in [first, 1 - first]
            .map(usize::from)
            .into_iter()
            .take(self.ways())
        {
            if self.page(way).owes.is_none() {
                continue;
            }
            if self.answer(way, true)? == Answer::Fresh {
                self.world.left |= self.left(way);
            }
            if self.page(way).owes.is_some() {
                break;
            }
        }
        Ok(())
    }

    /// The next word of a way that comes. A far half asks on a line of its own
    /// ([`super::talk::Asks`]), so an ask may come before what was said ahead of it, and
    /// after what was said behind it. But it waits for what says who has the page
    /// ([`super::talk::Heeds`]).
    fn comes(&mut self, way: usize) -> Option<u8> {
        let is_ask = |word: &u8| {
            matches!(
                Word::of(*word >> 1),
                Word::Says(Says::Ask(_)) | Word::Void(_)
            )
        };
        let says_who_has_it = |word: &u8| {
            !is_ask(word)
                && !matches!(
                    Word::of(*word >> 1),
                    Word::Inside | Word::Above(_) | Word::Heard | Word::Lock
                )
        };
        let waits = !self.is(Mistake::ActsOnAnAskTooSoon);
        let is_home = self.is_home();
        let from = *self.wires(way).1;
        let other = match from.all() {
            _ if !is_home => None,
            [] => None,
            all @ [first, ..] if is_ask(first) => all.iter().position(|word| !is_ask(word)),
            all => (all.iter().position(is_ask))
                .filter(|at| !waits || !all[..*at].iter().any(says_who_has_it)),
        };
        let at = match other {
            Some(other) if self.luck.pick(2) == 1 => other,
            _ => 0,
        };
        let ends_asks = matches!(
            from.all().get(at).map(|word| Word::of(*word >> 1)),
            Some(Word::Twin | Word::Untwin | Word::Alone(_))
        );
        let word = self.wires(way).1.takes(at);
        if ends_asks && !self.is(Mistake::ActsOnAnAskTooLate) {
            // All that is ahead of it are asks.
            for _ in 0..at {
                self.wires(way).1.takes(0);
            }
        }
        word
    }

    /// The next word of a way: `hear_of_page`, for the most part.
    fn hears(&mut self, way: usize) -> Result<(), Broken> {
        let Some(word) = self.comes(way) else {
            return Ok(());
        };
        let (word, old) = (Word::of(word >> 1), word & 1 == 1);
        let is_with = self.keeps().is_with(way);
        match word {
            Word::Void(need) if !is_with && self.is(Mistake::AnswersAVoidAsk) => {
                self.hears_ask(way, need)
            }
            Word::Void(_) => Ok(()),
            Word::Says(Says::Ask(_)) if is_with => Ok(()),
            Word::Says(Says::Ask(need)) => self.hears_ask(way, need),
            Word::Says(Says::Old) => {
                if !self.keeps().is_twin() {
                    let home = self.is_home();
                    self.change(way, |page| page.hears(Says::Old, home))?;
                    self.maps = Has::Nothing;
                }
                Ok(())
            }
            Word::Says(says) => {
                let brings = WITH_BYTES.contains(&word.code()).then_some(old);
                self.hears_of_page(way, says, brings)
            }
            Word::Twin => self.hears_of_twin(way, old),
            Word::Untwin => {
                // Both let go of it, and it is home's; or this half has said so
                // before, and has asked for it since as for any page.
                let asks = self.page(way).has == Has::Nothing && !self.is(Mistake::ForgetsItsAsk);
                if !is_with && (self.is_home() || asks) {
                    return Ok(());
                }
                self.keeps().untwinned(way);
                self.gone(way);
                self.owes()
            }
            Word::Alone(last) => {
                if self.is(Mistake::EndsItForAll) {
                    self.keeps().untwinned(way);
                } else if last || self.is(Mistake::TakesAnyAloneForTheLast) {
                    self.keeps().parts(way);
                }
                self.owes()
            }
            Word::Inside => {
                if is_with {
                    self.keeps().hears_inside(way)?;
                    self.lays(old);
                }
                Ok(())
            }
            Word::Above(named) => {
                let all = self.all();
                self.keeps().hears_above(named, way, all)
            }
            Word::Heard => {
                self.world.olds &= !(1 << way);
                Ok(())
            }
            Word::Lock => {
                self.world.lock = self.at as u8;
                Ok(())
            }
        }
    }

    fn hears_ask(&mut self, way: usize, need: Need) -> Result<(), Broken> {
        let home = self.is_home();
        self.change(way, |page| page.hears(Says::Ask(need), home))?;
        if home {
            let owes = |at: &usize| *at != way && self.page(*at).owes.is_some();
            let before = (0..self.ways()).find(owes);
            self.world.first = before.unwrap_or(way) as u8;
        }
        self.owes()
    }

    fn hears_of_page(
        &mut self,
        way: usize,
        says: Says,
        brings: Option<bool>,
    ) -> Result<(), Broken> {
        let (home, had) = (self.is_home(), self.has());
        let does = self.change(way, |page| page.hears(says, home))?;
        if does.came {
            let has = self.has();
            if has == Has::Nothing {
                return Err(Broken("the page came from two halves"));
            }
            if has != had || brings.is_some() {
                self.come(has, brings);
            }
        }
        self.says(does.says.map(|says| (way, says)))?;
        self.owes()
    }

    fn gone(&mut self, way: usize) {
        self.change(way, |page| *page = Page::far());
        self.maps = Has::Nothing;
    }

    fn hears_of_twin(&mut self, way: usize, old: bool) -> Result<(), Broken> {
        if self.has() == Has::Write && self.page(way).asked.is_none() {
            return Err(Broken("made a twin and is this half's alone"));
        }
        let is_named = match self.is(Mistake::GoesByWhatNoLookHasSeen) {
            true => self.keeps().named,
            false => self.keeps().agreed,
        };
        if is_named {
            self.change(way, |page| *page = Page::home());
            self.come(Has::Write, Some(old));
            self.keeps().twinned(way)?;
        } else {
            self.gone(way);
            if !self.is(Mistake::LetsGoInSilence) {
                self.tell(way, Word::Alone(true))?;
            }
            self.need(Need::Write)?;
        }
        self.owes()
    }
}

/// What `home.rs` does when a far half is lost, and `lost.rs`.
impl<const FAR: usize> Step<'_, FAR> {
    /// The far half ends, or its connection does, at this moment. Of what it did
    /// there is no more than what is on its way from it.
    fn is_cut(&mut self, far: usize) {
        let world = &mut self.world;
        world.loss[far] = Loss::Cut;
        if world.wires[far][0].has(Word::Lock) {
            world.lock = far as u8 + 1;
        }
        world.wires[far][0] = Wire::default();
        world.far[far] = packed(Page::far());
        world.keeps[far + 1] = Keeps::default();
        world.old |= 2 << far;
        world.olds &= !(1 << far);
        world.left &= !(0b11 << (2 * (far + 1)));
        world.waits = world
            .waits
            .filter(|(side, ..)| usize::from(*side) != far + 1);
    }

    /// `Half::contains`: programs alone could write the page, and all that ran
    /// at the lost half are killed. It is an empty one from now on.
    fn takes_empty(&mut self, far: usize) -> Result<(), Broken> {
        if !self.world.may_see_to(far)
            || self.world.is_lost_with(far)
            || self.world.stage != Stage::Data
            || self.page(far).has != Has::Nothing
        {
            return Ok(());
        }
        self.world.wires[far][1] = Wire::default();
        self.change(far, |page| *page = Page::home());
        if self.has() != Has::Write {
            return Err(Broken("a page that one half had alone is not home's"));
        }
        self.come(Has::Write, Some(false));
        // Whatever was in it, this is what is in it now.
        self.world.old = World::<FAR>::SIDES & !1;
        let wires = self.world.wires.iter_mut().flatten();
        wires.for_each(Wire::ages);
        Ok(())
    }

    /// And its last: the processors that were there go on at home, where the
    /// programs end that they ran, and hear what they had not heard.
    fn comes_home(&mut self, far: usize) {
        let has_nothing = self.page(far).has == Has::Nothing;
        if self.world.may_see_to(far) && !self.world.is_lost_with(far) && !has_nothing {
            self.world.wires[far][1] = Wire::default();
            self.world.uses &= !(2 << far);
            self.world.goes_to_data();
        }
    }

    /// The first step of `Half::goes_on_without`, if the machine does.
    fn drops(&mut self, far: usize) {
        let has_nothing = self.page(far).has == Has::Nothing;
        if !self.world.may_see_to(far)
            || self.world.is_lost_with(far)
            || has_nothing && !self.is(Mistake::LooksNotForWhatIsLost)
        {
            return;
        }
        self.comes_home(far);
        self.world.wires[far][1] = Wire::default();
        if !self.is(Mistake::KeepsItsTwins) {
            // `Twins::loses`.
            self.keeps().parts(far);
            let keeps = self.keeps();
            for untold in [&mut keeps.ended, &mut keeps.above, &mut keeps.inside] {
                *untold &= !(1 << far);
            }
        }
        if !self.is(Mistake::KeepsItsAsks) {
            self.change(far, |page| {
                (page.asked, page.again, page.owes) = (None, None, None);
            });
        }
        let others = |at: &usize| *at != far;
        let forgets = self.is(Mistake::ForgetsWhatOthersAsked);
        for other in (0..FAR).filter(others) {
            // What the thread that heard the lost half had left goes with it.
            let left = self.left(other);
            if self.world.left & left != 0 && self.luck.pick(2) == 1 {
                self.world.left &= !left;
            }
            self.world.owed |= self.page(other).owes.is_some() && !forgets;
        }
        let cut_is_enough = self.is(Mistake::TakesACutForSeenTo);
        let last = (0..FAR).filter(others).all(|other| match cut_is_enough {
            true => self.world.loss[other] != Loss::There,
            false => self.world.loss[other] == Loss::Gone,
        });
        self.world.loss[far] = Loss::Dropped { last };
    }

    /// What it had to read as well is home's: the pages that are looked at are
    /// those that home's host module does not have alone.
    fn takes_back(&mut self, far: usize) -> Result<(), Broken> {
        let Loss::Dropped { last } = self.world.loss[far] else {
            return Ok(());
        };
        let had = self.maps;
        if had != Has::Write {
            self.change(far, |page| *page = Page::home());
            if self.has() == Has::Write {
                self.come(Has::Write, None);
            }
        }
        if self.page(far) != Page::home() {
            return Err(Broken("a page is kept with a half that is gone"));
        }
        self.world.loss[far] = Loss::Gone;
        // `Half::joined`: from here on nobody asks who has a page.
        let is_whole = self.has() == Has::Write && self.world.lock == 0 && self.world.uses < 2;
        if last && !is_whole {
            return Err(Broken("home takes a part of the machine for all of it"));
        }
        Ok(())
    }
}

/// One thing that may happen next, and on which side.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Event {
    /// A half hears so many words of a way in one step.
    Hears(usize, usize, usize),
    /// It sees to what it left for a moment.
    Answers(usize, usize),
    SaysItHeard(usize),
    /// A processor waits for the page; it goes on, or asks again.
    Waits(usize, Need),
    GoesOn(usize),
    AsksAgain(usize),
    Acts(usize, Act),
    /// The lock of the machine's kernel goes to the other end of a way.
    PassesTheLock(usize, usize),
    AsksAhead(usize, Need),
    PutsBack(usize),
    SendsAlong(usize, Need),
    SendsTheTable(usize),
    SaysMore(usize, usize),
    /// The connection to that far half ends.
    IsCut(usize),
    /// At home, of that lost half, in this order: see [`Loss`].
    TakesEmpty(usize),
    ComesHome(usize),
    Drops(usize),
    TakesBack(usize),
    SeesToOthers,
}

impl Event {
    fn side(self) -> usize {
        match self {
            Self::Hears(side, ..)
            | Self::Answers(side, _)
            | Self::SaysItHeard(side)
            | Self::Waits(side, _)
            | Self::GoesOn(side)
            | Self::AsksAgain(side)
            | Self::Acts(side, _)
            | Self::PassesTheLock(side, _)
            | Self::AsksAhead(side, _)
            | Self::PutsBack(side)
            | Self::SaysMore(side, _) => side,
            Self::SendsAlong(..)
            | Self::SendsTheTable(_)
            | Self::IsCut(_)
            | Self::TakesEmpty(_)
            | Self::ComesHome(_)
            | Self::Drops(_)
            | Self::TakesBack(_)
            | Self::SeesToOthers => 0,
        }
    }
}

const NEEDS: [Need; 2] = [Need::Read, Need::Write];

impl<const FAR: usize> World<FAR> {
    /// What happens sooner or later, whatever else does.
    fn what_is_sure(&self) -> impl Iterator<Item = Event> {
        let world = *self;
        let of_a_way = move |far: usize| {
            let [to, from] = world.wires[far];
            let left = |side: usize, way: usize| world.left >> (2 * side + way) & 1 == 1;
            let unheard = world.olds >> far & 1 == 1
                && !to.has(Word::Says(Says::Old))
                && !from.has(Word::Heard);
            [
                (to.0[0] != 0).then_some(Event::Hears(far + 1, HOME, 1)),
                (from.0[0] != 0).then_some(Event::Hears(0, far, 1)),
                left(0, far).then_some(Event::Answers(0, far)),
                left(far + 1, HOME).then_some(Event::Answers(far + 1, HOME)),
                unheard.then_some(Event::SaysItHeard(far + 1)),
            ]
        };
        let of_a_loss = move |far: usize| match world.loss[far] {
            Loss::Cut => {
                [Event::TakesEmpty, Event::ComesHome, Event::Drops].map(|of| Some(of(far)))
            }
            Loss::Dropped { .. } => [Some(Event::TakesBack(far)), None, None],
            _ => [None; 3],
        };
        let is_dropped = |loss: &Loss| matches!(loss, Loss::Dropped { .. });
        let others = self.owed && !self.loss.iter().any(is_dropped);
        let waits = self.waits.map(|(side, need, said)| {
            let side = usize::from(side);
            match self.has(side).allows(need) {
                true => Some(Event::GoesOn(side)),
                false => (!said).then_some(Event::AsksAgain(side)),
            }
        });
        let ways = (0..FAR).flat_map(of_a_way);
        ways.chain([waits.flatten()])
            .chain((0..FAR).flat_map(of_a_loss))
            .chain([others.then_some(Event::SeesToOthers)])
            .flatten()
    }

    fn events(&self, free: &Free, may: &mut Vec<Event>) {
        may.clear();
        may.extend(self.what_is_sure());
        let locks = usize::from(self.lock);
        for far in 0..FAR {
            let [to, from] = self.wires[far].map(|wire| wire.many());
            let sides = [(0, far, from), (far + 1, HOME, to)];
            if !self.is_there(far) {
                may.extend((2..=free.at_once.min(from)).map(|many| Event::Hears(0, far, many)));
                continue;
            }
            let lost = self.loss.iter().filter(|loss| **loss != Loss::There);
            may.extend((lost.count() < free.lost).then_some(Event::IsCut(far)));
            for (side, way, comes) in sides {
                may.extend((2..=free.at_once.min(comes)).map(|many| Event::Hears(side, way, many)));
                may.extend((locks == side).then_some(Event::PassesTheLock(side, way)));
            }
            for what in free.unasked.iter().filter(|_| to + from < free.sends) {
                match what {
                    Unasked::Back => may.push(Event::PutsBack(far + 1)),
                    Unasked::Along => may.extend(NEEDS.map(|need| Event::SendsAlong(far, need))),
                    Unasked::Table => may.push(Event::SendsTheTable(far)),
                    Unasked::More => {
                        may.extend(sides.map(|(side, way, _)| Event::SaysMore(side, way)));
                    }
                }
            }
        }
        let is_there = |side: &usize| *side == 0 || self.is_there(side - 1);
        for side in (0..Self::ALL).filter(is_there) {
            if locks == side || self.uses >> side & 1 == 1 {
                may.extend(Act::ALL.map(|act| Event::Acts(side, act)));
            }
            may.extend(free.ahead.iter().map(|need| Event::AsksAhead(side, *need)));
            if self.waits.is_none() {
                may.extend(free.waits.iter().map(|need| Event::Waits(side, *need)));
            }
        }
    }

    /// The world after this, for each way in which it may go; none when nothing
    /// comes of it.
    fn after(&self, event: Event, how: &How, mut then: impl FnMut(Self)) -> Result<(), Broken> {
        let mut luck = Luck::default();
        loop {
            let mut step = Step::new(*self, event.side(), how, &mut luck);
            step.takes(event)?;
            let world = step.ends()?;
            if world != *self {
                then(world);
            }
            if !luck.again() {
                return Ok(());
            }
        }
    }

    /// All that may happen next, once it is seen that nothing is wrong now. Or
    /// what is, and the event with which it went wrong if it was right before.
    fn goes_on(
        &self,
        how: &How,
        events: &mut Vec<Event>,
        then: &mut impl FnMut(Self),
    ) -> Result<(), (Broken, Option<Event>)> {
        self.check().map_err(|why| (why, None))?;
        self.is_served(how)?;
        self.events(&how.free, events);
        events.iter().try_for_each(|event| {
            let after = self.after(*event, how, &mut *then);
            after.map_err(|why| (why, Some(*event)))
        })
    }

    /// The one that waits gets the page when nothing more happens than what is
    /// sure to.
    fn is_served(mut self, how: &How) -> Result<(), (Broken, Option<Event>)> {
        const SOON: usize = 100;
        let mut how = *how;
        how.free.meanwhile = false;
        for _ in 0..SOON {
            if self.waits.is_none() {
                return Ok(());
            }
            let mut next = None;
            for event in self.what_is_sure() {
                self.after(event, &how, |world| next = next.or(Some(world)))
                    .map_err(|why| (why, Some(event)))?;
                if next.is_some() {
                    break;
                }
            }
            let Some(world) = next else { break };
            self = world;
        }
        // Or the machine ends, with a half that had a part of it alone.
        if self.loss.contains(&Loss::Cut) {
            return Ok(());
        }
        Err((Broken("one waits for ever"), None))
    }
}

impl<const FAR: usize> Step<'_, FAR> {
    fn takes(&mut self, event: Event) -> Result<(), Broken> {
        match event {
            Event::Hears(_, way, many) => {
                for at in 0..many {
                    if at > 0 {
                        self.meanwhile();
                    }
                    self.hears(way)?;
                    self.answers_what_is_due()?;
                }
                Ok(())
            }
            Event::Answers(_, way) => self.answer_left(way),
            Event::SaysItHeard(_) => self.say(HOME, Word::Heard),
            Event::Waits(side, need) if !self.maps.allows(need) => {
                self.world.waits = Some((side as u8, need, true));
                self.need(need)
            }
            Event::Waits(..) => Ok(()),
            Event::GoesOn(_) => {
                self.world.waits = None;
                Ok(())
            }
            Event::AsksAgain(side) => {
                let need = self.world.waits.map_or(Need::Read, |(_, need, _)| need);
                self.world.waits = Some((side as u8, need, true));
                self.need(need)
            }
            Event::Acts(_, act) => {
                if self.may(act) {
                    self.act(act);
                }
                Ok(())
            }
            Event::PassesTheLock(_, way) => {
                self.world.lock = NOBODY;
                self.tell(way, Word::Lock)
            }
            Event::AsksAhead(_, need) => self.need(need),
            Event::PutsBack(_) => self.put_back(),
            Event::SendsAlong(way, need) => self.sends(way, need),
            Event::SendsTheTable(way) => self.answers_with_table(way).map(|_| ()),
            Event::SaysMore(_, way) => {
                self.tells |= 1 << way;
                Ok(())
            }
            Event::IsCut(far) => {
                self.is_cut(far);
                Ok(())
            }
            Event::TakesEmpty(far) => self.takes_empty(far),
            Event::ComesHome(far) => {
                self.comes_home(far);
                Ok(())
            }
            Event::Drops(far) => {
                self.drops(far);
                Ok(())
            }
            Event::TakesBack(far) => self.takes_back(far),
            Event::SeesToOthers => {
                self.world.owed = false;
                self.owes()
            }
        }
    }
}

/// The worlds that were come to: of each a number of 64 bits made from it, and
/// where the one is that it was come to from. Two worlds with one number would
/// be taken for one: among a hundred million there are two such with a chance of
/// one in some thousands.
struct Seen {
    numbers: Vec<AtomicU64>,
    from: Vec<AtomicU32>,
}

impl Seen {
    fn new(bits: u32) -> Self {
        Self {
            numbers: std::iter::repeat_with(AtomicU64::default)
                .take(1 << bits)
                .collect(),
            from: std::iter::repeat_with(AtomicU32::default)
                .take(1 << bits)
                .collect(),
        }
    }

    fn number<const FAR: usize>(world: &World<FAR>) -> u64 {
        let mut hasher = DefaultHasher::new();
        world.hash(&mut hasher);
        hasher.finish().max(1)
    }

    /// Its place, if it is new.
    fn insert(&self, number: u64, from: u32) -> Option<u32> {
        let last = self.numbers.len() - 1;
        let mut at = number as usize & last;
        loop {
            let there = &self.numbers[at];
            match there.compare_exchange(0, number, Ordering::AcqRel, Ordering::Acquire) {
                Ok(_) => {
                    self.from[at].store(from, Ordering::Release);
                    return Some(at as u32);
                }
                Err(other) if other == number => return None,
                Err(_) => at = (at + 1) & last,
            }
        }
    }

    /// What happened from the first world to the one at this place.
    fn how_it_came<const FAR: usize>(&self, mut at: u32, how: &How) -> Vec<Event> {
        let first = World::<FAR>::new();
        let mut numbers = Vec::new();
        let place = |at: u32| self.numbers[at as usize].load(Ordering::Acquire);
        while place(at) != Self::number(&first) {
            numbers.push(place(at));
            at = self.from[at as usize].load(Ordering::Acquire);
        }
        let (mut world, mut came, mut events) = (first, Vec::new(), Vec::new());
        while let Some(number) = numbers.pop() {
            world.events(&how.free, &mut events);
            let from = world;
            for event in &events {
                let mut found = false;
                let _ = from.after(*event, how, |next| {
                    let next = next.as_one_of_two();
                    if !found && Self::number(&next) == number {
                        (found, world) = (true, next);
                    }
                });
                if found {
                    came.push(*event);
                    break;
                }
            }
        }
        came
    }
}

/// What went wrong, and all that happened before. Of the far halves, which is
/// the first and which the second may change from one event to the next.
struct Fails {
    why: Broken,
    came: Vec<Event>,
    world: String,
}

impl std::fmt::Debug for Fails {
    fn fmt(&self, to: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        writeln!(to, "{}", self.why)?;
        self.came
            .iter()
            .try_for_each(|event| writeln!(to, "  {event:?}"))?;
        write!(to, "{}", self.world)
    }
}

/// Goes through every world there is, one event further each time, on all of
/// this computer's processors: how many there are, or the first in which
/// something is wrong. There is room for three quarters of 2 to the power of
/// `bits`, with 12 bytes for each.
fn walk<const FAR: usize>(how: How, bits: u32) -> Result<usize, Fails> {
    const AT_ONCE: usize = 64;
    let seen = Seen::new(bits);
    let room = seen.numbers.len() / 4 * 3;
    let first = World::<FAR>::new();
    let place = seen.insert(Seen::number(&first), 0).unwrap_or(0);
    let mut now = vec![vec![(first, place)]];
    let many = AtomicUsize::new(1);
    let threads = std::thread::available_parallelism().map_or(1, usize::from);
    while !now.is_empty() {
        let next = AtomicUsize::new(0);
        let pieces = now.iter().flat_map(|found| found.chunks(AT_ONCE));
        let pieces: Vec<_> = pieces.collect();
        let work = || {
            let (mut found, mut events) = (Vec::new(), Vec::new());
            let mut fails: Option<(World<FAR>, u32, Broken, Option<Event>)> = None;
            while let Some(piece) = pieces.get(next.fetch_add(1, Ordering::Relaxed)) {
                let before = found.len();
                for (world, at) in *piece {
                    let mut then = |world: World<FAR>| {
                        let world = world.as_one_of_two();
                        let place = seen.insert(Seen::number(&world), *at);
                        found.extend(place.map(|at| (world, at)));
                    };
                    if let Err((why, event)) = world.goes_on(&how, &mut events, &mut then) {
                        // Of several the least, so that it is the same one
                        // each time.
                        if fails.is_none_or(|(other, ..)| *world < other) {
                            fails = Some((*world, *at, why, event));
                        }
                    }
                }
                let before = many.fetch_add(found.len() - before, Ordering::Relaxed);
                assert!(before < room, "there is no room for so many worlds");
            }
            (found, fails)
        };
        let done: Vec<_> = std::thread::scope(|scope| {
            let works: Vec<_> = (0..threads).map(|_| scope.spawn(work)).collect();
            let done = works.into_iter().map(|work| work.join());
            done.map(|done| done.expect("no panic")).collect()
        });
        let fails = done.iter().filter_map(|(_, fails)| *fails);
        if let Some((world, at, why, event)) = fails.min_by_key(|(world, ..)| *world) {
            let mut came = seen.how_it_came::<FAR>(at, &how);
            came.extend(event);
            let world = format!("{world:?}");
            return Err(Fails { why, came, world });
        }
        now = done.into_iter().map(|(found, _)| found).collect();
        now.retain(|found| !found.is_empty());
    }
    Ok(many.into_inner())
}

/// All that goes though nobody asked for it.
const ANYTHING: &[Unasked] = &[Unasked::Back, Unasked::Along, Unasked::Table, Unasked::More];
const WRITE: &[Need] = &[Need::Write];

/// Nothing happens but what the machine's kernel does.
const QUIET: Free = Free {
    waits: &[],
    ahead: &[],
    unasked: &[],
    sends: 1,
    meanwhile: true,
    at_once: 1,
    lost: 0,
};

fn all<const FAR: usize>(what: &str, free: Free, bits: u32) {
    match walk::<FAR>(How { free, wrong: None }, bits) {
        Ok(many) => println!("{many} worlds with {FAR} far, {what}: every one gone through"),
        Err(fails) => panic!("{what}: {fails:?}"),
    }
}

/// One that waits while all of them ask, and all that goes unasked; and the far
/// half may be lost.
#[test]
fn in_every_order_a_table_of_two_halves_is_one_until_it_is_data() {
    let free = Free {
        waits: WRITE,
        ahead: WRITE,
        unasked: ANYTHING,
        at_once: 2,
        lost: 1,
        ..QUIET
    };
    all::<1>("one that waits and all that goes unasked", free, 20);
}

#[test]
fn in_every_order_a_table_of_three_halves_is_one_until_it_is_data() {
    let waits = Free {
        waits: WRITE,
        ..QUIET
    };
    all::<2>("one that waits", waits, 17);
    let lost = Free { lost: 2, ..waits };
    all::<2>("one that waits, and both may be lost", lost, 18);
    let ahead = Free {
        ahead: WRITE,
        unasked: &[Unasked::Table],
        meanwhile: false,
        ..QUIET
    };
    all::<2>("asks of all", ahead, 20);
}

/// As above with more at once: two gigabytes, and minutes in a debug build.
#[test]
#[ignore = "it takes two gigabytes"]
fn in_every_order_of_three_halves_with_more_at_once() {
    let more = Free {
        ahead: WRITE,
        unasked: &[Unasked::Table, Unasked::More],
        sends: 2,
        ..QUIET
    };
    all::<2>("asks of all and words of other pages", more, 26);
    let waits = Free {
        waits: WRITE,
        ahead: WRITE,
        unasked: &[Unasked::Table, Unasked::More],
        ..QUIET
    };
    all::<2>("one that waits among asks of all", waits, 26);
    let reads = Free {
        ahead: &NEEDS,
        meanwhile: false,
        ..QUIET
    };
    all::<2>("asks to read as well", reads, 26);
    let lost = Free {
        waits: WRITE,
        ahead: WRITE,
        unasked: &[Unasked::Table],
        lost: 2,
        ..QUIET
    };
    all::<2>("one that waits among asks, and both may be lost", lost, 26);
}

/// The walk sees each mistake, and this is what it leads to.
#[test]
fn whatever_is_left_out_goes_wrong_in_some_order() {
    const ANSWERS: Broken = Broken("an answer to nothing");
    const HANDS: Broken = Broken("data is in two hands");
    const OLD: Broken = Broken("an old page is read");
    const ALONE: Broken = Broken("two think that it is theirs alone");
    const EVER: Broken = Broken("one waits for ever");
    const MADE: Broken = Broken("made a twin and is this half's alone");
    const LOST: Broken = Broken("what was written last is lost");
    const KEPT: Broken = Broken("a page is kept with a half that is gone");
    const PART: Broken = Broken("home takes a part of the machine for all of it");
    let waits = Free {
        waits: WRITE,
        unasked: &[Unasked::Table],
        ..QUIET
    };
    let ahead = Free {
        ahead: WRITE,
        unasked: &[Unasked::Table],
        sends: 2,
        meanwhile: false,
        ..QUIET
    };
    let lost = Free {
        waits: WRITE,
        lost: 2,
        ..QUIET
    };
    let crossing = Free {
        waits: WRITE,
        ahead: WRITE,
        unasked: &[Unasked::Along],
        ..QUIET
    };
    let mistakes = [
        (Mistake::ActsOnAnAskTooSoon, waits, EVER),
        (Mistake::ActsOnAnAskTooLate, crossing, ANSWERS),
        (Mistake::AnswersAVoidAsk, ahead, ANSWERS),
        (Mistake::AnswersWithoutALook, waits, EVER),
        (Mistake::MakesATwinWithoutALook, ahead, MADE),
        (Mistake::LetsGoInSilence, waits, EVER),
        (Mistake::TellsNotTheSecond, ahead, HANDS),
        (Mistake::SaysNewsBeforeTheTwin, waits, OLD),
        (Mistake::GoesByWhatNoLookHasSeen, ahead, HANDS),
        (Mistake::ForgetsItsAsk, ahead, ANSWERS),
        (Mistake::EndsItForAll, ahead, ALONE),
        (Mistake::TakesAnyAloneForTheLast, ahead, MADE),
        (Mistake::HoldsWhatNobodySpeaksOf, waits, EVER),
        (Mistake::LooksNotForWhatIsLost, lost, LOST),
        (Mistake::KeepsItsAsks, lost, KEPT),
        (Mistake::KeepsItsTwins, lost, EVER),
        (Mistake::ForgetsWhatOthersAsked, lost, EVER),
        (Mistake::TakesACutForSeenTo, lost, PART),
    ];
    for (mistake, free, leads_to) in mistakes {
        let how = How {
            free,
            wrong: Some(mistake),
        };
        let fails = walk::<2>(how, 22).expect_err("something goes wrong");
        println!("{mistake:?}: {fails:?}\n");
        assert_eq!(fails.why, leads_to, "{mistake:?}");
    }
}

/// Where the table is, and the one above it, whose entry with this number names
/// it.
const PAGE: u64 = 2;
const ABOVE: u64 = 1;
const ENTRY: u16 = 5;
const BOTH: u8 = 0b11;

/// What is done with a table, on home with two far halves.
#[derive(Debug, Clone, Copy)]
enum Order {
    /// The kernel here puts the entry above, or takes it out; and changes the
    /// table.
    Names(bool),
    Writes,
    Look,
    News(usize),
    Twin(usize),
    Twinned(usize),
    Untwinned(usize),
    HearsAbove(bool, usize),
    HearsInside(usize),
}

impl Order {
    const ALL: [Self; 18] = [
        Self::Names(false),
        Self::Names(true),
        Self::Writes,
        Self::Look,
        Self::News(0),
        Self::News(1),
        Self::Twin(0),
        Self::Twin(1),
        Self::Twinned(0),
        Self::Twinned(1),
        Self::Untwinned(0),
        Self::Untwinned(1),
        Self::HearsAbove(false, 0),
        Self::HearsAbove(true, 0),
        Self::HearsAbove(false, 1),
        Self::HearsAbove(true, 1),
        Self::HearsInside(0),
        Self::HearsInside(1),
    ];
}

/// The machine's memory: a page for nothing, the table above, and the table.
#[repr(align(4096))]
struct Memory([[AtomicU64; 512]; 3]);

/// [`Keeps`] and the real [`twins::Twins`], given the same orders.
struct Alike<'a> {
    memory: &'a Memory,
    twins: twins::Twins,
    keeps: Keeps,
    /// What the first entry of the table was at the last look.
    agreed: u64,
}

impl<'a> Alike<'a> {
    fn new(memory: &'a Memory) -> Self {
        let map = twins::Map(vec![twins::Stretch {
            at: 0,
            size: size_of::<Memory>() as u64,
            offset: 0,
            here: std::ptr::from_ref(memory).expose_provenance(),
        }]);
        let above = twins::Table {
            level: 2,
            above: None,
            program: false,
        };
        memory.0[ABOVE as usize][usize::from(ENTRY)].store(Self::entry(true), Ordering::Release);
        memory.0[PAGE as usize][0].store(0, Ordering::Release);
        let mut twins = twins::Twins::new(map, None, [(ABOVE, above)], 2);
        for way in 0..2 {
            assert!(twins.twin(ABOVE, way).is_some(), "it is a table");
        }
        Self {
            memory,
            twins,
            keeps: World::<2>::new().keeps[0],
            agreed: 0,
        }
    }

    /// What the entry above is, there and writable.
    fn entry(named: bool) -> u64 {
        if named { PAGE << 12 | 3 } else { 0 }
    }

    fn first(&self) -> &AtomicU64 {
        &self.memory.0[PAGE as usize][0]
    }

    /// Does the same with both, and looks whether the same came of it. Whether
    /// it can be done at all.
    fn takes(&mut self, order: Order) -> bool {
        let table = twins::Table {
            level: 1,
            above: Some(ABOVE),
            program: false,
        };
        let is_told = |keeps: &Keeps, way: usize| keeps.ended >> way & 1 == 0;
        let next = self.first().load(Ordering::Acquire) + (1 << 12);
        let mut keeps = self.keeps;
        match order {
            Order::Names(named) => {
                keeps.named = named;
                let above = &self.memory.0[ABOVE as usize][usize::from(ENTRY)];
                above.store(Self::entry(named), Ordering::Release);
            }
            Order::Writes => {
                keeps.changed = keeps.is_twin();
                self.first().store(next, Ordering::Release);
            }
            Order::Look => {
                let changed = keeps.changed;
                keeps.look(BOTH);
                if changed && !keeps.changed {
                    self.agreed = self.first().load(Ordering::Acquire);
                }
                self.twins.look();
            }
            Order::News(way) => {
                let News {
                    ended,
                    above,
                    inside,
                } = keeps.news(way);
                let above = above.map(|named| (ABOVE, vec![(ENTRY, Self::entry(named))]));
                let inside = inside.then(|| (PAGE, vec![(0, self.agreed)]));
                let changed = |(page, entries)| twins::News::Changed(page, entries);
                let ended = ended.then_some(twins::News::Untwinned(PAGE));
                let news = ended.into_iter().chain(above.map(changed));
                let news: Vec<_> = news.chain(inside.map(changed)).collect();
                assert_eq!(self.twins.news(way), news, "the news");
            }
            // What was to be told goes before a table is a twin again.
            Order::Twin(way) if is_told(&keeps, way) => {
                if !keeps.is_twin() {
                    self.agreed = self.first().load(Ordering::Acquire);
                }
                let is_table = keeps.twin(way);
                let entries = self.twins.twin(PAGE, way).map(|(_, entries)| entries[0]);
                assert_eq!(entries, is_table.then_some(self.agreed), "the twin");
            }
            Order::Twinned(way) if is_told(&keeps, way) && keeps.twinned(way).is_ok() => {
                let mut entries = [0; 512];
                (entries[0], self.agreed) = (next, next);
                self.first().store(next, Ordering::Release);
                self.twins.twinned(PAGE, table, &entries, way);
            }
            Order::Untwinned(way) => {
                keeps.untwinned(way);
                self.twins.untwinned(PAGE, way);
            }
            Order::HearsAbove(named, way) if keeps.hears_above(named, way, BOTH).is_ok() => {
                let entries = [(ENTRY, Self::entry(named))];
                let heard = self.twins.changed(ABOVE, &entries, way);
                heard.expect("the table above is a twin");
            }
            Order::HearsInside(way) if keeps.is_with(way) && keeps.hears_inside(way).is_ok() => {
                self.agreed = next;
                let heard = self.twins.changed(PAGE, &[(0, next)], way);
                heard.expect("the table is a twin");
            }
            _ => return false,
        }
        let real = &self.twins;
        let with = (0..2).fold(0, |with, way| {
            with | u8::from(real.is_with(PAGE, way)) << way
        });
        assert_eq!((with, real.crossed), (keeps.with, 0));
        let is_known = keeps.known || keeps.is_twin();
        assert_eq!(real.table(PAGE).is_some(), is_known, "whether it is known");
        assert_eq!(real.is_named(PAGE, &table), keeps.named);
        self.keeps = keeps;
        true
    }
}

/// [`Keeps`] is what the real twins have of a page: in every state that it can
/// come to, each order does the same to both, and so do a look and the news
/// after that.
#[test]
fn what_is_kept_here_of_a_table_is_what_the_twins_keep() {
    let memory = Memory(std::array::from_fn(|_| {
        std::array::from_fn(|_| AtomicU64::new(0))
    }));
    let mut seen = std::collections::HashSet::from([Alike::new(&memory).keeps]);
    let mut left = std::collections::VecDeque::from([Vec::new()]);
    let mut many = 0;
    while let Some(orders) = left.pop_front() {
        for order in Order::ALL {
            let mut alike = Alike::new(&memory);
            assert!(orders.iter().all(|order| alike.takes(*order)));
            if !alike.takes(order) {
                continue;
            }
            many += 1;
            let keeps = alike.keeps;
            let last = [Order::Look, Order::News(0), Order::News(1)];
            assert!(last.into_iter().all(|order| alike.takes(order)));
            if seen.insert(keeps) {
                left.push_back(orders.iter().copied().chain([order]).collect());
            }
        }
    }
    println!("{many} orders, in each of {} states", seen.len());
}

/// Whether an ask is void, an `Alone` old, or an `Old` not heard yet, is said by
/// counts in [`super::pages::Olds`]. Here it is seen of the words on their way:
/// that comes to the same, whatever is said and heard in whichever order. Asks and
/// the rest come on two lines: each is held against what was heard on its own.
#[test]
fn what_is_seen_of_the_words_on_their_way_is_what_the_counts_say() {
    const STEPS: u32 = 7;
    let ask = Word::Says(Says::Ask(Need::Read));
    for number in 0..6u32.pow(STEPS) {
        // What asks, and the rest.
        let (mut to, mut from) = (Wire::default(), [Wire::default(); 2]);
        let mut made: [super::pages::Olds; 2] = Default::default();
        let (mut heard, mut counts) = (0, [const { std::collections::VecDeque::new() }; 2]);
        for step in 0..STEPS {
            let does = number / 6u32.pow(step) % 6;
            match does {
                0 => {
                    made.iter_mut().for_each(|made| made.says(PAGE));
                    from.iter_mut().for_each(Wire::is_before_a_twin);
                    to.push(Word::Twin.code() << 1).expect("room");
                }
                1 => heard += u64::from(to.pop().is_some()),
                2 | 3 => {
                    let (crosses, line) = (to.has(Word::Twin), does as usize - 2);
                    let word = match (line, crosses) {
                        (0, true) => Word::Void(Need::Read),
                        (0, false) => ask,
                        _ => Word::Alone(!crosses),
                    };
                    from[line].push(word.code() << 1).expect("room");
                    counts[line].push_back(heard);
                }
                _ => {
                    let line = does as usize - 4;
                    let Some((word, count)) = from[line].pop().zip(counts[line].pop_front()) else {
                        continue;
                    };
                    made[line].heard(count);
                    let word = Word::of(word >> 1);
                    let is_void = matches!(word, Word::Void(_) | Word::Alone(false));
                    assert_eq!(made[line].crossed(PAGE), is_void, "{number}, {step}");
                }
            }
        }
    }
}
