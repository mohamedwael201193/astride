//! Time on the far side: how far the machine's count of it is ahead of this
//! worker's own, and the timer of each processor that is here.

use std::fs::File;
use std::sync::atomic::{AtomicU8, AtomicU32};
use std::sync::{LazyLock, OnceLock};

use super::sealed::Sealed;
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
    /// How often a look found it in a program, and in the kernel.
    pub(super) found: [AtomicU32; 2],
    /// The next look is to see which of the two it is in.
    pub(super) is_seen: AtomicBool,
    /// It was to tick, and the machine's kernel had not said yet when it is to
    /// next: it is still at the tick before.
    pub(super) early: AtomicBool,
    /// It ran something else than at the tick before.
    pub(super) changed: AtomicBool,
    /// It slept when it was looked at last: what comes to it wakes it.
    pub(super) sleeps: AtomicBool,
    /// Another processor woke something on it.
    pub(super) woken: AtomicBool,
    /// It is to tick in its sleep, for its kernel to see whether another
    /// processor has too much to do.
    pub(super) looks_round: AtomicBool,
}

impl Clock {
    /// Of a processor whose count of time was set this far ahead. Were that not known
    /// here, one that comes before its thread first looks would be taken for one that is
    /// years off and may only be moved back a microsecond at a time: it would run by this
    /// worker's own count, and the machine's kernel with it.
    pub(super) fn new(offset: u64) -> Self {
        Self {
            offset: AtomicU64::new(offset),
            ..Self::default()
        }
    }

