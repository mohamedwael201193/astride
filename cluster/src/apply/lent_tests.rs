use prost::Message;

use super::*;

const GIB: u64 = 1 << 30;

fn change(change: Change) -> proto::Change {
    proto::Change {
        change: Some(change),
    }
}

fn done<M: Message + Default>(outcome: Outcome) -> M {
    match outcome {
        Outcome::Done(answer) => answer.decode().unwrap(),
        Outcome::Refused(refusal) => panic!("refused: {refusal:?}"),
    }
}

fn refused(outcome: Outcome) -> Refusal {
    match outcome {
        Outcome::Refused(refusal) => refusal,
        Outcome::Done(_) => panic!("not refused"),
    }
}

/// Why there is no room, in the refusal's own words.
fn why(outcome: Outcome) -> String {
    let refusal = refused(outcome);
    assert_eq!(refusal.detail_type, "virtax.machine.NoRoom");
    refusal
        .decode::<model::NoRoom>()
        .unwrap()
        .why
        .unwrap_or_default()
}

/// Workers w1, w2 and so on, with these many processors and 64 GiB each.
fn cluster(cpus: &[u32]) -> State {
    let mut state = State::default();
    state.set_rules(crate::rules::FOURTEENTH);
    for (at, cpus) in cpus.iter().enumerate() {
        let name = format!("w{}", at + 1);
        done::<proto::Member>(apply_to(
            &mut state,
            change(Change::Join(proto::JoinNode {
                name: name.clone(),
                at: format!("10.0.0.{}", at + 1),
                kind: proto::NodeKind::Worker as i32,
                applies: Some(crate::APPLIES),
                has: Some(model::Has {
                    architecture: model::Architecture::X8664 as i32,
                    interrupt_controllers: Vec::new(),
                }),
            })),
        ));
        done::<proto::Member>(apply_to(
            &mut state,
            change(Change::Capacity(proto::Capacity {
                node: name,
                cpus: *cpus,
                memory_total: 64 * GIB,
                memory_in_use: Some(0),
                ..Default::default()
            })),
        ));
    }
    state
}

fn create(state: &mut State, id: &str, cpus: u32, memory: u64, on: &str) -> Outcome {
    done::<model::Disk>(apply_to(
        state,
        change(Change::CreateDisk(proto::CreateDisk {
            id: format!("d-{id}"),
            size: GIB,
            live: format!("{id}-live"),
            base: format!("{id}-base"),
            ..Default::default()
        })),
    ));
    done::<model::Disk>(apply_to(
        state,
        change(Change::Reported(proto::Reported {
            reported: Some(proto::reported::Reported::Ready(proto::ReadyDisk {
                disk: format!("d-{id}"),
                ..Default::default()
            })),
            ..Default::default()
        })),
    ));
    create_on_its_disk(state, id, cpus, memory, on)
}

fn create_on_its_disk(state: &mut State, id: &str, cpus: u32, memory: u64, on: &str) -> Outcome {
    apply_to(
        state,
        change(Change::CreateMachine(proto::CreateMachine {
            id: String::from(id),
            start: Some(model::Start {
                from: Some(model::start::From::Efi(model::FromEfi {
                    architecture: None,
                    disk: format!("d-{id}"),
                    size: Some(model::Size {
                        cpus,
                        memory,
                        most: Some(model::MostGiven {
                            cpus: Some(64),
                            memory: Some(32 * GIB),
                        }),
                    }),
                })),
            }),
            on: String::from(on),
            ..Default::default()
        })),
    )
}

/// The names in `by`, which has a space between any two.
fn named(by: &str) -> Vec<String> {
    by.split_whitespace().map(String::from).collect()
}

fn lend(state: &mut State, machine: &str, by: &str, cpus: u32) -> Outcome {
    apply_to(
        state,
        change(Change::LendProcessors(proto::LendProcessors {
            machine: String::from(machine),
            by: named(by),
            cpus,
        })),
    )
}

fn runs(state: &mut State, machine: &str, on: &str) {
    done::<proto::Placed>(apply_to(
        state,
        change(Change::Reported(proto::Reported {
            reported: Some(proto::reported::Reported::Transition(proto::Transition {
                machine: String::from(machine),
                to: Phase::Running as i32,
                on: String::from(on),
            })),
            by: String::from(on),
            ..Default::default()
        })),
    ));
}

