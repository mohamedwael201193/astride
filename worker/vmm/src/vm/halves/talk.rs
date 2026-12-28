//! What one half says to the other. All of it is composed under one lock, in
//! steps: what a step gives up of the memory and what it says of that go
//! together, so nothing said later can overtake it.
//!
//! What changed in the page tables that both halves keep ([`twins`]) goes
//! ahead of whatever the other half could learn of the change by. It is looked
//! for once for each step, at its end, when the last page of the step has been
//! taken from this half's processors.
//!
//! A step never waits for the other half to read: what the connection does not
//! take at once is left to a thread that does nothing else. The two halves
//! would else wait for each other, each with its lock held.

use std::collections::HashMap;
use std::io::{self, Write};
use std::net::TcpStream;
use std::os::fd::AsRawFd;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use super::pages::Pages;
use super::twins::{News, Twins};
use super::wire::{self, Head, Kind};
use crate::vm::bus::lock;

/// The most that may wait for the other half to read it: every page it asked
/// for at once, many times over. A half that asks and does not read is gone.
const MOST: usize = 256 << 20;

pub struct Talk {
    pub pages: Pages,
    pub twins: Twins,
    /// The pages that came to be written, with until when each is kept.
    pub kept: HashMap<u64, Instant>,
    /// When each page that has an ask out was asked for.
    pub since: HashMap<u64, Instant>,
    /// The pages a tick was waiting for, taken out as they come.
    pub awaited: std::collections::HashSet<u64>,
    /// While a tick is under way: the pages its processors asked for.
    pub during: Option<Vec<(u64, super::pages::Need)>>,
    /// Until when, at the most, the ticks under way keep the pages they have:
    /// home's processors tick twenty times as often, and would take each page
    /// back before a tick here is through with it.
    pub held: Option<Instant>,
    /// The pages that ticks are known to use: on the far side.
    pub habit: super::ahead::Habit,
    /// At home, the pages that far may put back still while its copy is old;
    /// on the far side, how many such words it heard.
    pub olds: super::pages::Olds,
    pub heard_olds: u64,
    /// At home, the pages that are sent by themselves once they were written;
    /// on the far side, how the ones that came were used.
    pub feeds: super::feeds::Feeds,
    pub fed: super::feeds::Fed,
    /// Said in this step so far.
    said: Vec<u8>,
    /// What was said in this step may tell of a change in the twins.
    tells: bool,
    /// Composed and not yet taken by the connection.
    queue: Vec<u8>,
    /// The writer has what was before, and takes what is in the queue next.
    behind: bool,
    stream: Option<TcpStream>,
}

impl Talk {
    pub fn new(stream: TcpStream, pages: Pages, twins: Twins) -> Self {
        Self {
            pages,
            twins,
            kept: HashMap::new(),
            since: HashMap::new(),
            awaited: std::collections::HashSet::new(),
            during: None,
            held: None,
            habit: super::ahead::Habit::default(),
            olds: super::pages::Olds::default(),
            heard_olds: 0,
            feeds: super::feeds::Feeds::default(),
            fed: super::feeds::Fed::default(),
            said: Vec::new(),
            tells: false,
            queue: Vec::new(),
            behind: false,
            stream: Some(stream),
        }
    }

    /// Says something the other half learns nothing of the machine by.
    pub fn say(&mut self, head: Head, body: &[u8]) {
        wire::put(&mut self.said, head, body);
    }

    /// Says something the other half may learn of a change by.
    pub fn tell(&mut self, head: Head, body: &[u8]) {
        self.tells = true;
        wire::put(&mut self.said, head, body);
    }

    /// As [`Talk::compose`], with the news of the twins whatever was said.
    pub fn settle(&mut self) {
        self.tells = true;
        self.compose();
    }

    /// Puts what was said so far in its place on the wire, the news of the
    /// twins ahead of it: what is said from now on comes after both.
    pub fn compose(&mut self) {
        if std::mem::take(&mut self.tells) {
            for news in self.twins.news() {
                match news {
                    News::Untwinned(page) => {
                        wire::put(
                            &mut self.queue,
                            Head {
                                at: page,
                                ..Head::new(Kind::Untwin)
                            },
                            &[],
                        );
                    }
                    News::Changed(page, entries) => {
                        let body: Vec<u8> = entries
                            .iter()
                            .flat_map(|(at, entry)| {
                                let mut bytes = [0; 10];
                                bytes[..2].copy_from_slice(&at.to_le_bytes());
                                bytes[2..].copy_from_slice(&entry.to_le_bytes());
                                bytes
                            })
                            .collect();
                        wire::put(
                            &mut self.queue,
                            Head {
                                at: page,
                                ..Head::new(Kind::Changed)
                            },
                            &body,
                        );
                    }
                }
            }
        }
        match self.queue.is_empty() {
            true => std::mem::swap(&mut self.queue, &mut self.said),
            false => self.queue.append(&mut self.said),
        }
    }

    /// Ends the step: what was said goes out, or is left to the writer.
    fn flush(&mut self, writes: &Condvar) -> io::Result<()> {
        self.compose();
        let Some(stream) = &self.stream else {
            self.queue.clear();
            return Ok(());
        };
        if self.queue.is_empty() || self.behind {
            if self.queue.len() > MOST {
                return Err(io::Error::other("it asks and does not read"));
            }
            return Ok(());
        }
        let mut sent = 0;
        while sent < self.queue.len() {
            match at_once(stream, &self.queue[sent..]) {
                Ok(more) => sent += more,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => break,
                Err(error) => return Err(error),
            }
        }
        if sent == self.queue.len() {
            self.queue.clear();
        } else {
            self.queue.drain(..sent);
            self.behind = true;
            writes.notify_one();
        }
        Ok(())
    }

