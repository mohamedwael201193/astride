//! What the two halves say to each other, on one TCP connection: in order,
//! so that a page given up is never overtaken by an ask for it.

use std::io::{self, Read, Write};

pub const HEAD: usize = 32;
pub const PAGE: usize = 4096;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum Kind {
    /// The key, before anything else.
    Hello = 1,
    Welcome,
    Time,
    Want,
    Give,
    Interrupt,
    Io,
    IoDone,
    Processor,
    Arrived,
    Recall,
    End,
    Twin,
    Untwin,
    Changed,
    /// What the machine is made of.
    Machine,
    Gone,
    Alone,
    Beat,
    Back,
    Old,
    /// Where the machine says when its processors' next timers are due.
    Timers,
    /// A page that goes along with a processor, unasked.
    Along,
    /// Pages that nothing has written yet and that are the far half's from now
    /// on: a bit for each.
    Untouched,
    /// What each processor of the far half is at.
    Account,
    /// What a far half says that shows what its processors did, with what home
    /// needs to go on without it: messages, all acted on or none.
    Lot,
    /// What a page that stays the far half's holds by now.
    Kept,
    /// The machine is brought together: what nothing has written of the far
    /// half's part of the memory is to go home.
    MoveOut,
    /// It has.
    MovedOut,
    /// What changed of such a page since it was said last ([`super::parts`]).
    Part,
    /// On the line for asks: how many tables the far half has been told to keep too.
    Made,
}

impl Kind {
    /// Whether an ask for a page may not overtake it, if it is about the same page: it says
    /// who has the page from then on.
    pub fn is_counted(self) -> bool {
        matches!(
            self,
            Self::Give
                | Self::Gone
                | Self::Back
                | Self::Old
                | Self::Twin
                | Self::Untwin
                | Self::Alone
        )
    }

    /// Whether it is about one page of the machine's.
    pub fn is_of_a_page(self) -> bool {
        matches!(
            self,
            Self::Want
                | Self::Give
                | Self::Gone
                | Self::Back
                | Self::Old
                | Self::Twin
                | Self::Untwin
                | Self::Changed
                | Self::Alone
                | Self::Along
                | Self::Untouched
                | Self::Kept
                | Self::Part
        )
    }

    fn of(code: u32) -> Option<Self> {
        Some(match code {
            1 => Self::Hello,
            2 => Self::Welcome,
            3 => Self::Time,
            4 => Self::Want,
            5 => Self::Give,
            6 => Self::Interrupt,
            7 => Self::Io,
            8 => Self::IoDone,
            9 => Self::Processor,
            10 => Self::Arrived,
            11 => Self::Recall,
            12 => Self::End,
            13 => Self::Twin,
            14 => Self::Untwin,
            15 => Self::Changed,
            16 => Self::Machine,
            17 => Self::Gone,
            18 => Self::Alone,
            19 => Self::Beat,
            20 => Self::Back,
            21 => Self::Old,
            22 => Self::Timers,
            23 => Self::Along,
            24 => Self::Untouched,
            25 => Self::Account,
            26 => Self::Lot,
            27 => Self::Kept,
            28 => Self::MoveOut,
            29 => Self::MovedOut,
            30 => Self::Part,
            31 => Self::Made,
            _ => return None,
        })
    }
}

/// Which language this half speaks: another number with every change to what is said
/// here, or to what it means. Two workers may run different builds for a while, and a
/// word that one does not know would end the machine later on. So both say this first,
/// in what the machine is made of and in the welcome, and halves of two languages never
/// begin: the machine stays where it is, and is lent processors once both are the same.
pub const SPEAKS: u32 = 2;
/// Said in the welcome by a far half that tells home all that is written there ([`super::kept`]).
/// One of a build that does so only where home has room for all of the memory says nothing, and
/// home would take for kept what it was never told.
pub const KEEPS: u64 = 1;

/// The head of a message; `bytes` of body follow it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Head {
    pub kind: Kind,
    pub cpu: u32,
    pub how: u32,
    pub bytes: u32,
    pub at: u64,
    pub more: u64,
}

impl Head {
    pub fn new(kind: Kind) -> Self {
        Self {
            kind,
            cpu: 0,
            how: 0,
            bytes: 0,
            at: 0,
            more: 0,
        }
    }