fn resize(state: &mut State, machine: &str, cpus: u32) -> Outcome {
    apply_to(
        state,
        change(Change::ResizeMachine(proto::ResizeMachine {
            machine: String::from(machine),
            cpus: Some(cpus),
            memory: None,
        })),
    )
}

fn drain(state: &mut State, node: &str) -> proto::Membership {
    done::<proto::Member>(apply_to(
        state,
        change(Change::Drain(proto::DrainNode {
            node: String::from(node),
        })),
    ))
    .membership()
}

fn lent(state: &State, machine: &str) -> Option<(String, u32, bool)> {
    machine_at(state, machine)
        .unwrap()
        .lent
        .first()
        .map(|lent| (lent.by.clone(), lent.cpus, lent.asked))
}

fn by(name: &str, cpus: u32, asked: bool) -> Option<(String, u32, bool)> {
    Some((String::from(name), cpus, asked))
}

/// Who lends the machine how many, in the machine's order, as "w3 8, w1 2".
fn each(state: &State, machine: &str) -> String {
    let machine = machine_at(state, machine).unwrap();
    let each: Vec<String> = machine
        .lent
        .iter()
        .map(|lent| format!("{} {}", lent.by, lent.cpus))
        .collect();
    each.join(", ")
}

fn found(state: &mut State, node: &str, found: proto::Found) {
    done::<proto::Member>(apply_to(
        state,
        change(Change::Health(proto::FoundHealth {
            node: String::from(node),
            found: found as i32,
        })),
    ));
}

/// The memory each worker was given, by the sum kept and by a walk of all.
fn given_to(state: &State, worker: &str) -> u64 {
    let given = place::given_to(state, worker);
    assert_eq!(given, place::given_to_walked(state, worker), "{worker}");
    given / GIB
}

#[test]
fn a_machine_larger_than_any_worker_is_on_the_largest_and_lent_the_rest() {
    let mut state = cluster(&[8, 16, 12]);
    let machine: proto::Placed = done(create(&mut state, "big", 24, 4 * GIB, ""));
    assert_eq!(machine.on.as_deref(), Some("w2"));
    assert_eq!(lent(&state, "big"), by("w3", 8, false));
    assert_eq!((given_to(&state, "w2"), given_to(&state, "w3")), (4, 4));
    assert_eq!(given_to(&state, "w1"), 0);
}

#[test]
fn it_goes_where_it_is_asked_to_and_is_lent_what_that_worker_has_not() {
    let mut state = cluster(&[8, 16, 12]);
    let machine: proto::Placed = done(create(&mut state, "big", 18, GIB, "w1"));
    assert_eq!(machine.on.as_deref(), Some("w1"));
    assert_eq!(lent(&state, "big"), by("w2", 10, false));
}

#[test]
fn one_that_all_workers_together_cannot_hold_is_refused_as_before() {
    let mut state = cluster(&[8, 16, 12]);
    refused(create(&mut state, "big", 37, GIB, ""));
    refused(create(&mut state, "wide", 24, 33 * 4 * GIB, ""));
    let mut state = cluster(&[8, 8]);
    state.set_rules(crate::rules::TWELFTH);
    refused(create(&mut state, "big", 12, GIB, ""));
}

#[test]
fn a_machine_that_fits_is_lent_nothing_until_someone_asks() {
    let mut state = cluster(&[8, 8]);
    done::<proto::Placed>(create(&mut state, "m", 4, 2 * GIB, "w1"));
    assert_eq!(lent(&state, "m"), None);
    done::<proto::Placed>(lend(&mut state, "m", "w2", 2));
    assert_eq!(lent(&state, "m"), by("w2", 2, true));
    assert_eq!(given_to(&state, "w2"), 2);
    done::<proto::Placed>(lend(&mut state, "m", "w2", 3));
    assert_eq!(lent(&state, "m"), by("w2", 3, true));
    done::<proto::Placed>(lend(&mut state, "m", "", 0));
    assert_eq!((lent(&state, "m"), given_to(&state, "w2")), (None, 0));
    done::<proto::Placed>(lend(&mut state, "m", "", 1));
    assert_eq!(
        lent(&state, "m"),
        by("w2", 1, true),
        "the one that can is picked"
    );
}

