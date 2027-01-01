//! How a processor goes from one half to the other, alone, while the others
//! run, and how what its stand-in takes finds it.

use super::*;

/// What a processor's thread is asked to do before it next runs.
pub(super) enum Ask {
    Leave,
    Arrive(Box<saved::Processor>),
    /// It was on a half that is lost, and goes on here.
    GoOn(Box<kept::GoesOn>),
}

#[derive(Default)]
pub(super) struct Turn {
    pub ask: Option<Ask>,
    /// Until when it is asked to leave.
    pub until: Option<Instant>,
    /// It was in the middle of something until then, and stayed.
    pub stayed: bool,
    /// The processor is on its way here: from its state's coming until it is
    /// set.
    pub arriving: bool,
    /// The interrupts passed on to a processor that is on its way here: sent
    /// to it once it has arrived.
    pub held: Vec<u8>,
}

pub fn message(vector: u8, cpu: usize) -> kvm_msi {
    kvm_msi {
        address_lo: 0xfee0_0000 | u32::try_from(cpu & 0xff).unwrap_or(0) << 12,
        data: match vector {
            standin::NMI => 0x400,
            // The way of delivery by which KVM itself passes on a kick
            // (KVM_HC_KICK_CPU): the processor's next halt ends at once, if
            // it does not halt already. It is about to, when another one's
            // kick crosses it.
            standin::KICK => 0x300,
            vector => u32::from(vector),
        },
        ..Default::default()
    }
}

impl Half {
    /// Sends processor `cpu`, wherever it is by now, the interrupt that its
    /// stand-in on the other side took.
    pub(super) fn interrupt(&self, cpu: usize, vector: u8) -> anyhow::Result<()> {
        let seat = self.seat(cpu)?;
        tracing::trace!(cpu, vector, "an interrupt for a processor");
        self.hears_vector(seat, vector);
        loop {
            let mut turn = lock(&seat.turn);
            if turn.arriving {
                turn.held.push(vector);
                return Ok(());
            }
            drop(turn);
            if self.side == Side::Far || seat.here.load(Ordering::Acquire) {
                break;
            }
            // From one that is away to another: not by the stand-in here.
            if self.passes_on(cpu, seat, vector) {
                return Ok(());
            }
        }
        self.vm
            .signal_msi(message(vector, cpu))
            .with_context(|| format!("cannot pass vector {vector} on to processor {cpu}"))?;
        Ok(())
    }

    fn passes_on(&self, cpu: usize, seat: &Seat, vector: u8) -> bool {
        let head = Head {
            cpu: cpu as u32,
            how: u32::from(vector),
            ..Head::new(Kind::Interrupt)
        };
        let mut talk = self.line.lock();
        // It may have come home since it was looked for, as when its half was lost: what was
        // sent there and not taken is sent again once, and that was before this.
        if self.side == Side::Home && seat.here.load(Ordering::Acquire) {
            return false;
        }
        let to = &mut talk.ways[seat.way()];
        if self.side == Side::Home {
            to.known.sends(cpu as u32, vector);
        }
        to.tell(head, &[]);
        self.ends(talk);
        self.counts.interrupts.fetch_add(1, Ordering::Relaxed);
        true
    }

    /// The thread of processor `id` runs here: what interrupts it.
    pub fn sits(&self, id: usize) {
        if let Ok(seat) = self.seat(id) {
            seat.task.store(crate::vm::vcpu::task(), Ordering::Release);
        }
    }

    /// On a processor's own thread: the machine met a breakpoint at `at`.
    pub fn meets_breakpoint(&self, id: usize, vcpu: &VcpuFd, at: u64) -> anyhow::Result<()> {
        // The place may be a page that has to come: nothing is held meanwhile.
        let next = arch::meets_breakpoint(vcpu, at, |at| self.map.byte(at))?;
        if let arch::Breakpoint::Told(at) = next {
            self.seat(id)?.breakpoint.store(at, Ordering::Release);
        }
        tracing::trace!(at, ?next, "a breakpoint");
        Ok(())
    }

