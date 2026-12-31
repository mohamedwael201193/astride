//! Processors that other workers lend a machine. The machine runs on all of
//! them at once: its home has its devices, its disks and as many of its
//! processors as it keeps, and the lenders run the rest. From the seventeenth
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
//!
//! A machine may have more memory than any worker has too. Then its memory is
//! shared out ([`parts`]): each worker is the place of some of it, and holds that
//! and a quarter more at most, which is what it is given. That is settled as the
//! machine starts and stays so while it runs, as nowhere is room to bring it
//! together: neither can anything be done to it for which it has to be whole
//! ([`is_whole`]), nor is it promised to go on without any of its workers. A
//! machine that some worker has as much memory as waits for room there instead,
//! as ever: what it would lose is more than what waiting costs.

use self::parts::{Could, STEP, parts};
use super::place::{Need, Placing, holds_memory, listed, room_left, takes_machines};
use super::{
    Answer, Applied, Refusal, change_machine, machine_at, malformed, model, proto, worker_at,
};
use crate::state::{
    MachineLacksLenders, MachineLentBy, Machines, MemberLendingNoMore, MemberTakingMachines,
    Members, State, is_worker, member_name,
};

mod parts;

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

/// Whether `member` covers what a machine of `need` needs of a worker.
fn covers(member: &proto::Member, need: &Need) -> bool {
    need.needs.is_none_or(|needs| {
        super::architecture::covers(&super::architecture::has_of(member), needs).is_empty()
    })
}

/// Whether a machine of `need` can be on several workers at all: the vmm has halves
/// for x86-64 only, and for as many processors as a local APIC has numbers for.
fn can_be_lent(need: &Need) -> bool {
    need.cpus <= MOST_CPUS
        && need
            .needs
            .is_none_or(|needs| needs.architecture() == model::Architecture::X8664)
}

