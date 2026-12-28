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
                self.is_here(id, seat);
            }
            Some(Ask::Arrive(state)) => {
                if let Err(error) = arch::arrive_processor(vcpu, &state) {
                    return self.fall(&format!("processor {id} cannot be set: {error:#}"));
                }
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
        let held = std::mem::take(&mut turn.held);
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
    pub(super) fn comes(self: &Arc<Self>, cpu: usize, state: saved::Processor) -> anyhow::Result<()> {
        let seat = self.seat(cpu)?;
        let mut turn = lock(&seat.turn);
        anyhow::ensure!(
            !turn.arriving && !seat.here.load(Ordering::Acquire),
            "processor {cpu} came twice"
        );
        turn.ask = Some(Ask::Arrive(Box::new(state)));
        turn.arriving = true;
        drop(turn);
        let half = self.clone();
        std::thread::Builder::new()
            .name("virtax-arrives".into())
            .spawn(move || {
                while let Ok(seat) = half.seat(cpu)
                    && lock(&seat.turn).arriving
                    && !half.is_done()
                {
                    seat.nudge();
                    std::thread::sleep(NUDGE);
                }
            })?;
        Ok(())
    }

    /// On the far side: has processor `cpu` go home, unless it is on its way.
    pub(super) fn goes_home(self: &Arc<Self>, cpu: usize) -> anyhow::Result<()> {
        let half = self.clone();
        std::thread::Builder::new()
            .name("virtax-recall".into())
            .spawn(move || {
                if let Err(error) = half.leave(cpu) {
                    half.fall(&format!("processor {cpu} cannot leave: {error:#}"));
                }
            })?;
        Ok(())
    }

    /// Has processor `cpu` leave this side, and waits until its state is on
    /// its way.
    fn leave(self: &Arc<Self>, cpu: usize) -> anyhow::Result<()> {
        let seat = self.seat(cpu)?;
        let mut turn = lock(&seat.turn);
        if !seat.here.load(Ordering::Acquire) || matches!(turn.ask, Some(Ask::Leave)) {
            return Ok(());
        }
        anyhow::ensure!(turn.ask.is_none(), "processor {cpu} is on its way already");
        turn.ask = Some(Ask::Leave);
        drop(turn);
        let until = Instant::now() + PATIENCE;
        while seat.here.load(Ordering::Acquire) {
            if let Some(why) = self.fallen() {
                anyhow::bail!("{why}");
            }
            if Instant::now() > until {
                let asked = lock(&seat.turn).ask.take();
                anyhow::ensure!(
                    asked.is_none(),
                    "processor {cpu} was never between two instructions it could leave at"
                );
            }
            seat.nudge();
            std::thread::sleep(NUDGE);
        }
        Ok(())
    }

    fn arrival(self: &Arc<Self>, cpu: usize) -> anyhow::Result<()> {
        let seat = self.seat(cpu)?;
        let until = Instant::now() + PATIENCE;
        let mut answer = lock(&seat.answer);
        while answer.take().is_none() {
            if let Some(why) = self.fallen() {
                anyhow::bail!("{why}");
            }
            anyhow::ensure!(Instant::now() < until, "processor {cpu} did not arrive");
            answer = seat
                .answered
                .wait_timeout(answer, Duration::from_millis(50))
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .0;
        }
        Ok(())
    }

    /// At home: has processor `cpu` go on on the other side. How long it
    /// stood still, from here to there.
    pub fn send(self: &Arc<Self>, cpu: usize) -> anyhow::Result<Duration> {
        let _moving = lock(&self.moving);
        self.sent(cpu)
    }

    fn sent(self: &Arc<Self>, cpu: usize) -> anyhow::Result<Duration> {
        anyhow::ensure!(!self.is_done(), "the machine is on one worker");
        anyhow::ensure!(!self.is_away(cpu), "processor {cpu} is away already");
        *lock(&self.seat(cpu)?.answer) = None;
        let began = Instant::now();
        self.leave(cpu)?;
        self.arrival(cpu)?;
        Ok(began.elapsed())
    }

    /// At home: has processor `cpu` come back.
    pub fn fetch(self: &Arc<Self>, cpu: usize) -> anyhow::Result<Duration> {
        let _moving = lock(&self.moving);
        self.fetched(cpu)
    }

    /// Makes these moves, all at once: what each took, or why it was not made.
    pub fn moves(self: &Arc<Self>, moves: &[need::Move]) -> Vec<(need::Move, anyhow::Result<Duration>)> {
        let _moving = lock(&self.moving);
        if moves.iter().any(|step| matches!(step, need::Move::Send(_))) && !flag("bare") {
            self.learns_tops();
            if let Err(error) = self.sends_code() {
                self.fall(&format!("the kernel's code: {error:#}"));
            }
        }
        std::thread::scope(|scope| {
            let made: Vec<_> = moves
                .iter()
                .map(|step| {
                    let makes = move || match *step {
                        need::Move::Send(cpu) => self.sent(cpu),
                        need::Move::Fetch(cpu) => self.fetched(cpu),
                    };
                    (*step, scope.spawn(makes))
                })
                .collect();
            made.into_iter()
                .map(|(step, made)| {
                    let took = made.join().unwrap_or_else(|_| Err(anyhow::anyhow!("its thread ended")));
                    (step, took)
                })
                .collect()
        })
    }

    pub(super) fn fetched(self: &Arc<Self>, cpu: usize) -> anyhow::Result<Duration> {
        anyhow::ensure!(self.is_away(cpu), "processor {cpu} is at home");
        let seat = self.seat(cpu)?;
        let began = Instant::now();
        self.say(
            Head {
                cpu: cpu as u32,
                ..Head::new(Kind::Recall)
            },
            &[],
        );
        let until = began + PATIENCE;
        while !seat.here.load(Ordering::Acquire) {
            if let Some(why) = self.fallen() {
                anyhow::bail!("{why}");
            }
            anyhow::ensure!(Instant::now() < until, "processor {cpu} did not come back");
            std::thread::sleep(NUDGE);
        }
        Ok(began.elapsed())
    }
}
