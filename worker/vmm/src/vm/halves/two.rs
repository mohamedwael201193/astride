//! All halves in one process, with one far half and with several, on the host
//! module's real pages: what [`super::pages`] shows of the rules for a page or two, seen of
//! the program that runs them. Threads are the processors here, as many on
//! each side, and what they write is counted outside of the memory.

use std::sync::Barrier;
use std::sync::atomic::fence;

use super::far::Held;
use super::twins::{ENTRIES, Map, Stretch};
use super::*;
use vm_memory::mmap::MmapRegion;

/// The one table of the machine's kernel, which the last entry of every top of
/// an address space names.
const TABLE: usize = 1;
/// A page with the lock of the table, and one that says what the table has.
const LOCK: usize = 2;
const SHADOW: usize = 3;
/// The pages all of them write.
const DATA: usize = 4;
const ON_EACH_SIDE: usize = 3;
const FOR: Duration = Duration::from_secs(4);

struct Whose {
    half: Arc<Half>,
    region: MmapRegion,
    /// The memory is there as long as this is held, and goes once nothing maps it.
    _held: Held,
}

impl Whose {
    fn words(&self, page: usize) -> &[AtomicU64; ENTRIES] {
        assert!((page + 1) * wire::PAGE <= self.region.size());
        // SAFETY: the page is inside the mapping, which lives as long as this, and its words are only ever read and written atomically.
        unsafe { &*self.region.as_ptr().add(page * wire::PAGE).cast() }
    }
}

/// What two halves speak on, and the line for asks: home's ends and the far one's.
fn both_lines() -> (
    (sealed::Sealed, sealed::Sealed),
    (sealed::Sealed, sealed::Sealed),
) {
    let ((home, far), (asked, asks)) = (sealed::pair(), sealed::pair());
    ((home, asked), (far, asks))
}

/// A memory of `pages` pages at home, all of it at first, and in so many far
/// halves.
fn halves(pages: usize, far: usize) -> Vec<Whose> {
    housed(pages, far, None)
}

/// As [`halves`]: with `others` each half has a part of the memory of its own,
/// all as large, and room for so many pages of the rest.
fn housed(pages: usize, far: usize, others: Option<usize>) -> Vec<Whose> {
    housed_so(pages, far, others, false)
}

/// As [`housed`]: with `kept` home has all that is elsewhere, and its disk for what it has
/// no room for.
fn housed_so(pages: usize, far: usize, others: Option<usize>, kept: bool) -> Vec<Whose> {
    let part = (pages / (far + 1)) as u64;
    let own = |at: usize| match at == far {
        true => part * at as u64..pages as u64,
        false => part * at as u64..part * (at as u64 + 1),
    };
    let (homes, fars): (Vec<_>, Vec<_>) = (0..far).map(|_| both_lines()).unzip();
    std::iter::once((Side::Home, homes))
        .chain(fars.into_iter().map(|line| (Side::Far, vec![line])))
        .enumerate()
        .map(|(at, (side, lines))| {
            let rooms = others.map(|others| rooms::Rooms {
                own: own(at),
                theirs: match side {
                    Side::Home => (1..=far).map(own).collect(),
                    Side::Far => Vec::new(),
                },
                others,
                whole: false,
                kept,
            });
            half(side, lines, pages, rooms)
        })
        .collect()
}

fn half(
    side: Side,
    lines: Vec<(sealed::Sealed, sealed::Sealed)>,
    pages: usize,
    rooms: Option<rooms::Rooms>,
) -> Whose {
    let held = Held::make((pages * wire::PAGE) as u64).expect("a memory in the host module");
    half_in(held, side, lines, pages, rooms)
}

fn half_in(
    held: Held,
    side: Side,
    lines: Vec<(sealed::Sealed, sealed::Sealed)>,
    pages: usize,
    rooms: Option<rooms::Rooms>,
) -> Whose {
    half_with(held, side, lines, pages, rooms, &[])
}

/// As [`half_in`], of a machine with these processors.
fn half_with(
    held: Held,
    side: Side,
    lines: Vec<(sealed::Sealed, sealed::Sealed)>,
    pages: usize,
    rooms: Option<rooms::Rooms>,
    present: &[bool],
) -> Whose {
    let size = pages * wire::PAGE;
    let memory = held.memory.clone().expect("a memory");
    if side == Side::Far {
        memory.part(false).expect("parted");
    }
    let file = Arc::new(memory.file().try_clone().expect("its file"));
    let region =
        MmapRegion::from_file(vm_memory::FileOffset::from_arc(file, 0), size).expect("mapped");
    let map = Map(vec![Stretch {
        at: 0,
        size: size as u64,
        offset: 0,
        here: region.as_ptr().expose_provenance(),
    }]);
    let vm = kvm_ioctls::Kvm::new()
        .and_then(|kvm| kvm.create_vm())
        .expect("a VM");
    let mut kernel = [0; ENTRIES / 2];
    kernel[ENTRIES / 2 - 1] = (TABLE as u64) << 12 | 7;
    let table = twins::Table {
        level: 3,
        above: None,
        program: false,
    };
    let mut asked = Vec::new();
    let (ways, heard): (Vec<_>, Vec<_>) = lines
        .into_iter()
        .map(|(line, asks)| {
            watch(line.stream()).expect("watched");
            watch(asks.stream()).expect("watched");
            let stream = line.stream().try_clone().expect("its other end");
            let (seals, heard) = line.parts();
            let mut way = Way::new(stream, seals);
            let stream = asks.stream().try_clone().expect("its other end");
            let (seals, asks) = asks.parts();
            match side {
                Side::Home => asked.push(asks),
                Side::Far => way.asks = Some(talk::Asks::new(stream, seals)),
            }
            (way, heard)
        })
        .unzip();
    let is_kept = rooms.as_ref().is_none_or(|rooms| rooms.kept);
    let has_disk = |rooms: &rooms::Rooms| side == Side::Home && rooms.kept && !rooms.whole;
    let disk = rooms.as_ref().filter(|rooms| has_disk(rooms)).map(|_| {
        let keep = disk::putting::KEEP.load(Ordering::Acquire);
        disk::Disk::new(keep).expect("the host module")
    });
    let begun = Begun {
        side,
        vm: Arc::new(vm),
        memory: memory.clone(),
        present,
        ways,
        twins: twins::Twins::new(
            map.clone(),
            Some(twins::Tops {
                levels: 4,
                kernel,
                second: None,
            }),
            [(TABLE as u64, table)],
            heard.len(),
        ),
        map,
        mapped: Box::new(()),
        time_offset: 0,
        rooms,
        disk,
        is_larger: false,
    };
    let fallen = Box::new(move |why: &str| eprintln!("{side:?} fell: {why}"));
    let half = Arc::new(Half::new(begun, fallen).expect("a half"));
    let made = Whose {
        half,
        _held: held,
        region,
    };
    if side == Side::Home {
        match is_kept {
            true => memory.part_and_keep(),
            false => memory.part(true),
        }
        .expect("parted");
    }
    made.half.start(heard, asked).expect("begun");
    made
}

