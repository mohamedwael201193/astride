//! Processors that other workers lend a machine. The machine runs on all of
//! them at once: its home has its devices, its disks and as many of its
//! processors as it keeps, and the lenders run the rest. From the fourteenth
//! rules.
//!
//! A machine is lent processors because someone asked (`LendProcessors`), or
//! because it has more than its worker: no worker of the cluster may have as
//! many as it, and it runs all the same. Who lends is settled again whenever
//! where the machine is, how large it is or who may lend changes ([`settle`]),
//! so that a machine never is said to be lent processors by the worker it is
//! on, by one that takes no machines, or more than it needs or asked for.
//!
//! The lenders stand in the order of the machine's last processors: those of
//! the first come before those of the second. So whoever lends keeps its place
//! in that order for as long as it lends, and what changes is changed at the
//! end first: the processors of the others stay whose they are.

use super::place::{Need, Placing, holds_memory, listed, takes_machines};
use super::{
    Answer, Applied, Refusal, change_machine, machine_at, malformed, model, proto, worker_at,
};
use crate::state::{MachineLentBy, Machines, MemberTakingMachines, Members, State, member_name};

/// How many of a machine's processors other workers run.
pub fn cpus_of(lent: &[proto::Lent]) -> u32 {
    lent.iter()
        .fold(0, |cpus, lent| cpus.saturating_add(lent.cpus))
}

fn no_room(why: String) -> Refusal {
    model::NoRoom {
        why: Some(why),
        lacks: Vec::new(),
    }
    .into()
}

/// The most processors `member` may lend a machine of `need`: as many as it
/// has. None when it may lend it nothing: it takes no machines, does not cover
/// what the machine needs of a worker, or has no room for all of the machine's
/// memory, which may come to it page by page. One that lends to the machine
/// already, as `now` says, has what it was given of that memory before.
fn may_lend(
    state: &State,
    member: &proto::Member,
    need: &Need,
    now: Option<&proto::Lent>,
) -> Option<u32> {
    let covers = need.needs.is_none_or(|needs| {
        super::architecture::covers(&super::architecture::has_of(member), needs).is_empty()
    });
    let more = need.memory.saturating_sub(now.map_or(0, |lent| lent.room));
    (takes_machines(member) && covers && holds_memory(state, member, more))
        .then(|| member.cpus.unwrap_or(u32::MAX))
}

/// The workers that take machines, those with the most processors first, and
/// in the order they joined among those that have as many.
fn by_processors(state: &State) -> Vec<&proto::Member> {
    let taking = state
        .table::<Members>()
        .by_in_order::<MemberTakingMachines>(true..=true);
    let mut members = state.in_taken_order::<Members>(taking);
    members.sort_by_key(|member| std::cmp::Reverse(member.cpus.unwrap_or(0)));
    members
}

/// What one worker lends, of the most that it may.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Share {
    by: String,
    cpus: u32,
    most: u32,
}

fn shared(shares: &[Share]) -> u32 {
    shares
        .iter()
        .fold(0, |cpus, share| cpus.saturating_add(share.cpus))
}

/// Who lends a machine on `home` this many processors, and how many each: as
/// few workers as can, which are fewer processors than asked for when they do
/// not have as many between them.
///
/// Those that lend it some `now` keep their places while they may. One that may
/// not is replaced in its place by another that has as many. What is still
/// missing the others lend, the last one first; and only what they cannot,
/// further workers.
fn lenders(state: &State, home: &str, need: &Need, cpus: u32, now: &[proto::Lent]) -> Vec<Share> {
    let mut others = by_processors(state)
        .into_iter()
        .filter_map(|member| Some((member_name(member)?, member)))
        .filter(|(name, _)| *name != home && now.iter().all(|lent| lent.by != *name))
        .filter_map(|(name, member)| Some((name, may_lend(state, member, need, None)?)))
        .peekable();
    let mut left = cpus;
    let mut shares: Vec<Share> = Vec::new();
    for lent in now {
        let cpus = lent.cpus.min(left);
        if cpus == 0 {
            break;
        }
        let stays = worker_at(state, &lent.by)
            .ok()
            .filter(|_| lent.by != home)
            .and_then(|member| may_lend(state, member, need, Some(lent)))
            .map(|most| (lent.by.as_str(), most));
        let Some((by, most)) = stays.or_else(|| others.next_if(|(_, most)| *most >= cpus)) else {
            continue;
        };
        let cpus = cpus.min(most);
        left -= cpus;
        shares.push(Share {
            by: String::from(by),
            cpus,
            most,
        });
    }
    for share in shares.iter_mut().rev() {
        let more = left.min(share.most - share.cpus);
        share.cpus += more;
        left -= more;
    }
    while left > 0
        && let Some((by, most)) = others.next()
    {
        let cpus = left.min(most);
        left -= cpus;
        shares.push(Share {
            by: String::from(by),
            cpus,
            most,
        });
    }
    shares
}