/// The most processors `member` may lend a machine of `need`: as many as it
/// has. None when it may lend it nothing: it takes no machines, has not said yet
/// how many processors it has, as one that has just joined, does not cover what
/// the machine needs of a worker, or has no room for all of the machine's memory,
/// which may come to it page by page. One that lends to the machine already, as
/// `now` says, has what it was given of that memory before.
fn may_lend(
    state: &State,
    member: &proto::Member,
    need: &Need,
    now: Option<&proto::Lent>,
) -> Option<u32> {
    let room = match now {
        Some(lent) => holds_memory(state, member, need.memory.saturating_sub(lent.room)),
        None => holds_memory(state, member, need.memory),
    };
    member
        .cpus
        .or(now.map(|lent| lent.cpus))
        .filter(|_| takes_machines(member) && can_be_lent(need) && covers(member, need) && room)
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

impl Share {
    fn of(by: &str, cpus: u32, most: u32) -> Self {
        Self {
            by: String::from(by),
            cpus,
            most,
        }
    }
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
/// further workers. Those of `not_by` are left out if the others can lend it all.
fn lenders(
    state: &State,
    home: &str,
    need: &Need,
    cpus: u32,
    now: &[proto::Lent],
    not_by: &[String],
) -> Vec<Share> {
    if !not_by.is_empty() {
        let without = lenders_but(state, home, need, cpus, now, not_by);
        if shared(&without) == cpus {
            return without;
        }
    }
    lenders_but(state, home, need, cpus, now, &[])
}

/// As [`lenders`], with none of `but` among them.
fn lenders_but(
    state: &State,
    home: &str,
    need: &Need,
    cpus: u32,
    now: &[proto::Lent],
    but: &[String],
) -> Vec<Share> {
    let is_out = |name: &str| but.iter().any(|out| out == name);
    let mut others = by_processors(state)
        .into_iter()
        .filter_map(|member| Some((member_name(member)?, member)))
        .filter(|(name, _)| !is_out(name))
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
            .filter(|_| lent.by != home && !is_out(&lent.by))
            .and_then(|member| may_lend(state, member, need, Some(lent)));
        let share = match stays {
            Some(most) => Share::of(&lent.by, cpus.min(most), most),
            None => match others.next_if(|(_, most)| *most >= cpus) {
                Some((by, most)) => Share::of(by, cpus, most),
                None => continue,
            },
        };
        left -= share.cpus;
        shares.push(share);
    }
    let more_may = |shares: &[Share]| shares.len() < MOST_LENDERS;
    for share in shares.iter_mut().rev() {
        let more = left.min(share.most - share.cpus);
        share.cpus += more;
        left -= more;
    }
    while left > 0
        && more_may(&shares)
        && let Some((by, most)) = others.next()
    {
        let cpus = left.min(most);
        left -= cpus;
        shares.push(Share::of(by, cpus, most));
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

/// Where a machine goes that is more than one worker takes: the worker it is
/// on, the most of its memory that one holds when that is not all, and what the
/// others run and hold of it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Across {
    pub on: String,
    pub kept: Option<u64>,
    pub lent: Vec<proto::Lent>,
}

/// Where a machine goes that no worker has enough processors or memory for: on
/// `asked`, or on the one that is best for it, with the rest on as few others as
/// have it. `refusal` when all of them together have not enough, or when it is
/// neither that it is short of. One that may grow (`grows`) is not laid on
/// several by its memory: what comes to it later would have its place nowhere.
pub fn across(
    state: &State,
    asked: &str,
    need: &Need,
    grows: bool,
    refusal: Refusal,
) -> Result<Across, Refusal> {
    if !crate::rules::seventeenth(state) || !can_be_lent(need) {
        return Err(refusal);
    }
    let workers = by_processors(state);
    let across = lent_the_rest(state, &workers, asked, need)
        .or_else(|| spread(state, &workers, asked, need));
    match across {
        Some(across) if grows && across.kept.is_some() => Err(no_room(String::from(
            "the machine has more memory than any worker, so each of several would hold a part of it, and such a machine cannot be one that may grow: the most it may have is to be what it has",
        ))),
        Some(across) => Ok(across),
        None => Err(refusal),
    }
}

/// Whether a machine of this size may be given more while it runs.
pub fn may_grow(cpus: u32, memory: u64, most: Option<model::Most>) -> bool {
    most.is_some_and(|most| most.cpus > cpus || most.memory > memory)
}

/// [`across`] for a machine whose memory each of its workers has room for all
/// of: on the worker with the most processors, and lent the rest.
fn lent_the_rest(
    state: &State,
    workers: &[&proto::Member],
    asked: &str,
    need: &Need,
) -> Option<Across> {
    workers
        .iter()
        .filter_map(|member| Some((member_name(member)?, *member)))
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
            let shares = lenders(state, home, need, rest, &[], &[]);
            (shared(&shares) == rest).then(|| Across {
                on: String::from(home),
                kept: None,
                lent: recorded(shares, need, false),
            })
        })
}

/// How many homes a machine whose memory is shared out is tried on, once it
/// goes on them, for one that needs fewer lenders.
const HOMES_TRIED: usize = 8;
/// As many as may lend to one machine, and the most processors that it has on several: what
/// a vmm takes (its halves/pages.rs, and KVM's numbers of a local APIC).
const MOST_LENDERS: usize = 15;
const MOST_CPUS: u32 = 255;

/// Whether these have the processors and the room a machine of `need` takes.
fn enough<'a>(need: &Need, of: impl Iterator<Item = &'a Could> + Clone) -> bool {
    let cpus: u64 = of.clone().map(|one| u64::from(one.cpus)).sum();
    let memory = of.fold(0, |all: u64, one| {
        all.saturating_add(one.place(need.memory))
    });
    cpus >= u64::from(need.cpus) && memory >= need.memory
}