    /// What the count is to be ahead by now, if that is not so: at once for a stand-in,
    /// which runs no program that could tell, and by a little at a time else.
    fn off(&self, to: u64, here: bool) -> Option<u64> {
        let mine = self.offset.load(Ordering::Acquire);
        (mine != to).then(|| if here { moved(mine, to) } else { to })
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

/// Which tick a processor needs whose kernel set the next one to `at`, 0 for none, and
/// whose machine `said` when there is something to do, 0 for never. One that `sleeps`,
/// or did since the last look, needs that one alone. To go by the kernel's own whenever
/// it was found awake kept idle processors ticking: a tick there waits for pages, so the
/// longer it took the more often it was found in the middle of one, and got another.
fn needs(at: u64, said: Option<u64>, sleeps: bool) -> u64 {
    match said {
        Some(said) if sleeps && at != 0 => said,
        _ => at,
    }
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
        if clock.is_seen.swap(false, Ordering::AcqRel) && !asleep {
            let in_kernel = vcpu.get_sregs()?.cs.dpl == 0;
            clock.found[usize::from(in_kernel)].fetch_add(1, Ordering::Relaxed);
        }
        let vector = arch::hush_timer(vcpu)?;
        let now = arch::time_here().wrapping_add(clock.offset.load(Ordering::Acquire));
        let at = goes_off(
            arch::deadline(vcpu)?,
            clock.never.load(Ordering::Acquire),
            now,
            self.drops,
        );
        // One that sleeps needs no tick: it is woken for a timer. A kernel that
        // ticks on in its sleep (nohz=off) says so by its timers alone. One that has
        // slept since and is awake now is most often at the end of such a tick.
        let said = *lock(&clock.said);
        let looks_round = clock.looks_round.swap(false, Ordering::AcqRel);
        let at = match looks_round && asleep && at != 0 && said.is_some() {
            true => now,
            false => needs(at, said, sleeps),
        };
        let due = due(at, now, asleep, sleeps, round == TICK, self.per_ms);
        *lock(&clock.next) = match due {
            Due::Now => {
                if round == TICK {
                    let sregs = vcpu.get_sregs()?;
                    let top = sregs.cr3 & half.whose;
                    seat.top.store(top, Ordering::Release);
                    // A thread of the kernel's own, which has no memory of
                    // its own to find by fs, does its little and is gone: no
                    // other program.
                    let runs = match sregs.fs.base {
                        0 => clock.runs.load(Ordering::Acquire),
                        fs => top ^ fs.rotate_left(20),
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

/// How far ahead of this host's count of time the machine's is.
pub(super) struct Time(AtomicU64);

/// How often it is asked at a time, and at first; and how often it is.
const ASKS: u32 = 24;
const FIRST_ASKS: u32 = 400;
const ASKS_EVERY: Duration = Duration::from_millis(250);

/// What the far half asks what time it is at home by: a connection of its own,
/// so that no question waits behind pages.
///
/// The answer is known exactly but for the way: it was given somewhere between
/// the asking and its coming, and is taken for the middle. So the quickest of
/// some answers says the most. But when all of them were held up, and on one of
/// the two ways only, the middle is far off: then this half goes by what it
/// knew before, for as long as two clocks do not drift apart by more.
pub(super) struct Asks {
    line: Sealed,
    /// The quickest answer's way there and back, lately.
    shortest: u64,
    /// The quickest since one was gone by: its way, and what it said.
    best: Option<(u64, u64)>,
    /// How often in a row none was quick enough.
    slow: u32,
}

/// How often all may be slow before the best of them is gone by after all.
const SLOW: u32 = 8;

impl Asks {
    pub fn new(line: Sealed) -> Self {
        Self {
            line,
            shortest: u64::MAX,
            best: None,
            slow: 0,
        }
    }

    /// What the machine's count is ahead by, and the way there and back.
    pub fn first(&mut self) -> anyhow::Result<(u64, u64)> {
        let (way, found) = self.ask(FIRST_ASKS)?;
        self.shortest = way;
        Ok((found, way))
    }

    /// The quickest answer of so many, as its way and what it found.
    fn ask(&mut self, many: u32) -> anyhow::Result<(u64, u64)> {
        let mut best = (u64::MAX, 0);
        for _ in 0..many {
            let asked = arch::time_here();
            wire::send(&mut self.line, Head::new(Kind::Time), &[])?;
            let head = wire::receive(&mut self.line)?;
            let way = arch::time_here().wrapping_sub(asked);
            anyhow::ensure!(
                head.kind == Kind::Time,
                "{:?} for an answer of time",
                head.kind
            );
            if way < best.0 {
                best = (way, head.at.wrapping_sub(asked.wrapping_add(way / 2)));
            }
        }
        Ok(best)
    }

    /// An answer that is as quick as they are, or the best of many slow ones.
    fn is_gone_by(&mut self, (way, found): (u64, u64)) -> Option<(u64, u64)> {
        // What was the shortest way once may be none any more.
        self.shortest = way.min(self.shortest.saturating_add(self.shortest / 256));
        if self.best.is_none_or(|(best, _)| way < best) {
            self.best = Some((way, found));
        }
        self.slow += 1;
        if way > self.shortest.saturating_add(self.shortest / 4) && self.slow < SLOW {
            return None;
        }
        self.slow = 0;
        self.best.take()
    }
}

/// At home, on a thread of its own: says what time it is in the machine, whose
/// count is this far ahead of this host's, to a far half that asks, until that
/// one leaves.
pub(super) fn says_time(mut line: Sealed, ahead: u64) -> std::io::Result<()> {
    line.stream().set_read_timeout(None)?;
    std::thread::Builder::new()
        .name("virtax-time".into())
        .spawn(move || {
            goes_first();
            while let Ok(head) = wire::receive(&mut line) {
                let now = Head {
                    at: arch::time_here().wrapping_add(ahead),
                    ..head
                };
                if wire::send(&mut line, now, &[]).is_err() {
                    break;
                }
            }
        })?;
    Ok(())
}

/// The most a processor's count is moved back at once: about a microsecond,
/// and it was out of the machine for longer.
const STEP: i64 = 2500;

/// What the count is to be ahead by, once home's was `found` by a question
/// that was `way` there and back: as it is, while nothing can tell.
///
/// Where the question took longer than the `shortest`, nobody knows on which of the two
/// ways: what it found may be wrong by half of that. So it says between what the count
/// is, and no more than that is followed. To take it for the middle had the machine's
/// time jump ahead by milliseconds while the line one way was full, and go back after.
fn followed(offset: u64, found: u64, way: u64, shortest: u64) -> u64 {
    let off = found.wrapping_sub(offset).cast_signed();
    let held_up = way.saturating_sub(shortest) / 2;
    match off.unsigned_abs() > held_up + way / 4 {
        true => found.wrapping_add_signed(-off.signum() * held_up.cast_signed()),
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
        Self(AtomicU64::new(offset))
    }

    /// The machine's count of time now.
    pub fn count(&self) -> u64 {
        arch::time_here().wrapping_add(self.0.load(Ordering::Acquire))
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
        let _own = lock(&seat.own_state);
        let to = self.time.0.load(Ordering::Acquire);
        if let Some(next) = seat.clock.off(to, seat.here.load(Ordering::Acquire)) {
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
        let to = self.time.0.load(Ordering::Acquire);
        let off = |seat: &&Seat| seat.clock.offset.load(Ordering::Acquire) != to;
        self.seats
            .iter()
            .flatten()
            .filter(off)
            .for_each(Seat::nudge);
    }

    /// At home: says that this half is there. The far one says so with what its
    /// processors do.
    pub(super) fn beat(&self) -> anyhow::Result<()> {
        if self.side == Side::Far {
            return Ok(());
        }
        self.step(|talk| {
            for way in &mut talk.ways {
                way.say(Head::new(Kind::Beat), &[]);
            }
            Ok(())
        })
    }

    /// On the far side, a thread of its own: sees that the two workers' counts
    /// of time stay together.
    pub(super) fn asks_time(&self, mut asks: Asks) -> anyhow::Result<()> {
        while !self.is_done() {
            std::thread::sleep(ASKS_EVERY);
            let answer = match asks.ask(ASKS) {
                Ok(answer) => answer,
                Err(_) if self.is_done() => break,
                Err(error) => return Err(error).context("home does not say what time it is"),
            };
            if let Some((way, found)) = asks.is_gone_by(answer) {
                let offset = self.time.0.load(Ordering::Acquire);
                let to = followed(offset, found, way, asks.shortest);
                self.time.0.store(to, Ordering::Release);
            }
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

    #[test]
    fn one_with_nothing_to_do_ticks_when_the_machine_says_and_not_when_its_kernel_would() {
        let (now, ms) = (5_000_000_000, 1_000_000);
        let kernels = now + 4 * ms;
        // It is at the end of a tick, and will sleep: `asleep` is false still.
        let next = |said| due(needs(kernels, said, true), now, false, true, false, ms);
        assert_eq!(next(Some(0)), Due::WithTheRest, "there is nothing to do");
        assert_eq!(
            next(Some(now + 90 * ms)),
            Due::In(Duration::from_millis(90))
        );
        assert_eq!(next(Some(now)), Due::Now);
        assert_eq!(next(None), Due::In(Duration::from_millis(4)), "nobody says");
        assert_eq!(needs(0, Some(now), true), 0, "the timer is stopped");
        assert_eq!(needs(kernels, Some(now), false), kernels, "it computes");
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

    /// The machine began when this worker had been up for seven hours. A processor came
    /// before its thread had looked at its clock once, and ran by the worker's count.
    #[test]
    fn one_that_comes_before_its_first_look_counts_time_as_the_machine_does() {
        let began = 84_061_000_000_000u64;
        let offset = began.wrapping_neg();
        let half = Seat::new(false, offset);
        assert_eq!(half.clock.off(offset, true), None);
        assert_eq!(half.clock.off(offset - 9000, true), Some(offset - 2500));
        assert_eq!(half.clock.off(offset - 9000, false), Some(offset - 9000));
        assert_eq!(half.clock.off(offset + 9000, true), Some(offset + 9000));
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
                let next = followed(to, found, WAY, WAY);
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
            followed(100, 90, WAY, WAY),
            100,
            "two that do not drift are left alone"
        );
        assert_eq!(
            moved(5, u64::MAX - 4),
            5u64.wrapping_sub(10),
            "past nothing"
        );
    }

    #[test]
    fn a_question_held_up_one_way_has_no_count_jump() {
        // The quickest takes 160 us; then for a while each waits 10 ms on the way there.
        let (shortest, held, us) = (160 * 2500, 10_000 * 2500, 2500);
        let mut offset = 1_000_000_000u64;
        for _ in 0..20 {
            let found = offset + held / 2;
            offset = followed(offset, found, shortest + held, shortest);
        }
        assert_eq!(offset, 1_000_000_000, "it says nothing that was not known");
        // A count that is off by more than the way can hide is followed as far as is sure.
        let found = offset + held;
        let next = followed(offset, found, shortest + held, shortest);
        assert_eq!(next, offset + held / 2);
        let back = followed(offset, offset - held, shortest + held, shortest);
        assert_eq!(back, offset - held / 2);
        assert_eq!(
            followed(offset, offset + 100 * us, shortest, shortest),
            offset + 100 * us
        );
    }

    #[test]
    fn each_answer_of_the_time_is_gone_by_once_and_slow_ones_seldom() {
        let mut asks = Asks::new(crate::vm::halves::sealed::pair().0);
        assert_eq!(asks.is_gone_by((100, 5)), Some((100, 5)));
        assert_eq!(asks.is_gone_by((110, 7)), Some((110, 7)), "not the old one");
        for _ in 1..SLOW {
            assert_eq!(asks.is_gone_by((1000, 9)), None);
        }
        assert_eq!(asks.is_gone_by((900, 9)), Some((900, 9)), "one in so many");
        assert_eq!(asks.is_gone_by((1000, 9)), None, "and then none again");
    }
}
