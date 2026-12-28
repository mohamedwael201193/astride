//! Time on the far side: how far the machine's count of it is ahead of this
//! worker's own, and the timer of each processor that is here.

use std::fs::File;
use std::sync::atomic::{AtomicU8, AtomicU32};
use std::sync::{LazyLock, OnceLock};

use super::memory::HOME;
use super::*;

/// How a processor's timer is kept, as its own thread and the one that keeps
/// the time share it.
#[derive(Default)]
pub(super) struct Clock {
    pub(super) halts: OnceLock<Halts>,
    /// Its thread is to look at its timer.
    pub(super) look: AtomicBool,
    /// How far this processor is with the round that is under way.
    pub(super) round: AtomicU8,
    /// When it is to look again, if it sleeps until then.
    pub(super) next: Mutex<Option<Instant>>,
    /// How far ahead its own count of time was set last.
    offset: AtomicU64,
    /// What this vmm set the timer to that is never to go off.
    never: AtomicU64,
    /// When the machine says that its next timer is due, by its count of time:
    /// 0 for never, and none where it does not say.
    pub(super) said: Mutex<Option<u64>>,
    /// What it ran as it ticked last: its address space and its thread.
    runs: AtomicU64,
    /// How often a tick found it in a program, and in the kernel.
    pub(super) found: [AtomicU32; 2],
    /// It was to tick, and the machine's kernel had not said yet when it is to
    /// next: it is still at the tick before.
    pub(super) early: AtomicBool,
    /// It ran something else than at the tick before.
    pub(super) changed: AtomicBool,
    /// It slept when it was looked at last: what comes to it wakes it.
    pub(super) sleeps: AtomicBool,
    /// Another processor woke something on it.
    pub(super) woken: AtomicBool,
}

impl Clock {
    pub fn halts(&self) -> u64 {
        self.halts.get().map_or(0, Halts::count)
    }

    /// Whether it is halted at this moment, and so not in the machine.
    pub fn is_halted(&self) -> bool {
        self.halts.get().is_some_and(Halts::now)
    }

    pub fn is_asleep(&self) -> bool {
        self.sleeps.load(Ordering::Acquire)
    }
}

/// It has no part in a round, or is through with its own.
pub(super) const DONE: u8 = 0;
/// A tick that is due is to be sent.
pub(super) const TICK: u8 = 1;
/// It was, and the machine's kernel is at it.
pub(super) const AT_IT: u8 = 2;

/// The timer of one processor here, on its own thread. KVM lets a machine set
/// its timer without this vmm hearing of it, so the timer is left to KVM but
/// kept from interrupting (its entry in the local APIC is masked): what the
/// machine set is read when the processor is stopped for a moment, and the
/// interrupt sent once it is due.
pub(super) struct Timer {
    halted: u64,
    per_ms: u64,
    /// KVM drops a masked timer that goes off, and sets it to never.
    drops: bool,
}

/// So far ahead that no timer of a machine's is: half an hour, and little
/// enough for KVM to reckon with.
const FAR_OFF: u64 = 1 << 42;

/// Whether KVM has the local APIC done by the processor itself (AVIC, APICv).
fn is_accelerated() -> bool {
    static IS: LazyLock<bool> = LazyLock::new(|| {
        [
            "kvm_amd/parameters/avic",
            "kvm_intel/parameters/enable_apicv",
        ]
        .iter()
        .any(|which| {
            std::fs::read(format!("/sys/module/{which}"))
                .is_ok_and(|says| matches!(says.first(), Some(b'Y' | b'1')))
        })
    });
    *IS
}

/// When the timer goes off that is found set to `at`, 0 for one that is not
/// to: `never` is what this vmm set it to. One found at 0 was stopped by the
/// machine or, where KVM drops them, went off unseen: then it is due. A tick
/// too many does no harm, and one too few has a processor sleep for ever.
fn goes_off(at: u64, never: u64, now: u64, drops: bool) -> u64 {
    match at {
        0 if drops => now,
        _ if at == never => 0,
        _ => at,
    }
}

