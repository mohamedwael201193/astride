//! A point of the machine while it is on several workers, with nothing brought home
//! for it.
//!
//! Home could go on without all of the others at any moment ([`super::kept`]): of each
//! page that is elsewhere it has what the page held at the last lot, and of each
//! processor what it was at. So what home has at one instant is the whole machine, as
//! if all of the others had just been lost, and that is a state which the machine may
//! be in. A point is taken of that. The others run on meanwhile, and nothing of what they
//! do since their last lot is in it: nobody has seen any of that yet.
//!
//! The instant has to be one for all of it. So, with home's own processors held, no lot
//! is acted on from when the gate is shut until it is opened again: none is in the
//! middle then, and none comes between the processors' state and the memory's. Nor does
//! a processor move, and a worker that is lost just then is seen to after.
//!
//! One that is in the middle of an access of a device there, or that is on its way,
//! makes the instant a bad one: the next is tried a moment later.

use super::*;

/// How long the lots that are being acted on are given to be through, and the devices to
/// have made what was asked of them.
const SHUTS_WITHIN: Duration = Duration::from_millis(50);
/// For how long a good instant is looked for, and how long it is waited between two.
pub const TRIES_FOR: Duration = Duration::from_millis(250);
pub const TRIES_AGAIN: Duration = Duration::from_micros(700);
pub(super) const MOVES: &str = "a processor moves, or a loss is seen to";

/// Lots go through it, and nothing does while it is shut.
#[derive(Default)]
pub(super) struct Gate {
    state: Mutex<Through>,
    changed: Condvar,
}

#[derive(Default)]
struct Through {
    /// How many lots are being acted on.
    inside: usize,
    shut: bool,
}

/// A lot that is being acted on.
pub(super) struct Inside<'a>(&'a Gate);

impl Gate {
    /// Waits until it is open.
    pub(super) fn enters(&self) -> Inside<'_> {
        let mut through = self.opened();
        through.inside += 1;
        Inside(self)
    }

    /// Waits until it is open, for what may not begin while it is shut.
    pub(super) fn waits(&self) {
        drop(self.opened());
    }

    fn opened(&self) -> std::sync::MutexGuard<'_, Through> {
        let state = lock(&self.state);
        self.changed
            .wait_while(state, |through| through.shut)
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Whether nothing goes through any more, and nothing is in the middle.
    fn shuts(&self, within: Duration) -> bool {
        let mut state = lock(&self.state);
        state.shut = true;
        let (mut state, _) = self
            .changed
            .wait_timeout_while(state, within, |through| through.inside > 0)
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if state.inside > 0 {
            state.shut = false;
            drop(state);
            self.changed.notify_all();
            return false;
        }
        true
    }

    fn opens(&self) {
        lock(&self.state).shut = false;
        self.changed.notify_all();
    }

    pub(super) fn is_shut(&self) -> bool {
        lock(&self.state).shut
    }
}

impl Drop for Inside<'_> {
    fn drop(&mut self) {
        lock(&self.0.state).inside -= 1;
        self.0.changed.notify_all();
    }
}

/// How long something has been waited for that only a machine which runs can bring: the time in
/// which home's processors were held still does not count, up to a limit.
pub(super) struct Runs {
    began: Instant,
    last: Instant,
    counted: Duration,
}

impl Runs {
    /// The longest that is waited with the machine held: whoever holds it may wait for this.
    const AT_MOST: Duration = Duration::from_secs(120);

    pub(super) fn since(now: Instant) -> Self {
        Self {
            began: now,
            last: now,
            counted: Duration::ZERO,
        }
    }

    pub(super) fn is_over(&mut self, now: Instant, is_held: bool, within: Duration) -> bool {
        if !is_held {
            self.counted += now.saturating_duration_since(self.last);
        }
        self.last = now;
        self.counted >= within || now.saturating_duration_since(self.began) >= Self::AT_MOST
    }
}

/// What home has of a processor that is away, for a point.
pub struct Away {
    pub state: saved::Processor,
    /// It is in nothing that its half said yet, and goes on as it was sent.
    pub was_sent: bool,
    /// The interrupts that were sent there, and that it may not have had.
    pub missed: Vec<u8>,
}

