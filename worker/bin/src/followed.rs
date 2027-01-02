//! Machines of other workers that this one follows, save by save, and has go on if theirs is lost.
//!
//! A machine that is held back (`vx machine keep --hold`) says something to others only once
//! somebody has what it was at then. A point in the pool is that, and takes some tenths of a second.
//! A save is only what changed since the save before: what its processors and devices are
//! at, the pages that were written, and what its disks got. It comes straight from its worker
//! (`work/mirror.rs`), is written to this worker's own disk with one write, and is answered then. So
//! it outlives this worker's memory too: all servers may lose their power at once.
//!
//! Saves are in rows without a gap. A point says at which save of which row it was taken, so the
//! machine is that point with every save after it laid over. If one of these is not there it is
//! not had go on: somebody has heard what would be missing.
//!
//! The journal of a machine is some files that are written once as it begins, over and over after
//! that: so a write moves nothing else of the file system.

use std::collections::{HashMap, VecDeque};
use std::fs::File;
use std::io::{Read as _, Write as _};
use std::os::unix::fs::{FileExt as _, OpenOptionsExt as _};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use anyhow::{Context as _, bail, ensure};
use prost::Message as _;

#[cfg(test)]
mod model;
pub mod rules;

pub use rules::Place;
use rules::Takes;

/// How many files a journal has, and how large each is: more than one save may have.
const FILES: usize = 4;
const FILE: u64 = 96 << 20;
/// What a write to the disk itself is a multiple of.
const BLOCK: usize = 4096;
const MARK: &[u8; 8] = b"vx-saves";
const HEAD: usize = 64;
/// Is there once the machine went on here: no save of it is taken any more.
const CLOSED: &str = "closed";

/// What changed of a machine since the save before it.
#[derive(Clone, PartialEq, prost::Message)]
pub struct Save {
    /// What its vmm says of its processors and devices: these pieces laid over that of the save
    /// before, cut or made longer to `length`. With `is_whole` it is laid over nothing.
    #[prost(message, repeated, tag = "1")]
    pub state: Vec<virtax_storage::Written>,
    #[prost(uint64, tag = "2")]
    pub length: u64,
    #[prost(bool, tag = "3")]
    pub is_whole: bool,
    /// Its memory, by where that lies: what changed of each page, or all of it.
    #[prost(message, repeated, tag = "4")]
    pub pages: Vec<virtax_storage::Written>,
    #[prost(message, repeated, tag = "5")]
    pub disks: Vec<Got>,
}

/// What a disk of it got, in this order, by its name in the machine.
#[derive(Clone, PartialEq, prost::Message)]
pub struct Got {
    #[prost(string, tag = "1")]
    pub name: String,
    #[prost(message, repeated, tag = "2")]
    pub writes: Vec<virtax_storage::Written>,
}

/// All the saves after a point, laid over each other.
#[derive(Debug, Default, PartialEq)]
pub struct Since {
    /// None if there was none.
    pub state: Option<Vec<u8>>,
    /// What is to be laid over its memory, in this order.
    pub pages: Vec<virtax_storage::Written>,
    pub disks: Vec<Got>,
    pub saves: u64,
}

/// What differs between two states, in pieces of sixty-four bytes.
pub fn differs(was: &[u8], now: &[u8]) -> Vec<virtax_storage::Written> {
    const PIECE: usize = 64;
    let mut all: Vec<virtax_storage::Written> = Vec::new();
    for (at, piece) in now.chunks(PIECE).enumerate() {
        let at = at * PIECE;
        if was.get(at..at + piece.len()) == Some(piece) {
            continue;
        }
        let at = at as u64;
        match all.last_mut() {
            Some(last) if last.at + last.data.len() as u64 == at => {
                last.data.extend_from_slice(piece);
            }
            _ => all.push(virtax_storage::Written {
                at,
                data: piece.to_vec(),
                zeros: 0,
            }),
        }
    }
    all
}

