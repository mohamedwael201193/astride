//! The rules by which home passes a page among any number of far halves, each
//! on a worker of its own.
//!
//! The far halves never speak to one another. Home keeps [`Page`] once for
//! each of them, as if it were the only one, and goes by the rules of two for
//! each: a far half does not know that there are others. What is here is the
//! little that binds them together:
//!
//! - Home itself may do with a page what it may by all of these: the least.
//! - What one far half asks for is given once no other has more than goes
//!   with it. Home takes it back from them first, as if it needed the page
//!   itself.
//!
//! That the memory is still one, in which all happens in one order, needs no
//! word from one far half to another either. Home does all this under one
//! lock, so what it says to all of them has one order, and each far half has
//! heard a part of it from the beginning on, without a gap. What a processor
//! there does lies in that order right after the last word its half has heard:
//! a copy that is old by a word it has not heard yet was not old there. A far
//! half that writes a page was given it by a word that came after those that
//! took it from the others, so its writing lies after all their looks. That
//! is why home need not wait until the others have heard, and what one far
//! half wants to write it has as soon as home has said so, however many more
//! have had it to read. The tests below go through every order for this.

use super::pages::{Has, Need, Page, Says};

/// What home may do with the page.
pub fn has(each: &[Page]) -> Has {
    each.iter().map(|page| page.has).min().unwrap_or(Has::Write)
}

/// Something at home needs the page: `says` is told what to say to which.
pub fn need(each: &mut [Page], need: Need, mut says: impl FnMut(usize, Says)) {
    for (far, page) in each.iter_mut().enumerate() {
        if let Some(word) = page.need(need, true) {
            says(far, word);
        }
    }
}

/// Whether what `far` asked for may be given now, or is its already. What
/// another one has too much for that, home asks back.
pub fn may_answer(each: &mut [Page], far: usize, mut says: impl FnMut(usize, Says)) -> bool {
    let Some(asked) = each.get(far).copied().filter(|page| page.may_answer(true)) else {
        return false;
    };
    let (Some(wants), true) = (asked.owes, asked.has != Has::Nothing) else {
        // It went there already.
        return true;
    };
    let mut free = true;
    for (other, page) in each.iter_mut().enumerate().filter(|(at, _)| *at != far) {
        if let Some(word) = page.need(wants, true) {
            says(other, word);
        }
        free &= page.has.allows(wants);
    }
    free
}

/// Whether home may send the page along to `far`, unasked: only what goes with
/// what the others have, and none of them waits for.
pub fn may_go_along(each: &[Page], far: usize, need: Need) -> bool {
    each.iter()
        .enumerate()
        .filter(|(other, _)| *other != far)
        .all(|(_, page)| page.has.allows(need) && page.asked.is_none() && page.owes.is_none())
}

#[cfg(test)]
mod tests {
    use std::collections::{HashMap, HashSet};

    use super::super::pages::{packed, unpacked};
    use super::*;

    /// Home and three far halves, at the most that is gone through here.
    const MOST: usize = 4;
    /// As in the tests of two: what goes unasked goes while less than this is
    /// on its way, and far says how often it heard that its copy is old after
    /// this many at the latest.
    const OLDS: u8 = 2;
    const LONG: usize = 8;

    /// Words on their way, each in a byte: what is said, and whether the bytes
    /// that go with it are old by now.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
    struct Wire {
        words: [u8; LONG],
        many: u8,
    }

    impl Wire {
        fn push(&mut self, word: u8) {
            assert!(usize::from(self.many) < LONG, "words pile up");
            self.words[usize::from(self.many)] = word;
            self.many += 1;
        }

        fn pop(&mut self) -> Option<u8> {
            let first = self.words[0];
            self.many = self.many.checked_sub(1)?;
            self.words.copy_within(1.., 0);
            self.words[LONG - 1] = 0;
            Some(first)
        }

        fn all(&self) -> &[u8] {
            &self.words[..usize::from(self.many)]
        }
    }

