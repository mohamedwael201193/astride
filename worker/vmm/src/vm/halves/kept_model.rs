//! Nothing is lost with a server, gone through in every order.
//!
//! A far half may vanish at any moment, and the machine goes on at home with
//! everything that anybody has seen. For that a far half says whatever tells of
//! what its processors did in one message, a [`Lot`]: what is said, the bytes of
//! each page that it has alone and wrote since its last lot, and an [`Account`]
//! of its processors, all as of one instant. Home takes a lot in whole or not
//! at all. When the half is lost, the pages it had alone are home's again as they
//! lie there, and its processors go on from the last account.
//!
//! Here are home and one or two far halves, with two pages and up to three
//! processors, each with a short program. Who has a page is for the real rules
//! to say ([`Page`], [`star`]). Beside them is a model of the rest: lots, the
//! bytes that home keeps under a page that is not its own, accounts, the state
//! that home sent a processor with, processors that go and come, a device at home
//! that counts, interrupts and wakes. Every order in which all this can happen
//! is gone through, with each far half lost at any moment, and:
//!
//! - in every state a page is in one hand to be written or in several to be read;
//! - what the programs found in the end they could have found in one memory where
//!   one thing happens after another, and with no half lost as well;
//! - the device counted each access once, loss or no loss;
//! - each interrupt was seen, and nobody waits for ever: from every state there
//!   is a way to the end of all programs.
//!
//! What a program writes depends on all that it read. So whoever saw something
//! of a processor that was then set back finds a value that no run could have.
//!
//! [`Mistake`] has what somebody who writes this could do wrong, and a test
//! shows that each of them is found.
//!
//! Left out are:
//!
//! - Pages that are more than a lot carries, which are lost with their half: the
//!   programs that own them end, and there is nothing to compare.
//! - Of page tables that several halves keep, all but one word that one processor
//!   changes and any looks at. When a page becomes such a table and ends as one is
//!   in [`super::star_tables`], and not what its bytes are to home then.
//! - Home's steps while it sees to a loss. They are one step here, a while after
//!   the line was cut, with all others at work in between.
//! - Several things said in one lot. One lot for each goes through more orders.
//! - Time, and what a processor has besides its place in its program: what KVM
//!   writes for it, and its timer.

use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::sync::atomic::{AtomicUsize, Ordering};

use super::pages::{Broken, Has, Need, Page, Says, packed, unpacked};
use super::star;

const PAGES: usize = 2;
const FARS: usize = 2;
const SIDES: usize = FARS + 1;
const CPUS: usize = 3;
/// The longest program.
const LONG: usize = 4;

/// Kinds of interrupts: a wake may come once too often, as the kernel's own do,
/// and one of a device has a handler, which finds nothing to do the second time.
const WAKE: u8 = 1;
const DEVICE: u8 = 2;

/// One thing that a program does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Op {
    Write(usize),
    Read(usize),
    /// Writes what every other of these writes, as who takes a lock does.
    Lock(usize),
    /// Writes the page full of zeros again.
    Unlock(usize),
    /// Has the device count one more: a write of it.
    Add,
    /// Has it count, and reads how far it is.
    Take,
    /// Waits until the page was written, asleep between two looks at it.
    Await(usize),
    Wake(usize),
    /// Changes the page table that all halves keep, and finds what was there.
    Swap,
    /// Goes by that table, as it is where the processor is.
    Look,
}
use Op::{Add, Await, Lock, Look, Read, Swap, Take, Unlock, Wake, Write};

/// An access of a device that a processor is in the middle of.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
enum Access {
    #[default]
    None,
    /// The instruction is over, and the processor is held until home made it.
    Adds,
    /// The instruction is over once the answer is here.
    Takes,
    /// As that, in the handler of an interrupt, of another device.
    Handles,
}

/// The state of a processor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
struct Cpu {
    at: u8,
    found: [u16; LONG],
    sleeps: bool,
    access: Access,
    /// How many accesses it began.
    number: u8,
    /// The interrupts that wait for it.
    pending: u8,
    /// What the handler of the device's interrupt found: 0 before it ran.
    handled: u16,
}

/// Where a processor is, by the half that has it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Place {
    /// Its state is on a line, or gone.
    Nowhere,
    Home,
    Far(usize),
    /// Its state came, and it does not run yet.
    Arrives(usize),
    /// It runs no more, and its state is still to be said.
    Leaves(usize),
    /// It came home from this half, which may be lost before it runs there.
    Comes(usize),
}

/// What home needs of the processors of a half to have them go on without it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
struct Account {
    left: [Option<Cpu>; CPUS],
    /// A bit for each of these that does not run there any more: what came for it
    /// since is not in its state.
    leaves: u8,
    /// How many interrupts the half heard in all.
    heard: u8,
}

/// What a lot says of the processors.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Told {
    /// Of a mistake alone.
    Nothing,
    /// One could not be called out: home cannot go on from here.
    CannotGoOn,
    All(Account),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct Lot {
    /// What the table holds, if it changed: ahead of what is said.
    news: Option<u16>,
    said: Option<Box<Word>>,
    kept: [Option<u16>; PAGES],
    told: Told,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Word {
    /// What the rules say of a page, and what it holds.
    Page(usize, Says, u16),
    /// What the table holds now.
    Changed(u16),
    Interrupt(usize, u8),
    Processor(usize, Cpu),
    /// A processor's access with this number, and whether it is a handler's.
    Io(usize, u8, bool),
    IoDone(usize, u16),
    /// Far heard so many times that its copy of the page is old.
    Heard(usize, u8),
    Lot(Lot),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Line {
    There,
    /// It is lost, and home has not seen to it.
    Cut,
    Gone,
}

/// How often something may happen that nothing calls for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct Free {
    /// Lots in which nothing is said.
    lots: u8,
    /// Lots from which home cannot go on, since a processor waits for a page.
    bad: u8,
    /// Processors that leave one side for another.
    moves: u8,
    /// Pages that go unasked.
    unasked: u8,
    /// Far halves that are lost.
    lost: u8,
}

const NONE: Free = Free {
    lots: 0,
    bad: 0,
    moves: 0,
    unasked: 0,
    lost: 0,
};
/// A far half says how often it heard that a page is old after so many at the
/// latest.
const OLDS: u8 = 2;
const LOST: Free = Free { lost: 1, ..NONE };

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct World {
    /// Each page as home keeps it with each far half, and as that one does.
    home: [[u8; FARS]; PAGES],
    far: [[u8; FARS]; PAGES],
    /// What each side has in the page's place. At home that is what it keeps of
    /// a page that is a far half's alone.
    holds: [[u16; SIDES]; PAGES],
    /// On each far side: what home was told of a page that is that half's alone, or
    /// told it.
    told: [[Option<u16>; PAGES]; FARS],
    /// The table as each side has it, and whether each half changed it since its
    /// last lot.
    table: [u16; SIDES],
    changed: [bool; FARS],
    /// A bit for each page that the half wrote since its last lot.
    written: [u8; FARS],
    to: [Vec<Word>; FARS],
    from: [Vec<Word>; FARS],
    cpus: [Cpu; CPUS],
    place: [Place; CPUS],
    /// On each far side: the interrupts for processors that do not run there, and
    /// how many it heard.
    held: [[u8; CPUS]; FARS],
    heard: [u8; FARS],
    /// How often each heard that a page is old, and has not said.
    olds_heard: [[u8; PAGES]; FARS],
    /// From here on all is at home. With which half each processor is, 0 for
    /// none, and the state that it went there with, until an account names it.
    with: [u8; CPUS],
    sent: [Option<Cpu>; CPUS],
    /// How many interrupts were sent to each half, and those that are not
    /// forgotten, each with its number.
    interrupted: [u8; FARS],
    since: [Vec<(u8, usize, u8)>; FARS],
    /// None while home cannot go on without that half.
    accounts: [Option<Account>; FARS],
    /// The accesses that wait for their turn, and the last answer to each
    /// processor with its number.
    queue: Vec<(usize, u8, bool)>,
    answers: [(u8, u16); CPUS],
    /// Of a mistake alone: the answer that a processor's next access gets.
    gifts: [Option<u16>; CPUS],
    counts: [u16; 2],
    olds: [[u8; PAGES]; FARS],
    lines: [Line; FARS],
    /// The machine ended with a half that home could not go on without.
    ended: bool,
    /// A bit for each processor that a device is yet to interrupt.
    interrupts: u8,
    free: Free,
}

/// What may be wrong, one thing at a time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mistake {
    /// The account goes in a message of its own, behind what was said.
    AccountAfterThePages,
    /// Home acts on what is said in a lot before the rest of it is there.
    ActsOnHalfALot,
    /// The states are read first, and a processor goes on before the bytes are.
    WritesAfterTheAccount,
    /// The bytes are read first, and a processor goes on before the states are.
    BytesBeforeTheAccount,
    /// What changed in a table goes ahead of the lot, with nothing beside it.
    NewsWithNoLot,
    /// It is looked for when the processors go on already.
    LooksAfterTheAccount,
    /// Home keeps nothing of a page that it gives.
    ForgetsWhatItGave,
    /// A lot is without the bytes of the pages that nobody asked for.
    KeepsNothing,
    /// It has those of one page, and does not say that another was left out.
    LeavesOneOut,
    /// A processor that leaves is in no account though its state was not said.
    LeavesInSilence,
    /// One that arrived and runs since the processors were chosen is in none.
    MissesOneThatCame,
    /// Home drops the state it sent at the next account, whoever that names.
    DropsWhatItSent,
    /// Home does not keep the state that it sends.
    SendsAndForgets,
    /// Home goes by an older account for one that came home and went again.
    GoesByAnOldAccount,
    /// Home keeps no answer: the access is made again.
    MakesItAgain,
    /// The answer is dropped at the next account, though that has the processor
    /// in the same access still.
    DropsTheAnswer,
    /// The answer goes to whatever access of the processor comes first, and
    /// its interrupts go before that.
    AnswersTheFirst,
    /// A write that is over is waited for once more.
    WaitsForAWriteAgain,
    /// Accesses still wait for their turn as the processors go on.
    ForgetsTheQueue,
    /// What home sent since the account is not sent again.
    SendsNothingAgain,
    /// It is, but only to the processors that were there.
    SendsOnlyThere,
    /// Home forgets what is counted, whether or not its processor is named.
    ForgetsWhatIsCounted,
    /// It forgets what is counted and whose processor is named, though that one
    /// has left and its state is from before.
    TakesOneThatLeftForThere,
    /// Home forgets an interrupt after a while.
    ForgetsInTime,
    /// The interrupts are counted after the states were read.
    CountsLate,
    /// A processor that arrived runs before it was given what was held for it.
    RunsBeforeItsHeld,
    /// One leaves without its pending ones, which its stand-in passes on.
    LeavesThemBehind,
    /// After a loss nobody is woken.
    WakesNobody,
    /// The others that read a page are not told that one of them writes it.
    TellsNotWhoReads,
    /// What the lost half had to write counts as never written: the word that
    /// the other one's copy is old is taken back.
    TakesBackAnOld,
    /// The state of one that waits for a page cannot be read until it came.
    WaitsForWhoWaits,
    /// As that, and the word that a page went already waits for a lot as well.
    GoneInALot,
    /// Home does not lay the bytes of a lot from which it cannot go on.
    DropsTheBytesOfABadLot,
    /// Home goes by the account before such a lot.
    GoesBackBeforeABadLot,
    /// A far half remembers what home was told of a page that went as zeros.
    RemembersWhatWentAsZeros,
    /// Home looks for one that has come among those that were lost.
    LooksForOneThatCame,
}