    /// On a processor's own thread, once it may go in: the breakpoint that the
    /// machine's kernel is to be told of may have gone while it was held out.
    pub fn looks_again(self: &Arc<Self>, id: usize, vcpu: &VcpuFd) {
        let Ok(seat) = self.seat(id) else { return };
        let at = seat.breakpoint.swap(0, Ordering::AcqRel);
        if at != 0
            && self
                .map
                .byte(at)
                .is_some_and(|byte| !arch::is_breakpoint(byte))
            && let Err(error) = arch::forgets_breakpoint(vcpu)
        {
            self.stops(&format!(
                "processor {id} does not forget a breakpoint: {error:#}"
            ));
        }
    }

    /// The thread of processor `id` runs it no more.
    pub fn stands_up(&self, id: usize) {
        if let Ok(seat) = self.seat(id) {
            seat.task.store(0, Ordering::Release);
            seat.out.store(true, Ordering::Release);
        }
    }

    /// What is asked of processor `id` is done, by its own thread, before it
    /// runs again.
    pub fn before_run(self: &Arc<Self>, id: usize, vcpu: &mut VcpuFd) {
        let Ok(seat) = self.seat(id) else { return };
        if let Err(error) = self.has_halts(id, vcpu) {
            tracing::debug!(id, %error, "how much the processor sleeps is not known");
        }
        if seat.says_top.swap(false, Ordering::AcqRel)
            && let Ok((top, own)) = arch::runs_in(vcpu)
        {
            seat.top.store(top & self.whose, Ordering::Release);
            seat.own.store(own, Ordering::Release);
        }
        if seat.unblocks.swap(false, Ordering::AcqRel)
            && let Err(error) = arch::blocks_interrupts(vcpu, false)
        {
            return self.fall(&format!("processor {id} takes no interrupts: {error:#}"));
        }
        // The lock is let go before anything is done: KVM writes into the
        // machine's memory for some of it, and a page that has to come needs
        // the thread that hears the other half, which takes this lock.
        let ask = lock(&seat.turn).ask.take();
        if ask.is_some() {
            let _own = lock(&seat.own_state);
            // An access of a device that KVM has begun ends on this side.
            crate::vm::vcpu::settle_alone(vcpu);
            seat.reads.store(0, Ordering::Release);
        }
        match ask {
            Some(ask @ (Ask::Arrive(_) | Ask::GoOn(_))) if arch::is_busy(vcpu).unwrap_or(false) => {
                // Its stand-in is in the middle of an interrupt: once it said it.
                lock(&seat.turn).ask.get_or_insert(ask);
            }
            None => {}
            // Whoever asked learns that it did not go.
            Some(Ask::Leave) if !self.line.lock().ways[seat.way()].is_there() => {}
            Some(Ask::Leave) => match self.leave(id, seat, vcpu) {
                Ok(None) => {
                    let comes_back = {
                        let mut turn = lock(&seat.turn);
                        matches!(turn.ask.get_or_insert(Ask::Leave), Ask::Arrive(_))
                    };
                    if comes_back {
                        // Before its stand-in has taken anything.
                        self.before_run(id, vcpu);
                    }
                }
                Ok(Some(state)) => {
                    // Its interrupts are what this thread is woken for from now on.
                    goes_first();
                    if let Err(error) = self.sends_along(id, &state) {
                        return self.fall(&format!("what processor {id} uses: {error:#}"));
                    }
                    seat.top.store(0, Ordering::Release);
                    let head = Head {
                        cpu: id as u32,
                        more: self.own.load(Ordering::Acquire),
                        ..Head::new(Kind::Processor)
                    };
                    let mut talk = self.line.lock();
                    talk.ways[seat.way()].tell(head, &state.encode_to_vec());
                    // From here on its state is the other half's to tell.
                    lock(&seat.own_state).leaves = None;
                    self.forgets(id);
                    self.ends(talk);
                    seat.changed.notify_all();
                    if let Err(error) = self.is_followed(id, &state) {
                        self.fall(&format!("what follows processor {id}: {error:#}"));
                    }
                }
                Err(error) => self.fall(&format!("processor {id} cannot leave: {error:#}")),
            },
            Some(Ask::Arrive(_) | Ask::GoOn(_)) if !standin::is_itself(vcpu) => {
                // The machine started this processor anew meanwhile, and what
                // runs here is it: the one that comes was turned off.
                takes_turns();
                self.is_here(id, seat);
            }
            Some(Ask::Arrive(mut state)) => {
                if self.side == Side::Far {
                    let written_for = arch::WrittenFor::taken(&mut state);
                    // What it knew of the memory stayed where it was.
                    if let Some(at) = written_for.runs_at() {
                        self.map.clears(at);
                    }
                    *lock(&seat.written_for) = written_for;
                }
                let arrived =
                    arch::arrive_processor(vcpu, &state).and_then(|()| arch::pending(&state));
                match arrived {
                    Ok(pending) => lock(&seat.turn).held.extend(pending),
                    Err(error) => {
                        return self.fall(&format!("processor {id} cannot be set: {error:#}"));
                    }
                }
                takes_turns();
                self.is_here(id, seat);
            }
            Some(Ask::GoOn(on)) => {
                let kept::GoesOn {
                    state,
                    was_sent,
                    reads,
                    ..
                } = *on;
                let set = match was_sent {
                    true => arch::arrive_processor(vcpu, &state)
                        .and_then(|()| arch::pending(&state))
                        .map(|pending| lock(&seat.turn).held.extend(pending)),
                    false => arch::go_on_processor(vcpu, &state, reads.is_some()),
                };
                if let Err(error) = set {
                    return self.fall(&format!("processor {id} cannot go on here: {error:#}"));
                }
                *lock(&seat.reads_again) = reads;
                takes_turns();
                self.is_here(id, seat);
            }
        }
    }

