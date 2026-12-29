//! A memory in two halves: a page the other half has is asked for and waited for, what comes is what is read, and
//! nothing that waits keeps a processor from what would bring its page. The other half is a thread of the test.

use std::io;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use virtax_host_module::{Came, Holds, Lent, Memory, PAGE, PageBuffer};

use crate::common::{PAGES, base_page, mapped, open, removed, tid};
use crate::mapping::Address;

const AN_AGE: Duration = Duration::from_secs(20);

fn sent(memory: &Memory, page: u64, how: Holds) {
    let mut bytes = Box::new(PageBuffer([0; PAGE as usize]));
    bytes.0.copy_from_slice(&base_page(page));
    memory
        .come(page, how, &Came::Bytes(&bytes))
        .expect("a page that is not here may come");
}

/// The other half has the page again: the next touch asks for it.
fn fetched(memory: &Memory, page: u64) -> Lent {
    let mut into = Box::new(PageBuffer([0; PAGE as usize]));
    memory
        .lend(page, Holds::Sole, false, &mut into)
        .expect("a page of the memory may be lent")
}

/// What the faults ask for, `after` it was asked, until `over`: how many pages it sent.
fn answers(memory: &Memory, after: Duration, over: &AtomicBool) -> u64 {
    let mut asked = [0u64; 32];
    let mut answered = 0;
    while !over.load(Ordering::Relaxed) {
        let Ok(count) = memory.wants(&mut asked, Duration::from_millis(20), Duration::ZERO) else {
            continue;
        };
        if count > 0 {
            std::thread::sleep(after);
        }
        for want in &asked[..count] {
            sent(memory, want >> 1, Holds::Sole);
            answered += 1;
        }
    }
    answered
}

/// The one page asked for, and whether it is to be written.
fn asked(memory: &Memory) -> (u64, bool) {
    let mut asked = [0u64; 2];
    let since = Instant::now();
    loop {
        let count = memory
            .wants(&mut asked, Duration::from_millis(100), Duration::ZERO)
            .expect("the test machine can do this");
        assert!(count < 2, "one page at a time is touched");
        if count == 1 {
            return (asked[0] >> 1, asked[0] & 1 == 1);
        }
        assert!(since.elapsed() < AN_AGE, "nothing was asked for");
    }
}

/// Has the kernel write zeros to the page for this thread, as it writes the time stolen of a processor for KVM.
fn written_by_the_kernel(address: &Address, page: u64) -> io::Result<()> {
    let zero = std::fs::File::open("/dev/zero")?;
    loop {
        // SAFETY: the page lies inside a live mapping, and nothing else of the test looks at it meanwhile.
        let read = unsafe {
            libc::read(
                std::os::fd::AsRawFd::as_raw_fd(&zero),
                address.at(page).cast(),
                PAGE as usize,
            )
        };
        if read == PAGE as isize {
            return Ok(());
        }
        let error = io::Error::last_os_error();
        if read < 0 && error.kind() != io::ErrorKind::Interrupted {
            return Err(error);
        }
    }
}

static SIGNALS: AtomicUsize = AtomicUsize::new(0);

extern "C" fn counted(_: libc::c_int) {
    SIGNALS.fetch_add(1, Ordering::Relaxed);
}

/// A signal that interrupts what a thread waits for, as the vmm calls its processors' threads out.
fn a_signal() -> libc::c_int {
    let signal = libc::SIGUSR1;
    // SAFETY: the handler only counts, and the struct is whole.
    unsafe {
        let mut action: libc::sigaction = std::mem::zeroed();
        action.sa_sigaction = counted as *const () as usize;
        assert_eq!(libc::sigaction(signal, &action, std::ptr::null_mut()), 0);
    }
    signal
}

fn told(thread: libc::pid_t, signal: libc::c_int) {
    // SAFETY: a signal the test handles, to a thread of its own process or to none.
    unsafe { libc::syscall(libc::SYS_tgkill, libc::getpid(), thread, signal) };
}

#[test]
#[ignore = "needs the host module"]
fn a_page_of_the_other_half_is_waited_for_and_asked_for_once() {
    let control = open().expect("the test machine can do this");
    let (region, mapping) = mapped(&control, PAGES, &[], "parted-waited");
    let memory = &mapping.memory;
    memory.part(false).expect("a memory may be parted");
    let over = AtomicBool::new(false);
    let came = std::thread::scope(|scope| {
        let other = scope.spawn(|| answers(memory, Duration::ZERO, &over));
        let began = Instant::now();
        for page in 0..PAGES {
            assert_eq!(mapping.page(page), base_page(page), "page {page}");
        }
        let took = began.elapsed();
        assert!(
            took < Duration::from_millis(20) * PAGES as u32,
            "{PAGES} pages in {took:?}: who waits is told that a page came, and need not look for it"
        );
        over.store(true, Ordering::Relaxed);
        other.join().expect("the other half ends")
    });
    assert_eq!(came, PAGES);
    memory.join().expect("a parted memory may be joined");
    removed(&control, vec![(region, mapping)]);
}

