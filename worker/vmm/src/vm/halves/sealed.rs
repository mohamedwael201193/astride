//! The line between two halves, sealed: whoever listens to it cannot read the
//! machine's memory, and nobody who was not given the key can change it or be a
//! half of the machine.
//!
//! The key is made by the lending vmm for this machine and this once, and
//! reaches the machine's home over the workers' own channel, as all that workers
//! say to one another does. It never goes over this line. So this line is as safe
//! as that channel is against somebody who can change what goes through it, and
//! safer against somebody who only listens to it. Both sides make a pair of keys for the connection alone
//! (X25519), and each shows with the given one that it saw the public parts of
//! both, and which side it is. What they have in common, and the given key,
//! make a key for each direction: so neither a line that was listened to and
//! kept, nor the given key found later, opens anything.
//!
//! What is said goes in records of at most [`MOST`] bytes, sealed one after
//! the other (AES-256-GCM): each is numbered, so none can be left out, said
//! twice or put before another. One that does not open is the connection's
//! end. A line that ends without its last word is a half that is lost, sealed
//! or not. Whoever carries the line can end it so at any time: nothing here
//! could keep them from it.

use std::io::{self, Read, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

use anyhow::Context;
use ring::{aead, agreement, hkdf, hmac};

/// The most that one record holds: nothing of it is used before all of it is
/// here and opened, and the first page of many is not to wait for the last.
const MOST: usize = 16 << 10;
/// Before each record goes how long it is, and after it what shows it whole.
const LENGTH: usize = 4;
const TAG: usize = 16;
/// How many records one key seals: well below what is safe for AES-GCM with
/// records of this size (RFC 8446, 5.5).
const RECORDS: u64 = 1 << 23;
/// How much is read of the connection at once.
pub const AT_ONCE: usize = 256 << 10;

const PUBLIC: usize = 32;
/// Said first, that no other program is taken for one of these.
const NAMED: &[u8; 16] = b"virtax halves 2\n";
/// So much whoever comes to a lender says first.
pub const GREETS: usize = NAMED.len() + PUBLIC + SHOWS;
/// What shows that whoever said something has the key.
const SHOWS: usize = 32;

fn comes_for(what: &str, public: &[u8]) -> Vec<u8> {
    [b"home comes for ", what.as_bytes(), b"\n", public].concat()
}

/// Whether this is the first word of one that has the key and comes for `what`. It is
/// looked at before anything is done for whoever came.
pub fn is_greeting(said: &[u8; GREETS], key: &[u8], what: &str) -> bool {
    let (named, rest) = said.split_at(NAMED.len());
    let (public, shown) = rest.split_at(PUBLIC);
    let given = hmac::Key::new(hmac::HMAC_SHA256, key);
    named == NAMED && hmac::verify(&given, &comes_for(what, public), shown).is_ok()
}

/// Who is at which end.
#[derive(Clone, Copy, PartialEq, Eq)]
enum End {
    Home,
    Lender,
}

impl End {
    fn name(self) -> &'static [u8] {
        match self {
            Self::Home => b"home",
            Self::Lender => b"lender",
        }
    }
}

/// The key of one direction, and the ones after it.
struct Key {
    secret: hkdf::Prk,
    key: aead::LessSafeKey,
    /// How many records it was used for so far, or the ones before it were.
    many: u64,
}

struct Bytes(usize);

impl hkdf::KeyType for Bytes {
    fn len(&self) -> usize {
        self.0
    }
}

fn expanded(secret: &hkdf::Prk, what: &[&[u8]]) -> io::Result<[u8; 32]> {
    let mut key = [0; 32];
    secret
        .expand(what, Bytes(key.len()))
        .and_then(|expanded| expanded.fill(&mut key))
        .map_err(|_| io::Error::other("no key for the line"))?;
    Ok(key)
}

fn broken(what: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, what)
}

impl Key {
    fn new(secret: &[u8; 32]) -> io::Result<Self> {
        let secret = hkdf::Prk::new_less_safe(hkdf::HKDF_SHA256, secret);
        let key = expanded(&secret, &[b"record"])?;
        let key = aead::UnboundKey::new(&aead::AES_256_GCM, &key)
            .map_err(|_| io::Error::other("no key for the line"))?;
        Ok(Self {
            secret,
            key: aead::LessSafeKey::new(key),
            many: 0,
        })
    }