    /// Reads what processor `id` is at and puts its stand-in in its place: none
    /// when it cannot leave yet.
    fn leave(
        &self,
        id: usize,
        seat: &Seat,
        vcpu: &VcpuFd,
    ) -> anyhow::Result<Option<saved::Processor>> {
        let mut own = lock(&seat.own_state);
        if lock(&seat.reads_again).is_some() {
            return Ok(None);
        }
        // Looked at with the lock that who sees to a loss takes of each first: either
        // this one stays, or it is found among those that were on their way.
        if self.side == Side::Home && !self.line.lock().ways[seat.way()].is_there() {
            return Ok(None);
        }
        let Some(mut state) = arch::leave_processor(vcpu, &self.host)? else {
            return Ok(None);
        };
        match self.side {
            Side::Far => {
                self.gives_timer_back(seat, &mut state);
                lock(&seat.written_for).given(&mut state);
                own.leaves = Some(Box::new(state.clone()));
            }
            Side::Home => {}
        }
        // It meets it once more, where it goes on.
        seat.breakpoint.store(0, Ordering::Release);
        standin::stand_in(vcpu, id)
            .and_then(|()| standin::wake(&self.vm, id))
            .context("it has no stand-in")?;
        if self.side == Side::Home {
            // The half it goes to may be lost before it has said a word of it, or was
            // since this looked: whoever sees to that takes this lock, and finds it either
            // among those that are there or here still.
            let mut talk = self.line.lock();
            let way = &mut talk.ways[seat.way()];
            if !way.is_there() {
                drop(talk);
                lock(&seat.turn).ask = Some(Ask::Arrive(Box::new(state)));
                self.asked();
                return Ok(None);
            }
            way.known.sent(id as u32, state.clone());
            seat.here.store(false, Ordering::Release);
        } else {
            seat.here.store(false, Ordering::Release);
        }
        Ok(Some(state))
    }

    /// At home, on a processor's own thread, which reads a device: whether that
    /// is the access it was in the middle of on a half that is lost, and home
    /// had made for it. It is not made again then, and what it read is given
    /// `into`.
    pub fn reads_again(&self, id: usize, port: bool, at: u64, into: &mut [u8]) -> bool {
        let Ok(seat) = self.seat(id) else {
            return false;
        };
        let Some(made) = lock(&seat.reads_again).take() else {
            return false;
        };
        seat.unblocks.store(true, Ordering::Release);
        match made {
            Some(made) if (made.port, made.at, made.read.len()) == (port, at, into.len()) => {
                into.copy_from_slice(&made.read);
                true
            }
            made => {
                tracing::debug!(id, ?made, port, at, "home had not made the access");
                false
            }
        }
    }