/// [`across`] for a machine with more memory than any worker has: on as few as
/// have room for it, with a share of its memory placed on each. Never one that
/// starts over memory that is there already: all of that comes to the worker it
/// starts on.
fn spread(state: &State, workers: &[&proto::Member], asked: &str, need: &Need) -> Option<Across> {
    // Each of several has a processor of it at least.
    if need.cpus < 2 {
        return None;
    }
    let has = |member: &proto::Member| {
        covers(member, need)
            && member
                .memory_total
                .is_some_and(|total| need.memory <= total)
    };
    // One that takes no machines just now is waited for all the same. All are
    // looked at only for a machine that none of those that do is as large as.
    if workers.iter().any(|member| has(member))
        || state
            .taken_order::<Members>()
            .any(|member| is_worker(member) && has(member))
        || super::place::starts_over_memory(state, &need.under)
    {
        return None;
    }
    let able: Vec<(&str, Could)> = workers
        .iter()
        .copied()
        .filter(|member| member.memory_total.is_some() && covers(member, need))
        .filter_map(|member| {
            let could = Could {
                cpus: member.cpus?,
                memory: room_left(state, member),
            };
            // Less than that is the place of nothing.
            (could.place(need.memory) >= 2 * STEP).then_some((member_name(member)?, could))
        })
        .collect();
    let mut roomy = able.clone();
    roomy.sort_by_key(|(_, could)| std::cmp::Reverse(could.memory));
    // So it goes on no more workers than it has processors, nor if the best of
    // so many have not enough.
    let most = usize::try_from(need.cpus).unwrap_or(usize::MAX);
    let all = able.iter().take(most).map(|(_, could)| could.cpus);
    let cpus = all.fold(0, u32::saturating_add);
    let all = roomy
        .iter()
        .take(most)
        .map(|(_, could)| could.place(need.memory));
    if cpus < need.cpus || all.fold(0, u64::saturating_add) < need.memory {
        return None;
    }
    let homes = able
        .iter()
        .filter(|(name, _)| asked.is_empty() || *name == asked)
        .filter(|(name, _)| {
            let nothing = Need {
                cpus: 1,
                memory: 0,
                ..need.clone()
            };
            super::place::check(state, name, &nothing).is_ok()
        });
    homes
        .filter_map(|home| spread_from(home, [&able, &roomy], need))
        .take(HOMES_TRIED)
        .min_by_key(|across| across.lent.len())
}

/// [`spread`] with the machine on `home`: with the first of the others in one
/// of these orders, as few as have enough.
fn spread_from(home: &(&str, Could), orders: [&[(&str, Could)]; 2], need: &Need) -> Option<Across> {
    let orders = orders.map(|order| {
        let others = order.iter().filter(|(name, _)| *name != home.0);
        std::iter::once(home)
            .chain(others)
            .copied()
            .collect::<Vec<_>>()
    });
    let most = usize::try_from(need.cpus).unwrap_or(usize::MAX);
    (2..=orders[0].len().min(most).min(MOST_LENDERS + 1)).find_map(|few| {
        orders.iter().find_map(|order| {
            let on = &order[..few];
            if !enough(need, on.iter().map(|(_, could)| could)) {
                return None;
            }
            let could: Vec<Could> = on.iter().map(|(_, could)| *could).collect();
            let parts = parts(need.cpus, need.memory, &could)?;
            let (own, others) = parts.split_first()?;
            let lent = on[1..]
                .iter()
                .zip(others)
                .map(|((by, _), part)| proto::Lent {
                    by: String::from(*by),
                    cpus: part.cpus,
                    asked: false,
                    memory: part.memory,
                    room: part.room,
                });
            Some(Across {
                on: String::from(home.0),
                kept: Some(own.room),
                lent: lent.collect(),
            })
        })
    })
}

/// The need of all of `machine`, whoever runs its processors.
fn need_of_all(state: &State, machine: &proto::Placed) -> Need {
    Need {
        cpus: machine.shape.as_ref().map_or(0, |shape| shape.cpus),
        ..Need::of_machine(state, machine)
    }
}

/// What the others can lend a machine.
struct Lendable {
    lent: Vec<proto::Lent>,
    /// How many processors it has more than its worker.
    over: u32,
    /// That is fewer than it is to be lent.
    lacks: bool,
}

/// What `machine` is lent on `home`: what was asked for, no less than it has more
/// than that one, and always less than all it has; or of all this what the others
/// can lend.
fn lendable(state: &State, machine: &proto::Placed, home: &str) -> Result<Lendable, Refusal> {
    let need = need_of_all(state, machine);
    let over = worker_at(state, home)?
        .cpus
        .map_or(0, |has| need.cpus.saturating_sub(has));
    let asked = machine.lend.unwrap_or(0);
    let cpus = asked.min(need.cpus.saturating_sub(1)).max(over);
    let shares = match cpus {
        0 => Vec::new(),
        cpus => lenders(
            state,
            home,
            &need,
            cpus,
            &machine.lent,
            &machine.not_lent_by,
        ),
    };
    Ok(Lendable {
        lacks: shared(&shares) < cpus,
        lent: recorded(shares, &need, asked > 0),
        over,
    })
}