/// A machine and what its processors run.
#[derive(Debug, Clone)]
struct Scene {
    fars: usize,
    programs: Vec<Vec<Op>>,
    /// The half that each runs on at first, 0 for home.
    on: Vec<usize>,
    /// The side that has each page at first, or none for all to read.
    lies: [Option<usize>; PAGES],
    /// A bit for each processor that a device interrupts once, and whether the
    /// handler reads another device.
    interrupts: u8,
    handler: bool,
    free: Free,
    wrong: Option<Mistake>,
}

/// What happened, for the words of a failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Event {
    Does(usize, Op),
    Needs(usize, Op),
    Sleeps(usize),
    WakesUp(usize),
    IsInterrupted(usize),
    DeviceInterrupts(usize),
    /// Which far half, and which page.
    HomeAnswers(usize, usize),
    FarAnswers(usize, usize),
    PutsBack(usize, usize),
    SendsAlong(usize, usize),
    FarHears(usize),
    HomeHears(usize),
    HomeHearsAPart(usize),
    HomeForgets(usize),
    Arrives(usize),
    Leaves(usize),
    SaysProcessor(usize),
    GoesTo(usize, usize),
    /// The far half, and the processor that ran there.
    PassesOn(usize, usize),
    MakesAccess,
    SaysALot(usize),
    SaysItHeard(usize),
    IsLost(usize),
    GoesOnWithout(usize),
}

/// Who is told what may happen next, and what comes of it.
type Then<'a> = &'a mut dyn FnMut(Event, World);
/// What a far half says in a lot: it changes what the half has.
type Saying<'a> = &'a dyn Fn(&mut World) -> Word;

/// What each processor found, and its handler.
type Found = [([u16; LONG], u16); CPUS];

/// What a write writes: another value for each, and for all that was read before.
fn value(cpu: usize, state: &Cpu) -> u16 {
    let first = ((cpu as u32) << 8 | (u32::from(state.at) + 1)).wrapping_mul(0x9e37_79b1);
    let sum = state.found.iter().fold(first, |sum, found| {
        (sum ^ u32::from(*found)).wrapping_mul(0x0100_0193) ^ (sum >> 13)
    });
    (sum ^ (sum >> 16)) as u16 | 1
}

/// What the operation leaves in its page.
fn writes(op: Op, cpu: usize, state: &Cpu) -> Option<u16> {
    match op {
        Write(_) => Some(value(cpu, state)),
        Lock(_) => Some(LOCKED),
        Unlock(_) => Some(0),
        _ => None,
    }
}

const LOCKED: u16 = 0x10c4;
/// In the place of a page's bytes: that home has them already.
const AS_KEPT: u16 = 0x5a3e;
/// The bytes of a page that was thrown away: no write writes this.
const NO_BYTES: u16 = 0xdeac;

fn brings(says: Says) -> bool {
    matches!(
        says,
        Says::Give { bytes: true, .. } | Says::Back { bytes: true } | Says::Along(_)
    )
}

fn broken(error: Broken) -> String {
    error.to_string()
}

impl World {
    fn new(scene: &Scene) -> Self {
        let page = |has| {
            packed(Page {
                has,
                ..Page::home()
            })
        };
        let each = |lies: Option<usize>, there, elsewhere| {
            std::array::from_fn(|far| {
                page(match lies {
                    None => Has::Read,
                    Some(side) if side == far + 1 => there,
                    Some(_) => elsewhere,
                })
            })
        };
        let mut world = Self {
            home: scene.lies.map(|lies| each(lies, Has::Nothing, Has::Write)),
            far: scene.lies.map(|lies| each(lies, Has::Write, Has::Nothing)),
            holds: [[0; SIDES]; PAGES],
            told: Default::default(),
            table: [0; SIDES],
            changed: [false; FARS],
            written: [0; FARS],
            to: Default::default(),
            from: Default::default(),
            cpus: Default::default(),
            place: [Place::Home; CPUS],
            held: Default::default(),
            heard: [0; FARS],
            olds_heard: Default::default(),
            with: [0; CPUS],
            sent: Default::default(),
            interrupted: [0; FARS],
            since: Default::default(),
            accounts: [Some(Account::default()); FARS],
            queue: Vec::new(),
            answers: Default::default(),
            gifts: Default::default(),
            counts: [0; 2],
            olds: Default::default(),
            lines: [Line::There; FARS],
            ended: false,
            interrupts: scene.interrupts,
            free: scene.free,
        };
        for (cpu, on) in scene.on.iter().enumerate().filter(|(_, on)| **on > 0) {
            world.place[cpu] = Place::Far(on - 1);
            world.with[cpu] = *on as u8;
            if let Some(account) = &mut world.accounts[on - 1] {
                account.left[cpu] = Some(Cpu::default());
            }
        }
        for far in scene.fars..FARS {
            world.lines[far] = Line::Gone;
            for page in 0..PAGES {
                world.home[page][far] = packed(Page::home());
                world.far[page][far] = packed(Page::far());
            }
        }
        world
    }

    fn is_there(&self, far: usize) -> bool {
        self.lines[far] == Line::There
    }

    /// Whether the processor is with this half, running there or not.
    fn is_at(&self, cpu: usize, far: usize) -> bool {
        match self.place[cpu] {
            Place::Far(at) | Place::Arrives(at) | Place::Leaves(at) => at == far,
            Place::Nowhere | Place::Home | Place::Comes(_) => false,
        }
    }

    fn has(&self, side: usize, page: usize) -> Has {
        match side {
            0 => star::has(&self.home[page].map(unpacked)),
            side => unpacked(self.far[page][side - 1]).has,
        }
    }

    /// Home goes by a rule for all far halves: what it says is said, to those
    /// that are there.
    fn at_home<R>(
        &mut self,
        page: usize,
        rule: impl FnOnce(&mut [Page], &mut dyn FnMut(usize, Says)) -> R,
    ) -> R {
        let mut each = self.home[page].map(unpacked);
        let mut said = Vec::new();
        let done = rule(&mut each, &mut |far, says| said.push((far, says)));
        self.home[page] = each.map(packed);
        for (far, says) in said {
            if self.is_there(far) {
                self.olds[far][page] += u8::from(says == Says::Old && self.free.unasked > 0);
                let holds = if brings(says) { self.holds[page][0] } else { 0 };
                self.to[far].push(Word::Page(page, says, holds));
            }
        }
        done
    }

    fn at_far<R>(&mut self, far: usize, page: usize, rule: impl FnOnce(&mut Page) -> R) -> R {
        let mut kept = unpacked(self.far[page][far]);
        let done = rule(&mut kept);
        self.far[page][far] = packed(kept);
        done
    }

    /// Something on this side needs the page.
    fn needs(&mut self, side: usize, page: usize, need: Need) {
        if side == 0 {
            return self.at_home(page, |each, says| star::need(each, need, says));
        }
        let far = side - 1;
        if let Some(says) = self.at_far(far, page, |page| page.need(need, false)) {
            // An ask tells nothing: it goes with no lot.
            self.from[far].push(Word::Page(page, says, 0));
        }
    }

