//! A line of its own from the worker to the vmm of a machine that is kept.
//!
//! What a kept machine sends waits for a save, and for each save the machine is held still: it stops, says what
//! it is at, and runs on. As three orders over gRPC these took two milliseconds where the vmm needed less than one: each
//! order goes through a stream, a task and a thread on both sides. Here one thread of the vmm listens to
//! one worker, and what is said is a byte or two:
//!
//! - *hold*: the machine is held still, and the vmm says so at once, so that the worker reads meanwhile what the
//!   machine wrote. Then it says what the machine is at.
//! - *go on*: the machine runs on. The worker need not wait for that to be said.
//!
//! If the worker ends while it holds the machine still, the line ends with it, and the vmm has the machine run on: no
//! machine stands still for a worker that is gone.
//!
//! The line has a name that is in no directory and goes with the vmm. Only who runs as the vmm does may speak on it. A vmm of
//! a build before has none: the worker gives it the three orders then.

use std::io::{self, Read as _, Write as _};
use std::os::fd::AsRawFd as _;
use std::os::linux::net::SocketAddrExt as _;
use std::os::unix::ffi::OsStrExt as _;
use std::os::unix::net::{SocketAddr, UnixListener, UnixStream};
use std::path::Path;

use sha2::{Digest as _, Sha256};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

use crate::orders::Orders;

const HOLD: u8 = b'h';
/// Hold it where it is, on several workers.
const HOLD_APART: u8 = b'a';
const GO_ON: u8 = b'g';

const DONE: u8 = 0;
const REFUSED: u8 = 1;
/// The most that is said at once: a state is some tens of KiB.
const MOST: u32 = 64 << 20;

/// The name of the line to the vmm whose orders come at `orders`.
fn name(orders: &Path) -> io::Result<SocketAddr> {
    // A name has room for a hundred bytes, and a path may have more.
    let of = Sha256::digest(orders.as_os_str().as_bytes());
    let mut name = b"virtax-holds-".to_vec();
    for byte in &of[..16] {
        write!(name, "{byte:02x}")?;
    }
    SocketAddr::from_abstract_name(name)
}

/// Whether whoever is at the other end runs as this process does, or as root.
fn is_trusted(stream: &UnixStream) -> bool {
    let mut peer = libc::ucred {
        pid: 0,
        uid: u32::MAX,
        gid: u32::MAX,
    };
    let mut length = libc::socklen_t::try_from(size_of::<libc::ucred>()).unwrap_or(0);
    // SAFETY: the kernel writes at most `length` bytes of a ucred into one, on an open socket; geteuid takes nothing.
    let (asked, own) = unsafe {
        let asked = libc::getsockopt(
            stream.as_raw_fd(),
            libc::SOL_SOCKET,
            libc::SO_PEERCRED,
            (&raw mut peer).cast(),
            &raw mut length,
        );
        (asked, libc::geteuid())
    };
    asked == 0 && (peer.uid == 0 || peer.uid == own)
}

/// Takes the line of the vmm whose orders come at `at`, from now until the vmm ends.
pub fn serves(orders: &Orders, at: &Path) -> io::Result<()> {
    let listener = UnixListener::bind_addr(&name(at)?)?;
    let (orders, runtime) = (orders.clone(), tokio::runtime::Handle::current());
    let listens = move || {
        for stream in listener.incoming() {
            let stream = match stream {
                Ok(stream) => stream,
                Err(error) => {
                    tracing::warn!(%error, "nobody is heard on the line for holds");
                    std::thread::sleep(std::time::Duration::from_secs(1));
                    continue;
                }
            };
            if !is_trusted(&stream) {
                tracing::warn!("somebody else spoke on the line for holds, and is not heard");
                continue;
            }
            let (orders, runtime) = (orders.clone(), runtime.clone());
            let attends = move || {
                let _entered = runtime.enter();
                attends(&orders, stream);
            };
            if let Err(error) = std::thread::Builder::new()
                .name("holds".into())
                .spawn(attends)
            {
                tracing::warn!(%error, "no thread takes the line for holds");
            }
        }
    };
    std::thread::Builder::new()
        .name("holds-line".into())
        .spawn(listens)
        .map(drop)
}

