//! The devices stay at home: what a processor that is away reads and writes of
//! them is read and written there, once whatever becomes of the half that it is
//! on ([`super::kept`]).

use super::memory::HOME;
use super::*;

/// One access of a device by a processor that is away.
pub struct Access {
    pub cpu: u32,
    pub port: bool,
    pub at: u64,
    /// What is written, or how many bytes are read.
    pub what: Result<Vec<u8>, usize>,
}

/// What the thread that makes the accesses is given, in order.
pub(super) enum Turn {
    /// By the half at the other end of a way, with its number among its
    /// processor's.
    Access(usize, u64, Access),
    /// All before it were made.
    Reached(std::sync::mpsc::Sender<()>),
}

/// How many bytes one read of a device may be: of its memory what one instruction reads,
/// and of a port as many as KVM reads ahead for an instruction that repeats, up to a page.
fn may_read(port: bool, length: u32) -> anyhow::Result<usize> {
    let most = if port { wire::PAGE as u32 } else { 8 };
    anyhow::ensure!((1..=most).contains(&length), "an access of {length} bytes");
    Ok(length as usize)
}

impl Half {
    /// On the far side: a processor's access of a port or of a device's
    /// memory, made at home.
    pub fn read(self: &Arc<Self>, id: usize, port: bool, at: u64, into: &mut [u8]) {
        let read = self.access(id, (into.len() as u32) << 1 | u32::from(port), at, &[]);
        into.fill(0xff);
        let length = read.len().min(into.len());
        into[..length].copy_from_slice(&read[..length]);
    }

    /// What the processor writes is over for it: it is known to have been
    /// written from here on, by whoever reads what the processor is at. Said on
    /// its thread, before it is seen to be out of the machine.
    pub fn has_written(&self, id: usize, written: Vec<(bool, u64, Vec<u8>)>) {
        if let Ok(seat) = self.seat(id) {
            let written = written.into_iter();
            *lock(&seat.writes) = written
                .map(|(port, at, what)| proto::HalvesWrite { port, at, what })
                .collect();
        }
    }

    /// The processor goes on once the write is done at home: what it writes
    /// to memory after it is seen there after it.
    pub fn write(self: &Arc<Self>, id: usize) {
        let Ok(seat) = self.seat(id) else { return };
        let next = || lock(&seat.writes).front().cloned();
        while let Some(write) = next() {
            self.access(id, u32::from(write.port), write.at, &write.what);
            if self.is_done() {
                break;
            }
        }
    }

    fn access(self: &Arc<Self>, id: usize, how: u32, at: u64, data: &[u8]) -> Vec<u8> {
        let Ok(seat) = self.seat(id) else {
            return Vec::new();
        };
        *lock(&seat.answer) = None;
        let number = seat.accesses.fetch_add(1, Ordering::AcqRel) + 1;
        // Were this half lost now, home would have the processor wait for this read to
        // come out once more, and take no interrupt before. One that KVM answers there
        // never comes out: it is simply made again.
        if how >> 1 != 0 && !crate::vm::arch::ioapic::is_kvms(how & 1 != 0, at) {
            seat.reads.store(number, Ordering::Release);
        }
        let head = Head {
            cpu: id as u32,
            how,
            at,
            more: number,
            ..Head::new(Kind::Io)
        };
        let mut talk = self.line.lock();
        talk.ways[HOME].tell(head, data);
        // It is home's to make from now on.
        if how >> 1 == 0 {
            lock(&seat.writes).pop_front();
        }
        self.ends(talk);
        let mut answer = lock(&seat.answer);
        loop {
            if let Some(read) = answer.take() {
                return read;
            }
            if self.is_over() || self.fallen().is_some() {
                return Vec::new();
            }
            answer = seat
                .answered
                .wait_timeout(answer, Duration::from_millis(100))
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .0;
        }
    }

    /// At home: a processor that is away reads or writes a device.
    pub(super) fn hear_of_access(
        &self,
        way: usize,
        head: &Head,
        from: &mut impl std::io::Read,
    ) -> anyhow::Result<()> {
        anyhow::ensure!(self.side == Side::Home, "the devices are at home");
        let what = match head.how >> 1 {
            0 => Ok(wire::body(from, head)?),
            length => Err(may_read(head.how & 1 == 1, length)?),
        };
        let access = Access {
            cpu: head.cpu,
            port: head.how & 1 == 1,
            at: head.at,
            what,
        };
        self.counts.accesses.fetch_add(1, Ordering::Relaxed);
        if let Some(accesses) = &*lock(&self.accesses) {
            let _ = accesses.send(Turn::Access(way, head.more, access));
        }
        Ok(())
    }