    /// The number of the next record: each has one of its own, and so has the
    /// key that seals it.
    fn next(&mut self) -> io::Result<aead::Nonce> {
        if self.many > 0 && self.many.is_multiple_of(RECORDS) {
            let many = self.many;
            *self = Self::new(&expanded(&self.secret, &[b"next"])?)?;
            self.many = many;
        }
        let mut nonce = [0; aead::NONCE_LEN];
        nonce[..8].copy_from_slice(&self.many.to_le_bytes());
        self.many += 1;
        Ok(aead::Nonce::assume_unique_for_key(nonce))
    }
}

/// Seals what this side says.
pub struct Seals(Key);

impl Seals {
    /// Seals all of `said` as it is to go over the wire, after what is in `to`
    /// already.
    pub fn seal(&mut self, said: &[u8], to: &mut Vec<u8>) -> io::Result<()> {
        to.reserve(said.len() + said.len().div_ceil(MOST) * (LENGTH + TAG));
        for some in said.chunks(MOST) {
            let length = (some.len() as u32).to_le_bytes();
            to.extend_from_slice(&length);
            let from = to.len();
            to.extend_from_slice(some);
            let nonce = self.0.next()?;
            let tag = self
                .0
                .key
                .seal_in_place_separate_tag(nonce, aead::Aad::from(length), &mut to[from..])
                .map_err(|_| io::Error::other("what is said cannot be sealed"))?;
            to.extend_from_slice(tag.as_ref());
        }
        Ok(())
    }
}

/// Opens what the other side says.
struct Opens(Key);

/// What was read of the connection, and what of it was opened and not heard
/// yet.
pub struct Heard {
    stream: TcpStream,
    opens: Opens,
    sealed: Box<[u8]>,
    from: usize,
    to: usize,
    opened: Vec<u8>,
    heard: usize,
}

impl Heard {
    fn new(stream: TcpStream, opens: Opens) -> Self {
        Self {
            stream,
            opens,
            sealed: vec![0; AT_ONCE].into(),
            from: 0,
            to: 0,
            opened: Vec::with_capacity(AT_ONCE),
            heard: 0,
        }
    }

    pub fn stream(&self) -> &TcpStream {
        &self.stream
    }

    /// What is here and not heard yet.
    pub fn buffer(&self) -> &[u8] {
        &self.opened[self.heard..]
    }

    /// The first record that is here whole, as where it begins and how long it
    /// is.
    fn record(&self) -> io::Result<Option<(usize, usize)>> {
        let sealed = &self.sealed[self.from..self.to];
        let Some((length, rest)) = sealed.split_first_chunk::<LENGTH>() else {
            return Ok(None);
        };
        let length = u32::from_le_bytes(*length) as usize;
        if length == 0 || length > MOST {
            return Err(broken("a record of no size there is"));
        }
        Ok((rest.len() >= length + TAG).then_some((self.from + LENGTH, length)))
    }

    /// Reads what comes next, once something does, and opens what is whole.
    pub fn fill(&mut self) -> io::Result<()> {
        if self.heard > 0 {
            self.opened.drain(..self.heard);
            self.heard = 0;
        }
        if self.sealed.len() - self.to < LENGTH + MOST + TAG {
            self.sealed.copy_within(self.from..self.to, 0);
            self.to -= self.from;
            self.from = 0;
        }
        match self.stream.read(&mut self.sealed[self.to..])? {
            0 => return Err(io::ErrorKind::UnexpectedEof.into()),
            more => self.to += more,
        }
        while let Some((at, length)) = self.record()? {
            let nonce = self.opens.0.next()?;
            let length_said = aead::Aad::from((length as u32).to_le_bytes());
            let opened = self
                .opens
                .0
                .key
                .open_in_place(nonce, length_said, &mut self.sealed[at..at + length + TAG])
                .map_err(|_| broken("what came was changed on its way"))?;
            self.opened.extend_from_slice(opened);
            self.from = at + length + TAG;
        }
        if self.from == self.to {
            (self.from, self.to) = (0, 0);
        }
        Ok(())
    }
}

impl Read for Heard {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        while self.buffer().is_empty() {
            self.fill()?;
        }
        let many = self.buffer().read(into)?;
        self.heard += many;
        Ok(many)
    }
}

/// A connection between two that know each other, before they are two halves.
pub struct Sealed {
    seals: Seals,
    heard: Heard,
}

impl Sealed {
    /// This side came to the one that waits.
    pub fn greets(stream: TcpStream, key: &[u8], what: &str) -> anyhow::Result<Self> {
        Self::meets(stream, key, what, End::Home)
            .context("the other worker does not show the key that was agreed on")
    }

    /// This side was come to: the other has until `until` to show who it is.
    pub fn greeted(
        stream: TcpStream,
        key: &[u8],
        what: &str,
        until: Instant,
    ) -> anyhow::Result<Self> {
        let left = until.saturating_duration_since(Instant::now());
        anyhow::ensure!(!left.is_zero(), "it says nothing");
        let stream = Until { stream, until };
        Self::meets(stream, key, what, End::Lender)
    }