/// What is done about a timer set to go off at `at`.
#[derive(Debug, PartialEq, Eq)]
enum Due {
    Now,
    /// The processor sleeps until then, or until something else wakes it.
    In(Duration),
    /// With the next round, or once the processor sleeps.
    WithTheRest,
}

/// `sleeps`: the processor does, or did since the last look.
///
/// In a round one that computes ticks before its time too. Linux puts its next
/// tick off by as long as the last took (hrtimer_interrupt, by up to 100 ms),
/// and one here may take long; meanwhile whoever waits for the processor would
/// go on waiting. A tick too early finds the kernel's timers that are due.
fn due(at: u64, now: u64, asleep: bool, sleeps: bool, round: bool, per_ms: u64) -> Due {
    match at.checked_sub(now) {
        _ if at == 0 => Due::WithTheRest,
        None | Some(0) if sleeps || round => Due::Now,
        Some(_) if round && !asleep => Due::Now,
        Some(ahead) if sleeps => Due::In(Duration::from_micros(
            ahead.saturating_mul(1000) / per_ms.max(1),
        )),
        _ => Due::WithTheRest,
    }
}

impl Timer {
    pub fn new(vcpu: &VcpuFd) -> anyhow::Result<Self> {
        Ok(Self {
            halted: 0,
            per_ms: u64::from(vcpu.get_tsc_khz()?),
            drops: is_accelerated(),
        })
    }

    fn look(&mut self, id: usize, vcpu: &VcpuFd, half: &Half) -> anyhow::Result<()> {
        let seat = half.seat(id)?;
        let clock = &seat.clock;
        let round = clock.round.load(Ordering::Acquire);
        if round == AT_IT {
            // At the end of a tick the kernel says when the next one is.
            if arch::deadline(vcpu)? != clock.never.load(Ordering::Acquire) {
                clock.round.store(DONE, Ordering::Release);
            }
            return Ok(());
        }
        let halted = clock.halts.get().map_or(0, Halts::count);
        // One that was looked at as it fell asleep sleeps on: its time comes
        // with no other halt.
        let asleep = vcpu.get_mp_state()?.mp_state == kvm_bindings::KVM_MP_STATE_HALTED;
        clock.sleeps.store(asleep, Ordering::Release);
        let sleeps = asleep || halted != self.halted;
        self.halted = halted;
        let vector = arch::hush_timer(vcpu)?;
        let now = arch::time_here().wrapping_add(clock.offset.load(Ordering::Acquire));
        let at = goes_off(
            arch::deadline(vcpu)?,
            clock.never.load(Ordering::Acquire),
            now,
            self.drops,
        );
        // One that sleeps needs no tick: it is woken for a timer. A kernel that
        // ticks on in its sleep (nohz=off) says so by its timers alone.
        let said = *lock(&clock.said);
        let at = match said {
            Some(said) if asleep && at != 0 => said,
            _ => at,
        };
        let due = due(at, now, asleep, sleeps, round == TICK, self.per_ms);
        *lock(&clock.next) = match due {
            Due::Now => {
                if round == TICK {
                    let sregs = vcpu.get_sregs()?;
                    seat.top.store(sregs.cr3, Ordering::Release);
                    clock.found[usize::from(sregs.cs.dpl == 0)].fetch_add(1, Ordering::Relaxed);
                    // A thread of the kernel's own, which has no memory of
                    // its own to find by fs, does its little and is gone: no
                    // other program.
                    let runs = match sregs.fs.base {
                        0 => clock.runs.load(Ordering::Acquire),
                        fs => sregs.cr3 ^ fs.rotate_left(20),
                    };
                    let was = clock.runs.swap(runs, Ordering::AcqRel);
                    clock.changed.store(was != runs, Ordering::Release);
                }
                let never = if self.drops { now + FAR_OFF } else { 0 };
                clock.never.store(never, Ordering::Release);
                arch::set_deadline(vcpu, never)?;
                half.vm.signal_msi(processors::message(vector, id))?;
                None
            }
            Due::In(ahead) => Some(Instant::now() + ahead),
            Due::WithTheRest => None,
        };
        if round == TICK {
            clock.early.store(at == 0 && !asleep, Ordering::Release);
            let at = if due == Due::Now { AT_IT } else { DONE };
            clock.round.store(at, Ordering::Release);
        }
        Ok(())
    }
}

