//! `pages.rs` of the vmm, the very file, for the page where a visitor may try to break it. What is here only passes
//! numbers in and out: which half has what, who waits for what and what is on its way is kept by the page itself, and
//! each decision is made by the functions the vmm runs.

#[allow(dead_code)]
#[path = "../../../worker/vmm/src/vm/halves/pages.rs"]
mod pages;

use std::cell::RefCell;

use pages::{Broken, Has, Need, Page, Says};

thread_local! {
    static HALVES: RefCell<[Page; 2]> = RefCell::new([Page::home(), Page::far()]);
}

/// Said in place of a word: nothing, or that a rule was broken.
const NOTHING: u32 = 0;
const BROKEN: u32 = 255;
/// Beside a word: the half that heard has more of the page now.
const CAME: u32 = 256;

fn number(need: Need) -> u32 {
    match need {
        Need::Read => 0,
        Need::Write => 1,
    }
}

fn need(number: u32) -> Need {
    match number {
        0 => Need::Read,
        _ => Need::Write,
    }
}

fn word(says: Option<Says>) -> u32 {
    match says {
        None => NOTHING,
        Some(Says::Ask(need)) => 1 + number(need),
        Some(Says::Give { need, bytes }) => 3 + number(need) + 2 * u32::from(bytes),
        Some(Says::Gone) => 7,
        Some(Says::Back { bytes }) => 8 + u32::from(bytes),
        Some(Says::Along(need)) => 10 + number(need),
        Some(Says::Old) => 12,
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

fn with<T>(side: u32, act: impl FnOnce(&mut Page) -> T) -> T {
    HALVES.with_borrow_mut(|halves| act(&mut halves[side as usize & 1]))
}

#[unsafe(no_mangle)]
pub extern "C" fn begin() {
    HALVES.set([Page::home(), Page::far()]);
}

/// 0 nothing, 1 it may read it, 2 it alone has it.
#[unsafe(no_mangle)]
pub extern "C" fn has(side: u32) -> u32 {
    with(side, |page| match page.has {
        Has::Nothing => 0,
        Has::Read => 1,
        Has::Write => 2,
    })
}

/// Something on this side needs the page. What is said, if anything.
#[unsafe(no_mangle)]
pub extern "C" fn needs(side: u32, what: u32) -> u32 {
    with(side, |page| word(page.need(need(what), side == 0)))
}

#[unsafe(no_mangle)]
pub extern "C" fn may_answer(side: u32) -> u32 {
    with(side, |page| u32::from(page.may_answer(side == 0)))
}

#[unsafe(no_mangle)]
pub extern "C" fn answers(side: u32) -> u32 {
    with(side, |page| page.answer().map_or(BROKEN, |says| word(Some(says))))
}

/// This side hears a word of the other. What it says to that, and whether it
/// has more of the page now.
#[unsafe(no_mangle)]
pub extern "C" fn hears(side: u32, what: u32) -> u32 {
    let Some(says) = says(what) else {
        return BROKEN;
    };
    with(side, |page| match page.hears(says, side == 0) {
        Ok(does) => word(does.says) + CAME * u32::from(does.came),
        Err(Broken(_)) => BROKEN,
    })
}

/// Far gives the page back unasked.
#[unsafe(no_mangle)]
pub extern "C" fn puts_back() -> u32 {
    with(1, |page| word(page.put_back()))
}