    /// Home has an interrupt for a processor, wherever that is.
    fn interrupts(&mut self, cpu: usize, kind: u8) {
        let Some(far) = usize::from(self.with[cpu]).checked_sub(1) else {
            self.cpus[cpu].pending |= kind;
            return;
        };
        if matches!(self.place[cpu], Place::Comes(_)) {
            // It is held for it until it runs.
            self.cpus[cpu].pending |= kind;
            return;
        }
        self.interrupted[far] += 1;
        self.since[far].push((self.interrupted[far], cpu, kind));
        if self.is_there(far) {
            self.to[far].push(Word::Interrupt(cpu, kind));
        }
    }

    /// At home: the table holds this from now on, as this side has it already. The
    /// others are told before they can see anything that came of it.
    fn table_is(&mut self, holds: u16, from: usize) {
        self.table[0] = holds;
        for far in 0..FARS {
            if self.is_there(far) && far + 1 != from {
                self.to[far].push(Word::Changed(holds));
            }
        }
    }

    /// The access that a processor is in the middle of is answered.
    fn answers(&mut self, cpu: usize, result: u16) {
        let cpu = &mut self.cpus[cpu];
        match std::mem::take(&mut cpu.access) {
            Access::None | Access::Adds => {}
            Access::Takes => {
                cpu.found[usize::from(cpu.at)] = result;
                cpu.at += 1;
            }
            Access::Handles => cpu.handled = result,
        }
    }

    /// The device counts one more: which, and how far it is.
    fn counts(&mut self, handles: bool) -> u16 {
        let count = &mut self.counts[usize::from(handles)];
        *count += 1;
        *count
    }

    /// A processor on this side begins an access.
    fn begins(
        mut self,
        scene: &Scene,
        (cpu, side): (usize, usize),
        access: Access,
        event: Event,
        then: Then<'_>,
    ) {
        let state = &mut self.cpus[cpu];
        state.number += 1;
        state.access = access;
        // A write is brought to its end before it is said, and the state in the
        // account is the one after it: nothing comes again.
        state.at += u8::from(access == Access::Adds);
        let (number, handles) = (state.number, access == Access::Handles);
        if let Some(gift) = self.gifts[cpu].take() {
            self.answers(cpu, gift);
            return then(event, self);
        }
        if side == 0 {
            let result = self.counts(handles);
            self.answers(cpu, result);
            return then(event, self);
        }
        let io = |_: &mut Self| Word::Io(cpu, number, handles);
        self.says_in_a_lot(scene, side - 1, Some(&io), event, then);
    }

    /// What a processor may do next where it runs.
    fn runs(&self, scene: &Scene, cpu: usize, side: usize, then: Then<'_>) {
        let state = self.cpus[cpu];
        if state.access != Access::None {
            return;
        }
        if state.pending & DEVICE != 0 {
            let mut world = self.clone();
            world.cpus[cpu].pending &= !DEVICE;
            let event = Event::IsInterrupted(cpu);
            if scene.handler && state.handled == 0 {
                world.begins(scene, (cpu, side), Access::Handles, event, then);
            } else {
                world.cpus[cpu].handled = state.handled.max(1);
                then(event, world);
            }
        }
        let Some(op) = scene.programs[cpu].get(usize::from(state.at)).copied() else {
            return;
        };
        let mut world = self.clone();
        let does = Event::Does(cpu, op);
        match op {
            Await(_) if state.sleeps => {
                if state.pending & WAKE != 0 {
                    world.cpus[cpu].pending &= !WAKE;
                    world.cpus[cpu].sleeps = false;
                    then(Event::WakesUp(cpu), world);
                }
            }
            Read(page) | Write(page) | Lock(page) | Unlock(page) | Await(page) => {
                let need = need_of(op);
                if !self.has(side, page).allows(need) {
                    world.needs(side, page, need);
                    if world != *self {
                        then(Event::Needs(cpu, op), world);
                    }
                    return;
                }
                let holds = &mut world.holds[page][side];
                let after = &mut world.cpus[cpu];
                match op {
                    Write(_) | Lock(_) | Unlock(_) => {
                        *holds = writes(op, cpu, &state).unwrap_or_default();
                        if side > 0 {
                            world.written[side - 1] |= 1 << page;
                        }
                    }
                    Await(_) if *holds == 0 => {
                        after.sleeps = true;
                        return then(Event::Sleeps(cpu), world);
                    }
                    _ => after.found[usize::from(state.at)] = *holds,
                }
                after.at += 1;
                then(does, world);
            }
            Wake(other) => {
                world.cpus[cpu].at += 1;
                match side.checked_sub(1) {
                    None => world.interrupts(other, WAKE),
                    Some(far) if self.place[other] == Place::Far(far) => {
                        world.cpus[other].pending |= WAKE;
                    }
                    // Its stand-in takes it and passes it on, a moment later and with
                    // no lot: one too many does no harm.
                    Some(far) => world.held[far][other] |= WAKE,
                }
                then(does, world);
            }
            Swap => {
                world.cpus[cpu].found[usize::from(state.at)] = self.table[side];
                world.cpus[cpu].at += 1;
                match side.checked_sub(1) {
                    None => world.table_is(value(cpu, &state), 0),
                    Some(far) => {
                        world.table[side] = value(cpu, &state);
                        world.changed[far] = true;
                    }
                }
                then(does, world);
            }
            Look => {
                world.cpus[cpu].found[usize::from(state.at)] = self.table[side];
                world.cpus[cpu].at += 1;
                then(does, world);
            }
            Add => world.begins(scene, (cpu, side), Access::Adds, does, then),
            Take => world.begins(scene, (cpu, side), Access::Takes, does, then),
        }
    }

    /// The bytes of the pages that the half has alone and wrote since its last
    /// lot.
    fn keeps(&mut self, scene: &Scene, far: usize) -> [Option<u16>; PAGES] {
        let written = std::mem::take(&mut self.written[far]);
        let mut kept = [None; PAGES];
        for page in (0..PAGES).filter(|page| written >> page & 1 == 1) {
            let is_left_out = match scene.wrong {
                Some(Mistake::KeepsNothing) => true,
                Some(Mistake::LeavesOneOut) => kept.iter().any(Option::is_some),
                _ => false,
            };
            let holds = Some(self.holds[page][far + 1]);
            let is_alone = unpacked(self.far[page][far]).has == Has::Write;
            if is_alone && !is_left_out && self.told[far][page] != holds {
                (kept[page], self.told[far][page]) = (holds, holds);
            }
        }
        kept
    }

    /// The page goes home: what is said of what it holds.
    fn leaves(&mut self, scene: &Scene, far: usize, page: usize) -> u16 {
        let holds = self.holds[page][far + 1];
        let told = self.told[far][page];
        if holds != 0 || scene.wrong != Some(Mistake::RemembersWhatWentAsZeros) {
            self.told[far][page] = None;
        }
        match holds != 0 && told == Some(holds) {
            true => AS_KEPT,
            false => holds,
        }
    }

    /// Every processor of the half whose state home was not told, but one that has
    /// not run there: home has the state it sent that one with.
    fn accounts_for(&self, scene: &Scene, far: usize) -> Account {
        let is_named = |cpu: usize| match self.place[cpu] {
            Place::Far(at) => at == far,
            Place::Leaves(at) => at == far && scene.wrong != Some(Mistake::LeavesInSilence),
            _ => false,
        };
        let is_missed = |cpu: usize| {
            scene.wrong == Some(Mistake::MissesOneThatCame) && self.sent[cpu].is_some()
        };
        Account {
            left: std::array::from_fn(|cpu| {
                (is_named(cpu) && !is_missed(cpu)).then(|| self.cpus[cpu])
            }),
            leaves: (0..CPUS)
                .filter(|cpu| self.place[*cpu] == Place::Leaves(far))
                .map(|cpu| 1 << cpu)
                .sum(),
            heard: self.heard[far],
        }
    }

    /// Whether a processor of the half waits for a page that was asked for.
    fn some_waits(&self, scene: &Scene, far: usize) -> bool {
        scene.programs.iter().enumerate().any(|(cpu, program)| {
            let state = &self.cpus[cpu];
            let Some(op) = program.get(usize::from(state.at)) else {
                return false;
            };
            let (Read(page) | Write(page) | Await(page)) = *op else {
                return false;
            };
            let page = unpacked(self.far[page][far]);
            self.place[cpu] == Place::Far(far)
                && state.access == Access::None
                && !state.sleeps
                && !page.has.allows(need_of(*op))
                && page.asked.is_some()
        })
    }