/// Ends the tests if one waits for ever: a page that never comes holds up
/// threads that nothing can call back.
struct InTime(Arc<AtomicBool>);

impl InTime {
    fn new() -> Self {
        let over = Arc::new(AtomicBool::new(false));
        let seen = Arc::clone(&over);
        std::thread::spawn(move || {
            let until = Instant::now() + 10 * FOR;
            while !seen.load(Ordering::Relaxed) {
                if Instant::now() > until {
                    eprintln!("a thread waits for ever");
                    std::process::abort();
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        });
        Self(over)
    }
}

impl Drop for InTime {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

/// Has all of the memory be at home again, and every half end.
fn ends(sides: &[Whose]) {
    sides[0].half.gather().expect("whole again");
    let since = Instant::now();
    while sides
        .iter()
        .any(|side| !side.half.is_over() || Arc::strong_count(&side.half) > 1)
    {
        assert!(since.elapsed() < PATIENCE, "the halves do not end");
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(sides.iter().all(|side| side.half.fallen().is_none()));
    for side in sides {
        let crossed = side.half.line.lock().twins.crossed;
        assert_eq!(crossed, 0, "two changed one entry");
    }
}

struct Dice(u64);

impl Dice {
    fn roll(&mut self, sides: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) as usize % sides
    }
}

/// Of a machine's processors, wherever each is, every addition to a word all
/// have in common counts, none reads an older value than it did before, and a
/// table changed under a lock is found as whoever had the lock before left it.
#[test]
#[ignore = "needs /dev/kvm and the host module"]
fn what_threads_of_all_halves_do_to_one_memory_is_all_there() {
    [1, 2, 3].into_iter().for_each(all_is_there);
}

fn all_is_there(far: usize) {
    const PAGES: usize = 40;
    const WORDS: usize = 4;
    let _in_time = InTime::new();
    let sides = halves(DATA + PAGES, far);
    let added: Vec<[AtomicU64; WORDS]> = std::iter::repeat_with(Default::default)
        .take(PAGES)
        .collect();
    let (changes, until) = (AtomicU64::new(0), Instant::now() + FOR);
    std::thread::scope(|threads| {
        for (id, side) in (0..ON_EACH_SIDE).flat_map(|_| &sides).enumerate() {
            let (added, changes) = (&added, &changes);
            threads.spawn(move || {
                let mut dice = Dice(id as u64 + 1);
                let mut seen = [[0; WORDS]; PAGES];
                while Instant::now() < until {
                    let (page, word) = (dice.roll(PAGES), dice.roll(WORDS));
                    let at = &side.words(DATA + page)[word * 100];
                    let found = match dice.roll(10) {
                        0 => {
                            changes_the_table(side, &mut dice);
                            changes.fetch_add(1, Ordering::Relaxed);
                            continue;
                        }
                        1..4 => at.load(Ordering::SeqCst),
                        _ => {
                            added[page][word].fetch_add(1, Ordering::Relaxed);
                            at.fetch_add(1, Ordering::SeqCst) + 1
                        }
                    };
                    assert!(
                        found >= seen[page][word],
                        "{found} after {}",
                        seen[page][word]
                    );
                    seen[page][word] = found;
                }
            });
        }
    });
    let twins = sides[0].half.counts.twins.load(Ordering::Relaxed);
    ends(&sides);
    let home = &sides[0];
    let mut all = 0;
    for (page, added) in added.iter().enumerate() {
        for (word, added) in added.iter().enumerate() {
            let added = added.load(Ordering::Relaxed);
            assert_eq!(
                home.words(DATA + page)[word * 100].load(Ordering::SeqCst),
                added,
                "of page {page}"
            );
            all += added;
        }
    }
    for at in 0..TURNS {
        assert_eq!(
            home.words(TABLE)[at].load(Ordering::SeqCst),
            home.words(SHADOW)[at].load(Ordering::SeqCst)
        );
    }
    let count = |of: &AtomicU64| of.load(Ordering::Relaxed);
    println!(
        "{far} far: {all} additions, {} changes of a table, twin {twins} times; home asked for {} pages and gave {}",
        count(&changes),
        count(&home.half.counts.asked),
        count(&home.half.counts.lent)
    );
    assert!(twins > 0, "the table was no twin: nothing is shown of it");
}

/// A memory of which each half has room for its own part and a quarter more:
/// every addition is there all the same, wherever it was made, and at no time
/// has a half more than that.
#[test]
#[ignore = "needs /dev/kvm and the host module"]
fn a_memory_larger_than_any_half_has_room_for_is_all_there() {
    for far in [1, 3] {
        is_there_with_little_room(far);
    }
}

fn is_there_with_little_room(far: usize) {
    const PART: usize = 1024;
    /// More than is listed may be on its way at any time, and tables.
    const BESIDE: u64 = 300;
    let pages = PART * (far + 1);
    let others = PART / 4;
    let _in_time = InTime::new();
    let sides = housed(pages, far, Some(others));
    let added: Vec<AtomicU64> = std::iter::repeat_with(AtomicU64::default)
        .take(pages)
        .collect();
    let (over, most) = (AtomicBool::new(false), AtomicU64::new(0));
    std::thread::scope(|threads| {
        let works: Vec<_> = (0..2)
            .flat_map(|_| sides.iter().enumerate())
            .enumerate()
            .map(|(id, (at, side))| {
                let added = &added;
                threads.spawn(move || {
                    let mut dice = Dice(id as u64 + 5);
                    let until = Instant::now() + FOR;
                    while Instant::now() < until {
                        // Most of it in its own part, as a kernel has it.
                        let page = match dice.roll(3) {
                            0 => DATA + dice.roll(pages - DATA),
                            _ => at * PART + DATA + dice.roll(PART - DATA),
                        };
                        for _ in 0..8 {
                            side.words(page)[dice.roll(ENTRIES)].fetch_add(1, Ordering::SeqCst);
                        }
                        added[page].fetch_add(8, Ordering::Relaxed);
                    }
                })
            })
            .collect();
        threads.spawn(|| {
            while !over.load(Ordering::Relaxed) {
                for side in &sides {
                    let held = side._held.pages().expect("counted");
                    most.fetch_max(held, Ordering::Relaxed);
                }
                std::thread::sleep(Duration::from_millis(2));
            }
        });
        works
            .into_iter()
            .for_each(|work| work.join().expect("no panic"));
        // Home reads all of it, and has no room for it either.
        let mut all = 0;
        for (page, added) in added.iter().enumerate().skip(DATA) {
            let added = added.load(Ordering::Relaxed);
            let found: u64 = sides[0]
                .words(page)
                .iter()
                .map(|word| word.load(Ordering::SeqCst))
                .sum();
            assert_eq!(found, added, "of page {page}");
            all += added;
        }
        over.store(true, Ordering::Relaxed);
        println!(
            "{far} far: {all} additions in {pages} pages, and no half had more than {} of them at a time; home gave back {}",
            most.load(Ordering::Relaxed),
            sides[0].half.counts.along.load(Ordering::Relaxed),
        );
    });
    let room = (PART + others) as u64;
    let most = most.into_inner();
    assert!(most <= room + BESIDE, "{most} pages where {room} have room");
    assert!(sides.iter().all(|side| side.half.fallen().is_none()));
    assert!(sides[0].half.gather().is_err(), "it has no room for all");
    sides[0].half.stops("the test is over");
    let since = Instant::now();
    while sides
        .iter()
        .any(|side| Arc::strong_count(&side.half) > 1 && since.elapsed() < PATIENCE)
    {
        std::thread::sleep(Duration::from_millis(1));
    }
    afresh();
}

/// A machine with more memory than home has room for, which has the rest on its disk, loses
/// its lenders at moments that nobody chose, while threads of every half write all over it.
/// What the threads of a half wrote that goes on is all there. What was written at one
/// that is lost is there as far as anybody elsewhere had seen it, and it is home's.
#[test]
#[ignore = "needs /dev/kvm and the host module"]
fn what_a_lost_lender_had_is_on_homes_disk() {
    let times = std::env::var("HALVES_TIMES").map_or(4, |times| times.parse().expect("a number"));
    let (mut dice, puts) = (Dice(77), disk::putting::PutsAway::new());
    for time in 0..times {
        for far in [1, 2, 3] {
            let moments: Vec<Duration> = (0..1 + time % far)
                .map(|_| Duration::from_millis(dice.roll(700) as u64))
                .collect();
            loses_with_a_disk(far, &moments, dice.0, &puts);
        }
    }
}

/// The host module has more in memory than home was told that it is to, and its thread sleeps: it
/// puts nothing away before another page comes. Home takes in what a lender says all the same.
/// It waited five seconds for each step once, and the machine all but stood still.
#[test]
#[ignore = "needs /dev/kvm and the host module"]
fn home_does_not_wait_for_a_module_that_sleeps() {
    const PART: usize = 256;
    const TIMES: u64 = 10;
    let _in_time = InTime::new();
    // No bound is ordered here, so the module never has anything to put away.
    let held = virtax_host_module::Control::open()
        .and_then(|control| control.held())
        .expect("the host module");
    // Something is there beside this at any time, if it is no more than the memories made now.
    let keep = held.in_memory.0.saturating_sub(1 << 20).max(1);
    disk::putting::KEEP.store(keep, Ordering::Release);
    let sides = housed_so(2 * PART, 1, Some(PART / 4), true);
    disk::putting::KEEP.store(0, Ordering::Release);
    let (home, far) = (&sides[0], &sides[1]);
    for page in DATA..PART {
        home.words(page)[0].store(1, Ordering::SeqCst);
    }
    let since = Instant::now();
    for time in 1..=TIMES {
        let page = PART + DATA + time as usize;
        far.words(page)[0].store(time, Ordering::SeqCst);
        assert_eq!(home.words(page)[0].load(Ordering::SeqCst), time);
    }
    let took = since.elapsed();
    let waited = home.half.counts.disk_us.load(Ordering::Relaxed);
    println!("{TIMES} pages in {took:?}, home waited {waited} us for its disk");
    assert!(waited > 0, "the module was not behind: nothing is shown");
    assert!(
        took < Duration::from_secs(12),
        "{TIMES} pages took {took:?}"
    );
    assert_eq!(home.half.fallen(), None);
    home.half.stops("the test is over");
    let since = Instant::now();
    while sides.iter().any(|side| Arc::strong_count(&side.half) > 1) && since.elapsed() < PATIENCE {
        std::thread::sleep(Duration::from_millis(1));
    }
    afresh();
}

/// A word says which page it is of, and the how manyth its writer wrote.
fn said_of(page: usize, number: u64) -> u64 {
    (page as u64) << 40 | number
}

/// `moments`: when one more of the `far` lenders is lost, after the one before.
fn loses_with_a_disk(far: usize, moments: &[Duration], seed: u64, puts: &disk::putting::PutsAway) {
    const PART: usize = 6144;
    const NUMBER: u64 = (1 << 40) - 1;
    let (pages, others) = (PART * (far + 1), PART / 4);
    let _in_time = InTime::new();
    puts.keeps_beside(((PART + others) * (far + 1)) as u64);
    let sides = housed_so(pages, far, Some(others), true);
    let home = &sides[0].half;
    home.serve(|_| Vec::new()).expect("devices");
    for side in &sides[1..] {
        let keeper = side._held.keeper(Vec::new()).expect("a keeper");
        assert!(side.half.keeper.set(keeper).is_ok(), "it has none yet");
        side.half.line.lock().is_kept = true;
    }
    let writers = 2 * (far + 1);
    // By writer and page: the last it wrote, or was about to, and the last that was seen of it
    // on another half.
    let none = || -> Vec<AtomicU64> {
        std::iter::repeat_with(AtomicU64::default)
            .take(writers * pages)
            .collect()
    };
    let (wrote, seen) = (none(), none());
    let over = AtomicBool::new(false);
    let mut lost = vec![false; far + 1];
    let (mut took, mut away) = (Vec::new(), Vec::new());
    std::thread::scope(|threads| {
        for id in 0..writers {
            let at = id % (far + 1);
            let (side, wrote, seen, over) = (&sides[at], &wrote, &seen, &over);
            threads.spawn(move || {
                let mut dice = Dice(seed ^ (id as u64 + 1) << 20);
                let mut number = 0;
                // All of its own part first, as a program that fills its memory.
                let fills = at * PART + id / (far + 1)..(at + 1) * PART;
                let mut fills = fills.step_by(2).filter(|page| *page >= DATA);
                while !over.load(Ordering::Relaxed) {
                    let page = match (fills.next(), dice.roll(4)) {
                        (Some(page), _) => page,
                        (None, 0) => DATA + dice.roll(pages - DATA),
                        (None, _) => at * PART + DATA + dice.roll(PART - DATA),
                    };
                    number += 1;
                    wrote[id * pages + page].store(number, Ordering::SeqCst);
                    side.words(page)[id * 16].store(said_of(page, number), Ordering::SeqCst);
                    let (other, page) = (dice.roll(writers), DATA + dice.roll(pages - DATA));
                    if other % (far + 1) == at || dice.roll(8) > 0 {
                        continue;
                    }
                    let found = side.words(page)[other * 16].load(Ordering::SeqCst);
                    if found != 0 {
                        assert_eq!(found >> 40, page as u64, "a word of another page");
                        seen[other * pages + page].fetch_max(found & NUMBER, Ordering::SeqCst);
                    }
                }
            });
        }
        let mut dice = Dice(seed);
        for (nth, moment) in moments.iter().enumerate() {
            std::thread::sleep(*moment);
            let left: Vec<usize> = (1..=far).filter(|at| !lost[*at]).collect();
            let at = left[dice.roll(left.len())];
            away.push(puts.away());
            let since = Instant::now();
            match nth % 2 {
                0 => sides[at].half.stops("it is to be lost"),
                _ => home.line.lock().ways[at - 1].leave(),
            }
            while !home.line.lock().ways[at - 1].is_seen_to && !home.is_over() {
                assert_eq!(home.fallen(), None, "the machine ends");
                assert!(since.elapsed() < PATIENCE, "it does not go on");
                std::thread::sleep(Duration::from_millis(1));
            }
            took.push(since.elapsed());
            lost[at] = true;
        }
        std::thread::sleep(Duration::from_millis(300));
        over.store(true, Ordering::Relaxed);
    });
    let is_right = |when: &str| {
        for (at, wrote) in wrote.iter().enumerate() {
            let (id, page) = (at / pages, at % pages);
            let found = sides[0].words(page)[id * 16].load(Ordering::SeqCst);
            let wrote = wrote.load(Ordering::SeqCst);
            let of = format!("writer {id}, page {page:#x}, {when}");
            if !lost[id % (far + 1)] {
                let wants = if wrote == 0 { 0 } else { said_of(page, wrote) };
                assert_eq!(found, wants, "{of}");
                continue;
            }
            let seen = seen[at].load(Ordering::SeqCst);
            assert!(found == 0 || found >> 40 == page as u64, "{of}: {found:#x}");
            let found = found & NUMBER;
            assert!(
                (seen..=wrote).contains(&found),
                "{of}: {found}, seen {seen} of {wrote}"
            );
        }
    };
    is_right("with the others there");
    assert_eq!(home.fallen(), None, "the machine goes on");
    home.gather().expect("it is brought together");
    assert!(home.is_over());
    is_right("whole at home");
    let count = |of: &AtomicU64| of.load(Ordering::Relaxed);
    println!(
        "{far} far, {pages} pages: lost after {moments:?}, seen to in {took:?}, with {away:?} pages on the disk then and {} at the end; lots waited {} ms for it, {} words were written",
        puts.away(),
        count(&home.counts.disk_us) / 1000,
        wrote.iter().filter(|wrote| count(wrote) > 0).count(),
    );
    let since = Instant::now();
    while (sides.iter()).any(|side| Arc::strong_count(&side.half) > 1) && since.elapsed() < PATIENCE
    {
        std::thread::sleep(Duration::from_millis(1));
    }
    afresh();
}

/// How many entries of the table change.
const TURNS: usize = 8;

/// One entry of the table is changed as the machine's kernel does it: with a
/// lock that is on another page.
fn changes_the_table(side: &Whose, dice: &mut Dice) {
    let lock = &side.words(LOCK)[0];
    while lock
        .compare_exchange(0, 1, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        std::thread::yield_now();
    }
    let at = dice.roll(TURNS);
    let (entry, shadow) = (&side.words(TABLE)[at], &side.words(SHADOW)[at]);
    let was = shadow.load(Ordering::SeqCst);
    assert_eq!(
        entry.load(Ordering::SeqCst),
        was,
        "a table is not as it was left"
    );
    let next = (dice.roll(1 << 20) as u64) << 12 | MAPS;
    entry.store(next, Ordering::SeqCst);
    shadow.store(next, Ordering::SeqCst);
    lock.store(0, Ordering::SeqCst);
}

/// An entry that maps memory itself, and no table below.
const MAPS: u64 = 1 << 7 | 3;

/// What four processors may do to words on different pages, and what none of
/// x86's processors may ever find after it. Each word goes up by one a turn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Shape {
    /// One writes a, then b. Who finds b new finds a new.
    Message,
    /// The same, with a in a page table that both halves write.
    MessageOfATable,
    /// Two write one each, and then read the other's: one of them finds it new.
    Stores,
    /// Two read one each, and then write the other's: not both find it new.
    Loads,
    /// Two write one each, two read both, the one this way and the other that:
    /// they do not see the writes in two orders.
    Independent,
}

const SHAPES: [Shape; 5] = [
    Shape::Message,
    Shape::MessageOfATable,
    Shape::Stores,
    Shape::Loads,
    Shape::Independent,
];

/// Four threads, on as many sides as there are, take the parts of a shape in turn, all at
/// once each time.
#[test]
#[ignore = "needs /dev/kvm and the host module"]
fn processors_of_all_halves_see_each_others_writes_in_an_order_x86_allows() {
    [1, 2, 3].into_iter().for_each(in_order);
}

fn in_order(far: usize) {
    const PAGES: usize = 6;
    let _in_time = InTime::new();
    let sides = halves(DATA + PAGES, far);
    let begins = Barrier::new(4);
    let found: [[AtomicU64; 2]; 4] = Default::default();
    let turns: [AtomicU64; SHAPES.len()] = Default::default();
    let over = AtomicBool::new(false);
    let until = Instant::now() + 2 * FOR;
    std::thread::scope(|threads| {
        for id in 0..4 {
            let (begins, found, turns, over) = (&begins, &found, &turns, &over);
            let side = &sides[id % sides.len()];
            threads.spawn(move || {
                let (mut dice, mut same) = (Dice(id as u64 + 77), Dice(5));
                for turn in 1.. {
                    // All of them roll the same here.
                    let shape = SHAPES[same.roll(SHAPES.len())];
                    let (one, shifted) = (same.roll(PAGES), same.roll(4));
                    let other = (one + 1 + same.roll(PAGES - 1)) % PAGES;
                    let part = (id + shifted) % 4;
                    // Each side has entries of its own: two that change the
                    // same take turns by a lock, as in a machine's kernel.
                    let writers = (4 - shifted) % 4 % (far + 1);
                    let a = match shape {
                        Shape::MessageOfATable => &side.words(TABLE)[one * 4 + writers],
                        _ => &side.words(DATA + one)[7],
                    };
                    let b = &side.words(DATA + other)[7];
                    let new =
                        |word: &AtomicU64| u64::from(word.load(Ordering::SeqCst) >> 12 == turn);
                    let write = |word: &AtomicU64| word.store(turn << 12, Ordering::Release);
                    begins.wait();
                    for _ in 0..dice.roll(4000) {
                        std::hint::spin_loop();
                    }
                    let saw = match (shape, part) {
                        (Shape::Message | Shape::MessageOfATable, 0) => {
                            write(a);
                            write(b);
                            [0, 0]
                        }
                        (Shape::Message | Shape::MessageOfATable, _) => [new(b), new(a)],
                        (Shape::Stores, 0 | 1) => {
                            let (mine, others) = if part == 0 { (a, b) } else { (b, a) };
                            write(mine);
                            fence(Ordering::SeqCst);
                            [new(others), 0]
                        }
                        (Shape::Loads, 0 | 1) => {
                            let (mine, others) = if part == 0 { (a, b) } else { (b, a) };
                            let saw = new(others);
                            write(mine);
                            [saw, 0]
                        }
                        (Shape::Independent, 0) => {
                            write(a);
                            [0, 0]
                        }
                        (Shape::Independent, 1) => {
                            write(b);
                            [0, 0]
                        }
                        (Shape::Independent, 2) => [new(a), new(b)],
                        (Shape::Independent, _) => [new(b), new(a)],
                        (Shape::Stores | Shape::Loads, _) => [0, 0],
                    };
                    for (found, saw) in found[part].iter().zip(saw) {
                        found.store(saw, Ordering::SeqCst);
                    }
                    if begins.wait().is_leader() {
                        let saw =
                            |part: usize, at: usize| found[part][at].load(Ordering::SeqCst) == 1;
                        let forbidden = match shape {
                            Shape::Message | Shape::MessageOfATable => {
                                (1..4).any(|part| saw(part, 0) && !saw(part, 1))
                            }
                            Shape::Stores => !saw(0, 0) && !saw(1, 0),
                            Shape::Loads => saw(0, 0) && saw(1, 0),
                            Shape::Independent => {
                                saw(2, 0) && !saw(2, 1) && saw(3, 0) && !saw(3, 1)
                            }
                        };
                        if forbidden {
                            over.store(true, Ordering::SeqCst);
                            panic!(
                                "turn {turn}: {shape:?} in an order x86 does not allow: {found:?}"
                            );
                        }
                        turns[SHAPES
                            .iter()
                            .position(|known| *known == shape)
                            .expect("a shape")]
                        .fetch_add(1, Ordering::Relaxed);
                        over.store(Instant::now() > until, Ordering::SeqCst);
                    }
                    begins.wait();
                    if over.load(Ordering::SeqCst) {
                        return;
                    }
                }
            });
        }
    });
    let twins = sides[0].half.counts.twins.load(Ordering::Relaxed);
    println!("{far} far, {SHAPES:?}: {turns:?} turns, the table a twin {twins} times");
    assert!(twins > 0, "the table was no twin: nothing is shown of it");
    ends(&sides);
}

/// A lock alone on its page, which is all zeros while the lock is free. A far
/// processor takes it, lets it go, home looks, the far one takes it again, and home
/// looks once more: each time what it saw.
fn a_lock_taken_again(is_kept: bool) -> [u64; 3] {
    let _in_time = InTime::new();
    let sides = halves(DATA + 1, 1);
    // As a half has it that home can go on without.
    sides[1].half.line.lock().is_kept = is_kept;
    let home = &sides[0].words(DATA)[8];
    let far = &sides[1].words(DATA)[8];
    home.store(1, Ordering::SeqCst);
    let was = far.swap(1, Ordering::SeqCst);
    far.store(0, Ordering::SeqCst);
    let free = home.load(Ordering::SeqCst);
    // The page is again as it once came: home has zeros in its place now.
    far.store(1, Ordering::SeqCst);
    let held = home.load(Ordering::SeqCst);
    ends(&sides);
    [was, free, held]
}

#[test]
#[ignore = "needs /dev/kvm and the host module"]
fn a_page_that_was_zeros_in_between_is_told_whole() {
    assert_eq!(
        a_lock_taken_again(false),
        [1, 0, 1],
        "nothing is remembered"
    );
    assert_eq!(a_lock_taken_again(true), [1, 0, 1], "as far halves run");
}

/// A thread of the far half has a processor's state for itself while it waits for a page of
/// home's, as one that ends an instruction does, and a lot is due just then: the page comes
/// all the same, soon, and the lots after it are good.
#[test]
#[ignore = "needs /dev/kvm and the host module"]
fn a_lot_does_not_keep_away_the_page_that_a_processor_waits_for() {
    let _in_time = InTime::new();
    const PAGES: usize = DATA + 8;
    let (home, far) = both_lines();
    let held = Held::make((PAGES * wire::PAGE) as u64).expect("a memory in the host module");
    let sides = [
        half(Side::Home, vec![home], PAGES, None),
        half_with(held, Side::Far, vec![far], PAGES, None, &[false, true]),
    ];
    let far = &sides[1];
    let keeper = far._held.keeper(vec![None, None]).expect("a keeper");
    assert!(far.half.keeper.set(keeper).is_ok());
    let page = DATA + 1;
    sides[0].words(page)[0].store(77, Ordering::SeqCst);
    let (count, had) = (
        || {
            let counts = &far.half.counts;
            let of = |count: &std::sync::atomic::AtomicU64| count.load(Ordering::SeqCst);
            (
                of(&counts.lots),
                of(&counts.bad_lots),
                of(&counts.late_lots),
            )
        },
        std::sync::Barrier::new(2),
    );
    let before = count();
    let took = std::thread::scope(|scope| {
        let waits = scope.spawn(|| {
            let seat = far.half.seats.iter().flatten().next().expect("a processor");
            let _own = lock(&seat.own_state);
            had.wait();
            // A lot is under way by then.
            std::thread::sleep(Duration::from_millis(5));
            let since = Instant::now();
            assert_eq!(far.words(page)[0].load(Ordering::SeqCst), 77);
            since.elapsed()
        });
        had.wait();
        let step = far.half.step(|talk| {
            let way = &mut talk.ways[super::memory::HOME];
            way.shows(Head::new(Kind::Beat), &[]);
            Ok(())
        });
        step.expect("a step");
        waits.join().expect("the page comes")
    });
    assert!(took < Duration::from_millis(30), "the page took {took:?}");
    let since = Instant::now();
    while count().0 == before.0 {
        assert!(since.elapsed() < PATIENCE, "no lot is made any more");
        far.half.keeps_up().expect("a lot");
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(
        count().1,
        before.1,
        "no lot is one that home cannot go on from"
    );
    assert!(count().2 > before.2, "the one that was due was put off");
    ends(&sides);
}

/// One of two lenders is lost while a processor is on its way to the other, and does not
/// get away: it waits for a page of the first, say. The machine goes on without the first
/// at once, and the move is over.
#[test]
#[ignore = "needs /dev/kvm and the host module"]
fn a_lender_is_lost_while_a_processor_goes_to_another() {
    let _in_time = InTime::new();
    const PAGES: usize = DATA + 8;
    let (homes, fars): (Vec<_>, Vec<_>) = (0..2).map(|_| both_lines()).unzip();
    let held = || Held::make((PAGES * wire::PAGE) as u64).expect("a memory in the host module");
    let present = [true, true];
    let mut sides = vec![half_with(held(), Side::Home, homes, PAGES, None, &present)];
    for line in fars {
        sides.push(half_with(
            held(),
            Side::Far,
            vec![line],
            PAGES,
            None,
            &present,
        ));
    }
    let home = &sides[0].half;
    for most in &home.most {
        most.store(1, Ordering::Release);
    }
    let (took, moved) = std::thread::scope(|scope| {
        // No thread runs it, so it never leaves.
        let moves = scope.spawn(|| home.moves(&[need::Move::Send(1)]));
        let since = Instant::now();
        while lock(&home.seat(1).expect("its seat").turn).ask.is_none() {
            assert!(since.elapsed() < PATIENCE, "it is not asked to go");
            std::thread::sleep(Duration::from_millis(1));
        }
        let other = 1 - home.seat(1).expect("its seat").way();
        let since = Instant::now();
        home.line.lock().ways[other].leave();
        while !home.line.lock().ways[other].is_seen_to {
            assert!(home.fallen().is_none(), "the machine ends");
            assert!(since.elapsed() < PATIENCE, "it does not go on");
            std::thread::sleep(Duration::from_millis(1));
        }
        (since.elapsed(), moves.join().expect("no panic"))
    });
    assert!(took < Duration::from_secs(1), "it went on after {took:?}");
    assert!(moved[0].1.is_err(), "the move is given up");
    lock(&home.seat(1).expect("its seat").turn).ask = None;
}

/// A lender whose KVM fails a processor is lost, as one that is killed is, and the machine is
/// not: home hears no end of it, only that nobody is there any more, and soon, though it asks
/// for pages all along. What the lender is at by then is told to nobody.
#[test]
#[ignore = "needs /dev/kvm and the host module"]
fn a_lender_that_cannot_go_on_is_lost_and_the_machine_goes_on() {
    let _in_time = InTime::new();
    let sides = halves(DATA + 1, 1);
    let (home, far) = (&sides[0].half, &sides[1].half);
    let keeper = sides[1]._held.keeper(Vec::new()).expect("a keeper");
    assert!(far.keeper.set(keeper).is_ok(), "it has none yet");
    far.line.lock().is_kept = true;
    let word = &sides[1].words(DATA)[8];
    word.store(1, Ordering::SeqCst);
    assert_eq!(sides[0].words(DATA)[8].load(Ordering::SeqCst), 1);
    let lots = far.counts.lots.load(Ordering::Relaxed);
    far.stops("processor 1 ended at 0x1000: KVM: Cannot allocate memory");
    let since = Instant::now();
    while !home.line.lock().ways[0].is_seen_to && home.fallen().is_none() {
        assert!(since.elapsed() < PATIENCE, "home does not see it");
        sides[0].words(DATA)[9].fetch_add(1, Ordering::SeqCst);
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(home.fallen(), None, "the machine goes on");
    assert!(
        since.elapsed() < Duration::from_secs(1),
        "after {:?}",
        since.elapsed()
    );
    assert_eq!(
        far.counts.lots.load(Ordering::Relaxed),
        lots,
        "none was told"
    );
}

/// A machine that is brought together has all that its lenders told home, and does not ask for
/// it page by page: they are let go, all at once, and home hears no end of it.
#[test]
#[ignore = "needs /dev/kvm and the host module"]
fn lenders_that_are_let_go_leave_all_that_they_told() {
    const PAGES: usize = 64;
    let _in_time = InTime::new();
    let sides = halves(DATA + PAGES, 2);
    let (home, fars) = (&sides[0], &sides[1..]);
    home.half.serve(|_| Vec::new()).expect("devices");
    for far in fars {
        let keeper = far._held.keeper(Vec::new()).expect("a keeper");
        assert!(far.half.keeper.set(keeper).is_ok(), "it has none yet");
        far.half.line.lock().is_kept = true;
    }
    // Each page is written at one lender, and read at home or at the other one: so home has
    // been told of it, and it is then written there once more, which nobody hears of.
    for page in 0..PAGES {
        let (at, other) = (page % 2, 1 - page % 2);
        fars[at].words(DATA + page)[0].store(page as u64 + 1, Ordering::SeqCst);
        let hears = if page % 4 < 2 { home } else { &fars[other] };
        // One that had the page to read has it until it hears of the writing, which nothing in
        // a machine hears of before it does ([`star`]). This thread is in no machine.
        let since = Instant::now();
        while hears.words(DATA + page)[0].load(Ordering::SeqCst) != page as u64 + 1 {
            assert!(since.elapsed() < PATIENCE, "page {page} is not heard of");
            std::thread::sleep(Duration::from_micros(100));
        }
        fars[at].words(DATA + page)[1].store(7, Ordering::SeqCst);
    }
    let asked = home.half.counts.asked.load(Ordering::Relaxed);
    let since = Instant::now();
    home.half.gather().expect("whole again");
    let took = since.elapsed();
    assert!(home.half.is_over() && home.half.fallen().is_none());
    let asks = home.half.counts.asked.load(Ordering::Relaxed) - asked;
    assert_eq!(asks, 0, "a page was asked for by itself");
    assert!(took < Duration::from_secs(1), "it took {took:?}");
    for page in 0..PAGES {
        let word = |at: usize| home.words(DATA + page)[at].load(Ordering::SeqCst);
        assert_eq!(word(0), page as u64 + 1, "of page {page}");
        assert!([0, 7].contains(&word(1)), "of page {page}");
    }
    let since = Instant::now();
    while fars.iter().any(|far| far.half.fallen().is_none()) {
        assert!(since.elapsed() < PATIENCE, "a lender does not see it");
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// A lender is lost while another loss is still seen to, for longer than any move takes: it has
/// its turn after that, and the machine goes on without both.
#[test]
#[ignore = "needs /dev/kvm and the host module"]
fn a_second_loss_waits_for_the_first_however_long_that_takes() {
    let _in_time = InTime::new();
    let sides = halves(DATA + 1, 2);
    let home = &sides[0].half;
    let first = lock(&home.moving);
    home.sees_to_a_loss.store(true, Ordering::Release);
    home.line.lock().ways[1].leave();
    std::thread::sleep(Duration::from_secs(5));
    assert_eq!(home.fallen(), None, "it waits");
    home.sees_to_a_loss.store(false, Ordering::Release);
    drop(first);
    let since = Instant::now();
    while !home.line.lock().ways[1].is_seen_to && home.fallen().is_none() {
        assert!(since.elapsed() < PATIENCE, "it has no turn");
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(home.fallen(), None, "the machine goes on");
}

/// A processor that comes home is taken in by its own thread. A point holds that thread still, and
/// waited for the move: each waited for the other, for the twenty seconds that a move may take.
#[test]
#[ignore = "needs /dev/kvm and the host module"]
fn a_point_does_not_wait_for_a_processor_that_moves() {
    let _in_time = InTime::new();
    let sides = halves(DATA + 1, 1);
    let home = &sides[0].half;
    home.serve(|_| Vec::new()).expect("devices");
    assert_eq!(home.stands(), Ok(()), "nothing is in the way");
    home.goes_on();
    let moves = lock(&home.moving);
    let since = Instant::now();
    assert_eq!(home.stands(), Err(point::MOVES.into()));
    assert!(since.elapsed() < Duration::from_millis(50));
    assert!(!home.is_standing(), "lots go through");
    drop(moves);
    assert_eq!(home.stands(), Ok(()), "once it has moved");
    home.goes_on();
}

/// Whoever waits for what a thread of the vmm does would wait without end if that one were
/// gone and nobody knew.
#[test]
#[ignore = "needs /dev/kvm and the host module"]
fn a_thread_that_panics_ends_its_half() {
    let _in_time = InTime::new();
    let sides = halves(DATA + 1, 1);
    let far = &sides[1].half;
    far.runs("virtax-panics", |_| panic!("on purpose"))
        .expect("a thread");
    let since = Instant::now();
    while far.fallen().is_none() {
        assert!(since.elapsed() < PATIENCE, "nobody knows");
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// An interrupt that was sent to a processor of a lender and is in nothing that this one said
/// comes once more at home, and every processor is told to look for what others want of it.
/// They are said to be on their way here, so that what comes for them is seen to wait.
#[test]
#[ignore = "needs /dev/kvm and the host module"]
fn what_was_sent_to_a_lender_that_is_lost_is_sent_again() {
    let _in_time = InTime::new();
    const PAGES: usize = DATA + 8;
    let (homes, _fars) = both_lines();
    let held = Held::make((PAGES * wire::PAGE) as u64).expect("a memory in the host module");
    let home = half_with(held, Side::Home, vec![homes], PAGES, None, &[true, true]);
    home.half.serve(|_| Vec::new()).expect("devices");
    let turn = |id: usize| lock(&home.half.seat(id).expect("its seat").turn);
    (0..2).for_each(|id| turn(id).arriving = true);
    home.half.line.lock().ways[0].known.sends(1, 77);
    assert!(home.half.contains(0).expect("nothing is in the way"));
    // Calls, a new turn, and the end of a wait for a lock.
    let look = [0xfb, 0xfc, 0xfd, standin::KICK];
    assert_eq!(turn(0).held, look);
    assert_eq!(turn(1).held, [&[77], look.as_slice()].concat());
}

/// A processor of a lender had written to a device, and home had been told of it and had not
/// made it as the lender was lost: it is made, once, and before that processor goes on here.
#[test]
#[ignore = "needs /dev/kvm and the host module"]
fn a_write_to_a_device_that_a_lost_lender_still_had_is_made_once() {
    let _in_time = InTime::new();
    const PAGES: usize = DATA + 8;
    let (homes, _fars) = both_lines();
    let held = Held::make((PAGES * wire::PAGE) as u64).expect("a memory in the host module");
    let home = half_with(held, Side::Home, vec![homes], PAGES, None, &[true, true]);
    let (writes, made) = std::sync::mpsc::channel();
    let device = move |access: &Access| {
        let said = (access.cpu, access.at, access.what.clone());
        writes.send(said).expect("heard");
        Vec::new()
    };
    home.half.serve(device).expect("devices");
    // What this one is told to look for only waits: no KVM runs it.
    lock(&home.half.seat(0).expect("its seat").turn).arriving = true;
    let seat = home.half.seat(1).expect("its seat");
    seat.here.store(false, Ordering::Release);
    let write = proto::HalvesWrite {
        port: true,
        at: 0x3f8,
        what: vec![7],
    };
    let account = proto::HalvesAccount {
        left: vec![proto::HalvesLeft {
            cpu: 1,
            state: Some(saved::Processor::default()),
            writes: vec![write],
            ..Default::default()
        }],
        ..Default::default()
    };
    home.half.line.lock().ways[0].known.hears(account);
    std::thread::scope(|scope| {
        let goes_on = scope.spawn(|| home.half.contains(0));
        // It stands for the thread of that processor, which is told to go on.
        let since = Instant::now();
        while lock(&seat.turn).ask.is_none() {
            assert!(since.elapsed() < PATIENCE, "it is not told to go on");
            std::thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(made.recv_timeout(PATIENCE), Ok((1, 0x3f8, Ok(vec![7]))));
        lock(&seat.turn).ask = None;
        seat.here.store(true, Ordering::Release);
        assert!(
            goes_on
                .join()
                .expect("no panic")
                .expect("nothing is in the way")
        );
    });
    assert!(made.try_recv().is_err(), "it is made once");
}

/// A far half gives home what nothing has written around a page, all of it in one word that
/// names the first page of the stretch. That one it has written itself, home has it at hand
/// as it was told it, and hears what changes in it as before.
#[test]
#[ignore = "needs /dev/kvm and the host module"]
fn a_page_beside_those_that_nothing_wrote_is_still_at_hand() {
    let _in_time = InTime::new();
    const PAGES: usize = 64;
    const FIRST: usize = PAGES / 2;
    let held = Held::make((PAGES * wire::PAGE) as u64).expect("a memory in the host module");
    let sides = parted_with(held, PAGES);
    let far = &sides[1];
    let keeper = far._held.keeper(vec![]).expect("a keeper");
    assert!(far.half.keeper.set(keeper).is_ok());
    is_at_its_house(&sides, FIRST);
    is_at_its_house(&sides, PAGES - 1);
    let tells = || {
        far.half.step(|talk| {
            talk.ways[super::memory::HOME].shows = true;
            Ok(())
        })
    };
    far.words(FIRST)[0].store(7, Ordering::SeqCst);
    tells().expect("it is told whole");
    let gives = |page| {
        far.half
            .step(|talk| far.half.gives_those_around(talk, page))
    };
    gives(FIRST as u64 + 1).expect("those around go");
    let has = far.half.line.lock().pages.has(FIRST as u64 + 1);
    assert_eq!(
        has.expect("a page"),
        pages::Has::Nothing,
        "nothing was given"
    );
    far.words(FIRST)[1].store(8, Ordering::SeqCst);
    tells().expect("its change is told");
    let home = sides[0].words(FIRST);
    assert_eq!([0, 1].map(|at| home[at].load(Ordering::SeqCst)), [7, 8]);
    ends(&sides);
}

/// Two threads of one program on the far half: one in its own code, and one in the
/// kernel, which wrote 300 pages of the program's memory for it.
#[test]
#[ignore = "needs /dev/kvm and the host module"]
fn who_has_the_kernel_write_is_slowed_once_much_waits() {
    use zerocopy::IntoBytes;
    const BUFFER: usize = 300;
    let _in_time = InTime::new();
    let sides = halves(DATA + 4 + BUFFER, 1);
    let far = &sides[1];
    let entry = |level: usize, at: usize, page: usize| {
        far.words(DATA + level)[at].store((page as u64) << 12 | 7, Ordering::SeqCst);
    };
    (0..3).for_each(|level| entry(level, 0, DATA + level + 1));
    (0..BUFFER).for_each(|at| entry(3, at, DATA + 4 + at));
    let pages: Vec<u64> = (0..BUFFER).map(|at| (DATA + 4 + at) as u64).collect();
    let processor = |cpu: u32, ring: u8, top: usize| {
        let mut sregs = kvm_bindings::kvm_sregs::default();
        sregs.cs.dpl = ring;
        sregs.cr3 = (top as u64) << 12;
        proto::HalvesLeft {
            cpu,
            state: Some(saved::Processor {
                sregs: sregs.as_bytes().to_vec(),
                mp_state: kvm_bindings::kvm_mp_state::default().as_bytes().to_vec(),
                ..Default::default()
            }),
            ..Default::default()
        }
    };
    let slowed = |left: &[proto::HalvesLeft], waits: usize| {
        let mut talk = far.half.line.lock();
        talk.ways[super::memory::HOME].has_waiting(waits);
        let found = far.half.writers(&talk, &pages, left).expect("told");
        talk.ways[super::memory::HOME].has_waiting(0);
        found
    };
    let (computes, writes) = (processor(2, 3, DATA), processor(3, 0, DATA));
    // Of another program, whose tables are elsewhere.
    let another = processor(1, 3, DATA + 4);
    const MUCH: usize = 20 << 20;
    let both = [computes, writes.clone()];
    assert_eq!(slowed(&both, 0), [2], "it may hold what others wait for");
    assert_eq!(slowed(&both, MUCH), [2, 3], "it writes on for as long");
    let others = [another.clone(), writes];
    assert_eq!(
        slowed(&others, 0),
        [0; 0],
        "the other program wrote nothing"
    );
    assert_eq!(slowed(&others, MUCH), [3]);
    assert_eq!(slowed(&[another], 0), [1], "nobody else is there");
    ends(&sides);
}

/// Home and one far half of a machine of two nodes whose memory all has room at
/// home, over an older memory that had 7s where zeros were laid since.
fn over_older(pages: usize, at: usize) -> Vec<Whose> {
    let size = (pages * wire::PAGE) as u64;
    let home_held = Held::make_over(size, at as u64, true).expect("a memory in layers");
    parted_with(home_held, pages)
}

fn parted_with(home_held: Held, pages: usize) -> Vec<Whose> {
    let size = (pages * wire::PAGE) as u64;
    let part = pages as u64 / 2;
    let (home, far) = both_lines();
    let rooms = |own, theirs| rooms::Rooms {
        own,
        theirs,
        others: pages,
        whole: true,
        kept: true,
    };
    let far_held = Held::make(size).expect("a memory in the host module");
    vec![
        half_in(
            home_held,
            Side::Home,
            vec![home],
            pages,
            Some(rooms(
                0..part,
                std::iter::once(part..pages as u64).collect(),
            )),
        ),
        half_in(
            far_held,
            Side::Far,
            vec![far],
            pages,
            Some(rooms(part..pages as u64, Vec::new())),
        ),
    ]
}

fn is_at_its_house(sides: &[Whose], page: usize) {
    let since = Instant::now();
    while sides[1]
        .half
        .line
        .lock()
        .pages
        .has(page as u64)
        .expect("a page")
        != pages::Has::Write
    {
        assert!(since.elapsed() < PATIENCE, "it does not go to its house");
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
#[ignore = "needs /dev/kvm and the host module"]
fn zeros_are_zeros_still_after_a_house_and_back() {
    const MANY: usize = 64;
    let _in_time = InTime::new();
    // In home's part, it never goes: what it reads there.
    let sides = over_older(MANY, 8);
    let stays = sides[0].words(8)[0].load(Ordering::SeqCst);
    ends(&sides);
    drop(sides);
    let page = MANY / 2 + 8;
    let sides = over_older(MANY, page);
    is_at_its_house(&sides, page);
    let far = sides[1].words(page)[0].load(Ordering::SeqCst);
    sides[0].half.gather().expect("whole again");
    let back = sides[0].words(page)[0].load(Ordering::SeqCst);
    assert_eq!([stays, far, back], [0, 0, 0], "stayed, far, home again");
}

#[test]
#[ignore = "needs /dev/kvm and the host module"]
fn zeros_are_zeros_still_when_their_house_is_lost() {
    const MANY: usize = 64;
    let _in_time = InTime::new();
    let page = MANY / 2 + 8;
    let sides = over_older(MANY, page);
    is_at_its_house(&sides, page);
    sides[0].half.serve(|_| Vec::new()).expect("devices");
    sides[1].half.line.lock().ways[super::memory::HOME].leave();
    let since = Instant::now();
    while !sides[0].half.is_alone() {
        assert!(since.elapsed() < PATIENCE, "home does not go on");
        std::thread::sleep(Duration::from_millis(1));
    }
    let home = sides[0].words(page)[0].load(Ordering::SeqCst);
    assert_eq!(home, 0, "home, its house lost");
}

/// No zeros were laid by anybody: the machine was parted before, and zeroed a page
/// while that one was away.
#[test]
#[ignore = "needs /dev/kvm and the host module"]
fn zeros_are_zeros_still_when_the_machine_is_parted_again() {
    const MANY: usize = 64;
    let _in_time = InTime::new();
    let page = MANY / 2 + 8;
    let size = (MANY * wire::PAGE) as u64;
    let held = Held::make_over(size, page as u64, false).expect("a memory in layers");
    let mut sides = parted_with(held, MANY);
    is_at_its_house(&sides, page);
    let older = sides[1].words(page)[0].load(Ordering::SeqCst);
    for word in sides[1].words(page) {
        word.store(0, Ordering::SeqCst);
    }
    ends(&sides);
    let first = sides[0].words(page)[0].load(Ordering::SeqCst);
    let Whose {
        half,
        _held: held,
        region,
    } = sides.remove(0);
    drop((half, region, sides));
    let sides = parted_with(held, MANY);
    is_at_its_house(&sides, page);
    let far = sides[1].words(page)[0].load(Ordering::SeqCst);
    sides[0].half.gather().expect("whole again");
    let back = sides[0].words(page)[0].load(Ordering::SeqCst);
    assert_eq!(older, 0x0707_0707_0707_0707, "it came with what was there");
    assert_eq!(
        [first, far, back],
        [0, 0, 0],
        "whole, far again, home again"
    );
}
