//! What has come without being waited for is put in the processors' sight at once.
//!
//! A page that comes from another half is in this half's memory then, but nothing maps it
//! for the machine: the first touch of it is a fault, in which the processor leaves the
//! machine and this host finds the page. That costs two microseconds on a server, and
//! fifty on one that is a virtual machine itself. For one page that a processor waits for
//! it is paid already. A program of thirty megabytes that moves over would pay it eight
//! thousand times, and again when what it leaves behind goes home.
//!
//! So a thread maps what came unasked, many pages at a time, by the helper processor with
//! which virtax puts a machine's memory back in sight after a capture
//! ([`crate::vm::refill`]): a fraction of a microsecond for each. It is a favour. Where
//! this host's KVM cannot do it, or a page has gone again, the first touch finds it as
//! before.
//!
//! No such call may be under way while the machine's memory is laid out anew in KVM. A
//! call that meets a stretch which is being taken away is tried again inside KVM for as long as that
//! lasts (Linux 6.18, 7.0), and taking it away waits for all calls to be over: neither
//! ever ends. So this thread has let go of its processor before the stand-ins' memory goes
//! ([`Sight::ends`]).

use kvm_ioctls::VcpuFd;

use super::pages::Has;
use super::*;

/// How many pages are mapped in one step: others speak in between.
const STEP: usize = 64;
/// How long what came is gathered before it is mapped, and how often it is looked for.
const GATHERS: Duration = Duration::from_micros(50);
/// From more than this on that wait, those that came first are left to their first touch.
const MOST: usize = 1 << 17;

#[derive(Default)]
pub(super) struct Sight {
    /// A processor of the machine that it is never told of, and that never runs.
    /// None before it is there, and once the halves end.
    helper: Mutex<Option<VcpuFd>>,
    maps: AtomicBool,
    came: Mutex<Vec<u64>>,
    more: Condvar,
}

impl Sight {
    pub fn has(&self, helper: VcpuFd) {
        *lock(&self.helper) = Some(helper);
        self.maps.store(true, Ordering::Release);
    }

    /// Nothing is mapped any more once this returns: what KVM has of the memory may change.
    pub fn ends(&self) {
        self.maps.store(false, Ordering::Release);
        *lock(&self.helper) = None;
    }

    /// This page has come, and nothing waits for it.
    pub fn came(&self, page: u64) {
        if !self.maps.load(Ordering::Acquire) {
            return;
        }
        let mut came = lock(&self.came);
        if came.len() < MOST {
            came.push(page);
        }
        if came.len() == 1 {
            self.more.notify_one();
        }
    }
}

/// The runs of pages that follow one another in the machine's memory and in its
/// addresses, as `at` says where each is, with whether they may be written.
fn runs(
    pages: &[(u64, bool)],
    at: impl Fn(u64) -> Option<(u64, usize)>,
) -> Vec<(u64, usize, usize, bool)> {
    let mut runs: Vec<(u64, usize, usize, bool)> = Vec::new();
    for (page, writes) in pages {
        let Some((guest, here)) = at(*page) else {
            continue;
        };
        match runs.last_mut() {
            Some((first, from, bytes, may))
                if *may == *writes && *first + *bytes as u64 == guest && *from + *bytes == here =>
            {
                *bytes += wire::PAGE;
            }
            _ => runs.push((guest, here, wire::PAGE, *writes)),
        }
    }
    runs
}

impl Half {
    /// The processor by which pages are mapped before they are touched.
    pub fn maps_with(&self, helper: VcpuFd) {
        self.sight.has(helper);
    }

    /// A thread of its own: maps what came, until the halves are one again.
    pub(super) fn puts_in_sight(&self) -> anyhow::Result<()> {
        while !self.is_done() {
            let mut came = {
                let came = lock(&self.sight.came);
                let (mut came, _) = self
                    .sight
                    .more
                    .wait_timeout_while(came, BEATS, |came| came.is_empty())
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                std::mem::take(&mut *came)
            };
            if came.is_empty() {
                continue;
            }
            came.sort_unstable();
            came.dedup();
            for some in came.chunks(STEP) {
                // A page is this half's for as long as the lock is held: none of what
                // follows waits for another half.
                let talk = self.line.lock();
                let mut here = Vec::with_capacity(some.len());
                for page in some {
                    if talk.twins.is_twin(*page) {
                        continue;
                    }
                    match talk.pages.has(*page)? {
                        Has::Nothing => {}
                        Has::Read => here.push((*page, false)),
                        Has::Write => here.push((*page, true)),
                    }
                }
                let helper = lock(&self.sight.helper);
                let Some(helper) = helper.as_ref() else {
                    break;
                };
                for (guest, from, bytes, writes) in runs(&here, |page| self.map.both(page)) {
                    if !crate::vm::refill::puts_in_sight(helper, guest, from, bytes, writes) {
                        break;
                    }
                }
                drop(talk);
                std::thread::yield_now();
            }
            std::thread::sleep(GATHERS);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_lies_together_on_both_sides_is_one_run() {
        // The memory's pages from 8 on lie elsewhere in the machine.
        let at = |page: u64| {
            let guest = match page {
                ..8 => page,
                8..32 => page + 1000,
                _ => return None,
            };
            Some((guest << 12, 0x10_0000 + ((page as usize) << 12)))
        };
        let pages = [
            (1, true),
            (2, true),
            (3, false),
            (4, false),
            (7, true),
            (8, true),
            (9, true),
            (40, true),
        ];
        let runs: Vec<_> = runs(&pages, at)
            .into_iter()
            .map(|(guest, _, bytes, writes)| (guest >> 12, bytes >> 12, writes))
            .collect();
        assert_eq!(
            runs,
            [(1, 2, true), (3, 2, false), (7, 1, true), (1008, 2, true)]
        );
    }
}