    /// At home: every access that was asked for by now has been made.
    pub(super) fn all_made(&self, within: Duration) -> anyhow::Result<()> {
        let (made, all) = std::sync::mpsc::channel();
        let accesses = lock(&self.accesses).clone();
        let accesses = accesses.context("no device is reached any more")?;
        accesses
            .send(Turn::Reached(made))
            .context("the thread that serves the devices has ended")?;
        all.recv_timeout(within)
            .context("a device does not answer")?;
        Ok(())
    }

    /// As [`Half::all_made`], for whoever sees to a loss: a device that waits for the machine to
    /// run again is not one that does not answer.
    pub(super) fn all_made_as_it_runs(&self, within: Duration) -> anyhow::Result<()> {
        let (made, all) = std::sync::mpsc::channel();
        let accesses = lock(&self.accesses).clone();
        let accesses = accesses.context("no device is reached any more")?;
        accesses
            .send(Turn::Reached(made))
            .context("the thread that serves the devices has ended")?;
        let mut runs = point::Runs::since(Instant::now());
        loop {
            match all.recv_timeout(Duration::from_millis(1)) {
                Ok(()) => return Ok(()),
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                Err(error) => return Err(error).context("a device does not answer"),
            }
            let is_held = self.held.load(Ordering::Acquire);
            anyhow::ensure!(
                !runs.is_over(Instant::now(), is_held, within),
                "a device does not answer"
            );
        }
    }

    /// At home: whether what a processor asked of a device on a half that is gone could be
    /// made to its end.
    pub(super) fn reaches_devices(&self) -> bool {
        lock(&self.accesses).is_some()
    }

    /// At home: makes an access that a processor made on a half that is lost
    /// before it had said so.
    pub(super) fn makes(&self, way: usize, access: Access) {
        if let Some(accesses) = &*lock(&self.accesses) {
            let _ = accesses.send(Turn::Access(way, 0, access));
        }
    }

    /// No processor away reaches a device any more: the thread that served them
    /// ends, and lets go of the devices it had for that.
    pub(super) fn serves_no_more(&self) {
        *lock(&self.accesses) = None;
    }

    /// At home: `run` makes the accesses the far processors ask for, in
    /// order, on a thread of its own.
    pub(super) fn serve(
        self: &Arc<Self>,
        run: impl Fn(&Access) -> Vec<u8> + Send + 'static,
    ) -> std::io::Result<()> {
        let (sender, accesses) = std::sync::mpsc::channel();
        *lock(&self.accesses) = Some(sender);
        let half = self.clone();
        std::thread::Builder::new()
            .name("virtax-far-io".into())
            .spawn(move || {
                while let Ok(turn) = accesses.recv() {
                    let (way, number, access) = match turn {
                        Turn::Access(way, number, access) => (way, number, access),
                        Turn::Reached(reached) => {
                            let _ = reached.send(());
                            continue;
                        }
                    };
                    let read = run(&access);
                    let head = Head {
                        cpu: access.cpu,
                        ..Head::new(Kind::IoDone)
                    };
                    let mut talk = half.line.lock();
                    let way = &mut talk.ways[way];
                    if access.what.is_err() {
                        // Its processor may come to it once more, elsewhere.
                        let made = kept::Made {
                            number,
                            port: access.port,
                            at: access.at,
                            read: read.clone(),
                        };
                        way.known.made(access.cpu, made);
                    }
                    way.tell(head, &read);
                    half.ends(talk);
                }
            })?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_port_may_be_read_by_an_instruction_that_repeats() {
        // `rep insb` comes out once with all that KVM reads ahead.
        for length in [1, 4, 8, 64, 1024, 4096] {
            assert_eq!(may_read(true, length).expect("a read"), length as usize);
        }
        assert!(may_read(true, 0).is_err() && may_read(true, 4097).is_err());
        assert_eq!(may_read(false, 8).expect("a read"), 8);
        assert!(
            may_read(false, 9).is_err(),
            "no instruction reads as much of a device"
        );
    }
}