#[test]
fn what_makes_no_sense_or_does_not_fit_is_refused_and_changes_nothing() {
    let mut state = cluster(&[8, 8, 2]);
    done::<proto::Placed>(create(&mut state, "m", 4, 2 * GIB, "w1"));
    for (to, cpus) in [
        ("w1", 1),
        ("w2", 4),
        ("w2", 9),
        ("w3", 3),
        ("nowhere", 1),
        ("", 4),
    ] {
        refused(lend(&mut state, "m", to, cpus));
        assert_eq!(lent(&state, "m"), None, "{cpus} of {to}");
    }
    for (to, cpus) in [
        ("w2 w1", 2),
        ("w3 w1", 2),
        ("w3 w3", 3),
        ("w2 nowhere", 2),
        ("w2 w3", 4),
    ] {
        refused(lend(&mut state, "m", to, cpus));
        assert_eq!(each(&state, "m"), "", "{cpus} of {to}");
    }
    refused(lend(&mut state, "none", "w2", 1));
    state.set_rules(crate::rules::TWELFTH);
    refused(lend(&mut state, "m", "w2", 1));
}

#[test]
fn a_machine_larger_than_its_worker_cannot_give_all_of_it_back() {
    let mut state = cluster(&[8, 8]);
    done::<proto::Placed>(create(&mut state, "big", 12, GIB, "w1"));
    // What it needs it is lent, whoever asks for less.
    done::<proto::Placed>(lend(&mut state, "big", "", 0));
    assert_eq!(lent(&state, "big"), by("w2", 4, false));
    done::<proto::Placed>(lend(&mut state, "big", "w2", 1));
    assert_eq!(lent(&state, "big"), by("w2", 4, true));
}

#[test]
fn a_machine_grows_past_its_worker_and_shrinks_back_onto_it() {
    let mut state = cluster(&[8, 6]);
    done::<proto::Placed>(create(&mut state, "m", 4, GIB, "w1"));
    runs(&mut state, "m", "w1");
    done::<proto::Placed>(resize(&mut state, "m", 13));
    assert_eq!(lent(&state, "m"), by("w2", 5, false));
    assert!(why(resize(&mut state, "m", 15)).contains("7 processors more than w1"));
    let machine = machine_at(&state, "m").unwrap();
    assert_eq!(machine.shape.as_ref().unwrap().cpus, 13, "as it was");
    assert_eq!(lent(&state, "m"), by("w2", 5, false));
    done::<proto::Placed>(resize(&mut state, "m", 8));
    assert_eq!((lent(&state, "m"), given_to(&state, "w2")), (None, 0));
}

#[test]
fn a_lender_that_drains_is_replaced_or_done_without() {
    let mut state = cluster(&[8, 8, 8]);
    done::<proto::Placed>(create(&mut state, "big", 12, GIB, "w1"));
    done::<proto::Placed>(create(&mut state, "m", 4, GIB, "w3"));
    done::<proto::Placed>(lend(&mut state, "m", "w2", 2));
    assert_eq!(lent(&state, "big"), by("w2", 4, false));
    assert_eq!(drain(&mut state, "w2"), proto::Membership::Drained);
    assert_eq!(lent(&state, "big"), by("w3", 4, false));
    assert_eq!(lent(&state, "m"), by("w1", 2, true));
}

#[test]
fn a_lender_nothing_can_replace_drains_no_further_and_the_machine_says_why() {
    let mut state = cluster(&[8, 8]);
    done::<proto::Placed>(create(&mut state, "big", 12, GIB, "w1"));
    assert_eq!(drain(&mut state, "w2"), proto::Membership::Draining);
    assert_eq!(lent(&state, "big"), by("w2", 4, false));
    let waits = machine_at(&state, "big").unwrap().waiting.clone().unwrap();
    assert!(waits.starts_with(lent::LENDER_STAYS), "{waits}");
}

#[test]
fn a_machine_larger_than_any_two_workers_is_lent_the_rest_by_as_few_as_have_it() {
    let mut state = cluster(&[8, 16, 12, 4]);
    let machine: proto::Placed = done(create(&mut state, "three", 30, 4 * GIB, ""));
    assert_eq!(machine.on.as_deref(), Some("w2"));
    assert_eq!(each(&state, "three"), "w3 12, w1 2");
    for (worker, given) in [("w1", 4), ("w2", 4), ("w3", 4), ("w4", 0)] {
        assert_eq!(given_to(&state, worker), given, "{worker}");
    }
    let machine: proto::Placed = done(create(&mut state, "all", 40, GIB, "w4"));
    assert_eq!(machine.on.as_deref(), Some("w4"));
    assert_eq!(each(&state, "all"), "w2 16, w3 12, w1 8");
    refused(create(&mut state, "more", 41, GIB, ""));
}