    /// Processor `id` runs here from now on: what was sent to it on its way
    /// is sent to it now.
    fn is_here(self: &Arc<Self>, id: usize, seat: &Seat) {
        // Whoever reads what it is at finds what was held for it with it.
        let own = lock(&seat.own_state);
        seat.here.store(true, Ordering::Release);
        let mut turn = lock(&seat.turn);
        turn.arriving = false;
        let mut held = std::mem::take(&mut turn.held);
        // A kick that KVM took for it before its state was set is forgotten
        // with that, and one too many does no harm.
        held.push(standin::KICK);
        drop(turn);
        for vector in held {
            if let Err(error) = self.interrupt(id, vector) {
                return self.fall(&format!("{error:#}"));
            }
        }
        drop(own);
        let arrived = Head {
            cpu: id as u32,
            ..Head::new(Kind::Arrived)
        };
        self.say(seat.way(), arrived, &[]);
        seat.changed.notify_all();
    }

    /// The stand-in of processor `id` said this.
    pub fn said(self: &Arc<Self>, id: usize, port: u16, value: u8) {
        let Ok(seat) = self.seat(id) else { return };
        let vector = if port == standin::KICKED {
            standin::KICK
        } else {
            value
        };
        let mut turn = lock(&seat.turn);
        if turn.arriving {
            turn.held.push(vector);
            return;
        }
        drop(turn);
        if !self.passes_on(id, seat, vector)
            && let Err(error) = self.interrupt(id, vector)
        {
            self.fall(&format!("{error:#}"));
        }
    }

    /// Processor `cpu` is on its way here: its thread is had to take it in.
    /// `missed` was sent to it and may not have found it.
    pub(super) fn comes(
        &self,
        cpu: usize,
        state: saved::Processor,
        missed: Vec<u8>,
    ) -> anyhow::Result<()> {
        let seat = self.seat(cpu)?;
        let mut turn = lock(&seat.turn);
        anyhow::ensure!(
            !turn.arriving && !seat.here.load(Ordering::Acquire),
            "processor {cpu} came twice"
        );
        turn.ask = Some(Ask::Arrive(Box::new(state)));
        turn.arriving = true;
        turn.held.extend(missed);
        drop(turn);
        self.asked();
        Ok(())
    }

    /// On the far side: has processor `cpu` go home, unless it is on its way.
    pub(super) fn goes_home(&self, cpu: usize) -> anyhow::Result<()> {
        self.leaves(cpu)?;
        Ok(())
    }

    /// Asks processor `cpu` to leave this side. Whether it is here.
    fn leaves(&self, cpu: usize) -> anyhow::Result<bool> {
        let seat = self.seat(cpu)?;
        let mut turn = lock(&seat.turn);
        if !seat.here.load(Ordering::Acquire) {
            return Ok(false);
        }
        if turn.ask.is_none() {
            turn.ask = Some(Ask::Leave);
            turn.until = Some(Instant::now() + PATIENCE);
            turn.stayed = false;
        }
        drop(turn);
        self.asked();
        Ok(true)
    }

    pub(super) fn asked(&self) {
        *lock(&self.asks) = true;
        self.asked.notify_one();
    }

    /// A thread of its own: interrupts the thread of each processor that is
    /// asked for something until it has seen to it.
    ///
    /// The threads that pass pages never do so themselves, and start no thread
    /// for it. That would take this process's lock of its memory, which a
    /// processor's thread holds while it waits for a page that only they can
    /// bring.
    pub(super) fn call(&self) -> anyhow::Result<()> {
        while !self.is_done() {
            let mut waits = false;
            for (id, seat) in self.seats.iter().enumerate() {
                let Some(seat) = seat else { continue };
                let mut turn = lock(&seat.turn);
                if turn.ask.is_none() {
                    continue;
                }
                if matches!(turn.ask, Some(Ask::Leave))
                    && turn.until.is_some_and(|until| Instant::now() > until)
                {
                    // It was in the middle of something at each look. It stays,
                    // and whoever asked learns that it did.
                    turn.ask = None;
                    turn.stayed = true;
                    seat.stays.store(true, Ordering::Release);
                    tracing::warn!(
                        id,
                        "a processor was never between two instructions it could leave at"
                    );
                    continue;
                }
                drop(turn);
                waits = true;
                seat.nudge();
            }
            if waits {
                std::thread::sleep(NUDGE);
                continue;
            }
            let asks = lock(&self.asks);
            let (mut asks, _) = self
                .asked
                .wait_timeout_while(asks, BEATS, |asks| !*asks)
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            *asks = false;
        }
        Ok(())
    }

