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
            // One that a worker before this left behind is for no machine that is here.
            let _ = tc(&words(&["qdisc", "del", "dev", &self.device, "root"]));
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

    /// What came until now goes with the next [`HeldBack::goes`]. False if a mark waits already:
    /// what comes until then is counted with that of the next one.
    pub fn marks(&mut self, machine: &str) -> Result<bool, Error> {
        let Some(queue) = self.machines.get_mut(machine) else {
            return Ok(false);
        };
        if queue.is_marked {
            return Ok(false);
        }
        tc(&plug(&self.device, queue.band, "change", &["block"]))?;
        queue.is_marked = true;
        Ok(true)
    }

    /// What came before the mark goes.
    pub fn goes(&mut self, machine: &str) -> Result<(), Error> {
        let Some(queue) = self.machines.get_mut(machine).filter(|one| one.is_marked) else {
            return Ok(());
        };
        tc(&plug(&self.device, queue.band, "change", &["release"]))?;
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