impl Save {
    /// The state as it is with this save.
    fn lays(&self, state: &mut Vec<u8>) -> anyhow::Result<()> {
        if self.is_whole {
            state.clear();
        }
        state.resize(usize::try_from(self.length)?, 0);
        for piece in &self.state {
            let at = usize::try_from(piece.at)?;
            state
                .get_mut(at..at.saturating_add(piece.data.len()))
                .context("a piece of the state lies past its end")?
                .copy_from_slice(&piece.data);
        }
        Ok(())
    }
}

/// A buffer that the disk takes as it is.
struct Aligned {
    bytes: Vec<u8>,
    from: usize,
    len: usize,
}

impl Aligned {
    /// With `payload` behind its head, as one write.
    fn record(place: Place, payload: &[u8]) -> Self {
        let len = (HEAD + payload.len()).next_multiple_of(BLOCK);
        let bytes = vec![0u8; len + BLOCK];
        let from = bytes.as_ptr().align_offset(BLOCK);
        let mut this = Self { bytes, from, len };
        let into = this.all();
        into[HEAD..HEAD + payload.len()].copy_from_slice(payload);
        into[..8].copy_from_slice(MARK);
        into[8..16].copy_from_slice(&(payload.len() as u64).to_le_bytes());
        into[16..24].copy_from_slice(&place.epoch.to_le_bytes());
        into[24..32].copy_from_slice(&place.seq.to_le_bytes());
        let sum = crc32c::crc32c_append(crc32c::crc32c(&into[..32]), payload);
        into[32..36].copy_from_slice(&sum.to_le_bytes());
        this
    }

    fn all(&mut self) -> &mut [u8] {
        &mut self.bytes[self.from..self.from + self.len]
    }
}

/// The save at the beginning of `bytes`, if one is whole there, and how long it is there.
fn record(bytes: &[u8]) -> Option<(Place, &[u8], usize)> {
    let head = bytes.get(..HEAD)?;
    let word = |at: usize| Some(u64::from_le_bytes(head.get(at..at + 8)?.try_into().ok()?));
    if head.get(..8)? != MARK {
        return None;
    }
    let length = usize::try_from(word(8)?).ok()?;
    let payload = bytes.get(HEAD..HEAD.checked_add(length)?)?;
    let sum = crc32c::crc32c_append(crc32c::crc32c(&head[..32]), payload);
    if head[32..36] != sum.to_le_bytes() {
        return None;
    }
    let place = Place {
        epoch: word(16)?,
        seq: word(24)?,
    };
    Some((place, payload, (HEAD + length).next_multiple_of(BLOCK)))
}

/// The row of the save that a file of a journal begins with.
fn row(path: &Path) -> Option<u64> {
    let mut head = [0; HEAD];
    File::open(path).ok()?.read_exact(&mut head).ok()?;
    let epoch = head[16..24].try_into().ok()?;
    (head[..8] == *MARK).then(|| u64::from_le_bytes(epoch))
}

#[derive(Debug)]
struct Journal {
    files: Vec<File>,
    /// The first and the last save that each file has, of the row that goes on.
    has: Vec<Option<(u64, u64)>>,
    /// Which file is written to, and from where on.
    now: usize,
    end: u64,
    last: Place,
    /// The state as it is with the last save: a file begins with all of it.
    state: Vec<u8>,
    /// What the files have that may be needed, as it came: whoever goes on waits for nothing to be
    /// read. Without the states, as the last one is there.
    recent: VecDeque<(Place, Save)>,
    dir: PathBuf,
}

impl Journal {
    fn new(dir: PathBuf) -> anyhow::Result<Self> {
        std::fs::create_dir_all(&dir)?;
        let mut files = Vec::new();
        for number in 0..FILES {
            let path = dir.join(format!("saves-{number}"));
            if std::fs::metadata(&path).map_or(0, |found| found.len()) != FILE {
                let mut made = File::create(&path)?;
                let zeros = vec![0u8; 1 << 20];
                for _ in 0..FILE >> 20 {
                    made.write_all(&zeros)?;
                }
                made.sync_all()?;
            }
            let opened = std::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .custom_flags(libc::O_DIRECT | libc::O_DSYNC)
                .open(&path)?;
            files.push(opened);
        }
        File::open(&dir)?.sync_all()?;
        if let Some(parent) = dir.parent() {
            File::open(parent)?.sync_all()?;
        }
        Ok(Self {
            has: vec![None; files.len()],
            files,
            now: 0,
            end: 0,
            last: Place::default(),
            state: Vec::new(),
            recent: VecDeque::new(),
            dir,
        })
    }