/// How far ahead of this host's count of time the machine's is, by what home
/// answers. It is known exactly but for the way: the quickest answer is the
/// one that says the most.
pub(super) struct Time {
    offset: AtomicU64,
    asks: Mutex<Asks>,
}

#[derive(Default)]
struct Asks {
    left: u32,
    /// The quickest answer's way there and back, and what it said.
    best: Option<(u64, u64)>,
}

/// How often it is asked at a time.
const ASKS: u32 = 24;
/// The most a processor's count is moved back at once: about a microsecond,
/// and it was out of the machine for longer.
const STEP: i64 = 2500;

/// What the count is to be ahead by, once home's was `found` by a question
/// that was `way` there and back: as it is, while nothing can tell.
fn followed(offset: u64, found: u64, way: u64) -> u64 {
    let off = found.wrapping_sub(offset).cast_signed();
    match off.unsigned_abs() > way / 4 {
        true => found,
        false => offset,
    }
}

/// A processor's next offset, from its own towards what it is to be.
fn moved(offset: u64, to: u64) -> u64 {
    let off = to.wrapping_sub(offset).cast_signed();
    offset.wrapping_add_signed(off.max(-STEP))
}

impl Time {
    pub fn new(offset: u64) -> Self {
        Self {
            offset: AtomicU64::new(offset),
            asks: Mutex::default(),
        }
    }

    /// The machine's count of time now.
    pub fn count(&self) -> u64 {
        arch::time_here().wrapping_add(self.offset.load(Ordering::Acquire))
    }
}

impl Half {
    /// On the far side: the timer of a processor that leaves is KVM's to send
    /// again, as the machine set it.
    pub(super) fn gives_timer_back(&self, seat: &Seat, state: &mut saved::Processor) {
        let now = arch::time_here().wrapping_add(seat.clock.offset.load(Ordering::Acquire));
        let never = seat.clock.never.load(Ordering::Acquire);
        arch::let_timer(state, |at| goes_off(at, never, now, is_accelerated()));
    }

    /// On the far side, on the thread of a processor and before it runs: its
    /// count of time and its timer.
    pub(super) fn keep_clock(
        self: &Arc<Self>,
        id: usize,
        vcpu: &VcpuFd,
        timer: &mut Timer,
    ) -> anyhow::Result<()> {
        let seat = self.seat(id)?;
        let to = self.time.offset.load(Ordering::Acquire);
        let mine = seat.clock.offset.load(Ordering::Acquire);
        if mine != to {
            // A stand-in runs no program that could tell.
            let next = match seat.here.load(Ordering::Acquire) {
                true => moved(mine, to),
                false => to,
            };
            seat.clock.offset.store(next, Ordering::Release);
            arch::set_time_offset(vcpu, next)?;
        }
        if !seat.here.load(Ordering::Acquire) || !seat.clock.look.swap(false, Ordering::AcqRel) {
            return Ok(());
        }
        timer.look(id, vcpu, self)?;
        // One that the machine turned off halts for good, deaf to all but
        // being started again: that finds it at home.
        if vcpu.get_mp_state()?.mp_state == kvm_bindings::KVM_MP_STATE_HALTED
            && vcpu.get_regs()?.rflags & 1 << 9 == 0
        {
            self.goes_home(id)?;
        }
        Ok(())
    }

    pub(super) fn has_halts(&self, id: usize, vcpu: &VcpuFd) -> anyhow::Result<()> {
        let clock = &self.seat(id)?.clock;
        if clock.halts.get().is_none() {
            let _ = clock.halts.set(Halts::of(vcpu)?);
        }
        Ok(())
    }

