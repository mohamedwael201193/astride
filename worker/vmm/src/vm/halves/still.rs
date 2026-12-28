//! Holds the processors of this half out of the machine for a moment.
//!
//! A page that is given up is taken from every processor of this half, and KVM
//! interrupts each one that is in the machine for it. For one page that is as
//! it should be. But a tick of the processors away needs dozens at once, and
//! dozens of interrupts for each processor, one after another, are what this
//! half would spend its time on. So for many at once the processors are called
//! out first, one time: the pages go while none is in the machine, KVM has
//! nobody to interrupt, and each forgets what it knew of the memory as it goes
//! back in.
//!
//! No page is right or wrong by this. One that is still in the machine when a
//! page goes is interrupted by KVM as ever, so nothing here has to wait for
//! one that takes its time: it may be waiting for a page itself.

use std::sync::atomic::AtomicU32;

use super::*;

/// From how many pages at once on it is worth it.
pub(super) const MANY: usize = 3;
/// How long is waited for them to come out.
const OUT_WITHIN: Duration = Duration::from_micros(80);
/// And how long of that without sleep.
const LOOKS_ONLY: Duration = Duration::from_micros(15);
/// How long one looks for the way to be free again before it sleeps.
const LOOKS_FOR: Duration = Duration::from_micros(40);
/// How long it sleeps at the most.
const SLEEPS_FOR: Duration = Duration::from_millis(2);

/// How many hold them out: a page may go on either of two threads.
#[derive(Default)]
pub(super) struct Still(AtomicU32);

impl Still {
    /// Says that a processor is `inside` the machine, or as good as, once none
    /// is held out. Whoever holds them out counts first and looks who is
    /// inside after, and here it is the other way round: so one of the two
    /// sees the other.
    /// `meanwhile` is what it does while it is held out, again and again.
    fn enter(&self, inside: &AtomicBool, meanwhile: impl Fn()) {
        let mut since = None;
        loop {
            inside.store(true, Ordering::SeqCst);
            let held = self.0.load(Ordering::SeqCst);
            if held == 0 {
                return;
            }
            inside.store(false, Ordering::SeqCst);
            meanwhile();
            if since.get_or_insert_with(Instant::now).elapsed() < LOOKS_FOR {
                std::hint::spin_loop();
            } else {
                self.wait(held);
            }
        }
    }

    pub(super) fn hold(&self) -> Held<'_> {
        self.0.fetch_add(1, Ordering::SeqCst);
        Held(self)
    }

    /// Waits while they are held out, which `now` says how many do.
    fn wait(&self, now: u32) {
        let time = libc::timespec {
            tv_sec: 0,
            tv_nsec: i64::from(SLEEPS_FOR.subsec_nanos()),
        };
        // SAFETY: the word and the time live through the call, which reads them alone.
        unsafe {
            libc::syscall(
                libc::SYS_futex,
                self.0.as_ptr(),
                libc::FUTEX_WAIT | libc::FUTEX_PRIVATE_FLAG,
                now,
                &raw const time,
            )
        };
    }

    fn wake(&self) {
        // SAFETY: the call takes the word's address alone.
        unsafe {
            libc::syscall(
                libc::SYS_futex,
                self.0.as_ptr(),
                libc::FUTEX_WAKE | libc::FUTEX_PRIVATE_FLAG,
                i32::MAX,
            )
        };
    }
}

/// Until it is dropped, no processor of this half goes into the machine.
pub(super) struct Held<'a>(&'a Still);

impl Drop for Held<'_> {
    fn drop(&mut self) {
        if self.0.0.fetch_sub(1, Ordering::SeqCst) == 1 {
            self.0.wake();
        }
    }
}

impl Half {
    /// On the thread of a processor, right before it goes into the machine.
    pub fn goes_in(&self, id: usize, vcpu: &VcpuFd) {
        if let Ok(seat) = self.seat(id) {
            self.still
                .enter(&seat.inside, || self.says_what_it_is_at(id, vcpu));
        }
    }

    pub fn comes_out(&self, id: usize) {
        if let Ok(seat) = self.seat(id) {
            seat.inside.store(false, Ordering::SeqCst);
        }
    }

    /// Whether they are held out now: none looks at a page meanwhile.
    pub(super) fn is_still(&self) -> bool {
        self.still.0.load(Ordering::SeqCst) != 0
    }

    /// Calls the processors of this half out of the machine and keeps them
    /// out.
    pub(super) fn hold_still(&self) -> Held<'_> {
        let held = self.still.hold();
        let called: Vec<&Seat> = self
            .seats
            .iter()
            .flatten()
            .filter(|seat| seat.inside.load(Ordering::SeqCst) && !seat.clock.is_halted())
            .collect();
        for seat in &called {
            seat.nudge();
        }
        let since = Instant::now();
        while called.iter().any(|seat| seat.inside.load(Ordering::SeqCst)) {
            match since.elapsed() {
                looked if looked >= OUT_WITHIN => break,
                looked if looked < LOOKS_ONLY => std::hint::spin_loop(),
                // One may wait for the very processor this thread is on.
                _ => std::thread::sleep(Duration::from_micros(5)),
            }
        }
        held
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_that_waits_goes_on_once_the_last_that_held_it_lets_go() {
        let (still, inside) = (Still::default(), AtomicBool::new(false));
        let (one, other) = (still.hold(), still.hold());
        std::thread::scope(|threads| {
            let waits = threads.spawn(|| still.enter(&inside, || ()));
            drop(one);
            std::thread::sleep(Duration::from_millis(10));
            assert!(!waits.is_finished(), "it is held still");
            drop(other);
            waits.join().expect("it goes on");
        });
        assert!(inside.load(Ordering::SeqCst));
    }

    #[test]
    fn none_is_inside_while_they_are_held_out() {
        const HELD: usize = 20_000;
        let (still, over) = (Still::default(), AtomicBool::new(false));
        let inside: [AtomicBool; 3] = Default::default();
        // Whether pages are on the move, and whether one inside saw it.
        let (moves, seen) = (AtomicBool::new(false), AtomicBool::new(false));
        std::thread::scope(|threads| {
            for inside in &inside {
                threads.spawn(|| {
                    while !over.load(Ordering::Relaxed) {
                        still.enter(inside, || ());
                        seen.fetch_or(moves.load(Ordering::SeqCst), Ordering::Relaxed);
                        inside.store(false, Ordering::SeqCst);
                    }
                });
            }
            for _ in 0..HELD {
                let held = still.hold();
                while inside.iter().any(|inside| inside.load(Ordering::SeqCst)) {
                    std::hint::spin_loop();
                }
                moves.store(true, Ordering::SeqCst);
                std::hint::spin_loop();
                moves.store(false, Ordering::SeqCst);
                drop(held);
            }
            over.store(true, Ordering::Relaxed);
        });
        assert!(!seen.into_inner(), "one went in meanwhile");
    }
}