/// What a page given up holds stays here, out of reach, and is what the other half said last once that one is lost.
#[test]
#[ignore = "needs the host module"]
fn a_page_given_up_is_kept_as_the_other_half_has_it() {
    let control = open().expect("the test machine can do this");
    let (region, mapping) = mapped(&control, PAGES, &[], "parted-kept");
    let memory = &mapping.memory;
    let page = mapping.address();
    memory.part_and_keep().expect("a memory may be parted");
    page.write(1, 7);
    page.write(2, 8);
    for given in [1, 2] {
        assert_eq!(fetched(memory, given), Lent::Bytes);
        assert_eq!(fetched(memory, given), Lent::NotHere);
    }
    let mut bytes = Box::new(PageBuffer([0; PAGE as usize]));
    bytes.0.fill(5);
    memory
        .keep(2, &Came::Bytes(&bytes))
        .expect("what a page holds elsewhere may be kept");
    assert!(
        memory.keep(3, &Came::Bytes(&bytes)).is_err(),
        "a page that is here is this half's to write"
    );
    std::thread::scope(|scope| {
        let reads = scope.spawn(|| (page.read(1), page.read(2)).1);
        for lost in [1, 2] {
            assert_eq!(asked(memory), (lost, false), "it is out of reach");
            memory
                .come(lost, Holds::Sole, &Came::AsItIs)
                .expect("a page may be this half's again");
        }
        assert_eq!(reads.join().expect("the reads end"), 5);
    });
    page.write(2, 9);
    assert!(
        mapping.page(1).contains(&7),
        "as it was when it was given up"
    );
    assert!(mapping.page(2).contains(&9), "it may be written again");
    memory.join().expect("a parted memory may be joined");
    memory.part(true).expect("it may be parted once more");
    assert_eq!(fetched(memory, 1), Lent::Bytes);
    assert!(
        memory.keep(1, &Came::Bytes(&bytes)).is_err(),
        "nothing is kept that was not asked for"
    );
    memory.join().expect("a parted memory may be joined");
    removed(&control, vec![(region, mapping)]);
}

#[test]
#[ignore = "needs the host module"]
fn a_shared_page_is_read_here_and_asked_for_again_to_be_written() {
    let control = open().expect("the test machine can do this");
    let (region, mapping) = mapped(&control, PAGES, &[], "parted-shared");
    let memory = &mapping.memory;
    let page = mapping.address();
    memory.part(false).expect("a memory may be parted");
    std::thread::scope(|scope| {
        let reads = scope.spawn(|| page.read(3));
        assert_eq!(asked(memory), (3, false));
        sent(memory, 3, Holds::Shared);
        assert_eq!(reads.join().expect("the read ends"), base_page(3)[0]);
        let writes = scope.spawn(|| page.write(3, 9));
        assert_eq!(
            asked(memory),
            (3, true),
            "to be written, it must be here alone"
        );
        memory
            .come(3, Holds::Sole, &Came::AsItIs)
            .expect("the right to write a page may come");
        writes.join().expect("the write ends");
    });
    let mut into = Box::new(PageBuffer([0; PAGE as usize]));
    assert_eq!(
        memory
            .lend(3, Holds::Sole, false, &mut into)
            .expect("a page of the memory may be lent"),
        Lent::Bytes
    );
    assert!(into.0.contains(&9), "what was written goes with the page");
    assert_eq!(fetched(memory, 3), Lent::NotHere, "a page is in one place");
    memory.join().expect("a parted memory may be joined");
    removed(&control, vec![(region, mapping)]);
}

#[test]
#[ignore = "needs the host module"]
fn a_program_sees_to_a_signal_while_its_page_is_away() {
    let signal = a_signal();
    let control = open().expect("the test machine can do this");
    let (region, mapping) = mapped(&control, PAGES, &[], "parted-signal");
    let memory = &mapping.memory;
    memory.part(false).expect("a memory may be parted");
    std::thread::scope(|scope| {
        let (says, thread) = std::sync::mpsc::channel();
        let page = mapping.address();
        let reads = scope.spawn(move || {
            says.send(tid()).expect("the test listens");
            page.read(5)
        });
        let thread = thread.recv().expect("the reader says which thread it is");
        assert_eq!(asked(memory), (5, false));
        let (before, since) = (SIGNALS.load(Ordering::Relaxed), Instant::now());
        told(thread, signal);
        while SIGNALS.load(Ordering::Relaxed) == before {
            assert!(since.elapsed() < AN_AGE, "the signal waits for the page");
            std::thread::sleep(Duration::from_millis(1));
        }
        sent(memory, 5, Holds::Sole);
        assert_eq!(reads.join().expect("the read ends"), base_page(5)[0]);
    });
    memory.join().expect("a parted memory may be joined");
    removed(&control, vec![(region, mapping)]);
}