    /// Has each processor set right whose count of time is not as far ahead as
    /// it is to be.
    pub(super) fn keeps_time_together(&self) {
        let to = self.time.offset.load(Ordering::Acquire);
        let off = |seat: &&Seat| seat.clock.offset.load(Ordering::Acquire) != to;
        self.seats
            .iter()
            .flatten()
            .filter(off)
            .for_each(Seat::nudge);
    }

    /// Says that this half is there. The far one asks for the time.
    pub(super) fn beat(&self) -> anyhow::Result<()> {
        if self.side == Side::Home {
            return self.line.step(|talk| {
                for way in &mut talk.ways {
                    way.say(Head::new(Kind::Beat), &[]);
                }
                Ok(())
            });
        }
        *lock(&self.time.asks) = Asks {
            left: ASKS,
            best: None,
        };
        self.ask_time()
    }

    fn ask_time(&self) -> anyhow::Result<()> {
        self.line.step(|talk| {
            let head = Head {
                more: arch::time_here(),
                ..Head::new(Kind::Time)
            };
            talk.ways[HOME].say(head, &[]);
            Ok(())
        })
    }

    pub(super) fn hear_of_time(&self, way: usize, head: &Head) -> anyhow::Result<()> {
        if self.side == Side::Home {
            let offset = self.time.offset.load(Ordering::Acquire);
            return self.line.step(|talk| {
                let answer = Head {
                    at: arch::time_here().wrapping_add(offset),
                    ..*head
                };
                talk.ways[way].say(answer, &[]);
                Ok(())
            });
        }
        let now = arch::time_here();
        let way = now.wrapping_sub(head.more);
        let found = head.at.wrapping_sub(head.more.wrapping_add(way / 2));
        let mut asks = lock(&self.time.asks);
        if asks.best.is_none_or(|(best, _)| way < best) {
            asks.best = Some((way, found));
        }
        asks.left = asks.left.saturating_sub(1);
        if asks.left > 0 {
            drop(asks);
            return self.ask_time();
        }
        if let Some((way, found)) = asks.best.take() {
            let offset = self.time.offset.load(Ordering::Acquire);
            self.time
                .offset
                .store(followed(offset, found, way), Ordering::Release);
        }
        Ok(())
    }
}

/// How often a processor halted, and whether it is halted now, as KVM counts
/// it.
pub(super) struct Halts {
    counts: File,
    at: u64,
    now: u64,
}

impl Halts {
    fn of(vcpu: &VcpuFd) -> anyhow::Result<Self> {
        use std::os::fd::{AsRawFd, FromRawFd};
        use std::os::unix::fs::FileExt;
        const GET_STATS: libc::c_ulong = 0xaece;
        // SAFETY: the order takes no argument and answers with a new descriptor.
        let fd = unsafe { libc::ioctl(vcpu.as_raw_fd(), GET_STATS, 0) };
        anyhow::ensure!(
            fd >= 0,
            "KVM gives no counts: {}",
            std::io::Error::last_os_error()
        );
        // SAFETY: the descriptor is new and nothing else owns it.
        let counts = unsafe { File::from_raw_fd(fd) };
        // The head: flags, length of a name, how many, and where the names,
        // their descriptions and the counts are (struct kvm_stats_header).
        let mut head = [0; 24];
        counts.read_exact_at(&mut head, 0)?;
        let word =
            |at: usize| u32::from_le_bytes([head[at], head[at + 1], head[at + 2], head[at + 3]]);
        let (named, many, described, counted) = (word(4), word(8), word(16), word(20));
        let each = 16 + named as usize;
        let (mut at, mut now) = (None, None);
        for one in 0..many as usize {
            let mut description = vec![0; each];
            counts.read_exact_at(&mut description, u64::from(described) + (one * each) as u64)?;
            let name = description[16..]
                .split(|byte| *byte == 0)
                .next()
                .unwrap_or(&[]);
            let offset = u32::from_le_bytes([
                description[8],
                description[9],
                description[10],
                description[11],
            ]);
            let offset = u64::from(counted) + u64::from(offset);
            match name {
                b"halt_exits" => at = Some(offset),
                b"blocking" => now = Some(offset),
                _ => {}
            }
        }
        match (at, now) {
            (Some(at), Some(now)) => Ok(Self { counts, at, now }),
            _ => anyhow::bail!("KVM does not count a processor's halts"),
        }
    }

