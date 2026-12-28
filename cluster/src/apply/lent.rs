//! Processors that one worker lends a machine of another. The machine runs on
//! both at once: its home has its devices, its disks and as many of its
//! processors as it keeps, and the lender runs the rest. From the fourteenth
//! rules.
//!
//! A machine is lent processors because someone asked (`LendProcessors`), or
//! because it has more than its worker: no worker of the cluster may have as
//! many as it, and it runs all the same. Which worker lends is settled again
//! whenever where the machine is, how large it is or who may lend changes
//! ([`settle`]), so that a machine never is said to be lent processors by the
//! worker it is on, by one that takes no machines, or more than it needs or
//! asked for.

use super::place::{Need, Placing, holds_memory, takes_machines};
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

/// Whether `member` may lend a machine of `need` this many processors: it takes
/// machines, has as many, covers what the machine needs of a worker, and has
/// room for all of the machine's memory, which may come to it page by page.
/// One that lends to the machine already was given that memory before.
fn lends(state: &State, member: &proto::Member, need: &Need, cpus: u32, already: bool) -> bool {
    let covers = need.needs.is_none_or(|needs| {
        super::architecture::covers(&super::architecture::has_of(member), needs).is_empty()
    });
    let memory = if already { 0 } else { need.memory };
    takes_machines(member)
        && member.cpus.is_none_or(|has| cpus <= has)
        && covers
        && holds_memory(state, member, memory)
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

/// The worker that lends a machine on `home` this many processors: the one
/// that does already, while it may, or the first that may.
fn lender(state: &State, home: &str, need: &Need, cpus: u32, now: Option<&str>) -> Option<String> {
    let by = |name: &str| worker_at(state, name).ok();
    if let Some(now) = now.filter(|now| *now != home)
        && by(now).is_some_and(|member| lends(state, member, need, cpus, true))
    {
        return Some(String::from(now));
    }
    by_processors(state)
        .into_iter()
        .filter(|member| member_name(member) != Some(home))
        .find(|member| lends(state, member, need, cpus, false))
        .and_then(member_name)
        .map(String::from)
}

/// Where a machine goes that has more processors than any one worker with room
/// for it: on `asked`, or on the one with the most, with the rest lent by
/// another. None when no two have enough, or when it is not processors it is
/// short of.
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
            let by = lender(state, home, need, rest, None)?;
            Some((
                String::from(home),
                vec![proto::Lent {
                    by,
                    cpus: rest,
                    asked: false,
                    memory: 0,
                    room: need.memory,
                }],
            ))
        })
}

/// What `machine` is to be lent where it is now: what was asked for, no less
/// than it has more than its worker, and always less than all it has.
fn wished(state: &State, machine: &proto::Placed) -> Result<Vec<proto::Lent>, Refusal> {
    let Some(home) = machine.on.as_deref() else {
        return Ok(machine.lent.clone());
    };
    let need = Need {
        cpus: machine.shape.as_ref().map_or(0, |shape| shape.cpus),
        ..Need::of_machine(state, machine)
    };
    let over = worker_at(state, home)?
        .cpus
        .map_or(0, |has| need.cpus.saturating_sub(has));
    let asked = machine.lent.first().filter(|lent| lent.asked);
    let cpus = asked
        .map_or(0, |lent| lent.cpus.min(need.cpus.saturating_sub(1)))
        .max(over);
    if cpus == 0 {
        return Ok(Vec::new());
    }
    let now = machine.lent.first().map(|lent| lent.by.as_str());
    match lender(state, home, &need, cpus, now) {
        Some(by) => Ok(vec![proto::Lent {
            by,
            cpus,
            asked: asked.is_some(),
            memory: 0,
            room: need.memory,
        }]),
        // What was asked for is given up; what it cannot do without is not.
        None if over == 0 => Ok(Vec::new()),
        None => Err(no_room(format!(
            "the machine has {over} processors more than {home}, and no other worker can lend it as many"
        ))),
    }
}

/// Where a machine starts, as [`super::place::to_start`] has it. One that no
/// worker has enough processors for starts on two, and is settled as it is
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
/// large it is or who may lend. One that nobody can lend what it has more than
/// its worker keeps what it had, and its refusal says so.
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

/// How a machine says why the worker that lends it processors cannot stop while
/// it drains, before the reason itself.
pub const LENDER_STAYS: &str = "its processors stay lent while their worker drains: ";

/// A worker that is to stop lends no more: each machine it lends processors is
/// lent them by another, or does without. One that can do neither says so, and
/// the worker drains no further until it can.
pub fn drains(state: &mut State, node: &str) {
    let lent: Vec<String> = state
        .table::<Machines>()
        .on::<MachineLentBy>(&String::from(node))
        .map(|machine| machine.id.clone())
        .collect();
    for id in lent {
        if let Err(refusal) = settle(state, &id) {
            let why: Option<model::NoRoom> = refusal.decode().ok();
            let why = why.and_then(|why| why.why).unwrap_or(refusal.reason);
            let _ = change_machine(state, &id, |machine| {
                machine.waiting = Some(format!("{LENDER_STAYS}{why}"));
            });
        }
    }
}

/// `by` lends the machine this many of its processors from now on, whatever
/// it was lent before; none gives them back.
pub fn lend(state: &mut State, change: proto::LendProcessors) -> Applied {
    let machine = machine_at(state, &change.machine)?;
    let mut by = change.by.first().cloned().unwrap_or_default();
    if change.cpus > 0 {
        let need = Need {
            cpus: machine.shape.as_ref().map_or(0, |shape| shape.cpus),
            ..Need::of_machine(state, machine)
        };
        if change.cpus >= need.cpus {
            return Err(malformed(
                "fewer processors than the machine has: it keeps one of its own at least",
            ));
        }
        let now = machine.lent.first().map(|lent| lent.by.as_str());
        if by.is_empty() {
            let home = machine.on.as_deref().unwrap_or_default();
            by = lender(state, home, &need, change.cpus, now).ok_or_else(|| {
                no_room(format!(
                    "no other worker can lend {} processors to a machine of its size",
                    change.cpus
                ))
            })?;
        }
        if machine.on.as_deref() == Some(by.as_str()) {
            return Err(malformed("another worker than the one the machine is on"));
        }
        let member = worker_at(state, &by)?;
        let already = now == Some(by.as_str());
        if !lends(state, member, &need, change.cpus, already) {
            return Err(no_room(format!(
                "{by} cannot lend {} processors to a machine of its size",
                change.cpus
            )));
        }
    }
    let before = machine.lent.clone();
    let memory = machine.shape.as_ref().map_or(0, |shape| shape.memory);
    let lent: Vec<proto::Lent> = (change.cpus > 0)
        .then_some(proto::Lent {
            by,
            cpus: change.cpus,
            asked: true,
            memory: 0,
            room: memory,
        })
        .into_iter()
        .collect();
    change_machine(state, &change.machine, |machine| machine.lent = lent)?;
    if let Err(refusal) = settle(state, &change.machine) {
        change_machine(state, &change.machine, |machine| machine.lent = before)?;
        return Err(refusal);
    }
    Ok(Answer::of(machine_at(state, &change.machine)?))
}