    /// One of the two messages with which halves begin.
    pub fn first(kind: Kind) -> Self {
        Self {
            how: SPEAKS,
            ..Self::new(kind)
        }
    }

    /// Whether whoever said such a message speaks as this half does.
    pub fn is_understood(&self) -> io::Result<()> {
        match self.how {
            SPEAKS => Ok(()),
            other => Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!(
                    "it runs another build: its halves speak the language {other}, and these {SPEAKS}"
                ),
            )),
        }
    }

    pub fn encode(&self) -> [u8; HEAD] {
        let mut head = [0; HEAD];
        head[0..4].copy_from_slice(&(self.kind as u32).to_le_bytes());
        head[4..8].copy_from_slice(&self.cpu.to_le_bytes());
        head[8..12].copy_from_slice(&self.how.to_le_bytes());
        head[12..16].copy_from_slice(&self.bytes.to_le_bytes());
        head[16..24].copy_from_slice(&self.at.to_le_bytes());
        head[24..32].copy_from_slice(&self.more.to_le_bytes());
        head
    }

    pub fn decode(head: &[u8; HEAD]) -> io::Result<Self> {
        let word =
            |at: usize| u32::from_le_bytes([head[at], head[at + 1], head[at + 2], head[at + 3]]);
        let long = |at: usize| u64::from(word(at)) | u64::from(word(at + 4)) << 32;
        Ok(Self {
            kind: Kind::of(word(0)).ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("a message of kind {}", word(0)),
                )
            })?,
            cpu: word(4),
            how: word(8),
            bytes: word(12),
            at: long(16),
            more: long(24),
        })
    }
}

pub fn send(to: &mut impl Write, head: Head, body: &[u8]) -> io::Result<()> {
    let mut said = Vec::with_capacity(HEAD + body.len());
    put(&mut said, head, body);
    to.write_all(&said)
}

/// Composes a message, to be sent with others.
pub fn put(to: &mut Vec<u8>, mut head: Head, body: &[u8]) {
    head.bytes = u32::try_from(body.len()).unwrap_or(u32::MAX);
    to.extend_from_slice(&head.encode());
    to.extend_from_slice(body);
}

pub fn receive(from: &mut impl Read) -> io::Result<Head> {
    let mut head = [0; HEAD];
    from.read_exact(&mut head)?;
    Head::decode(&head)
}

/// The most a body may hold: the machine's assets go in pieces below it.
pub const MOST: u32 = 4 << 20;

pub fn body(from: &mut impl Read, head: &Head) -> io::Result<Vec<u8>> {
    if head.bytes > MOST {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("a message of {} bytes", head.bytes),
        ));
    }
    let mut body = vec![0; head.bytes as usize];
    from.read_exact(&mut body)?;
    Ok(body)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_head_reads_back_as_it_was_written() {
        for code in 1..=31 {
            let head = Head {
                kind: Kind::of(code).expect("a kind"),
                cpu: 7,
                how: 2,
                bytes: 9,
                at: 1 << 40 | 3,
                more: u64::MAX - 1,
            };
            assert_eq!(Head::decode(&head.encode()).expect("a head"), head);
        }
        assert!(Kind::of(0).is_none() && Kind::of(32).is_none());
    }

    #[test]
    fn what_is_about_one_page_is_told_from_the_rest() {
        for kind in [Kind::Want, Kind::Give, Kind::Old, Kind::Changed, Kind::Kept] {
            assert!(kind.is_of_a_page(), "{kind:?}");
        }
        for kind in [Kind::Account, Kind::Lot, Kind::Io, Kind::Beat] {
            assert!(!kind.is_of_a_page(), "{kind:?}");
        }
    }

    #[test]
    fn a_body_larger_than_any_is_refused_before_it_is_read() {
        let head = Head {
            bytes: MOST + 1,
            ..Head::new(Kind::Give)
        };
        let why = body(&mut [].as_slice(), &head).expect_err("too large");
        assert_eq!(why.kind(), io::ErrorKind::InvalidData);
    }

    #[test]
    fn halves_of_two_builds_do_not_begin() {
        for kind in [Kind::Machine, Kind::Welcome] {
            assert!(Head::first(kind).is_understood().is_ok());
            // A build from before there was a number says none.
            let before = Head::new(kind).is_understood();
            let why = before.expect_err("another language").to_string();
            assert!(why.contains("another build"), "{why}");
        }
    }
}
