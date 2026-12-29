//! `pages.rs` and `star.rs` of the vmm, the very files, for the page where a visitor may try to break them. What is
//! here only passes numbers in and out: who waits for what and what is on its way is kept by the page itself, and each
//! decision is made by the functions the vmm runs.
//!
//! Side 0 is home, and each after it a far half. Whatever is said waits until [`said`] takes it.

#[allow(dead_code)]
#[path = "../../../worker/vmm/src/vm/halves/pages.rs"]
mod pages;
#[allow(dead_code)]
#[path = "../../../worker/vmm/src/vm/halves/star.rs"]
mod star;

use std::cell::RefCell;
use std::collections::VecDeque;

use pages::{Has, Need, Page, Says};

struct Sides {
    /// The page as home keeps it with each far half, and as that one does.
    home: Vec<Page>,
    far: Vec<Page>,
    /// From where, to where, and the word.
    said: VecDeque<(usize, usize, Says)>,
}

thread_local! {
    static SIDES: RefCell<Sides> = const {
        RefCell::new(Sides { home: Vec::new(), far: Vec::new(), said: VecDeque::new() })
    };
}

/// Said in place of a word: nothing, or that a rule was broken.
const NOTHING: u32 = 0;
const BROKEN: u32 = 255;
/// The side that heard has more of the page now.
const CAME: u32 = 256;

fn need(number: u32) -> Need {
    match number {
        0 => Need::Read,
        _ => Need::Write,
    }
}

fn word(says: Says) -> u32 {
    match says {
        Says::Ask(need) => 1 + need as u32,
        Says::Give { need, bytes } => 3 + need as u32 + 2 * u32::from(bytes),
        Says::Gone => 7,
        Says::Back { bytes } => 8 + u32::from(bytes),
        Says::Along(need) => 10 + need as u32,
        Says::Old => 12,
    }
}

fn says(word: u32) -> Option<Says> {
    Some(match word {
        1 | 2 => Says::Ask(need(word - 1)),
        3..=6 => Says::Give {
            need: need((word - 3) % 2),
            bytes: word >= 5,
        },
        7 => Says::Gone,
        8 | 9 => Says::Back { bytes: word == 9 },
        10 | 11 => Says::Along(need(word - 10)),
        12 => Says::Old,
        _ => return None,
    })
}

fn with<T>(act: impl FnOnce(&mut Sides) -> T) -> T {
    SIDES.with_borrow_mut(act)
}

impl Sides {
    /// Home goes by a rule for all far halves: what it says is said.
    fn at_home<T>(
        &mut self,
        rule: impl FnOnce(&mut [Page], &mut dyn FnMut(usize, Says)) -> T,
    ) -> T {
        let Self { home, said, .. } = self;
        rule(home, &mut |far, says| said.push_back((0, far + 1, says)))
    }
}

/// Home has the page, and so many far halves have nothing.
#[unsafe(no_mangle)]
pub extern "C" fn begin(far: u32) {
    with(|sides| {
        sides.home = vec![Page::home(); far as usize];
        sides.far = vec![Page::far(); far as usize];
        sides.said.clear();
    });
}

/// 0 nothing, 1 it may read it, 2 it alone has it.
#[unsafe(no_mangle)]
pub extern "C" fn has(side: usize) -> u32 {
    with(|sides| match side {
        0 => star::has(&sides.home) as u32,
        far => sides.far[far - 1].has as u32,
    })
}

/// Something on this side needs the page.
#[unsafe(no_mangle)]
pub extern "C" fn needs(side: usize, what: u32) {
    let what = need(what);
    with(|sides| match side {
        0 => sides.at_home(|each, says| star::need(each, what, says)),
        far => {
            if let Some(says) = sides.far[far - 1].need(what, false) {
                sides.said.push_back((far, 0, says));
            }
        }
    });
}

/// The next word that was said since: from whom, to whom, and what.
#[unsafe(no_mangle)]
pub extern "C" fn said() -> u32 {
    with(|sides| match sides.said.pop_front() {
        None => NOTHING,
        Some((from, to, says)) => (from as u32) << 16 | (to as u32) << 8 | word(says),
    })
}

/// This far half answers what home asked of it, and home what this one asked,
/// if either may now. Home takes the page back from the others first.
#[unsafe(no_mangle)]
pub extern "C" fn answers(far: usize) -> u32 {
    with(|sides| {
        let at = far - 1;
        if sides.at_home(|each, says| star::may_answer(each, at, says)) {
            let Ok(says) = sides.home[at].answer() else {
                return BROKEN;
            };
            sides.said.push_back((0, far, says));
        }
        if sides.far[at].may_answer(false) {
            let Ok(says) = sides.far[at].answer() else {
                return BROKEN;
            };
            sides.said.push_back((far, 0, says));
        }
        NOTHING
    })
}

/// A mistake, for whoever wants to see it caught: home answers this far half
/// by the rules of two, as if there were no others.
#[unsafe(no_mangle)]
pub extern "C" fn answers_as_if_alone(far: usize) -> u32 {
    with(|sides| {
        let page = &mut sides.home[far - 1];
        if page.may_answer(true) {
            let Ok(says) = page.answer() else {
                return BROKEN;
            };
            sides.said.push_back((0, far, says));
        }
        NOTHING
    })
}

/// A side hears a word: home of a far half, or that one of home. Whether it has
/// more of the page now, or that the word breaks the rules.
#[unsafe(no_mangle)]
pub extern "C" fn hears(from: usize, to: usize, what: u32) -> u32 {
    let Some(what) = says(what) else {
        return BROKEN;
    };
    with(|sides| {
        let does = match to {
            0 => sides.home[from - 1].hears(what, true),
            far => sides.far[far - 1].hears(what, false),
        };
        let Ok(does) = does else {
            return BROKEN;
        };
        if let Some(says) = does.says {
            sides.said.push_back((to, from, says));
        }
        CAME * u32::from(does.came)
    })
}

/// A far half gives the page back unasked.
#[unsafe(no_mangle)]
pub extern "C" fn puts_back(far: usize) {
    with(|sides| {
        if let Some(says) = sides.far[far - 1].put_back() {
            sides.said.push_back((far, 0, says));
        }
    });
}

/// This far half is lost. The page is home's from now on, as far as that one
/// goes, as the vmm has it (lost.rs). Whether that one had it alone, by what
/// home knows: then home goes on from what the page held when it was last told
/// (kept.rs), which the page here keeps.
#[unsafe(no_mangle)]
pub extern "C" fn is_lost(far: usize) -> u32 {
    with(|sides| {
        let was = std::mem::replace(&mut sides.home[far - 1], Page::home());
        sides.far[far - 1] = Page::far();
        u32::from(was.has == Has::Nothing)
    })
}