    /// A far half says what tells of what its processors did.
    fn says_in_a_lot(
        &self,
        scene: &Scene,
        far: usize,
        says: Option<Saying<'_>>,
        event: Event,
        then: Then<'_>,
    ) {
        let say = |world: &mut Self| says.map(|says| Box::new(says(world)));
        let push = |mut world: Self, said, kept, told, then: Then<'_>| {
            let mut news = None;
            if std::mem::take(&mut world.changed[far]) {
                news = Some(world.table[far + 1]);
            }
            if scene.wrong == Some(Mistake::NewsWithNoLot)
                && let Some(holds) = news.take()
            {
                world.from[far].push(Word::Changed(holds));
            }
            world.from[far].push(Word::Lot(Lot {
                news,
                said,
                kept,
                told,
            }));
            then(event, world);
        };
        let waits = self.some_waits(scene, far);
        if waits && self.free.bad > 0 {
            let mut world = self.clone();
            world.free.bad -= 1;
            let said = say(&mut world);
            let kept = world.keeps(scene, far);
            push(world, said, kept, Told::CannotGoOn, then);
        }
        let holds_up = [Mistake::WaitsForWhoWaits, Mistake::GoneInALot].map(Some);
        if waits && holds_up.contains(&scene.wrong) {
            return;
        }
        // The way it is: all of one instant.
        let mut world = self.clone();
        let mut said = say(&mut world);
        let kept = world.keeps(scene, far);
        let told = Told::All(world.accounts_for(scene, far));
        if scene.wrong == Some(Mistake::AccountAfterThePages) && said.is_some() {
            world.from[far].push(Word::Lot(Lot {
                news: None,
                said: said.take(),
                kept: [None; PAGES],
                told: Told::Nothing,
            }));
        }
        push(world, said, kept, told, then);
        match scene.wrong {
            Some(Mistake::WritesAfterTheAccount) => {
                let told = Told::All(self.accounts_for(scene, far));
                self.goes_on_meanwhile(scene, far, &mut |mut world| {
                    let said = say(&mut world);
                    let kept = world.keeps(scene, far);
                    push(world, said, kept, told, then);
                });
            }
            Some(Mistake::LooksAfterTheAccount) => {
                let mut held = self.clone();
                let said = say(&mut held);
                let kept = held.keeps(scene, far);
                let told = Told::All(held.accounts_for(scene, far));
                held.goes_on_meanwhile(scene, far, &mut |world| {
                    push(world, said.clone(), kept, told, then);
                });
            }
            Some(Mistake::BytesBeforeTheAccount) => {
                let mut held = self.clone();
                let said = say(&mut held);
                let kept = held.keeps(scene, far);
                held.goes_on_meanwhile(scene, far, &mut |world| {
                    let told = Told::All(world.accounts_for(scene, far));
                    push(world, said.clone(), kept, told, then);
                });
            }
            Some(Mistake::CountsLate) => {
                let mut world = self.clone();
                let said = say(&mut world);
                let kept = world.keeps(scene, far);
                let mut account = world.accounts_for(scene, far);
                if let Some(Word::Interrupt(..)) = world.to[far].first() {
                    let word = world.to[far].remove(0);
                    if world.far_hears(far, word).is_ok() {
                        account.heard = world.heard[far];
                        push(world, said, kept, Told::All(account), then);
                    }
                }
            }
            _ => {}
        }
    }

    /// Of a mistake alone: a processor of the half reads or writes a page, or the
    /// table, while a lot is made.
    fn goes_on_meanwhile(&self, scene: &Scene, far: usize, then: &mut dyn FnMut(Self)) {
        for cpu in 0..scene.programs.len() {
            if self.place[cpu] == Place::Far(far) {
                self.runs(scene, cpu, far + 1, &mut |event, world| {
                    if matches!(event, Event::Does(_, Read(_) | Write(_) | Swap)) {
                        then(world);
                    }
                });
            }
        }
    }

    /// Everything that can happen next, each by itself; or what is wrong.
    fn next(&self, scene: &Scene, then: Then<'_>) -> Result<(), String> {
        for cpu in 0..scene.programs.len() {
            match self.place[cpu] {
                Place::Home => self.runs(scene, cpu, 0, then),
                Place::Far(far) => self.runs(scene, cpu, far + 1, then),
                _ => {}
            }
            self.moves(scene, cpu, then);
            if self.interrupts >> cpu & 1 == 1 {
                let mut world = self.clone();
                world.interrupts &= !(1 << cpu);
                world.interrupts(cpu, DEVICE);
                then(Event::DeviceInterrupts(cpu), world);
            }
        }
        if !self.queue.is_empty() {
            let mut world = self.clone();
            world.makes_access();
            then(Event::MakesAccess, world);
        }
        for far in 0..scene.fars {
            if scene.wrong == Some(Mistake::ForgetsInTime) && !self.since[far].is_empty() {
                let mut world = self.clone();
                world.since[far].remove(0);
                then(Event::HomeForgets(far), world);
            }
            match self.lines[far] {
                Line::There => self.next_of(scene, far, then)?,
                Line::Cut => {
                    let mut world = self.clone();
                    world.goes_on_without(scene, far)?;
                    then(Event::GoesOnWithout(far), world);
                }
                Line::Gone => {}
            }
        }
        Ok(())
    }

    /// A processor leaves its side, or comes to the other.
    fn moves(&self, scene: &Scene, cpu: usize, then: Then<'_>) {
        let may = self.free.moves > 0 && self.cpus[cpu].access == Access::None;
        let mut world = self.clone();
        match self.place[cpu] {
            // The first processor stays at home.
            Place::Home if may && cpu > 0 => {
                for far in (0..scene.fars).filter(|far| self.is_there(*far)) {
                    let mut world = self.clone();
                    world.free.moves -= 1;
                    let state = std::mem::take(&mut world.cpus[cpu]);
                    if scene.wrong != Some(Mistake::SendsAndForgets) {
                        world.sent[cpu] = Some(state);
                    }
                    world.place[cpu] = Place::Nowhere;
                    world.with[cpu] = far as u8 + 1;
                    world.to[far].push(Word::Processor(cpu, state));
                    then(Event::GoesTo(cpu, far), world);
                }
            }
            Place::Far(far) => {
                if world.held[far][cpu] != 0 {
                    // Of a mistake alone: it runs already.
                    let mut world = world.clone();
                    world.cpus[cpu].pending |= std::mem::take(&mut world.held[far][cpu]);
                    then(Event::Arrives(cpu), world);
                }
                if may {
                    world.free.moves -= 1;
                    world.place[cpu] = Place::Leaves(far);
                    then(Event::Leaves(cpu), world);
                }
            }
            Place::Arrives(far) => {
                world.place[cpu] = Place::Far(far);
                if scene.wrong != Some(Mistake::RunsBeforeItsHeld) {
                    world.cpus[cpu].pending |= std::mem::take(&mut world.held[far][cpu]);
                }
                then(Event::Arrives(cpu), world);
            }
            Place::Comes(_) => {
                world.place[cpu] = Place::Home;
                world.with[cpu] = 0;
                then(Event::Arrives(cpu), world);
            }
            Place::Leaves(far) => {
                let says = |world: &mut Self| {
                    let mut state = std::mem::take(&mut world.cpus[cpu]);
                    // The stand-in passes on what waits for it as well: twice
                    // does no harm.
                    world.held[far][cpu] |= state.pending;
                    state.pending = match scene.wrong {
                        Some(Mistake::LeavesThemBehind) => 0,
                        _ => world.held[far][cpu],
                    };
                    world.place[cpu] = Place::Nowhere;
                    Word::Processor(cpu, state)
                };
                self.says_in_a_lot(scene, far, Some(&says), Event::SaysProcessor(cpu), then);
            }
            _ => {}
        }
    }

    /// The thread that serves the devices makes the first access that waits.
    fn makes_access(&mut self) {
        let (cpu, number, handles) = self.queue.remove(0);
        let result = self.counts(handles);
        self.answers[cpu] = (number, result);
        if let Some(far) = usize::from(self.with[cpu]).checked_sub(1)
            && self.is_there(far)
        {
            self.to[far].push(Word::IoDone(cpu, result));
        }
    }

    /// What can happen between home and a far half that is there.
    fn next_of(&self, scene: &Scene, far: usize, then: Then<'_>) -> Result<(), String> {
        for page in 0..PAGES {
            let mut world = self.clone();
            world.home_answers(scene, far, page);
            if world != *self {
                then(Event::HomeAnswers(far, page), world);
            }
            self.far_answers(scene, far, page, then);
            if self.free.unasked > 0 {
                self.goes_unasked(scene, far, page, then);
            }
        }
        if !self.to[far].is_empty() {
            let mut world = self.clone();
            let word = world.to[far].remove(0);
            world.far_hears(far, word)?;
            then(Event::FarHears(far), world);
        }
        if !self.from[far].is_empty() {
            self.home_hears(scene, far, then)?;
        }
        for cpu in 0..scene.programs.len() {
            if self.held[far][cpu] != 0 && !self.is_at(cpu, far) {
                let mut world = self.clone();
                let held = std::mem::take(&mut world.held[far][cpu]);
                let kinds = [WAKE, DEVICE].into_iter().filter(|kind| held & kind != 0);
                world.from[far].extend(kinds.map(|kind| Word::Interrupt(cpu, kind)));
                then(Event::PassesOn(far, cpu), world);
            }
        }
        if self.free.lots > 0 {
            let mut world = self.clone();
            world.free.lots -= 1;
            world.says_in_a_lot(scene, far, None, Event::SaysALot(far), then);
        }
        if self.free.lost > 0 {
            let mut world = self.clone();
            world.free.lost -= 1;
            world.is_lost(scene, far);
            then(Event::IsLost(far), world);
        }
        Ok(())
    }

    fn home_answers(&mut self, scene: &Scene, far: usize, page: usize) {
        let owes = unpacked(self.home[page][far]).owes;
        if scene.wrong == Some(Mistake::TellsNotWhoReads) && owes == Some(Need::Write) {
            for kept in &mut self.home[page] {
                let page = unpacked(*kept);
                if page.has == Has::Read {
                    *kept = packed(Page {
                        has: Has::Write,
                        ..page
                    });
                }
            }
        }
        let gives = self.at_home(page, |each, says| {
            let may = star::may_answer(each, far, &mut *says);
            let answer = may.then(|| each[far].answer().ok()).flatten();
            if let Some(answer) = answer {
                says(far, answer);
            }
            answer
        });
        let need = Need::Write;
        if matches!(gives, Some(Says::Give { need: given, .. }) if given == need)
            && scene.wrong == Some(Mistake::ForgetsWhatItGave)
        {
            self.holds[page][0] = NO_BYTES;
        }
    }

    fn far_answers(&self, scene: &Scene, far: usize, page: usize, then: Then<'_>) {
        let kept = unpacked(self.far[page][far]);
        if !kept.may_answer(false) {
            return;
        }
        let event = Event::FarAnswers(far, page);
        let says = |world: &mut Self| {
            let says = world.at_far(far, page, Page::answer);
            let holds = world.leaves(scene, far, page);
            Word::Page(page, says.unwrap_or(Says::Gone), holds)
        };
        if kept.has == Has::Nothing && scene.wrong != Some(Mistake::GoneInALot) {
            // That it went already tells nothing, and nothing is to hold it up.
            let mut world = self.clone();
            let word = says(&mut world);
            world.from[far].push(word);
            return then(event, world);
        }
        self.says_in_a_lot(scene, far, Some(&says), event, then);
    }

    /// Pages that go though nobody asked for them.
    fn goes_unasked(&self, scene: &Scene, far: usize, page: usize, then: Then<'_>) {
        let mut less = self.clone();
        less.free.unasked -= 1;
        if less.free.unasked == 0 {
            // Nobody counts for what does not come any more.
            (less.olds, less.olds_heard) = Default::default();
            let counts = |word: &Word| !matches!(word, Word::Heard(..));
            less.from.iter_mut().for_each(|words| words.retain(counts));
        }
        if unpacked(self.far[page][far]).put_back().is_some() {
            let says = |world: &mut Self| {
                let says = world.at_far(far, page, Page::put_back);
                let holds = world.leaves(scene, far, page);
                Word::Page(page, says.unwrap_or(Says::Gone), holds)
            };
            less.says_in_a_lot(scene, far, Some(&says), Event::PutsBack(far, page), then);
        }
        for need in [Need::Read, Need::Write] {
            let mut world = less.clone();
            let crossed = self.olds[far][page] > 0;
            let goes = world.at_home(page, |each, says| {
                let goes = star::may_go_along(each, far, need)
                    .then(|| each[far].goes_along(need, crossed))
                    .flatten();
                if let Some(word) = goes {
                    says(far, word);
                }
                goes.is_some()
            });
            if goes {
                then(Event::SendsAlong(far, page), world);
            }
        }
        if self.olds_heard[far][page] > 0 {
            let mut world = self.clone();
            world.says_it_heard(far, page);
            then(Event::SaysItHeard(far), world);
        }
    }

    fn says_it_heard(&mut self, far: usize, page: usize) {
        let heard = std::mem::take(&mut self.olds_heard[far][page]);
        self.from[far].push(Word::Heard(page, heard));
    }

    fn far_hears(&mut self, far: usize, word: Word) -> Result<(), String> {
        match word {
            Word::Page(page, says, holds) => {
                if says == Says::Old && self.free.unasked > 0 {
                    self.olds_heard[far][page] += 1;
                    if self.olds_heard[far][page] == OLDS {
                        self.says_it_heard(far, page);
                    }
                }
                let does = self
                    .at_far(far, page, |page| page.hears(says, false))
                    .map_err(broken)?;
                if brings(says) {
                    self.holds[page][far + 1] = holds;
                    let is_alone = unpacked(self.far[page][far]).has == Has::Write;
                    if is_alone && holds != 0 {
                        self.told[far][page] = Some(holds);
                    }
                }
                if let Some(says) = does.says {
                    self.from[far].push(Word::Page(page, says, 0));
                }
            }
            Word::Interrupt(cpu, kind) => {
                self.heard[far] += 1;
                match self.place[cpu] == Place::Far(far) {
                    true => self.cpus[cpu].pending |= kind,
                    false => self.held[far][cpu] |= kind,
                }
            }
            Word::Processor(cpu, state) => {
                self.cpus[cpu] = state;
                self.place[cpu] = Place::Arrives(far);
            }
            Word::IoDone(cpu, result) => self.answers(cpu, result),
            Word::Changed(holds) => self.table[far + 1] = holds,
            other => return Err(format!("home said {other:?}")),
        }
        Ok(())
    }

    fn home_hears(&self, scene: &Scene, far: usize, then: Then<'_>) -> Result<(), String> {
        let mut world = self.clone();
        let word = world.from[far].remove(0);
        if scene.wrong == Some(Mistake::ActsOnHalfALot)
            && let Word::Lot(lot) = &word
            && let Some(said) = &lot.said
        {
            let mut world = world.clone();
            if let Some(holds) = lot.news {
                world.table_is(holds, far + 1);
            }
            world.hears_word(scene, far, (**said).clone())?;
            let rest = Lot {
                news: None,
                said: None,
                ..lot.clone()
            };
            world.from[far].insert(0, Word::Lot(rest));
            then(Event::HomeHearsAPart(far), world);
        }
        world.hears_word(scene, far, word)?;
        then(Event::HomeHears(far), world);
        Ok(())
    }

    fn hears_word(&mut self, scene: &Scene, far: usize, word: Word) -> Result<(), String> {
        match word {
            Word::Page(page, says, holds) => {
                if brings(says) && holds != AS_KEPT {
                    self.holds[page][0] = holds;
                }
                self.at_home(page, |each, to| {
                    let does = each[far].hears(says, true)?;
                    if let Some(word) = does.says {
                        to(far, word);
                    }
                    Ok(())
                })
                .map_err(broken)?;
            }
            Word::Changed(holds) => self.table_is(holds, far + 1),
            Word::Interrupt(cpu, kind) => self.interrupts(cpu, kind),
            Word::Heard(page, heard) => self.olds[far][page] -= heard,
            Word::Io(cpu, number, handles) => self.queue.push((cpu, number, handles)),
            Word::Processor(cpu, state) => {
                self.cpus[cpu] = state;
                self.place[cpu] = Place::Comes(far);
                self.sent[cpu] = None;
                if scene.wrong != Some(Mistake::SendsOnlyThere) {
                    // It may have left before it heard of these.
                    self.sends_again(far, |to| to == cpu);
                }
            }
            Word::Lot(Lot {
                news,
                said,
                kept,
                told,
            }) => {
                if let Some(holds) = news {
                    self.table_is(holds, far + 1);
                }
                let drops = scene.wrong == Some(Mistake::DropsTheBytesOfABadLot)
                    && told == Told::CannotGoOn;
                for (page, bytes) in kept.iter().enumerate() {
                    let Some(bytes) = bytes.filter(|_| !drops) else {
                        continue;
                    };
                    let is_away = unpacked(self.home[page][far]).has == Has::Nothing;
                    if !is_away && scene.wrong.is_none() {
                        return Err("bytes are laid under a page that is home's".into());
                    }
                    self.holds[page][0] = bytes;
                }
                match told {
                    Told::Nothing => {}
                    Told::CannotGoOn if scene.wrong == Some(Mistake::GoesBackBeforeABadLot) => {}
                    Told::CannotGoOn => self.accounts[far] = None,
                    Told::All(account) => self.hears_account(scene, far, account),
                }
                if let Some(said) = said {
                    self.hears_word(scene, far, *said)?;
                }
            }
            other => return Err(format!("a far half said {other:?}")),
        }
        Ok(())
    }

    fn hears_account(&mut self, scene: &Scene, far: usize, account: Account) {
        // One that is counted and whose processor does not run there is held, or on
        // its way back: it may be lost still.
        let has = |cpu: usize| match scene.wrong {
            Some(Mistake::ForgetsWhatIsCounted) => true,
            Some(Mistake::TakesOneThatLeftForThere) => account.left[cpu].is_some(),
            _ => account.left[cpu].is_some() && account.leaves >> cpu & 1 == 0,
        };
        self.since[far].retain(|(number, cpu, _)| *number > account.heard || !has(*cpu));
        let old = self.accounts[far].replace(account);
        for cpu in 0..CPUS {
            let is_there = usize::from(self.with[cpu]) == far + 1;
            if account.left[cpu].is_some() {
                self.sent[cpu] = None;
            } else if scene.wrong == Some(Mistake::GoesByAnOldAccount)
                && let Some(account) = &mut self.accounts[far]
            {
                account.left[cpu] = old.and_then(|old| old.left[cpu]);
            }
            match scene.wrong {
                Some(Mistake::DropsWhatItSent) if is_there => self.sent[cpu] = None,
                Some(Mistake::DropsTheAnswer) if is_there => self.answers[cpu] = (0, 0),
                _ => {}
            }
        }
    }

    /// What home sent to some processors of the half and has not forgotten goes to
    /// them where they are now.
    fn sends_again(&mut self, far: usize, to: impl Fn(usize) -> bool) {
        let since = std::mem::take(&mut self.since[far]);
        let (again, rest): (Vec<_>, Vec<_>) = since.into_iter().partition(|(_, cpu, _)| to(*cpu));
        self.since[far] = rest;
        for (_, cpu, kind) in again {
            self.interrupts(cpu, kind);
        }
    }

    /// The half vanishes. What home had heard of it by then it did in steps
    /// before: any part of what was on the line, up to a whole lot.
    fn is_lost(&mut self, scene: &Scene, far: usize) {
        self.lines[far] = Line::Cut;
        self.to[far].clear();
        self.from[far].clear();
        for cpu in 0..scene.programs.len() {
            if self.is_at(cpu, far) {
                self.place[cpu] = Place::Nowhere;
                self.cpus[cpu] = Cpu::default();
            }
        }
        for page in 0..PAGES {
            self.far[page][far] = packed(Page::far());
            self.holds[page][far + 1] = 0;
        }
        self.told[far] = [None; PAGES];
        self.table[far + 1] = 0;
        self.changed[far] = false;
        self.written[far] = 0;
        self.held[far] = [0; CPUS];
        self.heard[far] = 0;
        self.olds_heard[far] = [0; PAGES];
    }

    /// Home sees to the loss.
    fn goes_on_without(&mut self, scene: &Scene, far: usize) -> Result<(), String> {
        self.lines[far] = Line::Gone;
        let Some(account) = self.accounts[far].replace(Account::default()) else {
            self.ended = true;
            return Ok(());
        };
        self.olds[far] = [0; PAGES];
        for page in 0..PAGES {
            let was = std::mem::replace(&mut self.home[page][far], packed(Page::home()));
            if scene.wrong == Some(Mistake::TakesBackAnOld) && unpacked(was).has == Has::Nothing {
                self.takes_back_an_old(page);
            }
        }
        // Whatever came in a whole lot is made before its processor goes on. The
        // pages are home's by now: a device may need one for it.
        while !self.queue.is_empty() && scene.wrong != Some(Mistake::ForgetsTheQueue) {
            self.makes_access();
        }
        let there: [bool; CPUS] = std::array::from_fn(|cpu| {
            let has_come = self.place[cpu] == Place::Comes(far)
                && scene.wrong != Some(Mistake::LooksForOneThatCame);
            usize::from(self.with[cpu]) == far + 1 && !has_come
        });
        for cpu in (0..scene.programs.len()).filter(|cpu| there[*cpu]) {
            let sent = self.sent[cpu].take();
            let left = account.left[cpu];
            let from = match scene.wrong {
                Some(Mistake::GoesByAnOldAccount) => left.or(sent),
                _ => sent.or(left),
            };
            self.cpus[cpu] = from.ok_or("nobody knows the state of a processor")?;
            self.place[cpu] = Place::Home;
            self.with[cpu] = 0;
            if self.cpus[cpu].access != Access::None {
                self.goes_on_in_access(scene, cpu)?;
            }
        }
        match scene.wrong {
            Some(Mistake::SendsNothingAgain) => {}
            Some(Mistake::SendsOnlyThere) => self.sends_again(far, |cpu| there[cpu]),
            _ => self.sends_again(far, |_| true),
        }
        self.since[far].clear();
        // One that a processor there sent may have been on its way still.
        if scene.wrong != Some(Mistake::WakesNobody) {
            for (cpu, program) in scene.programs.iter().enumerate() {
                if program.iter().any(|op| matches!(op, Await(_))) {
                    self.interrupts(cpu, WAKE);
                }
            }
        }
        Ok(())
    }

    /// Of a mistake alone.
    fn takes_back_an_old(&mut self, page: usize) {
        for far in 0..FARS {
            let is_it = |word: &Word| matches!(word, Word::Page(of, Says::Old, _) if *of == page);
            if let Some(at) = self.to[far].iter().position(is_it) {
                self.to[far].remove(at);
                self.olds[far][page] = self.olds[far][page].saturating_sub(1);
                let kept = unpacked(self.home[page][far]);
                self.home[page][far] = packed(Page {
                    has: Has::Read,
                    ..kept
                });
            }
        }
    }

    /// A processor of the lost half is in the middle of an access. It gets that
    /// one's answer before anything else happens to it.
    fn goes_on_in_access(&mut self, scene: &Scene, cpu: usize) -> Result<(), String> {
        let state = self.cpus[cpu];
        let (number, result) = self.answers[cpu];
        if number == state.number && scene.wrong != Some(Mistake::MakesItAgain) {
            let comes_first = match scene.wrong {
                Some(Mistake::AnswersTheFirst) => state.access == Access::Takes,
                Some(Mistake::WaitsForAWriteAgain) => state.access == Access::Adds,
                _ => false,
            };
            if comes_first {
                self.cpus[cpu].access = Access::None;
                self.gifts[cpu] = Some(result);
            } else {
                self.answers(cpu, result);
            }
            return Ok(());
        }
        if scene.wrong.is_none() {
            return Err("nobody knows of the access that a processor is in".into());
        }
        let result = self.counts(state.access == Access::Handles);
        self.answers(cpu, result);
        Ok(())
    }

    /// Whether every page is in one hand to be written, or in several to be read.
    fn check(&self, scene: &Scene) -> Result<(), String> {
        for page in 0..PAGES {
            let old = |word: &Word| matches!(word, Word::Page(of, Says::Old, _) if *of == page);
            let far = (0..scene.fars).filter(|far| self.is_there(*far));
            let far = far.map(|far| match self.has(far + 1, page) {
                // It reads on what it has until it hears that it is old.
                Has::Read if self.to[far].iter().any(old) => Has::Nothing,
                has => has,
            });
            let all: Vec<Has> = far.chain([self.has(0, page)]).collect();
            let many = |of: Has| all.iter().filter(|has| **has == of).count();
            if many(Has::Write) > 1 || many(Has::Write) == 1 && many(Has::Read) > 0 {
                return Err(format!("page {page} is in two hands"));
            }
        }
        Ok(())
    }

    /// Whether all programs came to their end and every interrupt was seen; or
    /// what is wrong with that end.
    fn is_over(&self, scene: &Scene) -> Result<bool, String> {
        let is_through = |cpu: usize| {
            let state = &self.cpus[cpu];
            usize::from(state.at) == scene.programs[cpu].len()
                && state.access == Access::None
                && (scene.interrupts >> cpu & 1 == 0 || state.handled != 0)
        };
        if self.interrupts != 0 || !(0..scene.programs.len()).all(is_through) {
            return Ok(false);
        }
        let ops = scene.programs.iter().flatten();
        let many = ops.filter(|op| matches!(op, Add | Take)).count();
        let handled = match scene.handler {
            true => scene.interrupts.count_ones() as usize,
            false => 0,
        };
        let counts = self.counts.map(usize::from);
        match counts == [many, handled] {
            true => Ok(true),
            false => Err(format!("{counts:?} accesses, not {:?}", [many, handled])),
        }
    }

    fn found(&self) -> Found {
        self.cpus.map(|cpu| (cpu.found, cpu.handled))
    }
}

