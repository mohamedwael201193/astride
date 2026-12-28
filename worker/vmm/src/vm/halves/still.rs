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
/// How long one looks for the way to be free again before it sleeps.
const LOOKS_FOR: Duration = Duration::from_micros(40);
/// How long it sleeps at the most.
const SLEEPS_FOR: Duration = Duration::from_millis(2);

/// How many hold them out: a page may go on either of two threads.
#[derive(Default)]
pub(super) struct Still(AtomicU32);

impl Still {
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
    pub fn goes_in(&self, id: usize) {
        let Ok(seat) = self.seat(id) else { return };
        let mut since = None;
        loop {
            seat.inside.store(true, Ordering::SeqCst);
            let held = self.still.0.load(Ordering::SeqCst);
            if held == 0 {
                return;
            }
            seat.inside.store(false, Ordering::SeqCst);
            if since.get_or_insert_with(Instant::now).elapsed() < LOOKS_FOR {
                std::hint::spin_loop();
            } else {
                self.still.wait(held);
            }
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
        self.still.0.fetch_add(1, Ordering::SeqCst);
        let held = Held(&self.still);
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
        while called.iter().any(|seat| seat.inside.load(Ordering::SeqCst))
            && since.elapsed() < OUT_WITHIN
        {
            std::hint::spin_loop();
        }
        held
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicBool;

    use super::*;

    #[test]
    fn one_that_waits_goes_on_once_the_last_that_held_it_lets_go() {
        let still = Arc::new(Still::default());
        still.0.fetch_add(2, Ordering::SeqCst);
        let (one, other) = (Held(&still), Held(&still));
        let through = Arc::new(AtomicBool::new(false));
        let waits = {
            let (still, through) = (still.clone(), through.clone());
            std::thread::spawn(move || {
                loop {
                    match still.0.load(Ordering::SeqCst) {
                        0 => break,
                        held => still.wait(held),
                    }
                }
                through.store(true, Ordering::SeqCst);
            })
        };
        drop(one);
        std::thread::sleep(Duration::from_millis(10));
        assert!(!through.load(Ordering::SeqCst), "it is held still");
        drop(other);
        waits.join().expect("it goes on");
    }
}