    /// Whether no more than `most` bytes are on their way: what is said now is
    /// heard soon.
    pub fn has_room(&self, most: usize) -> bool {
        let Some(stream) = &self.stream else {
            return true;
        };
        let mut waits: libc::c_int = 0;
        // SAFETY: the order writes one int, which lives through the call.
        let asked = unsafe { libc::ioctl(stream.as_raw_fd(), libc::TIOCOUTQ, &raw mut waits) };
        !self.behind && (asked != 0 || usize::try_from(waits).unwrap_or(0) + self.queue.len() <= most)
    }

    /// The other half is gone: what is said from now on is said to nobody.
    pub fn leave(&mut self) {
        if let Some(stream) = self.stream.take() {
            let _ = stream.shutdown(std::net::Shutdown::Both);
        }
        self.queue.clear();
        self.behind = false;
    }

    /// Nothing more is said. The far half ends the connection once it heard
    /// so, whether or not all of it went at once.
    pub fn close(&mut self) {
        if !self.behind
            && let Some(stream) = self.stream.take()
        {
            let _ = stream.shutdown(std::net::Shutdown::Write);
        }
    }
}

fn at_once(stream: &TcpStream, bytes: &[u8]) -> io::Result<usize> {
    // SAFETY: the bytes live through the call, which reads as many as it is told there are.
    let sent = unsafe {
        libc::send(
            stream.as_raw_fd(),
            bytes.as_ptr().cast(),
            bytes.len(),
            libc::MSG_DONTWAIT | libc::MSG_NOSIGNAL,
        )
    };
    usize::try_from(sent).map_err(|_| io::Error::last_os_error())
}

/// The connection as every thread of this half speaks on it.
pub struct Line {
    talk: Mutex<Talk>,
    writes: Condvar,
}

impl Line {
    pub fn new(talk: Talk) -> Self {
        Self {
            talk: Mutex::new(talk),
            writes: Condvar::new(),
        }
    }

    /// The lock itself: for what says nothing, and for a step that
    /// [`Line::end`] ends.
    pub fn lock(&self) -> std::sync::MutexGuard<'_, Talk> {
        lock(&self.talk)
    }

    /// One step: whatever `step` gives up and says, together.
    pub fn step<R>(&self, step: impl FnOnce(&mut Talk) -> anyhow::Result<R>) -> anyhow::Result<R> {
        let mut talk = self.lock();
        let done = step(&mut talk)?;
        self.end(talk)?;
        Ok(done)
    }

    pub fn end(&self, mut talk: std::sync::MutexGuard<'_, Talk>) -> anyhow::Result<()> {
        talk.flush(&self.writes)
            .map_err(|error| anyhow::anyhow!("the other half is not reached: {error}"))
    }

    /// The writer: sends what the connection did not take at once, until
    /// `over` says that nobody waits for it any more.
    pub fn write(self: &Arc<Self>, over: impl Fn() -> bool) -> anyhow::Result<()> {
        let mut bytes = Vec::new();
        let mut talk = self.lock();
        // What was said before the end is sent still.
        while talk.behind || !over() {
            if !talk.behind || talk.queue.is_empty() {
                talk.behind = false;
                talk = self
                    .writes
                    .wait_timeout(talk, Duration::from_millis(100))
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .0;
                continue;
            }
            std::mem::swap(&mut bytes, &mut talk.queue);
            let Some(mut stream) = talk.stream.as_ref().map(TcpStream::try_clone).transpose()?
            else {
                return Ok(());
            };
            drop(talk);
            stream
                .write_all(&bytes)
                .map_err(|error| anyhow::anyhow!("the other half is not reached: {error}"))?;
            bytes.clear();
            talk = self.lock();
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::io::Read;
    use std::net::TcpListener;

    use super::*;
    use crate::vm::halves::pages::Page;

    fn pair() -> (TcpStream, TcpStream) {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
        let one =
            TcpStream::connect(listener.local_addr().expect("an address")).expect("a connection");
        let (other, _) = listener.accept().expect("its other end");
        (one, other)
    }

    #[test]
    fn a_half_that_does_not_read_holds_up_no_step_and_reads_all_in_order() {
        let (one, mut other) = pair();
        let line = Arc::new(Line::new(Talk::new(
            one,
            Pages::new(1, Page::home()),
            Twins::default(),
        )));
        let writer = line.clone();
        let done = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let over = done.clone();
        let thread = std::thread::spawn(move || {
            writer.write(|| over.load(std::sync::atomic::Ordering::Acquire))
        });
        const SAID: u64 = 6000;
        let began = Instant::now();
        for at in 0..SAID {
            line.step(|talk| {
                talk.say(
                    Head {
                        at,
                        ..Head::new(Kind::Give)
                    },
                    &[at as u8; 4096],
                );
                Ok(())
            })
            .expect("a step");
        }
        assert!(
            began.elapsed() < Duration::from_secs(5),
            "a step waited for the other half"
        );
        for at in 0..SAID {
            let head = wire::receive(&mut other).expect("a head");
            assert_eq!(head.at, at);
            let mut body = [0; 4096];
            other.read_exact(&mut body).expect("a body");
            assert!(body.iter().all(|byte| *byte == at as u8));
        }
        done.store(true, std::sync::atomic::Ordering::Release);
        thread.join().expect("the writer").expect("no fault");
    }
}