fn need_of(op: Op) -> Need {
    match op {
        Write(_) | Lock(_) | Unlock(_) => Need::Write,
        _ => Need::Read,
    }
}

/// What the programs may find in one memory, where one thing happens after
/// another and no half is lost.
fn in_one_memory(scene: &Scene) -> HashSet<Found> {
    let first = (
        [0u16; PAGES + 1],
        [0u16; 2],
        [Cpu::default(); CPUS],
        scene.interrupts,
    );
    let mut seen = HashSet::from([first]);
    let mut left = vec![first];
    let mut found = HashSet::new();
    while let Some(world) = left.pop() {
        let mut next = Vec::new();
        for (cpu, program) in scene.programs.iter().enumerate() {
            let state = world.2[cpu];
            if world.3 >> cpu & 1 == 1 {
                let mut world = world;
                world.3 &= !(1 << cpu);
                world.1[1] += u16::from(scene.handler);
                world.2[cpu].handled = world.1[1].max(1);
                next.push(world);
            }
            let at = usize::from(state.at);
            let mut world = world;
            let after = &mut world.2[cpu];
            match program.get(at).copied() {
                None => continue,
                Some(Await(page)) if world.0[page] == 0 => continue,
                Some(op @ (Write(page) | Lock(page) | Unlock(page))) => {
                    world.0[page] = writes(op, cpu, &state).unwrap_or_default();
                }
                Some(Read(page) | Await(page)) => after.found[at] = world.0[page],
                Some(Add) => world.1[0] += 1,
                Some(Take) => {
                    world.1[0] += 1;
                    after.found[at] = world.1[0];
                }
                Some(Look) => after.found[at] = world.0[PAGES],
                Some(Swap) => {
                    after.found[at] = std::mem::replace(&mut world.0[PAGES], value(cpu, &state));
                }
                Some(Wake(_)) => {}
            }
            after.at += 1;
            next.push(world);
        }
        if next.is_empty() {
            found.insert(world.2.map(|cpu| (cpu.found, cpu.handled)));
        }
        left.extend(next.into_iter().filter(|world| seen.insert(*world)));
    }
    found
}