/// What `machine` is to be lent where it is now: what was asked for as far as
/// the others can lend it, and what it cannot do without, all or the answer is
/// why. One whose worker holds only a part of it keeps the lenders it has.
fn wished(state: &State, machine: &proto::Placed) -> Result<Lendable, Refusal> {
    let as_it_is = || Lendable {
        lent: machine.lent.clone(),
        over: 0,
        lacks: false,
    };
    let Some(home) = machine.on.as_deref() else {
        return Ok(as_it_is());
    };
    if machine.kept.is_some() {
        let stay = |lent: &proto::Lent| worker_at(state, &lent.by).is_ok_and(takes_machines);
        return match machine.lent.iter().all(stay) {
            true => Ok(as_it_is()),
            false => Err(no_room(in_parts(machine, home))),
        };
    }
    let can = lendable(state, machine, home)?;
    if cpus_of(&can.lent) < can.over {
        return Err(no_room(format!(
            "the machine has {} processors more than {home}, and the other workers cannot lend it as many",
            can.over
        )));
    }
    Ok(can)
}

/// Why nothing can be done to `machine` on `home` for which it has to be whole.
fn in_parts(machine: &proto::Placed, home: &str) -> String {
    let names: Vec<&str> = machine.lent.iter().map(|lent| lent.by.as_str()).collect();
    format!(
        "some of the machine's memory has its place on {}, as no worker has as much as it: while it runs, nothing can be done to it for which all of it has to be on {home}",
        listed(&names)
    )
}

/// Whether what is asked of `machine` next can be done to it, for which all of
/// it has to be on its own worker: to move it, to pause, hibernate or capture
/// it, or to change its size or its devices. A machine whose memory that worker
/// has room for is brought together for it and lent its processors again after.
/// Of another only a part is there, and it is refused before anything is done.
pub fn is_whole(state: &State, id: &str) -> Result<(), Refusal> {
    let machine = machine_at(state, id)?;
    match (machine.kept, machine.on.as_deref()) {
        (Some(_), Some(home)) => Err(no_room(in_parts(machine, home))),
        _ => Ok(()),
    }
}

/// Where a machine starts, as [`super::place::to_start`] has it. One that no
/// worker has enough processors or room for starts on several, and with where
/// goes what each has of it. It is judged whole, whoever ran its processors the
/// last time: they lend it none until it is there.
pub fn to_start(
    state: &State,
    asked: &str,
    need: &Need,
    disks: &[String],
    point: Option<&str>,
    id: &str,
) -> Result<(Placing, Option<Across>), Refusal> {
    if !crate::rules::seventeenth(state) {
        let placing = super::place::to_start(state, asked, need, disks, point)?;
        return Ok((placing, None));
    }
    let shape = machine_at(state, id)?.shape.as_ref();
    let need = Need {
        cpus: shape.map_or(0, |shape| shape.cpus),
        ..need.clone()
    };
    let grows = shape.is_some_and(|shape| may_grow(shape.cpus, shape.memory, shape.most));
    let across = |on: &str, refusal: Refusal| {
        let across = across(state, on, &need, grows, refusal)?;
        Ok((Placing::On(across.on.clone()), Some(across)))
    };
    match super::place::to_start(state, asked, &need, disks, point) {
        Ok(Placing::On(on)) => Ok((Placing::On(on), None)),
        Err(refusal) => across(asked, refusal),
        // Its disks are held somewhere: there it starts at once or, as any
        // other, once they are let go.
        Ok(Placing::Waits(why)) => {
            super::place::where_held(state, disks.iter().map(String::as_str))
                .filter(|(_, holder)| asked.is_empty() || asked == holder)
                .and_then(|(_, holder)| across(&holder, no_room(why.clone())).ok())
                .map_or(Ok((Placing::Waits(why), None)), Ok)
        }
    }
}