    /// Writes the save down, and has it on the disk as this returns. None before `needed` is kept.
    fn takes(&mut self, place: Place, needed: u64, payload: &[u8]) -> anyhow::Result<()> {
        let mut save = Save::decode(payload).context("a save is not read")?;
        let went_on_here = self.dir.join(CLOSED).exists();
        let begins = match rules::takes(self.last, went_on_here, place, save.is_whole) {
            Ok(takes) => takes == Takes::Begins,
            Err(refused) => bail!(
                "no save {place:?} is taken after {:?}: {refused:?}",
                self.last
            ),
        };
        if begins {
            self.has.fill(None);
            self.state.clear();
            self.recent.clear();
        }
        save.lays(&mut self.state)?;
        let length = (HEAD + payload.len()).next_multiple_of(BLOCK) as u64;
        // The other files that have nothing which is needed are free.
        for (number, has) in self.has.iter_mut().enumerate() {
            if number != self.now && has.is_some_and(|(_, last)| last < needed) {
                *has = None;
            }
        }
        let mut whole = None;
        if begins || self.end + length > FILE {
            let free = (0..self.files.len()).find(|number| self.has[*number].is_none());
            self.now = free.context("the journal is full")?;
            self.end = 0;
            let first = Save {
                state: vec![virtax_storage::Written {
                    at: 0,
                    data: self.state.clone(),
                    zeros: 0,
                }],
                length: self.state.len() as u64,
                is_whole: true,
                ..save
            };
            whole = Some(first.encode_to_vec());
            save = first;
        }
        let mut record = Aligned::record(place, whole.as_deref().unwrap_or(payload));
        ensure!(
            self.end + record.len as u64 <= FILE,
            "a save of {} bytes is more than a file of the journal",
            payload.len()
        );
        self.files[self.now].write_all_at(record.all(), self.end)?;
        self.end += record.len as u64;
        let has = self.has[self.now].get_or_insert((place.seq, place.seq));
        has.1 = place.seq;
        self.last = place;
        save.state = Vec::new();
        self.recent.push_back((place, save));
        while (self.recent.front()).is_some_and(|(place, _)| place.seq < needed) {
            self.recent.pop_front();
        }
        Ok(())
    }
}

impl Journal {
    /// What came after `point`, if all of it is at hand: of this row, and without a gap.
    fn since(&mut self, point: Place) -> Option<Since> {
        let (first, _) = self.recent.front()?;
        if point.epoch != self.last.epoch || first.seq > point.seq + 1 || point > self.last {
            return None;
        }
        let mut since = Since::default();
        for (_, save) in self.recent.drain(..).filter(|(place, _)| *place > point) {
            since.saves += 1;
            since.pages.extend(save.pages);
            since.disks.extend(save.disks);
        }
        since.state = (since.saves > 0).then(|| std::mem::take(&mut self.state));
        Some(since)
    }
}

/// The saves of a journal's file, from its beginning to where the row ends.
fn saves(path: &Path) -> anyhow::Result<Vec<(Place, Save)>> {
    let mut bytes = Vec::new();
    File::open(path)?.read_to_end(&mut bytes)?;
    let (mut at, mut all) = (0, Vec::<(Place, Save)>::new());
    while let Some((place, payload, length)) = bytes.get(at..).and_then(record) {
        // What lies behind the last one is of an earlier use of the file.
        let goes_on =
            |(last, _): &(Place, Save)| last.epoch == place.epoch && last.seq + 1 == place.seq;
        if !all.last().is_none_or(goes_on) {
            break;
        }
        all.push((place, Save::decode(payload)?));
        at += length;
    }
    Ok(all)
}

/// The machines that this worker follows, with their journals in `dir`.
#[derive(Debug, Clone)]
pub struct Followed {
    dir: PathBuf,
    journals: Arc<Mutex<HashMap<String, Arc<Mutex<Journal>>>>>,
}