    /// Every word there is; those after it are far's, how often it heard.
    const WORDS: [Says; 12] = [
        Says::Ask(Need::Read),
        Says::Ask(Need::Write),
        Says::Give {
            need: Need::Read,
            bytes: true,
        },
        Says::Give {
            need: Need::Write,
            bytes: true,
        },
        Says::Back { bytes: true },
        Says::Along(Need::Read),
        Says::Along(Need::Write),
        Says::Give {
            need: Need::Read,
            bytes: false,
        },
        Says::Give {
            need: Need::Write,
            bytes: false,
        },
        Says::Gone,
        Says::Back { bytes: false },
        Says::Old,
    ];

    fn carries(word: u8) -> bool {
        (2..7).contains(&(word >> 1))
    }

    fn is_old(word: u8) -> bool {
        WORDS.get(usize::from(word >> 1)) == Some(&Says::Old)
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
    struct World<const FAR: usize> {
        /// The page as home keeps it with each far half, and as that one does.
        home: [u8; FAR],
        far: [u8; FAR],
        /// What home needs it for, and then each far half: 0 for nothing.
        needs: [u8; MOST],
        /// A bit for each: whether its module has said so, and whether the
        /// page was written since its bytes were what it is.
        told: u8,
        old: u8,
        /// To each far half, and from each.
        to: [Wire; FAR],
        from: [Wire; FAR],
        olds: [u8; FAR],
        heard: [u8; FAR],
    }

    fn code(need: Need) -> u8 {
        1 + need as u8
    }

    fn need_of(code: u8) -> Option<Need> {
        match code {
            0 => None,
            1 => Some(Need::Read),
            _ => Some(Need::Write),
        }
    }

    /// How much may happen that nobody asked for, for a model that ends.
    #[derive(Clone, Copy)]
    struct Free {
        sends: u8,
        ahead: bool,
    }

    impl<const FAR: usize> World<FAR> {
        const ALL: usize = FAR + 1;

        fn new() -> Self {
            Self {
                home: [packed(Page::home()); FAR],
                far: [packed(Page::far()); FAR],
                needs: [0; MOST],
                told: 0,
                old: 0,
                to: [Wire::default(); FAR],
                from: [Wire::default(); FAR],
                olds: [0; FAR],
                heard: [0; FAR],
            }
        }

        fn homes(&self) -> [Page; FAR] {
            self.home.map(unpacked)
        }

        /// Side 0 is home.
        fn has(&self, side: usize) -> Has {
            match side {
                0 => has(&self.homes()),
                far => unpacked(self.far[far - 1]).has,
            }
        }

        fn word(&self, side: usize, says: Says) -> u8 {
            let at = WORDS.iter().position(|word| *word == says).expect("a word") as u8;
            let old = carries(at << 1) && self.old >> side & 1 == 1;
            at << 1 | u8::from(old)
        }

        fn home_says(&mut self, far: usize, says: Says) {
            self.olds[far] += u8::from(says == Says::Old);
            let word = self.word(0, says);
            self.to[far].push(word);
        }

        /// Home goes by a rule for all far halves: what it says is said.
        fn at_home<R>(
            &mut self,
            rule: impl FnOnce(&mut [Page], &mut dyn FnMut(usize, Says)) -> R,
        ) -> R {
            let mut each = self.homes();
            let mut said = Vec::new();
            let done = rule(&mut each, &mut |far, says| said.push((far, says)));
            self.home = each.map(packed);
            for (far, says) in said {
                self.home_says(far, says);
            }
            done
        }

        fn at_far<R>(&mut self, far: usize, rule: impl FnOnce(&mut Page) -> R) -> R {
            let mut page = unpacked(self.far[far]);
            let done = rule(&mut page);
            self.far[far] = packed(page);
            done
        }

        fn asks(&mut self, side: usize, wants: Need) {
            match side {
                0 => self.at_home(|each, says| need(each, wants, says)),
                side => {
                    if let Some(says) = self.at_far(side - 1, |page| page.need(wants, false)) {
                        let word = self.word(side, says);
                        self.from[side - 1].push(word);
                    }
                }
            }
        }

        /// A fault of this side finds the page not here as it needs it.
        fn tells(&mut self, side: usize, wants: Need) {
            self.asks(side, wants);
            self.told &= !(1 << side);
            self.told |= u8::from(!self.has(side).allows(wants)) << side;
        }

        fn unheard(&self, side: usize) -> bool {
            side > 0 && self.to[side - 1].all().iter().any(|word| is_old(*word))
        }

        fn check(&self) {
            let current = |side: usize| match self.unheard(side) {
                // It reads on what it has until it hears that it is old.
                true => {
                    assert_ne!(self.has(side), Has::Write, "it may not write: {self:?}");
                    Has::Nothing
                }
                false => self.has(side),
            };
            let all: Vec<Has> = (0..Self::ALL).map(current).collect();
            let writes = all.iter().filter(|has| **has == Has::Write).count();
            let reads = all.iter().filter(|has| **has == Has::Read).count();
            assert!(
                writes == 0 || (writes == 1 && reads == 0),
                "in two hands: {self:?}"
            );
            for (side, has) in all.iter().enumerate() {
                assert!(
                    *has == Has::Nothing || self.old >> side & 1 == 0,
                    "an old page is read: {self:?}"
                );
            }
            let coming = self.to.iter().chain(&self.from).any(|wire| {
                wire.all().iter().any(|word| {
                    matches!(
                        WORDS.get(usize::from(word >> 1)),
                        Some(
                            Says::Give {
                                need: Need::Write,
                                ..
                            } | Says::Back { .. }
                                | Says::Along(Need::Write)
                        )
                    )
                })
            });
            assert!(writes + reads > 0 || coming, "in no hand: {self:?}");
        }

        /// The page is written on this side: every other copy is old from now
        /// on, for ever.
        fn is_written(&mut self, side: usize) {
            self.old = !(1 << side) & ((1 << Self::ALL) - 1);
            for wire in self.to.iter_mut().chain(&mut self.from) {
                for word in &mut wire.words[..usize::from(wire.many)] {
                    *word |= u8::from(carries(*word));
                }
            }
        }

        /// Everything that can happen next, each by itself.
        fn next(&self, free: Free, mut then: impl FnMut(Self)) {
            for side in 0..Self::ALL {
                let wants = need_of(self.needs[side]);
                let told = self.told >> side & 1 == 1;
                if wants.is_none() {
                    for wants in [Need::Read, Need::Write] {
                        let mut world = *self;
                        world.needs[side] = code(wants);
                        if !told && !world.has(side).allows(wants) {
                            world.tells(side, wants);
                        }
                        then(world);
                    }
                }
                if let Some(wants) = wants {
                    let mut world = *self;
                    if self.has(side).allows(wants) {
                        world.needs[side] = 0;
                        if wants == Need::Write {
                            world.is_written(side);
                        }
                        then(world);
                    } else if !told {
                        // It came for less, or went before it was used.
                        world.tells(side, wants);
                        then(world);
                    }
                }
                if free.ahead && self.has(side) == Has::Nothing {
                    let mut world = *self;
                    world.asks(side, Need::Read);
                    if world != *self {
                        then(world);
                    }
                }
            }
            for far in 0..FAR {
                self.next_of(far, free, &mut then);
            }
        }

        /// What can happen between home and one far half.
        fn next_of(&self, far: usize, free: Free, then: &mut impl FnMut(Self)) {
            // Home sees to what this one asked for.
            let mut world = *self;
            if world.at_home(|each, says| may_answer(each, far, says)) {
                let says = world.at_home(|each, _| each[far].answer().expect("owed"));
                world.home_says(far, says);
            }
            if world != *self {
                then(world);
            }
            if unpacked(self.far[far]).may_answer(false) {
                let mut world = *self;
                let says = world.at_far(far, |page| page.answer().expect("owed"));
                let word = world.word(far + 1, says);
                world.from[far].push(word);
                then(world);
            }
            let mut world = *self;
            if let Some(word) = world.to[far].pop() {
                let says = WORDS[usize::from(word >> 1)];
                world.heard[far] += u8::from(says == Says::Old);
                let does = world.at_far(far, |page| page.hears(says, false).expect("by the rules"));
                world.takes_in(far + 1, word, does.came);
                if world.heard[far] >= OLDS {
                    world.says_heard(far);
                }
                if let Some(says) = does.says {
                    let word = world.word(far + 1, says);
                    world.from[far].push(word);
                }
                then(world);
            }
            let mut world = *self;
            if let Some(word) = world.from[far].pop() {
                match WORDS.get(usize::from(word >> 1)) {
                    None => world.olds[far] -= (word >> 1) - WORDS.len() as u8,
                    Some(says) => {
                        let does = world
                            .at_home(|each, _| each[far].hears(*says, true).expect("by the rules"));
                        world.takes_in(0, word, does.came);
                        if let Some(says) = does.says {
                            world.home_says(far, says);
                        }
                    }
                }
                then(world);
            }
            if self.to[far].many >= free.sends || self.from[far].many >= free.sends {
                return;
            }
            let mut world = *self;
            if let Some(says) = world.at_far(far, Page::put_back) {
                let word = world.word(far + 1, says);
                world.from[far].push(word);
                then(world);
            }
            if self.heard[far] > 0 {
                let mut world = *self;
                world.says_heard(far);
                then(world);
            }
            for wants in [Need::Read, Need::Write] {
                let mut world = *self;
                let crossed = self.olds[far] > 0;
                let goes = world.at_home(|each, _| {
                    may_go_along(each, far, wants)
                        .then(|| each[far].goes_along(wants, crossed))
                        .flatten()
                });
                if let Some(says) = goes {
                    world.home_says(far, says);
                    then(world);
                }
            }
        }

        fn says_heard(&mut self, far: usize) {
            let heard = std::mem::take(&mut self.heard[far]);
            self.from[far].push((WORDS.len() as u8 + heard) << 1);
        }

        fn takes_in(&mut self, side: usize, word: u8, came: bool) {
            if carries(word) {
                self.old = self.old & !(1 << side) | (word & 1) << side;
            }
            self.told &= !(u8::from(came) << side);
        }
    }

    /// Goes through every state there is, and says how many. From wherever it
    /// is, a side that waits can still be served.
    fn all<const FAR: usize>(free: Free) -> usize {
        let first = World::<FAR>::new();
        let mut seen: HashMap<World<FAR>, u32> = HashMap::from([(first, 0)]);
        let mut worlds = vec![first];
        // From where each may be come to: where its list ends, and the list.
        let mut steps: Vec<(u32, u32)> = Vec::new();
        let mut at = 0;
        while let Some(world) = worlds.get(at).copied() {
            world.check();
            let before = steps.len();
            world.next(free, |world| {
                let to = *seen.entry(world).or_insert_with(|| {
                    worlds.push(world);
                    (worlds.len() - 1) as u32
                });
                steps.push((to, at as u32));
            });
            assert!(steps.len() > before, "nothing can happen: {world:?}");
            at += 1;
        }
        drop(seen);
        steps.sort_unstable();
        for side in 0..World::<FAR>::ALL {
            let mut served: Vec<bool> = worlds.iter().map(|world| world.needs[side] == 0).collect();
            let mut left: Vec<u32> = (0..worlds.len() as u32)
                .filter(|at| served[*at as usize])
                .collect();
            while let Some(at) = left.pop() {
                let from = steps.partition_point(|(to, _)| *to < at);
                for (_, before) in steps[from..].iter().take_while(|(to, _)| *to == at) {
                    if !std::mem::replace(&mut served[*before as usize], true) {
                        left.push(*before);
                    }
                }
            }
            if let Some(at) = served.iter().position(|served| !served) {
                panic!("{side} may wait for ever: {:?}", worlds[at]);
            }
        }
        worlds.len()
    }

    #[test]
    fn a_page_is_given_only_once_every_other_has_let_go_of_it() {
        let mut each = [Page::home(); 3];
        each[0].has = Has::Read;
        each[0].owes = Some(Need::Write);
        // The one in the middle still writes it, the last one has nothing.
        each[1].has = Has::Nothing;
        assert!(!super::may_answer(&mut each, 0, |_, _| {}));
    }

    #[test]
    fn a_page_goes_along_only_while_no_other_waits_for_it() {
        let mut each = [Page::home(); 2];
        assert!(super::may_go_along(&each, 0, Need::Read));
        each[1].asked = Some(Need::Write);
        assert!(
            !super::may_go_along(&each, 0, Need::Read),
            "it was asked back"
        );
        each[1] = Page::home();
        each[1].owes = Some(Need::Write);
        assert!(
            !super::may_go_along(&each, 0, Need::Read),
            "it waits for it"
        );
    }

    #[test]
    fn in_every_order_a_page_is_in_one_hand_among_several_and_whoever_waits_gets_it() {
        let one = all::<1>(Free {
            sends: 3,
            ahead: true,
        });
        let two = all::<2>(Free {
            sends: 0,
            ahead: true,
        });
        println!("{one} states with one far half, {two} with two, every one gone through");
    }

    /// As above with all that may happen unasked as well: gigabytes, and
    /// minutes.
    #[test]
    #[ignore = "it takes gigabytes: worker/try/halves/module runs it"]
    fn in_every_order_with_all_that_goes_unasked() {
        let two = all::<2>(Free {
            sends: 1,
            ahead: false,
        });
        let three = all::<3>(Free {
            sends: 0,
            ahead: false,
        });
        println!(
            "{two} states with two far halves and what goes unasked, {three} with three, every one gone through"
        );
    }

    /// One thing a short program does with one of two pages.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
    enum Op {
        Write(usize),
        Read(usize),
    }
    use Op::{Read, Write};

    /// What a write writes: another number for each.
    fn written(side: usize, at: usize) -> u8 {
        (side * 4 + at + 1) as u8
    }

    /// Home and some far halves with two pages, each side running a program:
    /// what each page holds on each side, and what each read has found. A word
    /// on its way is its number, its page and what the page held.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
    struct Several<const FAR: usize> {
        home: [[u8; FAR]; 2],
        far: [[u8; FAR]; 2],
        holds: [[u8; MOST]; 2],
        to: [[u16; IN_A_ROW]; FAR],
        from: [[u16; IN_A_ROW]; FAR],
        at: [u8; MOST],
        found: [[u8; 2]; MOST],
    }

    /// So many words are on their way at once at the most.
    const IN_A_ROW: usize = 7;

    fn push(wire: &mut [u16; IN_A_ROW], word: u16) {
        let end = wire.iter().position(|word| *word == 0);
        wire[end.expect("words pile up")] = word;
    }

    /// The rule that is tried: [`may_answer`], or a wrong one.
    type Rule = fn(&mut [Page], usize, &mut dyn FnMut(usize, Says)) -> bool;

    fn right(each: &mut [Page], far: usize, says: &mut dyn FnMut(usize, Says)) -> bool {
        may_answer(each, far, says)
    }

    impl<const FAR: usize> Several<FAR> {
        /// Each of the pages lies on one side at first, or `None` for on all.
        fn new(lies: [Option<usize>; 2]) -> Self {
            let page = |has| {
                packed(Page {
                    has,
                    ..Page::home()
                })
            };
            let each = |lies, here, elsewhere| {
                std::array::from_fn(|far| {
                    page(match lies {
                        None => Has::Read,
                        Some(at) if at == far + 1 => here,
                        Some(_) => elsewhere,
                    })
                })
            };
            Self {
                home: lies.map(|lies| each(lies, Has::Nothing, Has::Write)),
                far: lies.map(|lies| each(lies, Has::Write, Has::Nothing)),
                holds: [[0; MOST]; 2],
                to: [[0; IN_A_ROW]; FAR],
                from: [[0; IN_A_ROW]; FAR],
                at: [0; MOST],
                found: [[0; 2]; MOST],
            }
        }

        fn has(&self, side: usize, page: usize) -> Has {
            match side {
                0 => has(&self.home[page].map(unpacked)),
                far => unpacked(self.far[page][far - 1]).has,
            }
        }

        fn word(&self, side: usize, page: usize, says: Says) -> u16 {
            let word = WORDS.iter().position(|word| *word == says).expect("a word");
            let holds = usize::from(self.holds[page][side]);
            ((word + 1) | (page << 4) | (holds << 5)) as u16
        }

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
                let word = self.word(0, page, says);
                push(&mut self.to[far], word);
            }
            done
        }