/// What went wrong, after how many states, and by what events.
#[derive(Debug)]
struct Fails {
    why: String,
    states: usize,
    came: Vec<Event>,
}

/// Two numbers of 64 bits stand for a state: that two of some millions have the
/// same is not to be expected in the age of the world.
fn number(world: &World) -> (u64, u64) {
    let of = |first: u64| {
        let mut hasher = DefaultHasher::new();
        first.hash(&mut hasher);
        world.hash(&mut hasher);
        hasher.finish()
    };
    (of(1), of(2))
}

/// How a state was come to first: from which, and by which event.
type Came = (u32, Option<Event>);

fn fails(why: String, at: usize, came: &[Came]) -> Fails {
    let mut events = Vec::new();
    let mut from = at;
    while let (before, Some(event)) = came[from] {
        events.push(event);
        from = before as usize;
    }
    events.reverse();
    Fails {
        why,
        states: came.len(),
        came: events,
    }
}

/// Goes through every state that there is, nearest first: how many, and all that
/// the programs may find. Or the first thing that is wrong.
fn walk(scene: &Scene) -> Result<(usize, HashSet<Found>), Fails> {
    let may = in_one_memory(scene);
    let first = World::new(scene);
    let mut seen = HashMap::from([(number(&first), 0u32)]);
    let mut now = vec![(first, 0u32)];
    let mut came: Vec<Came> = vec![(0, None)];
    let mut steps: Vec<(u32, u32)> = Vec::new();
    let mut over: Vec<u32> = Vec::new();
    let mut found = HashSet::new();
    while !now.is_empty() {
        let mut next = Vec::new();
        for (world, at) in now {
            if world.ended {
                over.push(at);
                continue;
            }
            let is_over = world.check(scene).and_then(|()| world.is_over(scene));
            if is_over.map_err(|why| fails(why, at as usize, &came))? {
                if !may.contains(&world.found()) {
                    let why = format!("one memory never shows {:x?}", world.found());
                    return Err(fails(why, at as usize, &came));
                }
                found.insert(world.found());
                over.push(at);
            }
            let mut then = |event, world| {
                let to = *seen.entry(number(&world)).or_insert_with(|| {
                    came.push((at, Some(event)));
                    next.push((world, came.len() as u32 - 1));
                    came.len() as u32 - 1
                });
                steps.push((to, at));
            };
            let done = world.next(scene, &mut then);
            done.map_err(|why| fails(why, at as usize, &came))?;
        }
        now = next;
    }
    drop(seen);
    // From wherever it is there is a way to the end.
    steps.sort_unstable();
    let mut ends = vec![false; came.len()];
    over.iter().for_each(|at| ends[*at as usize] = true);
    while let Some(at) = over.pop() {
        let from = steps.partition_point(|(to, _)| *to < at);
        for (_, before) in steps[from..].iter().take_while(|(to, _)| *to == at) {
            if !std::mem::replace(&mut ends[*before as usize], true) {
                over.push(*before);
            }
        }
    }
    match ends.iter().position(|ends| !ends) {
        Some(at) => Err(fails("somebody waits for ever".into(), at, &came)),
        None => Ok((came.len(), found)),
    }
}

