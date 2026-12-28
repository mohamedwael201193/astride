//! The devices stay at home: what a processor that is away reads and writes of
//! them is read and written there.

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

impl Half {
    /// On the far side: a processor's access of a port or of a device's
    /// memory, made at home.
    pub fn read(self: &Arc<Self>, id: usize, port: bool, at: u64, into: &mut [u8]) {
        let read = self.access(id, (into.len() as u32) << 1 | u32::from(port), at, &[]);
        into.fill(0xff);
        let length = read.len().min(into.len());
        into[..length].copy_from_slice(&read[..length]);
    }

    /// The processor goes on once the write is done at home: what it writes
    /// to memory after it is seen there after it.
    pub fn write(self: &Arc<Self>, id: usize, port: bool, at: u64, data: &[u8]) {
        self.access(id, u32::from(port), at, data);
    }

    fn access(self: &Arc<Self>, id: usize, how: u32, at: u64, data: &[u8]) -> Vec<u8> {
        let Ok(seat) = self.seat(id) else {
            return Vec::new();
        };
        *lock(&seat.answer) = None;
        self.say(
            HOME,
            Head {
                cpu: id as u32,
                how,
                at,
                ..Head::new(Kind::Io)
            },
            data,
        );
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
            length @ 1..=8 => Err(length as usize),
            length => anyhow::bail!("an access of {length} bytes"),
        };
        let access = Access {
            cpu: head.cpu,
            port: head.how & 1 == 1,
            at: head.at,
            what,
        };
        self.counts.accesses.fetch_add(1, Ordering::Relaxed);
        if let Some(accesses) = &*lock(&self.accesses) {
            let _ = accesses.send((way, access));
        }
        Ok(())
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
                while let Ok((way, access)) = accesses.recv() {
                    let read = run(&access);
                    half.say(
                        way,
                        Head {
                            cpu: access.cpu,
                            ..Head::new(Kind::IoDone)
                        },
                        &read,
                    );
                }
            })?;
        Ok(())
    }
}
