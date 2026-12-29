//! What the machine's kernel knows of a page of its memory, as it keeps it: on a
//! far half that has to know whose a page is before it leaves it out of what home
//! is told ([`super::kept`]).
//!
//! The kernel has some words for each page (struct page), all of them in a row.
//! Its guest module says where, how large they are and what stands where in them.
//! Those of the pages that a half's processors were given are written there, and
//! so are most of the time on this side already. What is not here is asked for,
//! and not known now.

use super::along::page_at;
use super::*;

/// Where the kernel has its words for each page, and which are read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shape {
    /// The kernel's address of those of page 0.
    first: u64,
    size: u64,
    /// Where stands what the page belongs to; the page it is a part of, if it
    /// is; its type; and, for the first of free ones that lie together, how many
    /// times two they are.
    mapping: u64,
    head: u64,
    kind: u64,
    order: u64,
    /// The type of a free one.
    free: u8,
    /// How many have the page, whatever for; and, in what the kernel has of the
    /// second page of some that go together, how often these are mapped.
    refs: u64,
    large: u64,
}

impl Shape {
    /// As the guest module says it (its split.c): none when it does not.
    pub fn of(first: u64, how: u64) -> Option<Self> {
        let [size, mapping, head, kind, order, free, refs, large] = how.to_le_bytes();
        let last = mapping.max(head).max(kind).max(order).max(refs);
        let is_so = size.is_power_of_two() && last < size && free != 0 && refs != 0;
        (first != 0 && is_so && large > size).then(|| Self {
            first,
            size: size.into(),
            mapping: mapping.into(),
            head: head.into(),
            kind: kind.into(),
            order: order.into(),
            free,
            refs: refs.into(),
            large: large.into(),
        })
    }
}

/// What is known of the pages, read through the tables that begin at `top`: any
/// program's, as the kernel's part of them is the same in all.
pub struct Frames<'a> {
    half: &'a Half,
    talk: &'a Talk,
    shape: Option<Shape>,
    top: u64,
    /// Where the last of the kernel's pages was found that was looked at.
    last: Option<(u64, u64)>,
    /// The kernel's own pages that are not here.
    pub missing: std::collections::BTreeSet<u64>,
}

/// The lowest bits of what a page belongs to: a program's own memory.
const KIND: u64 = 3;
const ANONYMOUS: u64 = 1;
/// The most pages that lie together free are two to this.
const LARGEST: u64 = 10;

impl<'a> Frames<'a> {
    pub fn new(half: &'a Half, talk: &'a Talk, top: u64) -> Self {
        Self {
            half,
            talk,
            shape: *lock(&half.frames),
            top,
            last: None,
            missing: std::collections::BTreeSet::new(),
        }
    }

    fn word(&mut self, at: u64) -> Option<u64> {
        let page = match self.last {
            Some((of, page)) if of == at >> 12 => page,
            _ => {
                let talk = self.talk;
                let here = |page: u64| talk.is_here(page);
                let levels = talk.twins.levels().unwrap_or(4);
                let page = page_at(&self.half.map, self.top, levels, at, &here)?;
                if !here(page) {
                    self.missing.insert(page);
                    return None;
                }
                self.last = Some((at >> 12, page));
                page
            }
        };
        let words = self.half.map.table(page)?;
        Some(words[(at >> 3) as usize % twins::ENTRIES].load(Ordering::Acquire))
    }

    /// The kernel's address of what it has of the page, or of the one that it is
    /// a part of.
    fn of(&mut self, page: u64) -> Option<(Shape, u64)> {
        let shape = self.shape?;
        let frame = self.half.map.at(page)? >> 12;
        let own = shape.first + frame * shape.size;
        let head = self.word(own + shape.head)?;
        Some((shape, if head & 1 == 1 { head - 1 } else { own }))
    }

    /// Whether the page is memory of a program's own, which no other has: what
    /// a program may write that is nobody's file and nobody's shared memory.
    pub fn is_private(&mut self, page: u64) -> bool {
        let known = self.of(page);
        let mapping = known.and_then(|(shape, at)| self.word(at + shape.mapping));
        mapping.is_some_and(|mapping| mapping & KIND == ANONYMOUS)
    }

    fn int(&mut self, at: u64) -> Option<u32> {
        Some((self.word(at)? >> (8 * (at & 7))) as u32)
    }

    /// Whether anybody has the page beside the tables of programs: a device that
    /// is to read it or write it, a pipe, another program that looks into this
    /// one's memory. A new page may be on one of the kernel's own lists for a
    /// moment, and is taken for one that somebody has. So is one of which that is
    /// not known here.
    pub fn is_held(&mut self, page: u64) -> bool {
        let mut look = || {
            let (shape, head) = self.of(page)?;
            let refs = self.int(head + shape.refs)?;
            if !self.goes_together(shape, head)? {
                // The one table that has it: another program's would be one more.
                return Some(refs != 1);
            }
            let mapped = self.int(head + shape.large)?;
            Some(refs > mapped.wrapping_add(1))
        };
        look().unwrap_or(true)
    }

    /// The second of some that go together names the first.
    fn goes_together(&mut self, shape: Shape, head: u64) -> Option<bool> {
        Some(self.word(head + shape.size + shape.head)? == head | 1)
    }

    /// Whether a page that its program may only read is that one's alone all the
    /// same, by what is known of it: it was another's too, since a fork, and that
    /// one has ended or begun another program.
    pub fn is_alone(&mut self, page: u64) -> bool {
        let known = self.of(page);
        let together = known.and_then(|(shape, head)| self.goes_together(shape, head));
        together == Some(false) && self.is_private(page) && !self.is_held(page)
    }

    /// The page of the kernel's in which stands how many have this one.
    pub fn words_of(&mut self, page: u64) -> Option<u64> {
        let (shape, head) = self.of(page)?;
        self.word(head + shape.refs)?;
        self.last.map(|(_, page)| page)
    }

    /// Whether nobody has the page, by the kernel's lists of free ones: what it
    /// holds is of no use to anybody. Of a few that are free it does not say so.
    pub fn is_free(&mut self, page: u64) -> bool {
        let Some((shape, at)) = self.shape.zip(self.half.map.at(page)) else {
            return false;
        };
        let frame = at >> 12;
        (0..=LARGEST).any(|order| {
            // Free ones that lie together begin at a multiple of what they are,
            // and the first says how many there are.
            let first = frame & !((1 << order) - 1);
            let own = shape.first + first * shape.size;
            let kind = self.word(own + (shape.kind & !7));
            let kind = kind.map(|word| (word >> (8 * (shape.kind & 7))) as u32 >> 24);
            kind == Some(shape.free.into())
                && self
                    .word(own + shape.order)
                    .is_some_and(|order| order <= LARGEST && frame < first + (1 << order))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_module_that_says_nothing_of_its_pages_is_not_believed_anything() {
        let said = 0x5834_f028_3008_1840;
        assert_eq!(Shape::of(0, said), None);
        assert_eq!(Shape::of(1 << 63, 0), None);
        let shape = Shape::of(1 << 63, said).expect("a shape");
        assert_eq!(
            (shape.size, shape.mapping, shape.head, shape.kind),
            (64, 24, 8, 48)
        );
        assert_eq!((shape.order, shape.free), (40, 0xf0));
        assert_eq!((shape.refs, shape.large), (52, 88));
        assert_eq!(Shape::of(1 << 63, said | 0x4000), None, "past its end");
    }
}
