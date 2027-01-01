//! What a machine sends to other servers, held back until its worker says that it may go.
//!
//! A machine that is to go on from a point when its worker dies may not have been seen by
//! anybody to do what that point has not: what it said since would be taken back, and the
//! connections that heard it would end. So its frames wait on the way out of this worker, in
//! the order in which they came. Where a point is about to be taken a mark is put into the
//! queue, and once that point can be gone on from, what came before the mark goes.
//!
//! The queue is the kernel's own (`sch_plug`, made for just this), one for each such machine,
//! at the device on which this worker reaches the others. Every other machine's frames go
//! by it. What stays on this worker is not held back: whoever hears it there is lost with it.
//! Nor is what leaves by this worker's own address, as a port of the world does that is on it.

use std::collections::BTreeMap;
use std::net::Ipv4Addr;
use std::process::Command;

use crate::{Error, TUNNEL};

/// One queue is everybody's, and `prio` has sixteen.
const BANDS: std::ops::Range<u8> = 1..16;
/// The most that waits for one machine, in bytes: what comes after is dropped, and TCP says it
/// again.
const WAITS: &str = "33554432";

/// The machines whose frames are held back on this worker, by their queue.
#[derive(Debug)]
pub struct HeldBack {
    device: String,
    machines: BTreeMap<String, Queue>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Queue {
    band: u8,
    /// Whose frames come into it, by where they are from.
    addresses: Vec<Ipv4Addr>,
    /// A mark is in it: the kernel counts what came before one only.
    is_marked: bool,
}

impl Default for HeldBack {
    fn default() -> Self {
        Self::at(TUNNEL)
    }
}

impl HeldBack {
    fn at(device: &str) -> Self {
        Self {
            device: device.to_owned(),
            machines: BTreeMap::new(),
        }
    }

    pub fn has(&self, machine: &str) -> bool {
        self.machines.contains_key(machine)
    }

    /// The other machines that have a queue for one of these addresses: what `machine` sends
    /// would come into theirs.
    pub fn in_the_way(&self, machine: &str, addresses: &[Ipv4Addr]) -> Vec<String> {
        let has = |queue: &Queue| queue.addresses.iter().any(|one| addresses.contains(one));
        let others = self.machines.iter();
        others
            .filter(|(of, queue)| *of != machine && has(queue))
            .map(|(of, _)| of.clone())
            .collect()
    }

    /// Takes away the queues that a worker before this one left behind, while none is this one's:
    /// whoever has such an address now would be heard by no other server.
    pub fn sweeps(&self) {
        if self.machines.is_empty() {
            let _ = tc(&words(&["qdisc", "del", "dev", &self.device, "root"]));
        }
    }

    /// From now on what `machine` sends from these addresses waits.
    pub fn begins(&mut self, machine: &str, addresses: &[Ipv4Addr]) -> Result<(), Error> {
        if self.has(machine) {
            return Ok(());
        }
        let taken = |band: &u8| self.machines.values().any(|queue| queue.band == *band);
        let band = BANDS
            .into_iter()
            .find(|band| !taken(band))
            .ok_or_else(|| Error::HeldBack("this worker holds fifteen machines back".into()))?;
        if self.machines.is_empty() {
            self.sweeps();
            tc(&root(&self.device))?;
            tc(&everybodys(&self.device))?;
        }
        self.machines.insert(
            machine.to_owned(),
            Queue {
                band,
                addresses: addresses.to_vec(),
                is_marked: false,
            },
        );
        // One that was opened for the machine before it would stay open.
        let _ = tc(&no_plug(&self.device, band));
        let made = tc(&plug(&self.device, band, "add", &["limit", WAITS])).and_then(|()| {
            addresses
                .iter()
                .try_for_each(|address| tc(&filter(&self.device, band, *address)))
        });
        if made.is_err() {
            self.ends(machine, true);
        }
        made
    }