    fn meets(
        mut stream: impl Read + Write + Into<TcpStream>,
        key: &[u8],
        what: &str,
        end: End,
    ) -> anyhow::Result<Self> {
        let failed = |_| anyhow::anyhow!("no keys for the line");
        let random = ring::rand::SystemRandom::new();
        let own = agreement::EphemeralPrivateKey::generate(&agreement::X25519, &random)
            .map_err(failed)?;
        let public = own.compute_public_key().map_err(failed)?;
        let given = hmac::Key::new(hmac::HMAC_SHA256, key);
        // Home speaks first, and the lender answers with what shows that it
        // has the key: so home tells nothing to one that has not.
        let mut theirs = [0; PUBLIC];
        if end == End::Home {
            let shows = hmac::sign(&given, &comes_for(what, public.as_ref()));
            stream.write_all(&[NAMED.as_slice(), public.as_ref(), shows.as_ref()].concat())?;
            stream.read_exact(&mut theirs)?;
        } else {
            let mut said = [0; GREETS];
            stream.read_exact(&mut said)?;
            anyhow::ensure!(
                is_greeting(&said, key, what),
                "it is no half of this machine"
            );
            theirs.copy_from_slice(&said[NAMED.len()..][..PUBLIC]);
        }
        let (home, lender) = match end {
            End::Home => (public.as_ref(), theirs.as_slice()),
            End::Lender => (theirs.as_slice(), public.as_ref()),
        };
        let known = |end: End| [end.name(), b" of ", what.as_bytes(), b"\n", home, lender].concat();
        let shows = |end| hmac::sign(&given, &known(end));
        let mut shown = [0; 32];
        let is_shown = |shown: &[u8; 32], end| {
            hmac::verify(&given, &known(end), shown)
                .map_err(|_| anyhow::anyhow!("it shows another key"))
        };
        if end == End::Home {
            stream.read_exact(&mut shown)?;
            is_shown(&shown, End::Lender)?;
            stream.write_all(shows(End::Home).as_ref())?;
        } else {
            stream.write_all(&[public.as_ref(), shows(End::Lender).as_ref()].concat())?;
            stream.read_exact(&mut shown)?;
            is_shown(&shown, End::Home)?;
        }
        let theirs = agreement::UnparsedPublicKey::new(&agreement::X25519, theirs);
        let keys = agreement::agree_ephemeral(own, &theirs, |common| {
            let secret = hkdf::Salt::new(hkdf::HKDF_SHA256, key).extract(common);
            let of = |end: End| {
                let says = [
                    end.name(),
                    b" says of ",
                    what.as_bytes(),
                    b"\n",
                    home,
                    lender,
                ];
                Key::new(&expanded(&secret, &says)?)
            };
            Ok::<_, io::Error>((of(End::Home)?, of(End::Lender)?))
        });
        let (homes, lenders) = keys.map_err(failed)??;
        let (seals, opens) = match end {
            End::Home => (homes, lenders),
            End::Lender => (lenders, homes),
        };
        Ok(Self {
            seals: Seals(seals),
            heard: Heard::new(stream.into(), Opens(opens)),
        })
    }

    pub fn stream(&self) -> &TcpStream {
        self.heard.stream()
    }

    /// Each half of it for a thread of its own.
    pub fn parts(self) -> (Seals, Heard) {
        (self.seals, self.heard)
    }
}

impl Read for Sealed {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        self.heard.read(into)
    }
}

