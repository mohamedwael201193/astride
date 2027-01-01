//! What is decided about a machine whose home may die, apart from everything that carries it out.
//!
//! Each of these is a plain function of what it is told. The worker that follows a machine asks
//! them ([`super`]), its home does (`work/mirror.rs`, `work/unseen.rs`), and so does a model that
//! goes through every order in which all of it can happen ([`super::model`]): what is tried there
//! is what runs here.
//!
//! One thing has to hold: nobody has heard anything that the machine which goes on does not know.

use std::time::Duration;

/// Where a save is: in which row, and where in it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Place {
    pub epoch: u64,
    pub seq: u64,
}

/// What a save is for whoever follows the machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Takes {
    /// The first of a row: it has all of the state, and what was there before is for nothing.
    Begins,
    /// The one after the last.
    GoesOn,
}

/// Why a save is not taken. Its home hears no word that it is there then, and lets nothing out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refused {
    /// The machine went on here: its home was only taken for dead, and may live.
    WentOnHere,
    /// One before it is missing.
    NotTheNext,
    /// It begins a row, and has not all of the state.
    NotWhole,
}

/// What to do with the save at `place`, after the `last` that was taken.
pub fn takes(
    last: Place,
    went_on_here: bool,
    place: Place,
    is_whole: bool,
) -> Result<Takes, Refused> {
    if went_on_here {
        return Err(Refused::WentOnHere);
    }
    if place.epoch > last.epoch {
        return match is_whole {
            true => Ok(Takes::Begins),
            false => Err(Refused::NotWhole),
        };
    }
    match place.epoch == last.epoch && place.seq == last.seq + 1 {
        true => Ok(Takes::GoesOn),
        false => Err(Refused::NotTheNext),
    }
}

/// Why a machine does not go on from a point with the saves that are there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotAll {
    /// This one is not there, and a later one is: somebody may have heard what it has.
    Missing(u64),
    /// The row that is there began with a later point than this one.
    AnotherRow,
}

/// Which of the saves `there`, in their order, are laid over the point that was taken at `point`:
/// those from this one on. None where nobody followed the machine as it was taken: what was let
/// out before it was so by a save that is older than the point, and what was let out after it by
/// a point.
pub fn after(point: Option<Place>, there: &[Place]) -> Result<usize, NotAll> {
    let (Some(point), Some(last)) = (point, there.last()) else {
        return Ok(there.len());
    };
    if last.epoch > point.epoch {
        return Err(NotAll::AnotherRow);
    }
    let first = there.partition_point(|place| *place <= point);
    for (place, seq) in there[first..].iter().zip(point.seq + 1..) {
        if place.seq != seq {
            return Err(NotAll::Missing(seq));
        }
    }
    Ok(first)
}

/// Whether what the machine sent before the save at `place` may go, when whoever follows it has
/// said that it has everything up to `said` on its disk.
pub fn is_there(said: Option<Place>, place: Place) -> bool {
    said.is_some_and(|said| said >= place)
}

/// What a point of a machine that is followed is in the row of its saves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Counts {
    /// One more save, for whoever goes on from an earlier point of the row.
    AsASave,
    /// The row begins with it, and with nothing before it.
    AsTheFirst,
}

/// A save may be written over those of the row before. Those are needed as long as no point of this
/// row is `ready`: so nothing goes to the disk there before one is, also where the first failed.
pub fn counts(has_ready: bool) -> Counts {
    match has_ready {
        true => Counts::AsASave,
        false => Counts::AsTheFirst,
    }
}

/// The point that is waited for, as the cluster has it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Point {
    pub ready: bool,
    pub failed: bool,
}

/// What is to be done about a machine whose frames are held back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Next {
    /// The point that is waited for has what came before the mark, and the cluster knows it.
    Goes,
    /// The point will never be one: the mark is the next one's.
    NoPoint,
    Waits,
    /// It is here, and is not to be held back any more.
    Opens,
    /// It is not this worker's any more.
    Leaves,
    /// Nobody takes points of it, as it seems from here.
    NobodyKeepsIt,
}

/// For how long no point was taken of a machine that somebody keeps, at the most.
pub const NO_POINT: Duration = Duration::from_secs(60);

/// `point`: the one that is waited for, if any is, as the cluster has it, if it does. `since`: how
/// long ago the last one was taken.
pub fn next(is_here: bool, is_held: bool, point: Option<Option<Point>>, since: Duration) -> Next {
    match point {
        _ if !is_here => Next::Leaves,
        _ if !is_held => Next::Opens,
        Some(Some(point)) if point.ready => Next::Goes,
        Some(Some(point)) if point.failed => Next::NoPoint,
        Some(None) => Next::NoPoint,
        _ if since > NO_POINT => Next::NobodyKeepsIt,
        _ => Next::Waits,
    }
}