const HERE: [Option<usize>; PAGES] = [Some(0); PAGES];
const THERE: [Option<usize>; PAGES] = [Some(1); PAGES];
const TO_READ: [Option<usize>; PAGES] = [None; PAGES];
/// Each page with another far half.
const APART: [Option<usize>; PAGES] = [Some(1), Some(2)];
const ANYWHERE: [[Option<usize>; PAGES]; 4] = [HERE, THERE, TO_READ, APART];

impl Scene {
    /// Home, and each program after the first on a far half of its own.
    fn new(programs: &[&[Op]], lies: [Option<usize>; PAGES], free: Free) -> Self {
        Self {
            fars: programs.len() - 1,
            programs: programs.iter().map(|program| program.to_vec()).collect(),
            on: (0..programs.len()).collect(),
            lies,
            interrupts: 0,
            handler: false,
            free,
            wrong: None,
        }
    }

    /// As that, with all but the first on one far half.
    fn together(self) -> Self {
        Self {
            fars: 1,
            on: self.on.iter().map(|on| *on.min(&1)).collect(),
            ..self
        }
    }

    /// As that, with all of them at home at first.
    fn at_home(self) -> Self {
        Self {
            on: vec![0; self.on.len()],
            ..self
        }
    }

    /// A device interrupts this processor once, and its handler reads another.
    fn interrupted(self, cpu: usize) -> Self {
        Self {
            interrupts: 1 << cpu,
            handler: true,
            ..self
        }
    }

    fn wrong(&self, wrong: Mistake) -> Self {
        Self {
            wrong: Some(wrong),
            ..self.clone()
        }
    }
}

/// Goes through each of these, and through each with no half lost: what is found
/// with a loss is found without one, and one memory shows it. How many states.
fn all_hold(scenes: &[Scene]) -> usize {
    const THREADS: usize = 4;
    let (next, many) = (AtomicUsize::new(0), AtomicUsize::new(0));
    let hold = |scene: &Scene| match walk(scene) {
        Ok((states, found)) => {
            many.fetch_add(states, Ordering::Relaxed);
            found
        }
        Err(fails) => panic!("{scene:?}: {fails:?}"),
    };
    std::thread::scope(|threads| {
        for _ in 0..THREADS {
            threads.spawn(|| {
                while let Some(scene) = scenes.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let none = Free {
                        lost: 0,
                        ..scene.free
                    };
                    let whole = hold(&Scene {
                        free: none,
                        ..scene.clone()
                    });
                    let found = hold(scene);
                    assert!(found.is_subset(&whole), "found only with a loss: {scene:?}");
                }
            });
        }
    });
    many.into_inner()
}

/// Every program of two steps.
fn short() -> Vec<[Op; 2]> {
    const OPS: [Op; 6] = [Write(0), Write(1), Read(0), Read(1), Add, Take];
    OPS.iter()
        .flat_map(|one| OPS.map(|other| [*one, other]))
        .collect()
}

/// Scenes that have something to them, each by its name.
fn scenes() -> Vec<(&'static str, Scene)> {
    let lots = Free { lots: 1, ..LOST };
    let moves = Free { moves: 1, ..lots };
    let both = Free { lost: 2, ..NONE };
    let unasked = Free { unasked: 1, ..NONE };
    let bad = Free { bad: 1, ..lots };
    let sees: [&[Op]; 2] = [&[Read(1), Read(0)], &[Write(0), Write(1)]];
    let reads: [&[Op]; 2] = [&[Read(0), Write(1)], &[Read(1), Write(0), Write(0)]];
    let once: [&[Op]; 2] = [&[Read(0), Write(0), Read(0)], &[Write(0), Read(1)]];
    let told: [&[Op]; 2] = [&[Take, Read(0), Read(1)], &[Write(0), Write(1), Take]];
    let later: [&[Op]; 2] = [&[Take, Read(0)], &[Write(0), Read(1), Take]];
    let takes: [&[Op]; 2] = [&[Read(0)], &[Take, Write(0), Take]];
    // Who saw what is written last sees the lock taken.
    let lock: [&[Op]; 2] = [
        &[Read(0), Read(1), Read(0)],
        &[Lock(0), Unlock(0), Lock(0), Write(1)],
    ];
    let adds: [&[Op]; 2] = [&[Take], &[Add, Add]];
    let goes: [&[Op]; 2] = [&[Read(0)], &[Take, Write(0)]];
    let wakes: [&[Op]; 2] = [&[Await(0), Take], &[Write(0), Wake(0)]];
    let sleeps: [&[Op]; 2] = [&[Write(0), Wake(1)], &[Await(0), Write(1)]];
    let one: [&[Op]; 2] = [&[Read(0)], &[Read(0)]];
    let by_another: [&[Op]; 3] = [&[Write(0)], &[Read(0), Write(1)], &[Read(1), Read(0)]];
    let in_one: [&[Op]; 3] = [&[Read(0)], &[Take], &[Write(0)]];
    let crossed: [&[Op]; 3] = [&[], &[Read(1), Write(0)], &[Read(0), Write(1)]];
    let reading: [&[Op]; 3] = [&[Read(0)], &[Write(0), Write(1)], &[Read(1), Read(0)]];
    let old: [&[Op]; 3] = [&[], &[Write(0), Take], &[Take, Read(0)]];
    let far_wakes: [&[Op]; 3] = [&[], &[Write(0), Wake(2)], &[Await(0), Take]];
    let unmaps: [&[Op]; 2] = [&[Read(0), Look, Read(1)], &[Swap, Write(0), Write(1)]];
    let told_on: [&[Op]; 3] = [&[], &[Swap, Write(0)], &[Read(0), Look]];
    let split = [Some(1), Some(0)];
    let interrupted = Scene::new(&takes, THERE, moves).interrupted(1);
    vec![
        ("sees", Scene::new(&sees, THERE, LOST)),
        ("reads", Scene::new(&reads, HERE, lots)),
        ("once", Scene::new(&once, HERE, LOST)),
        ("told", Scene::new(&told, THERE, LOST)),
        ("takes", Scene::new(&takes, HERE, lots)),
        ("adds", Scene::new(&adds, HERE, lots)),
        (
            "in the middle",
            Scene::new(&takes, HERE, LOST).interrupted(1),
        ),
        ("wakes", Scene::new(&wakes, THERE, lots)),
        ("sleeps", Scene::new(&sleeps, HERE, moves)),
        ("a table", Scene::new(&unmaps, THERE, moves)),
        ("a table of three", Scene::new(&told_on, HERE, both)),
        ("leaves", Scene::new(&reads, THERE, moves)),
        ("leaves interrupted", interrupted.clone()),
        ("comes interrupted", interrupted.at_home()),
        (
            "comes again",
            Scene::new(&goes, THERE, Free { moves: 2, ..lots }),
        ),
        ("cannot go on", Scene::new(&later, split, bad)),
        ("cannot go on once", Scene::new(&once, split, bad)),
        (
            "unasked",
            Scene::new(&sees, THERE, Free { lost: 1, ..unasked }),
        ),
        ("asks cross", Scene::new(&one, THERE, unasked)),
        ("two on one", Scene::new(&by_another, HERE, lots).together()),
        (
            "two on one take",
            Scene::new(&in_one, HERE, lots).together(),
        ),
        (
            "one wakes one on another half",
            Scene::new(&far_wakes, THERE, both),
        ),
        ("by way of another", Scene::new(&by_another, HERE, both)),
        ("wait for each other", Scene::new(&crossed, APART, NONE)),
        ("wait and are lost", Scene::new(&crossed, APART, both)),
        ("one writes", Scene::new(&reading, TO_READ, both)),
        ("reads what is old", Scene::new(&old, TO_READ, both)),
        ("a lock", Scene::new(&lock, HERE, lots)),
    ]
}