/// Settles what others run and hold of a machine that was just placed to start,
/// `across` several workers when no one takes it. What they did the last time it
/// ran is over. Only what someone asked for is lent again, while its worker
/// holds all of its memory.
pub fn settle_start(state: &mut State, id: &str, across: Option<Across>) {
    if !crate::rules::seventeenth(state) {
        return;
    }
    let Ok(machine) = machine_at(state, id) else {
        return;
    };
    let across = across.unwrap_or_default();
    let asked = machine.lend.is_some() && across.kept.is_none();
    let mut lent = match asked {
        true => machine.lent.clone(),
        false => across.lent.clone(),
    };
    if asked {
        // Those that lent to it are asked first, and hold nothing of it now.
        lent.iter_mut().for_each(|lent| lent.room = 0);
    }
    let was = machine.lacks || !machine.not_lent_by.is_empty();
    if machine.kept != across.kept || machine.lent != lent || was {
        let _ = change_machine(state, id, |machine| {
            machine.kept = across.kept;
            machine.lent = lent;
            machine.lacks = false;
            machine.not_lent_by.clear();
        });
    }
    if asked && settle(state, id).is_err() {
        let _ = change_machine(state, id, |machine| machine.lent = across.lent);
    }
}

/// Settles who lends the machine processors, after a change to where it is, how
/// large it is or who may lend. One that the others cannot lend what it has
/// more than its worker keeps what it had, and its refusal says so.
pub fn settle(state: &mut State, id: &str) -> Result<(), Refusal> {
    if !crate::rules::seventeenth(state) {
        return Ok(());
    }
    let machine = machine_at(state, id)?;
    let Lendable { lent, lacks, .. } = wished(state, machine)?;
    let stays = machine
        .waiting
        .as_ref()
        .is_some_and(|why| why.starts_with(LENDER_STAYS));
    if machine.lent != lent || machine.lacks != lacks || stays {
        change_machine(state, id, |machine| {
            machine.lent = lent;
            machine.lacks = lacks;
            if stays {
                machine.waiting = None;
            }
        })?;
    }
    Ok(())
}