    /// At home: makes these moves, all at once: what each took, or why it was
    /// not made.
    pub fn moves(
        self: &Arc<Self>,
        moves: &[need::Move],
    ) -> Vec<(need::Move, anyhow::Result<Duration>)> {
        let _moving = lock(&self.moving);
        self.gate.waits();
        self.moved(moves)
    }

    /// As [`Half::moves`], for one who holds [`Half::moving`].
    pub(super) fn moved(
        self: &Arc<Self>,
        moves: &[need::Move],
    ) -> Vec<(need::Move, anyhow::Result<Duration>)> {
        if moves.iter().any(|step| matches!(step, need::Move::Send(_))) {
            self.learns_tops(false);
        }
        let mut made: Vec<_> = moves.iter().map(|step| (*step, None)).collect();
        let began = Instant::now();
        for (step, done) in &mut made {
            if let Err(error) = self.begins(*step) {
                *done = Some(Err(error));
            }
        }
        while made.iter().any(|(_, done)| done.is_none()) {
            // A half that is lost is seen to once this lets go, and a processor that is to
            // move may wait for a page that comes only then: the moves go on by themselves.
            if self.line.lock().ways.iter().any(Way::is_to_be_seen_to) {
                for (_, done) in made.iter_mut().filter(|(_, done)| done.is_none()) {
                    *done = Some(Err(anyhow::anyhow!(
                        "a half of the machine is lost meanwhile"
                    )));
                }
                break;
            }
            for (step, done) in made.iter_mut().filter(|(_, done)| done.is_none()) {
                *done = match self.is_made(*step, began) {
                    Ok(true) => Some(Ok(began.elapsed())),
                    Ok(false) => None,
                    Err(error) => Some(Err(error)),
                };
            }
            std::thread::sleep(NUDGE);
        }
        made.into_iter()
            .map(|(step, done)| {
                (
                    step,
                    done.unwrap_or_else(|| Err(anyhow::anyhow!("it was not made"))),
                )
            })
            .collect()
    }

    fn begins(self: &Arc<Self>, step: need::Move) -> anyhow::Result<()> {
        match step {
            need::Move::Send(cpu) => {
                anyhow::ensure!(!self.is_done(), "the machine is on one worker");
                anyhow::ensure!(
                    cpu != 0,
                    "the first processor stays: what interrupts it is here"
                );
                anyhow::ensure!(!self.is_away(cpu), "processor {cpu} is away already");
                let way = self
                    .goes_to(cpu)
                    .context("no other worker is there for it")?;
                let seat = self.seat(cpu)?;
                *lock(&seat.answer) = None;
                seat.with.store(way, Ordering::Release);
                self.leaves(cpu)?;
            }
            need::Move::Fetch(cpu) => {
                anyhow::ensure!(self.is_away(cpu), "processor {cpu} is at home");
                let head = Head {
                    cpu: cpu as u32,
                    ..Head::new(Kind::Recall)
                };
                self.say(self.seat(cpu)?.way(), head, &[]);
            }
        }
        Ok(())
    }

    /// Whether the move that `began` then is made.
    fn is_made(&self, step: need::Move, began: Instant) -> anyhow::Result<bool> {
        let (need::Move::Send(cpu) | need::Move::Fetch(cpu)) = step;
        let seat = self.seat(cpu)?;
        let made = match step {
            need::Move::Send(_) => lock(&seat.answer).take().is_some(),
            need::Move::Fetch(_) => seat.here.load(Ordering::Acquire),
        };
        if made {
            return Ok(true);
        }
        if let Some(why) = self.fallen() {
            anyhow::bail!("{why}");
        }
        anyhow::ensure!(
            self.line.lock().ways[seat.way()].is_there(),
            "the half that processor {cpu} goes to or comes from is gone"
        );
        if matches!(step, need::Move::Send(_)) {
            anyhow::ensure!(!lock(&seat.turn).stayed, "processor {cpu} could not leave");
        }
        anyhow::ensure!(
            began.elapsed() < 2 * PATIENCE,
            "processor {cpu} did not arrive"
        );
        Ok(false)
    }
}