fn says(mut stream: &UnixStream, how: u8, what: &[u8]) -> io::Result<()> {
    let length = u32::try_from(what.len()).map_err(io::Error::other)?;
    let mut head = [how, 0, 0, 0, 0];
    head[1..].copy_from_slice(&length.to_le_bytes());
    stream.write_all(&head)?;
    stream.write_all(what)
}

fn answers<T>(
    stream: &UnixStream,
    done: &Result<T, tonic::Status>,
    what: impl Fn(&T) -> &[u8],
) -> io::Result<()> {
    match done {
        Ok(done) => says(stream, DONE, what(done)),
        Err(status) => says(stream, REFUSED, status.message().as_bytes()),
    }
}

/// One worker, until it goes.
fn attends(orders: &Orders, mut stream: UnixStream) {
    let mut is_held = false;
    let mut once = || -> io::Result<()> {
        let mut order = [0];
        stream.read_exact(&mut order)?;
        match order[0] {
            HOLD | HOLD_APART => {
                let held = orders.holds_still(order[0] == HOLD_APART);
                is_held |= held.is_ok();
                answers(&stream, &held, |()| &[])?;
                if held.is_ok() {
                    answers(&stream, &orders.is_at(), |state| state)?;
                }
                Ok(())
            }
            GO_ON => {
                let goes = orders.goes_on();
                is_held &= goes.is_err();
                answers(&stream, &goes, |()| &[])
            }
            _ => Err(io::ErrorKind::InvalidData.into()),
        }
    };
    while once().is_ok() {}
    if is_held {
        tracing::warn!("the worker went while it held the machine still, which runs on");
        if let Err(status) = orders.goes_on() {
            tracing::error!("the machine does not run on: {}", status.message());
        }
    }
}

/// The worker's end of the line.
pub struct Line {
    stream: tokio::net::UnixStream,
    /// It was told to go on, and has not said that it did.
    owes: bool,
}

impl Line {
    /// The line to the vmm whose orders come at `orders`, if it has one.
    pub fn to(orders: &Path) -> io::Result<Self> {
        let stream = UnixStream::connect_addr(&name(orders)?)?;
        stream.set_nonblocking(true)?;
        Ok(Self {
            stream: tokio::net::UnixStream::from_std(stream)?,
            owes: false,
        })
    }

    async fn hears(&mut self) -> anyhow::Result<Vec<u8>> {
        let mut head = [0; 5];
        self.stream.read_exact(&mut head).await?;
        let [how, length @ ..] = head;
        let length = u32::from_le_bytes(length);
        anyhow::ensure!(length <= MOST, "the vmm says what is no answer");
        let mut what = vec![0; length as usize];
        self.stream.read_exact(&mut what).await?;
        anyhow::ensure!(how == DONE, "{}", String::from_utf8_lossy(&what));
        Ok(what)
    }

    /// Holds the machine still, where it is if `apart`: it is as this returns. Then [`Line::is_at`] and
    /// [`Line::goes_on`], in this order. Refused, the machine runs as before.
    pub async fn holds(&mut self, apart: bool) -> anyhow::Result<()> {
        self.went_on().await?;
        let order = if apart { HOLD_APART } else { HOLD };
        self.stream.write_all(&[order]).await?;
        self.hears().await.map(drop)
    }

    /// What the machine is at that is held still.
    pub async fn is_at(&mut self) -> anyhow::Result<Vec<u8>> {
        self.hears().await
    }

    /// Has it run on. [`Line::went_on`] says whether it did.
    pub async fn goes_on(&mut self) -> io::Result<()> {
        self.owes = true;
        self.stream.write_all(&[GO_ON]).await
    }

    pub async fn went_on(&mut self) -> anyhow::Result<()> {
        if std::mem::take(&mut self.owes) {
            self.hears().await?;
        }
        Ok(())
    }
}