/// The scene of this name.
fn of(name: &str) -> Scene {
    let found = scenes().into_iter().find(|(other, _)| *other == name);
    found.expect("a scene").1
}

#[test]
fn nothing_is_lost_with_a_half_in_any_order() {
    let scenes: Vec<Scene> = scenes().into_iter().map(|(_, scene)| scene).collect();
    let states = all_hold(&scenes);
    println!(
        "{} scenes, {states} states, every one gone through",
        scenes.len()
    );
}

/// One of so many of the programs of two steps, of home and one far half and of
/// home and two. By default that is 723,000 states. All pairs and one of 149
/// triples are 3,470,394 and 25,662,400.
fn some_short(one_of: usize, three: usize) {
    let short = short();
    let many = short.len();
    let at = |number: usize, of: usize| short[number / of % many].as_slice();
    let lots = Free { lots: 1, ..LOST };
    let both = Free { lost: 2, ..NONE };
    let pairs = (0..3 * many * many).step_by(one_of).map(|number| {
        let programs = [at(number, 3), at(number, 3 * many)];
        Scene::new(&programs, ANYWHERE[number % 3], lots)
    });
    let triples = (0..4 * many * many * many).step_by(three).map(|number| {
        let programs = [
            at(number, 4),
            at(number, 4 * many),
            at(number, 4 * many * many),
        ];
        Scene::new(&programs, ANYWHERE[number % 4], both)
    });
    for (of, scenes) in [
        ("one", pairs.collect::<Vec<_>>()),
        ("two", triples.collect()),
    ] {
        let states = all_hold(&scenes);
        println!(
            "{} times some programs of home and {of}, {states} states",
            scenes.len()
        );
    }
}

#[test]
fn short_programs_find_with_a_loss_what_they_could_in_one_memory() {
    some_short(29, 6007);
}

#[test]
#[ignore = "about 135 million states: some minutes when optimised"]
fn every_short_program_finds_with_a_loss_what_it_could_in_one_memory() {
    some_short(1, 29);
}

#[test]
#[ignore = "about 4 billion states: hours when optimised"]
fn every_three_short_programs_find_with_two_losses_what_they_could_in_one_memory() {
    some_short(1, 1);
}

/// One of so many of the pairs of programs of three steps that take and let go of a
/// lock which is alone on its page, and pass something on by another page.
fn some_with_locks(one_of: usize) {
    const OPS: [Op; 5] = [Lock(0), Unlock(0), Read(0), Write(1), Read(1)];
    let steps = |number: usize| [0, 1, 2].map(|step| OPS[number / OPS.len().pow(step) % 5]);
    let many = OPS.len().pow(3);
    let lots = Free { lots: 1, ..LOST };
    let scenes: Vec<Scene> = (0..3 * many * many)
        .step_by(one_of)
        .map(|number| {
            let programs = [steps(number / 3 % many), steps(number / 3 / many)];
            Scene::new(&[&programs[0], &programs[1]], ANYWHERE[number % 3], lots)
        })
        .collect();
    let states = all_hold(&scenes);
    println!(
        "{} times some programs with locks, {states} states",
        scenes.len()
    );
}

#[test]
fn programs_with_locks_find_with_a_loss_what_they_could_in_one_memory() {
    some_with_locks(199);
}

#[test]
#[ignore = "tens of millions of states: some minutes when optimised"]
fn every_two_programs_with_locks_find_with_a_loss_what_they_could_in_one_memory() {
    some_with_locks(1);
}

/// The scenes with more of all that nothing calls for: some 200,000 states for
/// most of them, and 6,581,988 in all.
#[test]
#[ignore = "6 million states: a minute when optimised, and half a gigabyte"]
fn nothing_is_lost_with_more_at_once() {
    let around: [&[Op]; 3] = [&[Read(0)], &[Take], &[Write(0)]];
    let moves = Free {
        moves: 2,
        lost: 2,
        ..NONE
    };
    let among_three = Scene::new(&around, APART, moves);
    let more = [
        ("one goes among three", among_three.clone()),
        ("and is interrupted", among_three.interrupted(1)),
    ];
    let mut many = 0;
    for (name, scene) in scenes().into_iter().chain(more) {
        let free = match (scene.fars, scene.free.moves) {
            (1, moves) => Free {
                lots: scene.free.lots + 1,
                moves: moves.max(1),
                bad: 1,
                ..scene.free
            },
            (_, 0) => Free {
                lots: 1,
                bad: 1,
                ..scene.free
            },
            _ => scene.free,
        };
        let states = all_hold(&[Scene { free, ..scene }]);
        println!("{name}: {states} states");
        many += states;
    }
    println!("{many} states in all, every one gone through");
}

/// Each mistake is found, and this is where.
#[test]
fn whatever_is_done_wrong_goes_wrong_in_some_order() {
    use Mistake::*;
    const NEVER: &str = "one memory never shows";
    const EVER: &str = "somebody waits for ever";
    const TIMES: &str = "accesses, not";
    const NOBODY: &str = "nobody knows the state";
    let mistakes = [
        (AccountAfterThePages, "sees", NEVER),
        (ActsOnHalfALot, "sees", NEVER),
        (WritesAfterTheAccount, "once", NEVER),
        (BytesBeforeTheAccount, "sees", NEVER),
        (NewsWithNoLot, "a table", NEVER),
        (LooksAfterTheAccount, "a table", NEVER),
        (ForgetsWhatItGave, "sees", NEVER),
        (KeepsNothing, "sees", NEVER),
        (LeavesOneOut, "told", NEVER),
        (LeavesInSilence, "leaves", NOBODY),
        (MissesOneThatCame, "comes again", TIMES),
        (DropsWhatItSent, "comes again", NOBODY),
        (SendsAndForgets, "comes interrupted", NOBODY),
        (GoesByAnOldAccount, "comes again", TIMES),
        (MakesItAgain, "takes", TIMES),
        (DropsTheAnswer, "takes", TIMES),
        (AnswersTheFirst, "in the middle", TIMES),
        (WaitsForAWriteAgain, "adds", TIMES),
        (ForgetsTheQueue, "takes", TIMES),
        (SendsNothingAgain, "in the middle", EVER),
        (SendsOnlyThere, "leaves interrupted", EVER),
        (ForgetsWhatIsCounted, "comes interrupted", EVER),
        (TakesOneThatLeftForThere, "leaves interrupted", EVER),
        (ForgetsInTime, "in the middle", EVER),
        (CountsLate, "in the middle", EVER),
        (RunsBeforeItsHeld, "comes interrupted", EVER),
        (LeavesThemBehind, "leaves interrupted", EVER),
        (WakesNobody, "wakes", EVER),
        (TellsNotWhoReads, "one writes", "in two hands"),
        (TakesBackAnOld, "reads what is old", NEVER),
        (WaitsForWhoWaits, "wait for each other", EVER),
        (GoneInALot, "asks cross", EVER),
        (DropsTheBytesOfABadLot, "cannot go on", NEVER),
        (GoesBackBeforeABadLot, "cannot go on once", NEVER),
        (RemembersWhatWentAsZeros, "a lock", NEVER),
        (LooksForOneThatCame, "leaves", NOBODY),
    ];
    for (wrong, name, why) in mistakes {
        match walk(&of(name).wrong(wrong)) {
            Ok((states, _)) => panic!("{wrong:?} is not seen in {states} states of {name}"),
            Err(fails) => {
                assert!(fails.why.contains(why), "{wrong:?}: {fails:?}");
                let (states, came) = (fails.states, fails.came.len());
                println!("{wrong:?}: {why}, {states} states, {came} events");
            }
        }
    }
}