        fn at_far(
            &mut self,
            page: usize,
            far: usize,
            rule: impl FnOnce(&mut Page) -> Option<Says>,
        ) {
            let mut kept = unpacked(self.far[page][far]);
            let says = rule(&mut kept);
            self.far[page][far] = packed(kept);
            if let Some(says) = says {
                let word = self.word(far + 1, page, says);
                push(&mut self.from[far], word);
            }
        }

        /// What the first of these words says, of which page.
        fn first(wire: &mut [u16; IN_A_ROW]) -> Option<(usize, Says, u8)> {
            let word = usize::from(std::mem::take(&mut wire[0]));
            wire.rotate_left(1);
            let says = WORDS.get((word & 15).checked_sub(1)?)?;
            Some((word >> 4 & 1, *says, (word >> 5) as u8))
        }

        fn next(&self, programs: &[&[Op]], rule: Rule, mut then: impl FnMut(Self)) {
            for (side, program) in programs.iter().enumerate() {
                let at = usize::from(self.at[side]);
                let Some(op) = program.get(at) else { continue };
                let (page, wants) = match op {
                    Write(page) => (*page, Need::Write),
                    Read(page) => (*page, Need::Read),
                };
                let mut world = *self;
                if world.has(side, page).allows(wants) {
                    match wants {
                        Need::Write => world.holds[page][side] = written(side, at),
                        Need::Read => world.found[side][at] = 1 + world.holds[page][side],
                    }
                    world.at[side] += 1;
                } else if side == 0 {
                    world.at_home(page, |each, says| need(each, wants, says));
                } else {
                    world.at_far(page, side - 1, |page| page.need(wants, false));
                }
                if world != *self {
                    then(world);
                }
            }
            for far in 0..FAR {
                for page in 0..2 {
                    let mut world = *self;
                    world.at_home(page, |each, says| {
                        if rule(each, far, says) {
                            says(far, each[far].answer().expect("owed"));
                        }
                    });
                    if world != *self {
                        then(world);
                    }
                    if unpacked(self.far[page][far]).may_answer(false) {
                        let mut world = *self;
                        world.at_far(page, far, |page| page.answer().ok());
                        then(world);
                    }
                }
                let brings = |says| {
                    matches!(
                        says,
                        Says::Give { bytes: true, .. } | Says::Back { bytes: true }
                    )
                };
                let mut world = *self;
                if let Some((page, says, holds)) = Self::first(&mut world.to[far]) {
                    if brings(says) {
                        world.holds[page][far + 1] = holds;
                    }
                    world.at_far(page, far, |page| {
                        page.hears(says, false).expect("the rules").says
                    });
                    then(world);
                }
                let mut world = *self;
                if let Some((page, heard, holds)) = Self::first(&mut world.from[far]) {
                    if brings(heard) {
                        world.holds[page][0] = holds;
                    }
                    world.at_home(page, |each, says| {
                        let does = each[far].hears(heard, true).expect("the rules");
                        if let Some(word) = does.says {
                            says(far, word);
                        }
                    });
                    then(world);
                }
            }
        }