/// [`settle`] for a machine that has moved. It is where it went, whatever the
/// others can lend it there, so it is lent as much as they can: the rest of its
/// processors take turns.
pub fn settle_moved(state: &mut State, id: &str) {
    if settle(state, id).is_ok() {
        return;
    }
    let Ok(machine) = machine_at(state, id) else {
        return;
    };
    let home = machine.on.as_deref().unwrap_or_default();
    if let Ok(can) = lendable(state, machine, home) {
        let _ = change_machine(state, id, |machine| {
            machine.lent = can.lent;
            machine.lacks = can.lacks;
            // What it was said to wait for is over.
            if (machine.waiting.as_ref()).is_some_and(|why| why.starts_with(LENDER_STAYS)) {
                machine.waiting = None;
            }
        });
    }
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
/// the worker drains no further until it can. One found dead runs none of them,
/// whatever becomes of this: the machine has all of its processors at home by now,
/// so it is lent what others can, and more once they can ([`some_lack`]).
pub fn drains(state: &mut State, node: &str) {
    let is_dead = worker_at(state, node).is_ok_and(|member| member.health() == proto::Health::Dead);
    for id in lent_by(state, node) {
        let Err(refusal) = settle(state, &id) else {
            continue;
        };
        if is_dead && machine_at(state, &id).is_ok_and(|machine| machine.kept.is_none()) {
            settle_moved(state, &id);
            continue;
        }
        let why: Option<model::NoRoom> = refusal.decode().ok();
        let why = why.and_then(|why| why.why).unwrap_or(refusal.reason);
        let why = format!("{LENDER_STAYS}{why}");
        if machine_at(state, &id).is_ok_and(|machine| machine.waiting.as_ref() != Some(&why)) {
            let _ = change_machine(state, &id, |machine| machine.waiting = Some(why));
        }
    }
}

/// A worker found dead lends nothing: each machine it lent processors is lent
/// them by others. One that they cannot lend as many keeps it as its lender,
/// for when it is back: a worker is found dead for a moment too.
fn died(state: &mut State, node: &str) {
    for id in lent_by(state, node) {
        let Ok(machine) = machine_at(state, &id) else {
            continue;
        };
        if let Ok(can) = wished(state, machine)
            && can.lent != machine.lent
            && cpus_of(&can.lent) >= cpus_of(&machine.lent)
        {
            let _ = change_machine(state, &id, |machine| {
                machine.lent = can.lent;
                machine.lacks = can.lacks;
            });
        }
    }
}

/// Each machine that is lent fewer processors than it is to be is lent more once
/// others can: a worker came back, takes machines again, or has room now.
fn some_lack(state: &mut State) {
    let machines = state.table::<Machines>();
    if machines.count::<MachineLacksLenders>(&true) == 0 {
        return;
    }
    let ids: Vec<String> = machines
        .on::<MachineLacksLenders>(&true)
        .map(|machine| machine.id.clone())
        .collect();
    for id in ids {
        let Ok(machine) = machine_at(state, &id) else {
            continue;
        };
        let home = machine.on.as_deref().unwrap_or_default();
        if let Ok(can) = lendable(state, machine, home)
            && (cpus_of(&can.lent) > cpus_of(&machine.lent) || !can.lacks)
        {
            let _ = change_machine(state, &id, |machine| {
                machine.lent = can.lent;
                machine.lacks = can.lacks;
            });
        }
    }
}

/// The worker that `machine` is on says that `by`, which is to lend it processors,
/// does not: it refused, or its vmm is not reached from there. Another is asked, if
/// one can. If none can that one stays; but if others were left out before it,
/// they are asked once more in its place.
pub fn not_lent(state: &mut State, id: &str, by: &str) -> Result<(), Refusal> {
    let machine = machine_at(state, id)?;
    let is_its = machine.lent.iter().any(|lent| lent.by == by);
    if !crate::rules::seventeenth(state) || !is_its || machine.kept.is_some() {
        return Ok(());
    }
    let mut not_by = machine.not_lent_by.clone();
    not_by.retain(|not| not != by);
    not_by.push(String::from(by));
    change_machine(state, id, |machine| machine.not_lent_by = not_by)?;
    settle_moved(state, id);
    let machine = machine_at(state, id)?;
    if machine.not_lent_by.len() > 1 && machine.lent.iter().any(|lent| lent.by == by) {
        change_machine(state, id, |machine| {
            machine.not_lent_by = vec![String::from(by)];
        })?;
        settle_moved(state, id);
    }
    Ok(())
}

/// After every change, as it may have made room somewhere: for what workers
/// that died or drain still lend, others are looked for once more.
pub fn looked_again(state: &mut State) {
    if !crate::rules::seventeenth(state) {
        return;
    }
    some_lack(state);
    let members = state.table::<Members>();
    if members.count::<MemberLendingNoMore>(&true) == 0 {
        return;
    }
    let going: Vec<(String, bool)> = members
        .by_in_order::<MemberLendingNoMore>(true..=true)
        .filter_map(|member| {
            let drains = member.membership() == proto::Membership::Draining;
            Some((String::from(member_name(member)?), drains))
        })
        .collect();
    for (node, draining) in going {
        match draining {
            true => drains(state, &node),
            false => died(state, &node),
        }
    }
    super::settle_drains(state);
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
        shares.push(Share::of(name, left.min(most), most));
    }
    Ok(shares)
}

/// The workers `by`, or those the cluster picks when none is named, lend the
/// machine this many of its processors from now on, whatever it was lent
/// before; none gives them back.
pub fn lend(state: &mut State, change: proto::LendProcessors) -> Applied {
    is_whole(state, &change.machine)?;
    let machine = machine_at(state, &change.machine)?;
    let need = need_of_all(state, machine);
    if change.cpus > 0 && !can_be_lent(&need) {
        return Err(no_room(String::from(
            "only an x86-64 machine of at most 255 processors can have them on several workers",
        )));
    }
    let before = machine.clone();
    let shares = match (change.cpus, change.by.is_empty()) {
        (0, _) => Vec::new(),
        (cpus, _) if cpus >= need.cpus => {
            return Err(malformed(
                "fewer processors than the machine has: it keeps one of its own at least",
            ));
        }
        (cpus, true) => {
            let home = machine.on.as_deref().unwrap_or_default();
            lenders(state, home, &need, cpus, &before.lent, &[])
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
    change_machine(state, &change.machine, |machine| {
        machine.lent = lent;
        machine.lend = (change.cpus > 0).then_some(change.cpus);
        // Whoever asks may know better.
        machine.not_lent_by.clear();
    })?;
    if let Err(refusal) = settle(state, &change.machine) {
        change_machine(state, &change.machine, |machine| *machine = before)?;
        return Err(refusal);
    }
    Ok(Answer::of(machine_at(state, &change.machine)?))
}