#[test]
fn a_worker_with_no_room_for_the_machine_s_memory_lends_it_nothing() {
    let mut state = cluster(&[8, 8, 8, 8]);
    // A worker gives its memory twice: this leaves w2 16 GiB of 128.
    for at in 0..4 {
        let id = format!("full{at}");
        done::<proto::Placed>(create(&mut state, &id, 1, 28 * GIB, "w2"));
    }
    done::<proto::Placed>(create(&mut state, "big", 24, 17 * GIB, "w1"));
    assert_eq!(each(&state, "big"), "w3 8, w4 8");
    refused(create(&mut state, "wide", 25, 17 * GIB, "w1"));
    done::<proto::Placed>(create(&mut state, "fits", 25, 16 * GIB, "w1"));
    assert_eq!(each(&state, "fits"), "w2 8, w3 8, w4 1");
}

#[test]
fn those_named_lend_in_the_order_they_are_named_each_as_many_as_it_has() {
    let mut state = cluster(&[16, 4, 8, 2]);
    done::<proto::Placed>(create(&mut state, "m", 16, 2 * GIB, "w1"));
    done::<proto::Placed>(lend(&mut state, "m", "w4 w2 w3", 9));
    assert_eq!(each(&state, "m"), "w4 2, w2 4, w3 3");
    done::<proto::Placed>(lend(&mut state, "m", "w3 w2 w4", 9));
    assert_eq!(each(&state, "m"), "w3 8, w2 1", "w4 is not needed");
    assert_eq!((given_to(&state, "w3"), given_to(&state, "w4")), (2, 0));
    assert_eq!(
        why(lend(&mut state, "m", "w2 w4", 7)),
        "w2 and w4 cannot lend 7 processors to a machine of its size"
    );
    assert_eq!(each(&state, "m"), "w3 8, w2 1", "as it was");
    assert_eq!(
        why(lend(&mut state, "m", "", 15)),
        "the other workers cannot lend 15 processors to a machine of its size"
    );
}

#[test]
fn the_cluster_picks_several_when_no_one_worker_can_and_keeps_those_that_lend() {
    let mut state = cluster(&[16, 4, 8, 2]);
    done::<proto::Placed>(create(&mut state, "m", 16, GIB, "w1"));
    done::<proto::Placed>(lend(&mut state, "m", "", 10));
    assert_eq!(each(&state, "m"), "w3 8, w2 2");
    done::<proto::Placed>(lend(&mut state, "m", "w4", 2));
    done::<proto::Placed>(lend(&mut state, "m", "", 5));
    assert_eq!(each(&state, "m"), "w4 2, w3 3", "w4 lends it some already");
}

#[test]
fn what_changes_with_the_size_of_a_machine_is_changed_at_its_last_lender_first() {
    let mut state = cluster(&[8, 4, 6, 2]);
    done::<proto::Placed>(create(&mut state, "m", 8, GIB, "w1"));
    runs(&mut state, "m", "w1");
    done::<proto::Placed>(resize(&mut state, "m", 16));
    assert_eq!(each(&state, "m"), "w3 6, w2 2");
    done::<proto::Placed>(resize(&mut state, "m", 18));
    assert_eq!(each(&state, "m"), "w3 6, w2 4", "the last lends more first");
    done::<proto::Placed>(resize(&mut state, "m", 19));
    assert_eq!(each(&state, "m"), "w3 6, w2 4, w4 1");
    assert!(why(resize(&mut state, "m", 21)).contains("13 processors more than w1"));
    done::<proto::Placed>(resize(&mut state, "m", 15));
    assert_eq!(each(&state, "m"), "w3 6, w2 1");
    done::<proto::Placed>(resize(&mut state, "m", 12));
    assert_eq!(each(&state, "m"), "w3 4");
    done::<proto::Placed>(resize(&mut state, "m", 16));
    assert_eq!(
        each(&state, "m"),
        "w3 6, w2 2",
        "the first lends more before another does"
    );
}