fn lock<T>(what: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    what.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Followed {
    pub fn at(dir: PathBuf) -> Self {
        Self {
            dir,
            journals: Arc::default(),
        }
    }

    fn of(&self, machine: &str) -> anyhow::Result<PathBuf> {
        let is_plain = |one: char| one.is_ascii_alphanumeric() || one == '_' || one == '-';
        ensure!(
            !machine.is_empty() && machine.chars().all(is_plain),
            "{machine:?} is no machine's id"
        );
        Ok(self.dir.join(machine))
    }

    /// Saves of the machine are to come. It takes as long as its journal is written for the first
    /// time. The highest row that it has of the machine from before, or none: the next has to be above
    /// it, also where the home's clock went back.
    pub fn begins(&self, machine: &str) -> anyhow::Result<u64> {
        let dir = self.of(machine)?;
        ensure!(
            !dir.join(CLOSED).exists(),
            "the machine went on here: it is not followed any more"
        );
        let highest = (0..FILES).filter_map(|number| row(&dir.join(format!("saves-{number}"))));
        let highest = highest.max().unwrap_or_default();
        let journal = Journal::new(dir)
            .context("there is no journal for the machine on this worker's disk")?;
        lock(&self.journals).insert(machine.to_owned(), Arc::new(Mutex::new(journal)));
        Ok(highest)
    }

    /// Takes one: it is on the disk once this returns.
    pub fn takes(
        &self,
        machine: &str,
        place: Place,
        needed: u64,
        payload: &[u8],
    ) -> anyhow::Result<()> {
        let journal = lock(&self.journals).get(machine).cloned();
        let journal = journal.context("the machine is not followed here")?;
        let mut journal = lock(&journal);
        let taken = journal.takes(place, needed, payload);
        if taken.is_err() {
            // What is at hand may have part of it: whoever goes on reads what the disk has.
            journal.recent.clear();
        }
        taken
    }

    /// Every save of the machine after `point`, laid over each other: none if it was not followed here.
    /// From now on no more are taken. An error where one is missing.
    pub fn since(&self, machine: &str, point: Option<Place>) -> anyhow::Result<Option<Since>> {
        let dir = self.of(machine)?;
        if !dir.exists() {
            return Ok(None);
        }
        // Whoever writes one just now is through first, and nobody does after.
        let journal = lock(&self.journals).remove(machine);
        let mut held = journal.as_ref().map(|journal| lock(journal));
        File::create(dir.join(CLOSED))?.sync_all()?;
        File::open(&dir)?.sync_all()?;
        if let (Some(journal), Some(point)) = (held.as_deref_mut(), point)
            && let Some(since) = journal.since(point)
        {
            return Ok(Some(since));
        }
        let mut all = Vec::new();
        for number in 0..FILES {
            let path = dir.join(format!("saves-{number}"));
            if path.exists() {
                all.extend(saves(&path)?);
            }
        }
        all.sort_by_key(|(place, _)| *place);
        let places: Vec<Place> = all.iter().map(|(place, _)| *place).collect();
        let first = match rules::after(point, &places) {
            Ok(first) => first,
            Err(why) => bail!("the machine does not go on from {point:?}: {why:?}"),
        };
        let (mut since, mut state) = (Since::default(), Vec::new());
        for (number, (_, save)) in all.into_iter().enumerate() {
            // Each file begins with the whole state, so what comes before the point is laid too.
            save.lays(&mut state)?;
            if number < first {
                continue;
            }
            since.saves += 1;
            since.pages.extend(save.pages);
            since.disks.extend(save.disks);
        }
        since.state = (since.saves > 0).then_some(state);
        Ok(Some(since))
    }

    /// The machines of which there is a journal that nothing was added to for `quiet`.
    pub fn quiet_for(&self, quiet: std::time::Duration) -> Vec<String> {
        let is_quiet = |found: &std::fs::DirEntry| {
            let files = std::fs::read_dir(found.path()).into_iter().flatten();
            let mut ages = files.flatten().map(|file| {
                let changed = file.metadata().and_then(|file| file.modified());
                changed.map_or(quiet, |at| at.elapsed().unwrap_or_default())
            });
            ages.all(|age| age >= quiet)
        };
        let found = std::fs::read_dir(&self.dir).into_iter().flatten();
        let quiet = found.flatten().filter(is_quiet);
        quiet
            .map(|found| found.file_name().to_string_lossy().into_owned())
            .collect()
    }

    /// The journals of these machines go, if `is_gone` says that they are gone for good.
    pub fn tidies_up(&self, machines: Vec<String>, is_gone: impl Fn(&str) -> bool) {
        for name in machines {
            if is_gone(&name) {
                lock(&self.journals).remove(&name);
                if let Err(error) = std::fs::remove_dir_all(self.dir.join(&name)) {
                    tracing::warn!(
                        machine = name,
                        "the journal of a machine that is gone stays: {error}"
                    );
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn written(at: u64, data: &[u8]) -> virtax_storage::Written {
        virtax_storage::Written {
            at,
            data: data.to_vec(),
            zeros: 0,
        }
    }

    fn save(state: (&[u8], &[u8]), page: u8, disk: u8) -> Vec<u8> {
        let (was, now) = state;
        Save {
            state: differs(was, now),
            length: now.len() as u64,
            is_whole: was.is_empty(),
            pages: vec![written(u64::from(page) * 4096, &[page; 4096])],
            disks: vec![Got {
                name: "boot".into(),
                writes: vec![written(0, &[disk; 512])],
            }],
        }
        .encode_to_vec()
    }

    const fn at(epoch: u64, seq: u64) -> Place {
        Place { epoch, seq }
    }

    fn followed() -> (tempfile::TempDir, Followed) {
        // Not in memory: that takes no write past its cache on every kernel.
        let dir = tempfile::tempdir_in(".").expect("a directory");
        let followed = Followed::at(dir.path().join("followed"));
        (dir, followed)
    }

    #[test]
    fn what_differs_makes_one_state_of_the_other() {
        let was: Vec<u8> = (0..1000u32).map(|one| one as u8).collect();
        let mut now = was.clone();
        now[70] = 7;
        now[130] = 9;
        now.extend([5; 100]);
        let save = Save {
            state: differs(&was, &now),
            length: now.len() as u64,
            ..Save::default()
        };
        assert!(save.state.iter().map(|one| one.data.len()).sum::<usize>() < 400);
        let mut state = was;
        save.lays(&mut state).expect("laid");
        assert_eq!(state, now);
    }

    #[test]
    fn a_machine_is_its_point_with_every_save_after_it_also_after_a_restart() {
        let (_dir, followed) = followed();
        followed.begins("mch_1").expect("a journal");
        let states: Vec<Vec<u8>> = (0..5u8).map(|one| vec![one; 300]).collect();
        followed
            .takes("mch_1", at(1, 4), 0, &save((&[], &states[0]), 1, 1))
            .expect("the first");
        for seq in 5..8usize {
            let (was, now) = (&states[seq - 5], &states[seq - 4]);
            let payload = save((was, now), seq as u8, seq as u8);
            followed
                .takes("mch_1", at(1, seq as u64), 0, &payload)
                .expect("one");
        }
        let gap = save((&states[3], &states[4]), 9, 9);
        assert!(
            followed.takes("mch_1", at(1, 9), 0, &gap).is_err(),
            "no gap"
        );
        // As after this worker's program, or its server, began again.
        let again = Followed::at(followed.dir.clone());
        let since = again
            .since("mch_1", Some(at(1, 4)))
            .expect("read")
            .expect("some");
        assert_eq!(since.saves, 3);
        assert_eq!(since.state.as_ref(), None.or(Some(&states[3])));
        assert_eq!(
            since.pages.iter().map(|page| page.at).collect::<Vec<_>>(),
            [5 * 4096, 6 * 4096, 7 * 4096]
        );
        assert_eq!(since.disks.last().expect("a disk").writes[0].data[0], 7);
        let late = save((&states[3], &states[4]), 8, 8);
        assert!(
            followed.takes("mch_1", at(1, 8), 0, &late).is_err(),
            "it is closed"
        );
        assert!(again.begins("mch_1").is_err(), "for good");
    }

    #[test]
    fn whoever_begins_again_is_told_the_highest_row_there() {
        let (_dir, followed) = followed();
        assert_eq!(followed.begins("mch_1").expect("a journal"), 0);
        let first = save((&[], &[1; 10]), 1, 1);
        followed
            .takes("mch_1", at(9, 1), 0, &first)
            .expect("the first");
        // Its home began again, and its clock had gone back.
        assert_eq!(followed.begins("mch_1").expect("the same"), 9);
        followed
            .takes("mch_1", at(10, 1), 0, &first)
            .expect("above it");
        let since = followed.since("mch_1", Some(at(10, 0))).expect("read");
        assert_eq!(since.map(|since| since.saves), Some(1));
    }

    #[test]
    fn what_is_at_hand_is_what_the_disk_has() {
        let (_dir, followed) = followed();
        followed.begins("mch_1").expect("a journal");
        let states: Vec<Vec<u8>> = (0..9u8).map(|one| vec![one; 300]).collect();
        for seq in 1..9usize {
            let was: &[u8] = if seq == 1 { &[] } else { &states[seq - 1] };
            let payload = save((was, &states[seq]), seq as u8, seq as u8);
            followed
                .takes("mch_1", at(1, seq as u64), 3, &payload)
                .expect("one");
        }
        let again = Followed::at(followed.dir.clone());
        let read = again.since("mch_1", Some(at(1, 4))).expect("read");
        let at_hand = followed.since("mch_1", Some(at(1, 4))).expect("at hand");
        assert_eq!(read.as_ref().map(|since| since.saves), Some(4));
        assert_eq!(at_hand, read);
    }

    #[test]
    fn a_point_of_before_the_saves_or_with_one_missing_is_refused() {
        let (_dir, followed) = followed();
        followed.begins("mch_1").expect("a journal");
        assert_eq!(followed.since("mch_2", None).expect("read"), None);
        let first = save((&[], &[1; 10]), 1, 1);
        followed
            .takes("mch_1", at(2, 7), 0, &first)
            .expect("the first");
        assert!(
            followed.since("mch_1", Some(at(1, 3))).is_err(),
            "another row"
        );
        assert!(
            followed.since("mch_1", Some(at(2, 5))).is_err(),
            "6 is missing"
        );
        let none = followed
            .since("mch_1", None)
            .expect("read")
            .expect("followed");
        assert_eq!(none.saves, 0, "taken when nobody followed it any more");
        let all = followed
            .since("mch_1", Some(at(2, 7)))
            .expect("read")
            .expect("some");
        assert_eq!((all.saves, all.state), (0, None));
    }

    #[test]
    fn a_journal_goes_round_with_what_is_needed_in_it_and_is_full_without() {
        let (_dir, followed) = followed();
        followed.begins("mch_1").expect("a journal");
        let big = |seq: u64, was: &[u8], now: &[u8]| {
            let mut save = Save {
                state: differs(was, now),
                length: now.len() as u64,
                is_whole: was.is_empty(),
                ..Save::default()
            };
            save.pages = vec![written(seq * 4096, &vec![seq as u8; 27 << 20])];
            save.encode_to_vec()
        };
        // Three to a file: thirty are more than all files have.
        let state = |seq: u64| vec![seq as u8; 500];
        for seq in 1..=30u64 {
            let was = if seq == 1 { Vec::new() } else { state(seq - 1) };
            let payload = big(seq, &was, &state(seq));
            followed
                .takes("mch_1", at(1, seq), seq.saturating_sub(2), &payload)
                .expect("there is room");
        }
        let mut refused = None;
        for seq in 31..=60u64 {
            let payload = big(seq, &state(seq - 1), &state(seq));
            if followed.takes("mch_1", at(1, seq), 28, &payload).is_err() {
                refused = Some(seq);
                break;
            }
        }
        let refused = refused.expect("it is full once nothing goes");
        let since = followed
            .since("mch_1", Some(at(1, 28)))
            .expect("read")
            .expect("some");
        assert_eq!(since.saves, refused - 1 - 28);
        assert_eq!(since.state, Some(state(refused - 1)));
    }
}