    /// What it sends from an address that it got since waits too.
    pub fn adds(&mut self, machine: &str, addresses: &[Ipv4Addr]) -> Result<(), Error> {
        for address in self.lacks(machine, addresses) {
            let Some(queue) = self.machines.get_mut(machine) else {
                return Ok(());
            };
            tc(&filter(&self.device, queue.band, address))?;
            queue.addresses.push(address);
        }
        Ok(())
    }

    /// Those of these addresses from which nothing of it comes into its queue.
    pub fn lacks(&self, machine: &str, addresses: &[Ipv4Addr]) -> Vec<Ipv4Addr> {
        let Some(queue) = self.machines.get(machine) else {
            return Vec::new();
        };
        let all = addresses.iter().copied();
        all.filter(|one| !queue.addresses.contains(one)).collect()
    }

    /// What came until now goes with the next [`HeldBack::goes`]. False if a mark waits already:
    /// what comes until then is counted with that of the next one.
    pub fn marks(&mut self, machine: &str) -> Result<bool, Error> {
        let Some(queue) = self.machines.get_mut(machine) else {
            return Ok(false);
        };
        if queue.is_marked {
            return Ok(false);
        }
        plugs(&self.device, queue.band, BUFFER)?;
        queue.is_marked = true;
        Ok(true)
    }

    /// What came before the mark goes.
    pub fn goes(&mut self, machine: &str) -> Result<(), Error> {
        let Some(queue) = self.machines.get_mut(machine).filter(|one| one.is_marked) else {
            return Ok(());
        };
        plugs(&self.device, queue.band, RELEASE_ONE)?;
        queue.is_marked = false;
        Ok(())
    }