/// More threads than the machine has processors each have the kernel write to a page the other half has, with signals
/// on their way all the time. A wait that a signal ended at once would have the kernel try again for good without
/// giving the processor away: the thread that brings the pages would never run, and nor would anything else.
#[test]
#[ignore = "needs the host module"]
fn what_waits_with_a_signal_pending_leaves_its_processor_to_what_brings_the_page() {
    let signal = a_signal();
    let control = open().expect("the test machine can do this");
    let threads = 2 * std::thread::available_parallelism().map_or(2, usize::from) as u64;
    let (region, mapping) = mapped(&control, threads, &[], "parted-storm");
    let memory = &mapping.memory;
    memory.part(false).expect("a memory may be parted");
    let (over, done) = (AtomicBool::new(false), AtomicBool::new(false));
    let address = &mapping.address();
    std::thread::scope(|scope| {
        let (says, heard) = std::sync::mpsc::channel();
        scope.spawn(|| answers(memory, Duration::from_millis(1), &over));
        let writers: Vec<_> = (0..threads)
            .map(|page| {
                let says = says.clone();
                scope.spawn(move || {
                    says.send(tid()).expect("the test listens");
                    for _ in 0..200 {
                        written_by_the_kernel(address, page).expect("the page comes");
                        assert_ne!(fetched(memory, page), Lent::NotHere);
                    }
                })
            })
            .collect();
        let writing: Vec<_> = heard.iter().take(writers.len()).collect();
        let done = &done;
        scope.spawn(move || {
            while !done.load(Ordering::Relaxed) {
                for thread in &writing {
                    told(*thread, signal);
                }
                std::thread::sleep(Duration::from_micros(100));
            }
        });
        let since = Instant::now();
        for writer in writers {
            writer.join().expect("each writer ends");
        }
        done.store(true, Ordering::Relaxed);
        over.store(true, Ordering::Relaxed);
        assert!(since.elapsed() < AN_AGE, "took {:?}", since.elapsed());
    });
    memory.join().expect("a parted memory may be joined");
    removed(&control, vec![(region, mapping)]);
}

#[test]
#[ignore = "needs the host module"]
fn a_lost_half_ends_every_wait() {
    let control = open().expect("the test machine can do this");
    let (region, mapping) = mapped(&control, PAGES, &[], "parted-lost");
    let memory = &mapping.memory;
    let before = virtax_host_module::losses(memory.file());
    memory.part(false).expect("a memory may be parted");
    std::thread::scope(|scope| {
        let address = mapping.address();
        let kernel = scope.spawn(move || written_by_the_kernel(&address, 7));
        assert_eq!(asked(memory), (7, true));
        memory.lose().expect("a parted memory may lose a half");
        let refused = kernel
            .join()
            .expect("the write ends")
            .expect_err("the kernel is told that there is no such page");
        assert_eq!(refused.raw_os_error(), Some(libc::EFAULT));
    });
    assert_eq!(
        virtax_host_module::losses(memory.file()),
        before + 1,
        "whoever reads the memory for others learns that it lost pages"
    );
    memory.join().expect("a parted memory may be joined");
    removed(&control, vec![(region, mapping)]);
}

/// The vmm is gone and one of KVM's own threads waits for a page still, which no signal ends: nobody would ever bring
/// it, and the vmm's last thread waits for that one.
#[test]
#[ignore = "needs the host module"]
fn a_wait_ends_when_nobody_asks_what_is_wanted_any_more() {
    let control = open().expect("the test machine can do this");
    let (region, mapping) = mapped(&control, PAGES, &[], "parted-unasked");
    let memory = &mapping.memory;
    memory.part(false).expect("a memory may be parted");
    let (address, since) = (mapping.address(), Instant::now());
    let refused = written_by_the_kernel(&address, 9).expect_err("nobody brings the page");
    assert_eq!(refused.raw_os_error(), Some(libc::EFAULT));
    let took = since.elapsed();
    assert!(
        took > Duration::from_secs(9) && took < AN_AGE,
        "took {took:?}"
    );
    memory.join().expect("a parted memory may be joined");
    removed(&control, vec![(region, mapping)]);
}