    fn read(&self, at: u64) -> u64 {
        use std::os::unix::fs::FileExt;
        let mut count = [0; 8];
        match self.counts.read_exact_at(&mut count, at) {
            Ok(()) => u64::from_le_bytes(count),
            Err(_) => 0,
        }
    }

    pub fn count(&self) -> u64 {
        self.read(self.at)
    }

    fn now(&self) -> bool {
        self.read(self.now) != 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_that_sleeps_is_woken_in_time_and_one_that_computes_ticks_with_the_rest() {
        let (now, ms) = (5_000_000_000, 1_000_000);
        let due = |at, sleeps, round| due(at, now, sleeps, sleeps, round, ms);
        assert_eq!(due(now - 1, true, false), Due::Now);
        assert_eq!(due(now - 1, false, true), Due::Now);
        assert_eq!(due(now - 1, false, false), Due::WithTheRest);
        assert_eq!(
            due(now + 2 * ms, true, false),
            Due::In(Duration::from_millis(2))
        );
        assert_eq!(
            due(now + 2 * ms, true, true),
            Due::In(Duration::from_millis(2))
        );
        assert_eq!(
            due(now + 2 * ms, false, true),
            Due::Now,
            "the kernel put it off"
        );
        assert_eq!(due(now + 2 * ms, false, false), Due::WithTheRest);
        assert_eq!(due(0, true, true), Due::WithTheRest, "the timer is stopped");
    }

    /// With the local APIC done by the processor itself, KVM takes a masked
    /// timer that goes off for one that was let off.
    #[test]
    fn a_timer_that_kvm_dropped_is_not_taken_for_one_that_was_stopped() {
        let never = 700 + FAR_OFF;
        assert_eq!(goes_off(0, never, 700, true), 700, "it went off unseen");
        assert_eq!(goes_off(0, 0, 700, true), 700, "before any was set here");
        assert_eq!(
            goes_off(never, never, 700, true),
            0,
            "nothing was set since"
        );
        assert_eq!(goes_off(0, 0, 700, false), 0, "the machine stopped it");
        for drops in [false, true] {
            assert_eq!(goes_off(900, never, 700, drops), 900);
        }
    }

    /// Fifty parts in a million either way, at 2.5 GHz and with a way of
    /// 160 microseconds, looked at four times a second.
    #[test]
    fn a_count_that_drifts_is_followed_and_never_seen_to_go_back() {
        const WAY: u64 = 400_000;
        for drift in [31_250i64, -31_250] {
            let (mut to, mut mine) = (1 << 40, 1 << 40);
            let mut changes = 0;
            for look in 1..4000 {
                let found = (1u64 << 40).wrapping_add_signed(look * drift);
                let next = followed(to, found, WAY);
                changes += u32::from(next != to);
                to = next;
                // It is moved every two milliseconds until it is right.
                for _ in 0..125 {
                    let next = moved(mine, to);
                    assert!(next.wrapping_sub(mine).cast_signed() >= -STEP);
                    mine = next;
                }
                let off = found.wrapping_sub(mine).cast_signed().unsigned_abs();
                assert!(off < WAY / 2, "{off} apart");
            }
            assert!(changes < 2200, "{changes}");
        }
        assert_eq!(
            followed(100, 90, WAY),
            100,
            "two that do not drift are left alone"
        );
        assert_eq!(
            moved(5, u64::MAX - 4),
            5u64.wrapping_sub(10),
            "past nothing"
        );
    }
}
