//! How a processor goes from one half to the other, alone, while the others
//! run, and how what its stand-in takes finds it.

use super::*;

/// What a processor's thread is asked to do before it next runs.
pub(super) enum Ask {
    Leave,
    Arrive(Box<saved::Processor>),
}

#[derive(Default)]
pub(super) struct Turn {
    pub ask: Option<Ask>,
    /// Until when it is asked to leave.
    pub until: Option<Instant>,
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
        self.hears_vector(seat, vector);
        let mut turn = lock(&seat.turn);
        seat.notes(if turn.arriving { "held" } else if seat.here.load(Ordering::Acquire) { "to it" } else { "to its stand-in" }, u32::from(vector)); // DEBUG
        if turn.arriving {
            turn.held.push(vector);
            return Ok(());
        }
        drop(turn);
        let took = self.vm
            .signal_msi(message(vector, cpu))
            .with_context(|| format!("cannot pass vector {vector} on to processor {cpu}"))?;
        if took != 1 { seat.notes("NOT TAKEN", u32::from(vector) << 8 | took as u32 & 255); } // DEBUG
        Ok(())
    }

    /// The thread of processor `id` runs here: what interrupts it.
    pub fn sits(&self, id: usize) {
        if let Ok(seat) = self.seat(id) {
            seat.task.store(crate::vm::vcpu::task(), Ordering::Release);
        }
    }

    /// On a processor's own thread: the machine met a breakpoint at `at`.
    pub fn meets_breakpoint(&self, vcpu: &VcpuFd, at: u64) -> anyhow::Result<()> {
        // The place may be a page that has to come: nothing is held meanwhile.
        let map = self.line.lock().twins.map().clone();
        let next = arch::meets_breakpoint(vcpu, at, |at| map.byte(at))?;
        tracing::trace!(at, ?next, "a breakpoint");
        Ok(())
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
        if seat.dump.swap(false, Ordering::AcqRel) { let _ = self.dumps(id, seat, vcpu); } // DEBUG
        if seat.says_top.swap(false, Ordering::AcqRel)
            && let Ok(sregs) = vcpu.get_sregs()
        {
            seat.top.store(sregs.cr3, Ordering::Release);
        }
        // The lock is let go before anything is done: KVM writes into the
        // machine's memory for some of it, and a page that has to come needs
        // the thread that hears the other half, which takes this lock.
        let ask = lock(&seat.turn).ask.take();
        if ask.is_some() {
            // An access of a device that KVM has begun ends on this side.
            crate::vm::vcpu::settle(vcpu);
        }
        match ask {
            Some(ask @ Ask::Arrive(_)) if arch::is_busy(vcpu).unwrap_or(false) => {
                // Its stand-in is in the middle of an interrupt: once it said it.
                lock(&seat.turn).ask.get_or_insert(ask);
            }
            None => {}
            Some(Ask::Leave) => match arch::leave_processor(vcpu, &self.host) {
                Ok(None) => {
                    lock(&seat.turn).ask.get_or_insert(Ask::Leave);
                }
                Ok(Some(mut state)) => {
                    seat.notes("LEFT", vcpu.get_mp_state().map_or(99, |state| state.mp_state)); // DEBUG
                    if self.side == Side::Far {
                        arch::let_timer(&mut state);
                    }
                    if let Err(error) = standin::stand_in(vcpu, id).and_then(|()| standin::wake(&self.vm, id)) {
                        return self.fall(&format!("processor {id} has no stand-in: {error:#}"));
                    }
                    seat.here.store(false, Ordering::Release);
                    // Its interrupts are what this thread is woken for from now on.
                    goes_first();
                    if !flag("bare") { // DEBUG
                    if let Err(error) = self.sends_along(id, &state) {
                        return self.fall(&format!("what processor {id} uses: {error:#}"));
                    }
                    } // DEBUG
                    seat.top.store(0, Ordering::Release);
                    self.say(
                        Head {
                            cpu: id as u32,
                            ..Head::new(Kind::Processor)
                        },
                        &state.encode_to_vec(),
                    );
                    seat.changed.notify_all();
                }
                Err(error) => self.fall(&format!("processor {id} cannot be read: {error:#}")),
            },
            Some(Ask::Arrive(_)) if !standin::is_itself(vcpu) => {
                // The machine started this processor anew meanwhile, and what
                // runs here is it: the one that comes was turned off.
                takes_turns();
                self.is_here(id, seat);
            }
            Some(Ask::Arrive(state)) => {
                if let Err(error) = arch::arrive_processor(vcpu, &state) {
                    return self.fall(&format!("processor {id} cannot be set: {error:#}"));
                }
                takes_turns();
                self.is_here(id, seat);
            }
        }
    }

    fn dumps(&self, id: usize, seat: &Seat, vcpu: &VcpuFd) -> anyhow::Result<()> { let r = vcpu.get_regs()?; let s = vcpu.get_sregs()?; let l = vcpu.get_lapic()?; let e = vcpu.get_vcpu_events()?; let w = |at: usize| u32::from_le_bytes([l.regs[at] as u8, l.regs[at + 1] as u8, l.regs[at + 2] as u8, l.regs[at + 3] as u8]); let bits = |at: usize| (0..256).filter(|v| w(at + v / 32 * 16) >> (v % 32) & 1 == 1).collect::<Vec<usize>>(); let now = arch::time_here().wrapping_add(arch::time_offset(vcpu)?); let d = arch::deadline(vcpu)?; eprintln!("STATE {:?} {{\"cpu\":{id},\"here\":{},\"rip\":{},\"rsp\":{},\"rbp\":{},\"rax\":{},\"rbx\":{},\"rcx\":{},\"rdx\":{},\"rsi\":{},\"rdi\":{},\"r8\":{},\"r9\":{},\"r10\":{},\"r11\":{},\"r12\":{},\"r13\":{},\"r14\":{},\"r15\":{},\"rflags\":{},\"cr3\":{},\"cpl\":{},\"mp\":{},\"irr\":{:?},\"isr\":{:?},\"lvtt\":{},\"tpr\":{},\"tsc\":{now},\"deadline\":{d},\"events\":[{},{},{},{},{},{}]}}", self.side, seat.here.load(Ordering::Acquire), r.rip, r.rsp, r.rbp, r.rax, r.rbx, r.rcx, r.rdx, r.rsi, r.rdi, r.r8, r.r9, r.r10, r.r11, r.r12, r.r13, r.r14, r.r15, r.rflags, s.cr3, s.cs.dpl, vcpu.get_mp_state()?.mp_state, bits(0x200), bits(0x100), w(0x320), w(0x80), e.interrupt.injected, e.interrupt.nr, e.exception.injected, e.exception.nr, e.nmi.masked, e.interrupt.shadow); Ok(()) } // DEBUG

    /// Processor `id` runs here from now on: what was sent to it on its way
    /// is sent to it now.
    fn is_here(self: &Arc<Self>, id: usize, seat: &Seat) {
        seat.here.store(true, Ordering::Release);
        seat.notes("HERE", 0); // DEBUG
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
        self.say(
            Head {
                cpu: id as u32,
                ..Head::new(Kind::Arrived)
            },
            &[],
        );
        seat.changed.notify_all();
    }

    /// The stand-in of processor `id` said this.
    pub fn said(self: &Arc<Self>, id: usize, port: u16, value: u8) {
        let Ok(seat) = self.seat(id) else { return };
        let vector = if port == standin::KICKED { standin::KICK } else { value };
        self.counts.interrupts.fetch_add(1, Ordering::Relaxed);
        let mut turn = lock(&seat.turn);
        seat.notes(if turn.arriving { "said and held" } else { "said" }, u32::from(vector)); // DEBUG
        if turn.arriving {
            turn.held.push(vector);
            return;
        }
        drop(turn);
        let head = Head {
            cpu: id as u32,
            how: u32::from(vector),
            ..Head::new(Kind::Interrupt)
        };
        self.say(head, &[]);
    }

    /// Processor `cpu` is on its way here: its thread is had to take it in.
    pub(super) fn comes(&self, cpu: usize, state: saved::Processor) -> anyhow::Result<()> {
        let seat = self.seat(cpu)?;
        let mut turn = lock(&seat.turn);
        anyhow::ensure!(
            !turn.arriving && !seat.here.load(Ordering::Acquire),
            "processor {cpu} came twice"
        );
        turn.ask = Some(Ask::Arrive(Box::new(state)));
        turn.arriving = true;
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
        }
        drop(turn);
        self.asked();
        Ok(true)
    }

    fn asked(&self) {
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
                if matches!(turn.ask, Some(Ask::Leave)) && turn.until.is_some_and(|until| Instant::now() > until) {
                    // It was in the middle of something at each look. It stays,
                    // and whoever asked learns that it did.
                    turn.ask = None;
                    seat.stays.store(true, Ordering::Release);
                    tracing::warn!(id, "a processor was never between two instructions it could leave at");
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

    /// At home: has processor `cpu` go on on the other side. How long it
    /// stood still, from here to there.
    pub fn send(self: &Arc<Self>, cpu: usize) -> anyhow::Result<Duration> {
        self.moves(&[need::Move::Send(cpu)]).remove(0).1
    }

    /// At home: has processor `cpu` come back.
    pub fn fetch(self: &Arc<Self>, cpu: usize) -> anyhow::Result<Duration> {
        self.moves(&[need::Move::Fetch(cpu)]).remove(0).1
    }

    /// Makes these moves, all at once: what each took, or why it was not made.
    pub fn moves(self: &Arc<Self>, moves: &[need::Move]) -> Vec<(need::Move, anyhow::Result<Duration>)> {
        let _moving = lock(&self.moving);
        self.moved(moves)
    }

    /// As [`Half::moves`], for one who holds [`Half::moving`].
    pub(super) fn moved(self: &Arc<Self>, moves: &[need::Move]) -> Vec<(need::Move, anyhow::Result<Duration>)> {
        if moves.iter().any(|step| matches!(step, need::Move::Send(_))) && !flag("bare") {
            self.learns_tops();
            if let Err(error) = self.sends_code() {
                self.fall(&format!("the kernel's code: {error:#}"));
            }
        }
        let mut made: Vec<_> = moves.iter().map(|step| (*step, None)).collect();
        let began = Instant::now();
        for (step, done) in &mut made {
            if let Err(error) = self.begins(*step) {
                *done = Some(Err(error));
            }
        }
        while made.iter().any(|(_, done)| done.is_none()) {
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
            .map(|(step, done)| (step, done.unwrap_or_else(|| Err(anyhow::anyhow!("it was not made")))))
            .collect()
    }

    fn begins(self: &Arc<Self>, step: need::Move) -> anyhow::Result<()> {
        match step {
            need::Move::Send(cpu) => {
                anyhow::ensure!(!self.is_done(), "the machine is on one worker");
                anyhow::ensure!(cpu != 0, "the first processor stays: what interrupts it is here");
                anyhow::ensure!(!self.is_away(cpu), "processor {cpu} is away already");
                *lock(&self.seat(cpu)?.answer) = None;
                self.leaves(cpu)?;
            }
            need::Move::Fetch(cpu) => {
                anyhow::ensure!(self.is_away(cpu), "processor {cpu} is at home");
                let head = Head { cpu: cpu as u32, ..Head::new(Kind::Recall) };
                self.say(head, &[]);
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
        if matches!(step, need::Move::Send(_)) && seat.here.load(Ordering::Acquire) {
            // One that could not leave in time is asked no more.
            anyhow::ensure!(lock(&seat.turn).ask.is_some(), "processor {cpu} could not leave");
        }
        anyhow::ensure!(began.elapsed() < 2 * PATIENCE, "processor {cpu} did not arrive");
        Ok(false)
    }
}