        /// What the programs may find, in any order in which things happen.
        fn found(self, programs: &[&[Op]], rule: Rule) -> HashSet<[[u8; 2]; MOST]> {
            assert_eq!(programs.len(), FAR + 1);
            let mut found = HashSet::new();
            let mut seen = HashSet::from([self]);
            let mut left = vec![self];
            while let Some(world) = left.pop() {
                let ended =
                    |(side, program): (usize, &&[Op])| usize::from(world.at[side]) == program.len();
                if programs.iter().enumerate().all(ended) {
                    found.insert(world.found);
                    continue;
                }
                let mut any = false;
                world.next(programs, rule, |world| {
                    any = true;
                    if seen.insert(world) {
                        left.push(world);
                    }
                });
                assert!(any, "all wait for ever: {world:?}");
            }
            found
        }
    }

    /// What they may find in one memory, where one thing happens after another.
    fn in_one_memory(programs: &[&[Op]]) -> HashSet<[[u8; 2]; MOST]> {
        let mut found = HashSet::new();
        let mut left = vec![([0u8; 2], [0usize; MOST], [[0; 2]; MOST])];
        while let Some((memory, at, seen)) = left.pop() {
            let mut ended = true;
            for (side, program) in programs.iter().enumerate() {
                let Some(op) = program.get(at[side]) else {
                    continue;
                };
                ended = false;
                let (mut memory, mut next, mut seen) = (memory, at, seen);
                match op {
                    Write(page) => memory[*page] = written(side, at[side]),
                    Read(page) => seen[side][at[side]] = 1 + memory[*page],
                }
                next[side] += 1;
                left.push((memory, next, seen));
            }
            if ended {
                found.insert(seen);
            }
        }
        found
    }

    /// The programs find nothing that one memory never shows, with the two
    /// pages at first where `lies` says: how many were gone through. Or what
    /// they found.
    fn are_one_memory<const FAR: usize>(
        programs: &[&[Op]],
        lies: &[Option<usize>],
        rule: Rule,
    ) -> Result<usize, [[u8; 2]; MOST]> {
        let one = in_one_memory(programs);
        for first in lies {
            for second in lies {
                let found = Several::<FAR>::new([*first, *second]).found(programs, rule);
                if let Some(never) = found.difference(&one).next() {
                    return Err(*never);
                }
            }
        }
        Ok(lies.len() * lies.len())
    }

    /// Every program of two steps with two pages.
    fn short() -> Vec<[Op; 2]> {
        const OPS: [Op; 4] = [Write(0), Write(1), Read(0), Read(1)];
        OPS.iter()
            .flat_map(|one| OPS.map(|other| [*one, other]))
            .collect()
    }

    const ANYWHERE: [Option<usize>; 4] = [None, Some(0), Some(1), Some(2)];

    #[test]
    fn what_programs_on_three_workers_find_they_could_in_one_memory() {
        let short = short();
        let many = short.len();
        let mut gone_through = 0;
        // The far halves are alike, and one of so many is gone through.
        for number in (0..many * many * many).step_by(293) {
            let at = |of: usize| short[number / of % many].as_slice();
            let programs = [at(1), at(many), at(many * many)];
            gone_through += are_one_memory::<2>(&programs, &ANYWHERE, right)
                .unwrap_or_else(|never| panic!("{programs:?} found {never:?}"));
        }
        println!("{gone_through} times three programs, every order of each");
    }

    /// The known hard ones of three and four processors: two that read what
    /// two others write agree on which was first, and what is seen by way of
    /// another processor is seen.
    #[test]
    fn who_reads_what_others_write_agrees_on_the_order() {
        let by_another: [[&[Op]; 3]; 3] = [
            [&[Write(0)], &[Read(0), Write(1)], &[Read(1), Read(0)]],
            [&[Read(1), Read(0)], &[Write(0)], &[Read(0), Write(1)]],
            [&[Read(0), Write(1)], &[Write(0)], &[Read(1), Read(0)]],
        ];
        for programs in by_another {
            if let Err(never) = are_one_memory::<2>(&programs, &ANYWHERE, right) {
                panic!("{programs:?} found {never:?}");
            }
        }
        let two_write: [[&[Op]; 4]; 2] = [
            [
                &[Write(0)],
                &[Write(1)],
                &[Read(0), Read(1)],
                &[Read(1), Read(0)],
            ],
            [
                &[Read(0), Read(1)],
                &[Read(1), Read(0)],
                &[Write(0)],
                &[Write(1)],
            ],
        ];
        for programs in two_write {
            if let Err(never) = are_one_memory::<3>(&programs, &[None], right) {
                panic!("{programs:?} found {never:?}");
            }
        }
    }

    /// The same check sees it when home gives a page away without a word to
    /// the others that read it.
    #[test]
    fn were_the_others_not_told_it_would_not_be_one_memory() {
        fn forgets(each: &mut [Page], far: usize, says: &mut dyn FnMut(usize, Says)) -> bool {
            if each[far].owes == Some(Need::Write) {
                for page in each.iter_mut().filter(|page| page.has == Has::Read) {
                    page.has = Has::Write;
                }
            }
            may_answer(each, far, says)
        }
        let programs: [&[Op]; 3] = [&[], &[Write(0), Write(1)], &[Read(1), Read(0)]];
        assert!(are_one_memory::<2>(&programs, &ANYWHERE, forgets).is_err());
        assert!(are_one_memory::<2>(&programs, &ANYWHERE, right).is_ok());
    }
}