#[test]
fn a_machine_s_memory_grows_only_where_every_lender_has_room_for_it() {
    let mut state = cluster(&[8, 8, 8]);
    done::<proto::Placed>(create(&mut state, "m", 24, 4 * GIB, "w1"));
    runs(&mut state, "m", "w1");
    for at in 0..4 {
        let id = format!("full{at}");
        done::<proto::Placed>(create(&mut state, &id, 1, 30 * GIB, "w3"));
    }
    let grows = |memory: u64| {
        change(Change::ResizeMachine(proto::ResizeMachine {
            machine: String::from("m"),
            cpus: None,
            memory: Some(memory),
        }))
    };
    done::<proto::Placed>(apply_to(&mut state, grows(8 * GIB)));
    for (worker, given) in [("w1", 8), ("w2", 8), ("w3", 128)] {
        assert_eq!(given_to(&state, worker), given, "{worker}");
    }
    refused(apply_to(&mut state, grows(9 * GIB)));
    assert_eq!(each(&state, "m"), "w2 8, w3 8");
    assert_eq!((given_to(&state, "w1"), given_to(&state, "w3")), (8, 128));
}

#[test]
fn one_lender_that_drains_is_replaced_in_its_place_and_the_others_stay() {
    let mut state = cluster(&[8, 4, 4, 4, 2]);
    done::<proto::Placed>(create(&mut state, "big", 16, GIB, "w1"));
    assert_eq!(each(&state, "big"), "w2 4, w3 4");
    assert_eq!(drain(&mut state, "w2"), proto::Membership::Drained);
    assert_eq!(each(&state, "big"), "w4 4, w3 4");
    // Nobody has as many as w4 lends now.
    assert_eq!(drain(&mut state, "w4"), proto::Membership::Draining);
    assert_eq!(each(&state, "big"), "w4 4, w3 4");
    done::<proto::Placed>(create(&mut state, "m", 8, GIB, "w1"));
    done::<proto::Placed>(lend(&mut state, "m", "w3 w5", 6));
    assert_eq!(drain(&mut state, "w3"), proto::Membership::Draining, "big");
    assert_eq!(each(&state, "m"), "w5 2", "as many as there are");
}

#[test]
fn a_machine_that_moves_onto_a_lender_is_lent_those_by_another() {
    let mut state = cluster(&[8, 8, 8, 4]);
    done::<proto::Placed>(create(&mut state, "m", 8, GIB, "w1"));
    runs(&mut state, "m", "w1");
    done::<proto::Placed>(lend(&mut state, "m", "w4 w2", 6));
    assert_eq!(each(&state, "m"), "w4 4, w2 2");
    done::<proto::Placed>(apply_to(
        &mut state,
        change(Change::MoveMachine(proto::MoveMachine {
            machine: String::from("m"),
            to: String::from("w2"),
            ..Default::default()
        })),
    ));
    assert_eq!(given_to(&state, "w2"), 1, "given once for both");
    done::<proto::Noted>(apply_to(
        &mut state,
        change(Change::Reported(proto::Reported {
            reported: Some(proto::reported::Reported::Taken(proto::TakenHere {
                point: String::from("m.move.1"),
                of: Some(proto::Taken::default()),
                machine: String::from("m"),
            })),
            ..Default::default()
        })),
    ));
    done::<proto::Placed>(apply_to(
        &mut state,
        change(Change::Reported(proto::Reported {
            reported: Some(proto::reported::Reported::Moved(proto::reported::Moved {
                machine: String::from("m"),
                to: String::from("w2"),
                from: String::from("m.move.1"),
            })),
            ..Default::default()
        })),
    ));
    assert_eq!(each(&state, "m"), "w4 4, w1 2");
    for (worker, given) in [("w1", 1), ("w2", 1), ("w3", 0), ("w4", 1)] {
        assert_eq!(given_to(&state, worker), given, "{worker}");
    }
}

#[test]
fn a_lender_found_dead_is_replaced_and_kept_when_there_is_none_other() {
    let mut state = cluster(&[8, 4, 4, 4]);
    done::<proto::Placed>(create(&mut state, "big", 16, GIB, "w1"));
    done::<proto::Placed>(create(&mut state, "m", 8, GIB, "w1"));
    done::<proto::Placed>(lend(&mut state, "m", "w2 w3 w4", 7));
    assert_eq!(each(&state, "m"), "w2 4, w3 3");
    found(&mut state, "w3", proto::Found::Dead);
    assert_eq!(each(&state, "big"), "w2 4, w4 4");
    assert_eq!(each(&state, "m"), "w2 4, w4 3");
    found(&mut state, "w2", proto::Found::Dead);
    assert_eq!(each(&state, "big"), "w2 4, w4 4", "for when w2 is back");
    assert_eq!(
        each(&state, "m"),
        "w2 4, w4 3",
        "nor does it lose what was asked"
    );
}