/// The shares as the record has them. Each lender is given room for all of the
/// machine's memory, any of which may come to it.
fn recorded(shares: Vec<Share>, need: &Need, asked: bool) -> Vec<proto::Lent> {
    shares
        .into_iter()
        .map(|share| proto::Lent {
            by: share.by,
            cpus: share.cpus,
            asked,
            memory: 0,
            room: need.memory,
        })
        .collect()
}

/// Where a machine goes that has more processors than any one worker with room
/// for it: on `asked`, or on the one with the most, with the rest lent by as
/// few others as have them. None when all of them together have not enough, or
/// when it is not processors it is short of.
pub fn across(state: &State, asked: &str, need: &Need) -> Option<(String, Vec<proto::Lent>)> {
    if !crate::rules::fourteenth(state) {
        return None;
    }
    by_processors(state)
        .into_iter()
        .filter_map(|member| Some((member_name(member)?, member)))
        .filter(|(name, _)| asked.is_empty() || *name == asked)
        .find_map(|(home, member)| {
            let rest = need
                .cpus
                .checked_sub(member.cpus?)
                .filter(|rest| *rest > 0)?;
            super::place::check(
                state,
                home,
                &Need {
                    cpus: need.cpus - rest,
                    ..need.clone()
                },
            )
            .ok()?;
            let shares = lenders(state, home, need, rest, &[]);
            (shared(&shares) == rest).then(|| (String::from(home), recorded(shares, need, false)))
        })
}

/// The need of all of `machine`, whoever runs its processors.
fn need_of_all(state: &State, machine: &proto::Placed) -> Need {
    Need {
        cpus: machine.shape.as_ref().map_or(0, |shape| shape.cpus),
        ..Need::of_machine(state, machine)
    }
}

/// What `machine` is to be lent where it is now: what was asked for, no less
/// than it has more than its worker, and always less than all it has. Of what
/// was asked for, it is lent what the others can still lend; what it cannot do
/// without, all or the answer is why.
fn wished(state: &State, machine: &proto::Placed) -> Result<Vec<proto::Lent>, Refusal> {
    let Some(home) = machine.on.as_deref() else {
        return Ok(machine.lent.clone());
    };
    let need = need_of_all(state, machine);
    let over = worker_at(state, home)?
        .cpus
        .map_or(0, |has| need.cpus.saturating_sub(has));
    let asked = machine.lent.iter().any(|lent| lent.asked);
    let cpus = match asked {
        true => cpus_of(&machine.lent).min(need.cpus.saturating_sub(1)),
        false => 0,
    }
    .max(over);
    if cpus == 0 {
        return Ok(Vec::new());
    }
    let shares = lenders(state, home, &need, cpus, &machine.lent);
    if shared(&shares) < over {
        return Err(no_room(format!(
            "the machine has {over} processors more than {home}, and the other workers cannot lend it as many"
        )));
    }
    Ok(recorded(shares, &need, asked))
}

/// Where a machine starts, as [`super::place::to_start`] has it. One that no
/// worker has enough processors for starts on several, and is settled as it is
/// placed.
pub fn to_start(
    state: &State,
    asked: &str,
    need: &Need,
    disks: &[String],
    point: Option<&str>,
    id: &str,
) -> Result<Placing, Refusal> {
    let refusal = match super::place::to_start(state, asked, need, disks, point) {
        Ok(placing) => return Ok(placing),
        Err(refusal) if !crate::rules::fourteenth(state) => return Err(refusal),
        Err(refusal) => refusal,
    };
    let whole = machine_at(state, id)?
        .shape
        .as_ref()
        .map_or(0, |shape| shape.cpus);
    match across(
        state,
        asked,
        &Need {
            cpus: whole,
            ..need.clone()
        },
    ) {
        Some((on, _)) => Ok(Placing::On(on)),
        None => Err(refusal),
    }
}

/// Settles who lends the machine processors, after a change to where it is, how
/// large it is or who may lend. One that the others cannot lend what it has
/// more than its worker keeps what it had, and its refusal says so.
pub fn settle(state: &mut State, id: &str) -> Result<(), Refusal> {
    if !crate::rules::fourteenth(state) {
        return Ok(());
    }
    let machine = machine_at(state, id)?;
    let lent = wished(state, machine)?;
    if machine.lent != lent {
        change_machine(state, id, |machine| machine.lent = lent)?;
    }
    Ok(())
}