impl Half {
    /// At home, with its processors held: why no point can be taken of the machine as it
    /// is now. If one can, nothing that home has of it changes until [`Half::goes_on`].
    pub fn stands(&self) -> Result<(), String> {
        if self.side != Side::Home || self.is_housed() {
            return Err("home has not all of the machine's memory".into());
        }
        if self.is_done() {
            return Err("its halves end".into());
        }
        if !self.reaches_devices() {
            return Err("its devices are not reached".into());
        }
        {
            // Whoever moves a processor, or sees to a loss, is through first. It is not waited for
            // here: one that comes home is taken in by its own thread, and that is held still now.
            let _moving = match self.moving.try_lock() {
                Ok(moving) => moving,
                Err(std::sync::TryLockError::Poisoned(moving)) => moving.into_inner(),
                Err(std::sync::TryLockError::WouldBlock) => return Err(MOVES.into()),
            };
            if !self.gate.shuts(SHUTS_WITHIN) {
                return Err("a lot takes long".into());
            }
        }
        // What was asked of the devices is in what the machine is at.
        let is_good = self
            .all_made(SHUTS_WITHIN)
            .map_err(|error| format!("{error:#}"))
            .and_then(|()| self.is_between());
        if is_good.is_err() {
            self.gate.opens();
        }
        is_good
    }

    /// Said before home's processors are held still, and after they run again.
    pub fn is_held(&self, held: bool) {
        self.held.store(held, Ordering::Release);
    }

    /// Lots are acted on again.
    pub fn goes_on(&self) {
        self.gate.opens();
    }

    /// Whether a point is being taken.
    pub fn is_standing(&self) -> bool {
        self.gate.is_shut()
    }

    /// Whether no processor is on its way, or in the middle of something that it would
    /// have to do over in a way which a point cannot say.
    fn is_between(&self) -> Result<(), String> {
        let talk = self.line.lock();
        for (id, seat) in self.seats.iter().enumerate() {
            let Some(seat) = seat else { continue };
            let turn = lock(&seat.turn);
            if turn.arriving || turn.ask.is_some() || !turn.held.is_empty() {
                return Err(format!("processor {id} is on its way"));
            }
            drop(turn);
            if lock(&seat.reads_again).is_some() {
                return Err(format!("processor {id} reads a device once more"));
            }
            if seat.here.load(Ordering::Acquire) {
                continue;
            }
            let way = &talk.ways[seat.way()];
            if !way.is_there() {
                return Err(format!("processor {id} is on a half that is lost"));
            }
            way.known.is_between(id as u32)?;
        }
        Ok(())
    }

    /// What home has of processor `id`, if that is away: while it stands.
    pub fn away_for_point(&self, id: usize) -> Option<Away> {
        let seat = self.seat(id).ok()?;
        if seat.here.load(Ordering::Acquire) {
            return None;
        }
        self.line.lock().ways[seat.way()].known.shows(id as u32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_time_in_which_the_machine_is_held_still_does_not_count() {
        let (began, second) = (Instant::now(), Duration::from_secs(1));
        let within = 20 * second;
        let mut runs = Runs::since(began);
        assert!(!runs.is_over(began + 5 * second, false, within));
        assert!(!runs.is_over(began + 50 * second, true, within));
        assert!(
            !runs.is_over(began + 64 * second, false, within),
            "nineteen"
        );
        assert!(runs.is_over(began + 65 * second, false, within), "twenty");
        let mut runs = Runs::since(began);
        assert!(!runs.is_over(began + 119 * second, true, within));
        assert!(
            runs.is_over(began + 120 * second, true, within),
            "not for ever"
        );
    }

    #[test]
    fn a_lot_that_is_acted_on_is_through_before_the_gate_is_shut() {
        let gate = Gate::default();
        let inside = gate.enters();
        assert!(
            !gate.shuts(Duration::from_millis(5)),
            "one is in the middle"
        );
        assert!(!gate.is_shut(), "it is open again for the others");
        drop(inside);
        assert!(gate.shuts(Duration::from_millis(5)));
        std::thread::scope(|scope| {
            let (said, heard) = std::sync::mpsc::channel();
            let gate = &gate;
            scope.spawn(move || {
                drop(gate.enters());
                said.send(()).expect("heard");
            });
            let waits = heard.recv_timeout(Duration::from_millis(20));
            assert!(waits.is_err(), "nothing goes through while it is shut");
            gate.opens();
            heard.recv_timeout(PATIENCE).expect("it goes through");
        });
    }
}