/// What holds of every machine in `state`, whatever was done before.
fn holds(state: &State, workers: &[u32], after: &str) {
    for at in 1..=workers.len() {
        given_to(state, &format!("w{at}"));
    }
    let has = |name: &str| workers[name[1..].parse::<usize>().unwrap() - 1];
    for machine in state.table::<Machines>().in_order() {
        let said = format!(
            "{after}: {} is lent {}",
            machine.id,
            each(state, &machine.id)
        );
        let shape = machine.shape.as_ref().unwrap();
        let mut names: Vec<&str> = machine.lent.iter().map(|lent| lent.by.as_str()).collect();
        names.extend(machine.on.as_deref());
        let mut once = names.clone();
        once.sort_unstable();
        once.dedup();
        assert_eq!(once.len(), names.len(), "{said}");
        for lent in &machine.lent {
            assert!((1..=has(&lent.by)).contains(&lent.cpus), "{said}");
            assert_eq!((lent.memory, lent.room), (0, shape.memory), "{said}");
        }
        let cpus = lent::cpus_of(&machine.lent);
        assert!(cpus < shape.cpus, "{said}");
        let asked: Vec<bool> = machine.lent.iter().map(|lent| lent.asked).collect();
        assert!(asked.windows(2).all(|two| two[0] == two[1]), "{said}");
        if let Some(on) = &machine.on {
            let over = shape.cpus.saturating_sub(has(on));
            assert!(cpus >= over, "{said}, and needs {over}");
            assert!(
                asked.contains(&true) || cpus == over,
                "{said}, and needs {over}"
            );
        }
    }
}

#[test]
fn whatever_is_done_no_machine_is_lent_by_its_own_worker_twice_by_one_or_too_few() {
    const WORKERS: [u32; 6] = [8, 12, 4, 16, 2, 6];
    let mut lent_by_several = 0;
    for seed in 1..=40_u64 {
        let mut dice = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15);
        let mut roll = move |most: u64| {
            dice ^= dice << 13;
            dice ^= dice >> 7;
            dice ^= dice << 17;
            dice % most
        };
        let mut state = cluster(&WORKERS);
        let mut disks = std::collections::BTreeSet::new();
        for step in 0..120 {
            let worker = |at: u64| format!("w{}", at + 1);
            let id = format!("m{}", roll(6));
            let on = machine_at(&state, &id)
                .ok()
                .and_then(|machine| machine.on.clone());
            let did = match roll(10) {
                0 | 1 => {
                    let cpus = 1 + u32::try_from(roll(44)).unwrap();
                    let on = [String::new(), worker(roll(6))][usize::from(roll(2) == 0)].clone();
                    if machine_at(&state, &id).is_ok() {
                        continue;
                    }
                    let memory = (1 + roll(12)) * GIB;
                    match disks.insert(id.clone()) {
                        true => create(&mut state, &id, cpus, memory, &on),
                        false => create_on_its_disk(&mut state, &id, cpus, memory, &on),
                    }
                }
                2..=4 => {
                    let names: Vec<String> = (0..roll(4)).map(|_| worker(roll(6))).collect();
                    let cpus = u32::try_from(roll(20)).unwrap();
                    lend(&mut state, &id, &names.join(" "), cpus)
                }
                5 | 6 => {
                    if let Some(on) = &on {
                        runs(&mut state, &id, on);
                    }
                    resize(&mut state, &id, 1 + u32::try_from(roll(44)).unwrap())
                }
                7 => {
                    let node = worker(roll(6));
                    apply_to(&mut state, change(Change::Drain(proto::DrainNode { node })))
                }
                8 => {
                    let node = worker(roll(6));
                    found(&mut state, &node, proto::Found::Dead);
                    apply_to(
                        &mut state,
                        change(Change::Health(proto::FoundHealth {
                            node,
                            found: proto::Found::Alive as i32,
                        })),
                    )
                }
                _ => {
                    let node = worker(roll(6));
                    apply_to(
                        &mut state,
                        change(Change::Undrain(proto::UndrainNode { node })),
                    )
                }
            };
            let done = matches!(did, Outcome::Done(_));
            holds(
                &state,
                &WORKERS,
                &format!("seed {seed}, step {step}, {id}, done {done}"),
            );
            lent_by_several += state
                .table::<Machines>()
                .in_order()
                .filter(|machine| machine.lent.len() > 1)
                .count();
        }
    }
    assert!(lent_by_several > 1000, "{lent_by_several}");
}