/// The machines that `node` lends processors.
fn lent_by(state: &State, node: &str) -> Vec<String> {
    state
        .table::<Machines>()
        .on::<MachineLentBy>(&String::from(node))
        .map(|machine| machine.id.clone())
        .collect()
}

/// How a machine says why the worker that lends it processors cannot stop while
/// it drains, before the reason itself.
pub const LENDER_STAYS: &str = "its processors stay lent while their worker drains: ";

/// A worker that is to stop lends no more: each machine it lends processors is
/// lent them by another, or does without. One that can do neither says so, and
/// the worker drains no further until it can.
pub fn drains(state: &mut State, node: &str) {
    for id in lent_by(state, node) {
        if let Err(refusal) = settle(state, &id) {
            let why: Option<model::NoRoom> = refusal.decode().ok();
            let why = why.and_then(|why| why.why).unwrap_or(refusal.reason);
            let _ = change_machine(state, &id, |machine| {
                machine.waiting = Some(format!("{LENDER_STAYS}{why}"));
            });
        }
    }
}

/// A worker found dead lends nothing: each machine it lent processors is lent
/// them by others. One that they cannot lend as many keeps it as its lender,
/// for when it is back: a worker is found dead for a moment too.
pub fn died(state: &mut State, node: &str) {
    if !crate::rules::fourteenth(state) {
        return;
    }
    for id in lent_by(state, node) {
        let Ok(machine) = machine_at(state, &id) else {
            continue;
        };
        if let Ok(lent) = wished(state, machine)
            && cpus_of(&lent) >= cpus_of(&machine.lent)
        {
            let _ = change_machine(state, &id, |machine| machine.lent = lent);
        }
    }
}

/// How many of `cpus` processors each of the workers `by` lends: the first as
/// many as it has, then the next. One that is not needed any more lends none.
fn of_those_named(
    state: &State,
    machine: &proto::Placed,
    need: &Need,
    cpus: u32,
    by: &[String],
) -> Result<Vec<Share>, Refusal> {
    let mut shares: Vec<Share> = Vec::new();
    for (at, name) in by.iter().enumerate() {
        if machine.on.as_ref() == Some(name) {
            return Err(malformed("another worker than the one the machine is on"));
        }
        if by[..at].contains(name) {
            return Err(malformed("each worker that lends once"));
        }
        let member = worker_at(state, name)?;
        let left = cpus - shared(&shares);
        if left == 0 {
            continue;
        }
        let now = machine.lent.iter().find(|lent| lent.by == *name);
        let most = may_lend(state, member, need, now).ok_or_else(|| {
            no_room(format!(
                "{name} cannot lend processors to a machine of its size"
            ))
        })?;
        shares.push(Share {
            by: name.clone(),
            cpus: left.min(most),
            most,
        });
    }
    Ok(shares)
}

/// The workers `by`, or those the cluster picks when none is named, lend the
/// machine this many of its processors from now on, whatever it was lent
/// before; none gives them back.
pub fn lend(state: &mut State, change: proto::LendProcessors) -> Applied {
    let machine = machine_at(state, &change.machine)?;
    let need = need_of_all(state, machine);
    let before = machine.lent.clone();
    let shares = match (change.cpus, change.by.is_empty()) {
        (0, _) => Vec::new(),
        (cpus, _) if cpus >= need.cpus => {
            return Err(malformed(
                "fewer processors than the machine has: it keeps one of its own at least",
            ));
        }
        (cpus, true) => {
            let home = machine.on.as_deref().unwrap_or_default();
            lenders(state, home, &need, cpus, &before)
        }
        (cpus, false) => of_those_named(state, machine, &need, cpus, &change.by)?,
    };
    if shared(&shares) < change.cpus {
        let named: Vec<&str> = change.by.iter().map(String::as_str).collect();
        let who = match named.is_empty() {
            true => String::from("the other workers"),
            false => listed(&named),
        };
        return Err(no_room(format!(
            "{who} cannot lend {} processors to a machine of its size",
            change.cpus
        )));
    }
    let lent = recorded(shares, &need, true);
    change_machine(state, &change.machine, |machine| machine.lent = lent)?;
    if let Err(refusal) = settle(state, &change.machine) {
        change_machine(state, &change.machine, |machine| machine.lent = before)?;
        return Err(refusal);
    }
    Ok(Answer::of(machine_at(state, &change.machine)?))
}