impl Write for Sealed {
    fn write(&mut self, said: &[u8]) -> io::Result<usize> {
        let mut sealed = Vec::new();
        self.seals.seal(said, &mut sealed)?;
        (&self.heard.stream).write_all(&sealed)?;
        Ok(said.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// A connection that is given up at a moment, however little by little
/// something comes.
struct Until {
    stream: TcpStream,
    until: Instant,
}

impl Read for Until {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        let left = self.until.saturating_duration_since(Instant::now());
        self.stream
            .set_read_timeout(Some(left.max(Duration::from_millis(1))))?;
        self.stream.read(into)
    }
}

impl Write for Until {
    fn write(&mut self, said: &[u8]) -> io::Result<usize> {
        self.stream.write(said)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl From<Until> for TcpStream {
    fn from(until: Until) -> Self {
        until.stream
    }
}

/// Two ends of a connection that know each other: home's first.
#[cfg(test)]
pub fn pair() -> (Sealed, Sealed) {
    let (home, lender) = tests::connected();
    let until = Instant::now() + Duration::from_secs(5);
    let waits = std::thread::spawn(move || Sealed::greeted(lender, b"the key", "pages", until));
    let home = Sealed::greets(home, b"the key", "pages").expect("it is let in");
    let lender = waits.join().expect("no panic").expect("it knows home");
    (home, lender)
}

#[cfg(test)]
mod tests {
    use std::net::TcpListener;

    use super::*;

    pub fn connected() -> (TcpStream, TcpStream) {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
        let one =
            TcpStream::connect(listener.local_addr().expect("an address")).expect("a connection");
        (one, listener.accept().expect("its other end").0)
    }

    fn soon() -> Instant {
        Instant::now() + Duration::from_millis(300)
    }

    #[test]
    fn what_one_side_says_the_other_hears_and_nobody_between() {
        let (mut home, mut lender) = pair();
        let page: Vec<u8> = (0..100_000u32).map(|at| (at * 7) as u8).collect();
        let said = page.clone();
        let says = std::thread::spawn(move || {
            home.write_all(&said).expect("said");
            home
        });
        let mut heard = vec![0; page.len()];
        lender.read_exact(&mut heard).expect("heard");
        assert_eq!(heard, page);
        let mut home = says.join().expect("no panic");
        lender.write_all(b"an answer").expect("said");
        let mut answer = [0; 9];
        home.read_exact(&mut answer).expect("heard");
        assert_eq!(&answer, b"an answer");
        // What went over the wire has none of it.
        let mut wire = Vec::new();
        home.seals.seal(&page[..4096], &mut wire).expect("sealed");
        assert_eq!(wire.len(), LENGTH + 4096 + TAG);
        assert!(wire.windows(8).all(|some| some != &page[..8]));
    }

    #[test]
    fn each_direction_has_a_key_of_its_own() {
        let (mut home, mut lender) = pair();
        let (mut homes, mut lenders) = (Vec::new(), Vec::new());
        home.seals.seal(b"the same", &mut homes).expect("sealed");
        lender
            .seals
            .seal(b"the same", &mut lenders)
            .expect("sealed");
        assert_ne!(homes, lenders, "one key and one number for two records");
    }

    #[test]
    fn what_was_heard_is_not_heard_again() {
        let (mut home, mut lender) = pair();
        for said in [b"one", b"two"] {
            home.write_all(said).expect("said");
            let mut heard = [0; 3];
            lender.read_exact(&mut heard).expect("heard");
            assert_eq!(&heard, said);
        }
    }

    #[test]
    fn a_record_longer_than_any_there_is_ends_the_line() {
        let (home, lender) = pair();
        let (_, mut lender) = lender.parts();
        let length = (MOST as u32 + 1).to_le_bytes();
        home.stream().write_all(&length).expect("said");
        drop(home);
        let ended = lender.read_to_end(&mut Vec::new()).expect_err("it ends");
        assert_eq!(ended.kind(), io::ErrorKind::InvalidData);
    }

    #[test]
    fn neither_side_goes_on_with_one_that_has_another_key() {
        for (home, lender, whats) in [
            ("the key", "another", ("pages", "pages")),
            ("the key", "the key", ("pages", "time")),
        ] {
            let (one, other) = connected();
            let waits = std::thread::spawn(move || {
                Sealed::greeted(other, lender.as_bytes(), whats.1, soon()).is_ok()
            });
            assert!(Sealed::greets(one, home.as_bytes(), whats.0).is_err());
            assert!(!waits.join().expect("no panic"), "it was let in");
        }
    }

    /// One that speaks as home does, has not the key, and goes on whatever the
    /// lender shows it: the lender does not go on with it.
    #[test]
    fn whoever_comes_without_the_key_is_not_let_in_however_it_goes_on() {
        let random = ring::rand::SystemRandom::new();
        let (mut stranger, lender) = connected();
        let waits = std::thread::spawn(move || {
            Sealed::greeted(lender, b"the key", "pages", soon())
                .map(drop)
                .map_err(|error| format!("{error:#}"))
        });
        let own = agreement::EphemeralPrivateKey::generate(&agreement::X25519, &random)
            .expect("a key of its own");
        let public = own.compute_public_key().expect("its public part");
        // It heard the machine's home once, and says what that one said first.
        let given = hmac::Key::new(hmac::HMAC_SHA256, b"the key");
        let heard = hmac::sign(&given, &comes_for("pages", public.as_ref()));
        for said in [NAMED.as_slice(), public.as_ref(), heard.as_ref()] {
            stranger.write_all(said).expect("said");
        }
        let mut shown = [0; PUBLIC + 32];
        stranger.read_exact(&mut shown).expect("the lender shows");
        // What it was shown is the lender's word, and no home's.
        stranger.write_all(&shown[PUBLIC..]).expect("said");
        let why = waits.join().expect("no panic").expect_err("it was let in");
        assert_eq!(why, "it shows another key");
    }

    /// Whoever repeats to each side what it said itself is none of them.
    #[test]
    fn a_side_that_hears_itself_is_not_met() {
        let (one, mut mirror) = connected();
        let greets = std::thread::spawn(move || Sealed::greets(one, b"the key", "pages").is_ok());
        let mut first = [0; GREETS];
        mirror.read_exact(&mut first).expect("its first word");
        let public = &first[NAMED.len()..][..PUBLIC];
        mirror.write_all(public).expect("said");
        mirror.write_all(&[7; 32]).expect("said");
        assert!(!greets.join().expect("no panic"));
    }

    #[test]
    fn one_that_says_little_by_little_is_not_waited_for() {
        let (one, other) = connected();
        let since = Instant::now();
        let says = std::thread::spawn(move || {
            for byte in NAMED {
                std::thread::sleep(Duration::from_millis(50));
                if (&one).write_all(&[*byte]).is_err() {
                    return;
                }
            }
        });
        assert!(Sealed::greeted(other, b"the key", "pages", soon()).is_err());
        assert!(since.elapsed() < Duration::from_millis(600));
        says.join().expect("no panic");
    }

    /// What is changed, left out, said twice or said out of its turn on its way
    /// is not heard.
    #[test]
    fn a_line_that_was_meddled_with_ends() {
        type Meddles = fn(&mut Vec<Vec<u8>>);
        let meddled: [(&str, Meddles); 6] = [
            ("nothing", |_| {}),
            ("a bit", |records| records[1][LENGTH + 5] ^= 1),
            ("its length", |records| records[1][0] ^= 1),
            ("one left out", |records| drop(records.remove(1))),
            ("one twice", |records| records.insert(1, records[0].clone())),
            ("two in turn", |records| records.swap(1, 2)),
        ];
        for (what, meddles) in meddled {
            let (home, lender) = pair();
            let (mut seals, heard) = home.parts();
            let mut records: Vec<Vec<u8>> = (0..4u8)
                .map(|at| {
                    let mut record = Vec::new();
                    seals.seal(&[at; 100], &mut record).expect("sealed");
                    record
                })
                .collect();
            meddles(&mut records);
            heard.stream().write_all(&records.concat()).expect("said");
            drop((seals, heard));
            let (_, mut lender) = lender.parts();
            let mut all = Vec::new();
            let ended = lender.read_to_end(&mut all).expect_err("it ends").kind();
            match what {
                "nothing" => {
                    assert_eq!(ended, io::ErrorKind::UnexpectedEof);
                    assert_eq!(all.len(), 400);
                }
                _ => {
                    assert_ne!(all.len(), 400, "{what}: all of it was heard");
                    assert!(all.iter().all(|at| *at == 0), "{what}: {all:?}");
                }
            }
        }
    }

    #[test]
    fn a_key_is_followed_by_the_next_on_both_sides_at_once() {
        let mut seals = Seals(Key::new(&[3; 32]).expect("a key"));
        let mut opens = Key::new(&[3; 32]).expect("a key");
        seals.0.many = RECORDS - 1;
        opens.many = RECORDS - 1;
        let mut same = Vec::new();
        for _ in 0..3 {
            let mut record = Vec::new();
            seals.seal(b"the same", &mut record).expect("sealed");
            let length = aead::Aad::from([8, 0, 0, 0]);
            let nonce = opens.next().expect("a number");
            let opened = opens
                .key
                .open_in_place(nonce, length, &mut record[LENGTH..])
                .expect("opened");
            assert_eq!(opened, b"the same");
            same.push(opens.many);
        }
        assert_eq!(same, [RECORDS, RECORDS + 1, RECORDS + 2]);
        let first = Key::new(&[3; 32]).expect("a key");
        let mut record = Vec::new();
        seals.seal(b"the same", &mut record).expect("sealed");
        let mut nonce = [0; aead::NONCE_LEN];
        nonce[..8].copy_from_slice(&(RECORDS + 2).to_le_bytes());
        let nonce = aead::Nonce::assume_unique_for_key(nonce);
        let length = aead::Aad::from([8, 0, 0, 0]);
        let opened = first
            .key
            .open_in_place(nonce, length, &mut record[LENGTH..]);
        assert!(opened.is_err(), "the first key does not open it any more");
    }
}