    /// Nothing of `machine` is held back any more. What waited goes, or it is dropped: the
    /// machine went on elsewhere, and what it said here since was never so.
    pub fn ends(&mut self, machine: &str, goes: bool) {
        let Some(queue) = self.machines.remove(machine) else {
            return;
        };
        if goes {
            let opens = plug(&self.device, queue.band, "change", &["release_indefinite"]);
            let _ = tc(&opens);
        } else {
            let _ = tc(&no_plug(&self.device, queue.band));
        }
        let band = queue.band.to_string();
        let _ = tc(&words(&[
            "filter",
            "del",
            "dev",
            &self.device,
            "parent",
            "1:",
            "pref",
            &band,
        ]));
        // A queue that is taken away loses what is in it: one that was opened stays until
        // another machine gets the band, or no machine is held back any more.
        if self.machines.is_empty() {
            std::thread::sleep(std::time::Duration::from_millis(20));
            let _ = tc(&words(&["qdisc", "del", "dev", &self.device, "root"]));
        }
    }
}

fn words(words: &[&str]) -> Vec<String> {
    words.iter().map(|word| (*word).to_owned()).collect()
}

/// Everybody's frames go to the first queue, unless a filter says otherwise.
fn root(device: &str) -> Vec<String> {
    let mut all = words(&["qdisc", "add", "dev", device, "root", "handle", "1:"]);
    all.extend(words(&["prio", "bands", "16", "priomap"]));
    all.extend(std::iter::repeat_n("0".to_owned(), 16));
    all
}

fn everybodys(device: &str) -> Vec<String> {
    words(&[
        "qdisc", "add", "dev", device, "parent", "1:1", "pfifo", "limit", "10000",
    ])
}

fn plug(device: &str, band: u8, does: &str, what: &[&str]) -> Vec<String> {
    // Classes are written in hexadecimal, and counted from one.
    let (parent, handle) = (format!("1:{:x}", band + 1), format!("{:x}:", 16 + band));
    let mut all = words(&[
        "qdisc", does, "dev", device, "parent", &parent, "handle", &handle, "plug",
    ]);
    all.extend(words(what));
    all
}

fn no_plug(device: &str, band: u8) -> Vec<String> {
    let (parent, handle) = (format!("1:{:x}", band + 1), format!("{:x}:", 16 + band));
    words(&[
        "qdisc", "del", "dev", device, "parent", &parent, "handle", &handle,
    ])
}

fn filter(device: &str, band: u8, address: Ipv4Addr) -> Vec<String> {
    let (pref, class) = (band.to_string(), format!("1:{:x}", band + 1));
    let from = format!("{address}/32");
    words(&[
        "filter", "add", "dev", device, "parent", "1:", "protocol", "ip", "pref", &pref, "flower",
        "src_ip", &from, "flowid", &class,
    ])
}

/// What the kernel is told of a queue that exists (`linux/pkt_sched.h`): a mark, and that what
/// came before it goes.
const BUFFER: i32 = 0;
const RELEASE_ONE: i32 = 1;

/// Tells the kernel this of a queue. Somebody waits for it some hundred times a second, and to begin
/// `tc` takes some milliseconds: so it is said to the kernel here, in the same words.
fn plugs(device: &str, band: u8, action: i32) -> Result<(), Error> {
    let failed = |what: &str, error: std::io::Error| Error::HeldBack(format!("{what}: {error}"));
    let name = std::ffi::CString::new(device)
        .map_err(|_| Error::HeldBack(format!("no device is called {device}")))?;
    // SAFETY: a name that ends with a zero byte, read during the call.
    let index = unsafe { libc::if_nametoindex(name.as_ptr()) };
    if index == 0 {
        let error = std::io::Error::last_os_error();
        return Err(failed(&format!("no device {device}"), error));
    }
    let message = change(index, band, action);
    use std::os::fd::{AsRawFd as _, FromRawFd as _, OwnedFd};
    // SAFETY: a new descriptor or an error, and the descriptor is this one's alone.
    let socket = unsafe {
        let kind = libc::SOCK_RAW | libc::SOCK_CLOEXEC;
        let made = libc::socket(libc::AF_NETLINK, kind, libc::NETLINK_ROUTE);
        if made < 0 {
            return Err(failed("no netlink socket", std::io::Error::last_os_error()));
        }
        OwnedFd::from_raw_fd(made)
    };
    let mut answer = [0u8; 512];
    // SAFETY: both buffers live through the calls, with their lengths. The kernel answers a
    // request of this kind before the send returns.
    let got = unsafe {
        if libc::send(
            socket.as_raw_fd(),
            message.as_ptr().cast(),
            message.len(),
            0,
        ) < 0
        {
            return Err(failed(
                "the queue is not told",
                std::io::Error::last_os_error(),
            ));
        }
        libc::recv(
            socket.as_raw_fd(),
            answer.as_mut_ptr().cast(),
            answer.len(),
            0,
        )
    };
    if got < 20 {
        return Err(failed(
            "the queue says nothing",
            std::io::Error::last_os_error(),
        ));
    }
    let number = i32::from_ne_bytes([answer[16], answer[17], answer[18], answer[19]]);
    let kind = u16::from_ne_bytes([answer[4], answer[5]]);
    if i32::from(kind) != libc::NLMSG_ERROR || number != 0 {
        let error = std::io::Error::from_raw_os_error(-number);
        return Err(failed("the queue does not take it", error));
    }
    Ok(())
}

/// `tc qdisc change dev INDEX parent 1:BAND handle BAND: plug ACTION`, as the kernel reads it.
fn change(index: u32, band: u8, action: i32) -> Vec<u8> {
    let (parent, handle) = (
        (1 << 16) | (u32::from(band) + 1),
        (16 + u32::from(band)) << 16,
    );
    let mut body = Vec::with_capacity(64);
    // nlmsghdr: its length is set below.
    body.extend(0u32.to_ne_bytes());
    body.extend(libc::RTM_NEWQDISC.to_ne_bytes());
    let flags = libc::NLM_F_REQUEST | libc::NLM_F_ACK;
    body.extend(u16::try_from(flags).unwrap_or_default().to_ne_bytes());
    body.extend([0u8; 8]);
    // tcmsg: the family and what fills it up to four bytes, then four words.
    body.extend([0u8; 4]);
    for word in [index, handle, parent, 0] {
        body.extend(word.to_ne_bytes());
    }
    // TCA_KIND, then TCA_OPTIONS with a tc_plug_qopt.
    body.extend(9u16.to_ne_bytes());
    body.extend(1u16.to_ne_bytes());
    body.extend(b"plug\0\0\0\0");
    body.extend(12u16.to_ne_bytes());
    body.extend(2u16.to_ne_bytes());
    body.extend(action.to_ne_bytes());
    body.extend(0u32.to_ne_bytes());
    let length = u32::try_from(body.len()).unwrap_or_default();
    body[..4].copy_from_slice(&length.to_ne_bytes());
    body
}

fn tc(words: &[String]) -> Result<(), Error> {
    let ran = Command::new("tc")
        .args(words)
        .output()
        .map_err(|error| Error::HeldBack(format!("tc cannot be run: {error}")))?;
    if ran.status.success() {
        return Ok(());
    }
    Err(Error::HeldBack(format!(
        "tc {}: {}",
        words.join(" "),
        String::from_utf8_lossy(&ran.stderr).trim()
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_machine_has_a_class_and_a_queue_of_its_own() {
        assert_eq!(
            plug("tun", 1, "add", &["limit", "9"]).join(" "),
            "qdisc add dev tun parent 1:2 handle 11: plug limit 9"
        );
        assert_eq!(
            plug("tun", 15, "change", &["block"]).join(" "),
            "qdisc change dev tun parent 1:10 handle 1f: plug block"
        );
        assert_eq!(
            no_plug("tun", 1).join(" "),
            "qdisc del dev tun parent 1:2 handle 11:"
        );
        assert_eq!(
            filter("tun", 9, Ipv4Addr::new(10, 64, 0, 7)).join(" "),
            "filter add dev tun parent 1: protocol ip pref 9 flower src_ip 10.64.0.7/32 flowid 1:a"
        );
    }

    #[test]
    fn a_mark_is_said_to_the_kernel_as_tc_says_it() {
        let said = change(7, 2, RELEASE_ONE);
        assert_eq!(said.len(), 16 + 20 + 12 + 12);
        assert_eq!(said[..4], 60u32.to_ne_bytes());
        assert_eq!(said[20..24], 7u32.to_ne_bytes());
        assert_eq!(said[24..28], 0x12_0000u32.to_ne_bytes(), "its handle, 12:");
        assert_eq!(said[28..32], 0x1_0003u32.to_ne_bytes(), "its class, 1:3");
        assert_eq!(&said[40..44], b"plug");
        assert_eq!(said[52..56], RELEASE_ONE.to_ne_bytes());
    }

    #[test]
    fn everybody_else_has_the_first_queue() {
        let said = root("tun").join(" ");
        assert!(said.ends_with("prio bands 16 priomap 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0"));
        assert!(everybodys("tun").join(" ").contains("parent 1:1 pfifo"));
    }

    #[test]
    fn a_queue_of_a_machine_before_is_in_the_way_of_the_next_with_its_address() {
        let (one, other) = (Ipv4Addr::new(10, 64, 0, 14), Ipv4Addr::new(10, 64, 0, 15));
        let mut held = HeldBack::at("no-such-device");
        let queue = Queue {
            band: 1,
            addresses: vec![one],
            is_marked: false,
        };
        held.machines.insert("before".into(), queue);
        assert_eq!(held.in_the_way("next", &[other, one]), ["before"]);
        assert_eq!(
            held.lacks("before", &[one, other]),
            [other],
            "it got it since"
        );
        assert!(
            held.adds("before", &[one]).is_ok(),
            "nothing is asked of the kernel"
        );
        assert!(
            held.adds("before", &[other]).is_err(),
            "there is no such device"
        );
        assert!(held.in_the_way("next", &[other]).is_empty());
        assert!(
            held.in_the_way("before", &[one]).is_empty(),
            "it is its own"
        );
    }

    #[test]
    fn one_that_is_not_held_back_has_nothing_to_mark() {
        let mut held = HeldBack::at("no-such-device");
        assert!(!held.marks("m").expect("nothing is asked of the kernel"));
        held.goes("m").expect("nothing is asked of the kernel");
        assert!(held.begins("m", &[]).is_err(), "there is no such device");
        assert!(!held.has("m"));
    }
}
