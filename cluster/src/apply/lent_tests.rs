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
    state.set_rules(crate::rules::SEVENTEENTH);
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

/// A machine with as much memory as is said, which cannot grow.
fn create_large(state: &mut State, id: &str, cpus: u32, memory: u64, on: &str) -> Outcome {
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
    large_on_its_disk(state, id, cpus, memory, on)
}

fn large_on_its_disk(state: &mut State, id: &str, cpus: u32, memory: u64, on: &str) -> Outcome {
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
                        most: None,
                    }),
                })),
            }),
            on: String::from(on),
            ..Default::default()
        })),
    )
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
    refused(create(&mut state, "wide", 24, 160 * GIB, ""));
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

/// A server that lent and is gone for good is taken out of the cluster while the machine, which
/// nobody else can lend as much, runs on at home; and it is lent the rest once somebody can.
#[test]
fn a_lender_that_is_dead_for_good_is_drained_and_leaves_while_the_machine_runs() {
    let mut state = cluster(&[8, 8]);
    done::<proto::Placed>(create(&mut state, "big", 12, GIB, "w1"));
    runs(&mut state, "big", "w1");
    assert_eq!(drain(&mut state, "w2"), proto::Membership::Draining);
    found(&mut state, "w2", proto::Found::Dead);
    let membership = |state: &State| {
        let member = state.table::<Members>().get(&String::from("w2"));
        member.map(|member| member.membership())
    };
    assert_eq!(membership(&state), Some(proto::Membership::Drained));
    let machine = machine_at(&state, "big").unwrap();
    assert_eq!(
        (machine.lent.len(), machine.lacks, &machine.waiting),
        (0, true, &None),
        "it does without, and waits for nothing"
    );
    let left = apply_to(
        &mut state,
        change(Change::Leave(proto::LeaveNode {
            node: String::from("w2"),
        })),
    );
    assert!(matches!(left, Outcome::Done(_)), "it leaves");
    // Whichever comes first, the drain or the death.
    let mut state = cluster(&[8, 8, 2]);
    done::<proto::Placed>(create(&mut state, "big", 12, GIB, "w1"));
    runs(&mut state, "big", "w1");
    found(&mut state, "w2", proto::Found::Dead);
    assert_eq!(drain(&mut state, "w2"), proto::Membership::Drained);
    assert_eq!(
        lent(&state, "big"),
        by("w3", 2, false),
        "as many as there are"
    );
    assert!(machine_at(&state, "big").unwrap().lacks);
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
    done::<proto::Placed>(create(&mut state, "fits", 25, 16 * GIB, "w1"));
    assert_eq!(each(&state, "fits"), "w2 8, w3 8, w4 1");
    refused(create(&mut state, "wide", 25, 17 * GIB, "w1"));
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

/// It goes to the worker that lends to it, is lent processors by the one it left, and is
/// brought back there before the other ran it.
#[test]
fn a_machine_that_is_brought_back_is_not_lent_processors_by_its_own_worker() {
    let mut state = cluster(&[8, 8]);
    done::<proto::Placed>(create(&mut state, "m", 8, GIB, "w1"));
    runs(&mut state, "m", "w1");
    done::<proto::Placed>(lend(&mut state, "m", "w2", 4));
    done::<proto::Placed>(apply_to(
        &mut state,
        change(Change::MoveMachine(proto::MoveMachine {
            machine: String::from("m"),
            to: String::from("w2"),
            ..Default::default()
        })),
    ));
    done::<proto::Placed>(apply_to(
        &mut state,
        change(Change::Switch(proto::Switch {
            machine: String::from("m"),
            from: String::from("w1"),
            to: String::from("w2"),
            volumes: vec![proto::switch::Volume {
                volume: String::from("d-m"),
                live: String::from("m-live"),
                ..Default::default()
            }],
            ..Default::default()
        })),
    ));
    assert_eq!(each(&state, "m"), "w1 4", "by the one it left");
    done::<proto::Placed>(apply_to(
        &mut state,
        change(Change::BringBack(proto::BringBack {
            machine: String::from("m"),
            from: String::from("w1"),
            to: String::from("w2"),
        })),
    ));
    let machine = machine_at(&state, "m").unwrap();
    assert_eq!(machine.on.as_deref(), Some("w1"));
    assert_eq!(each(&state, "m"), "w2 4");
}

#[test]
fn a_machine_is_on_no_more_workers_than_a_vmm_takes() {
    let mut state = cluster(&[1; 18]);
    done::<proto::Placed>(create(&mut state, "m", 16, GIB, ""));
    assert_eq!(machine_at(&state, "m").unwrap().lent.len(), 15);
    let mut state = cluster(&[1; 18]);
    let refusal = refused(create(&mut state, "n", 17, GIB, ""));
    assert_eq!(refusal.detail_type, "virtax.machine.NoRoom");
}

#[test]
fn a_dead_or_draining_lender_is_replaced_as_soon_as_another_can() {
    let mut state = cluster(&[8, 4, 4]);
    done::<proto::Placed>(create(&mut state, "big", 16, 20 * GIB, "w1"));
    assert_eq!(each(&state, "big"), "w2 4, w3 4");
    found(&mut state, "w3", proto::Found::Dead);
    assert_eq!(each(&state, "big"), "w2 4, w3 4", "there is none other");
    // Another joins, and is one as soon as it has said what it has.
    let joins = |name: &str, cpus: u32| {
        [
            change(Change::Join(proto::JoinNode {
                name: String::from(name),
                at: format!("10.0.1.{cpus}"),
                kind: proto::NodeKind::Worker as i32,
                applies: Some(crate::APPLIES),
                has: Some(model::Has {
                    architecture: model::Architecture::X8664 as i32,
                    interrupt_controllers: Vec::new(),
                }),
            })),
            change(Change::Capacity(proto::Capacity {
                node: String::from(name),
                cpus,
                memory_total: 64 * GIB,
                memory_in_use: Some(0),
                ..Default::default()
            })),
        ]
    };
    let [joined, said] = joins("w4", 4);
    done::<proto::Member>(apply_to(&mut state, joined));
    assert_eq!(each(&state, "big"), "w2 4, w3 4", "it may have two");
    done::<proto::Member>(apply_to(&mut state, said));
    assert_eq!(each(&state, "big"), "w2 4, w4 4");
    // The dead one is back, and lends nothing unless it is needed again.
    found(&mut state, "w3", proto::Found::Alive);
    assert_eq!(each(&state, "big"), "w2 4, w4 4");

    // One that drains waits until a machine that stops has made room.
    for (id, memory) in [("a", 30), ("b", 30), ("c", 30), ("d", 30)] {
        done::<proto::Placed>(create(&mut state, id, 1, memory * GIB, "w3"));
    }
    assert_eq!(drain(&mut state, "w4"), proto::Membership::Draining);
    assert_eq!(each(&state, "big"), "w2 4, w4 4");
    let waiting = |state: &State| machine_at(state, "big").unwrap().waiting.clone();
    assert!(waiting(&state).unwrap().starts_with(lent::LENDER_STAYS));
    stops(&mut state, "a");
    assert_eq!(each(&state, "big"), "w2 4, w3 4");
    assert_eq!(waiting(&state), None);
    let w4 = worker_at(&state, "w4").unwrap();
    assert_eq!(w4.membership(), proto::Membership::Drained);
}

#[test]
fn a_machine_says_no_more_that_its_lender_stays_once_that_one_serves_again() {
    let mut state = cluster(&[8, 8]);
    done::<proto::Placed>(create(&mut state, "big", 12, GIB, "w1"));
    assert_eq!(drain(&mut state, "w2"), proto::Membership::Draining);
    let waiting = |state: &State| machine_at(state, "big").unwrap().waiting.clone();
    assert!(waiting(&state).is_some());
    let undrained = proto::UndrainNode {
        node: String::from("w2"),
    };
    done::<proto::Member>(apply_to(&mut state, change(Change::Undrain(undrained))));
    assert_eq!(
        (waiting(&state), each(&state, "big")),
        (None, String::from("w2 4"))
    );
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
            // One of its lenders that was dead for good is drained, and no other has as many: it
            // says that it lacks some, and is lent them once somebody can.
            assert!(cpus >= over || machine.lacks, "{said}, and needs {over}");
            assert!(
                asked.contains(&true) || cpus == over || machine.lacks,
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

/// What each worker has of the machine in GiB, its own first: the processors,
/// the memory that has its place there, and the most that it holds.
fn laid(state: &State, machine: &str) -> String {
    let machine = machine_at(state, machine).unwrap();
    let shape = machine.shape.as_ref().unwrap();
    let away: u64 = machine.lent.iter().map(|lent| lent.memory).sum();
    let own = format!(
        "{} {}/{}/{}",
        machine.on.as_deref().unwrap_or("none"),
        shape.cpus - lent::cpus_of(&machine.lent),
        (shape.memory - away) / GIB,
        machine.kept.unwrap_or(shape.memory) / GIB
    );
    let others = machine.lent.iter().map(|lent| {
        let (memory, room) = (lent.memory / GIB, lent.room / GIB);
        format!("{} {}/{memory}/{room}", lent.by, lent.cpus)
    });
    let all: Vec<String> = std::iter::once(own).chain(others).collect();
    all.join(", ")
}

#[test]
fn a_machine_with_more_memory_than_any_worker_is_laid_on_as_few_as_have_it() {
    let mut state = cluster(&[8, 8, 8, 8]);
    let machine: proto::Placed = done(create_large(&mut state, "wide", 16, 96 * GIB, ""));
    assert_eq!(machine.on.as_deref(), Some("w1"));
    assert_eq!(laid(&state, "wide"), "w1 8/48/60, w2 8/48/60");
    assert_eq!((given_to(&state, "w1"), given_to(&state, "w2")), (60, 60));
    // Its processors would go on one worker; its memory takes three.
    done::<proto::Placed>(create_large(&mut state, "few", 6, 144 * GIB, "w4"));
    assert_eq!(laid(&state, "few"), "w4 2/48/60, w1 2/48/60, w2 2/48/60");
    // What is left is less than any more of this size takes.
    assert_eq!((given_to(&state, "w1"), given_to(&state, "w2")), (120, 120));
    refused(create_large(&mut state, "more", 16, 128 * GIB, ""));
    // One that a worker has room for goes on that one.
    done::<proto::Placed>(create_large(&mut state, "fits", 8, 64 * GIB, ""));
    assert_eq!(laid(&state, "fits"), "w3 8/64/64");
}

#[test]
fn a_machine_that_may_grow_is_not_laid_on_several_by_its_memory_and_says_why() {
    let mut state = cluster(&[8, 8]);
    let grows = change(Change::CreateMachine(proto::CreateMachine {
        id: String::from("grows"),
        start: Some(model::Start {
            from: Some(model::start::From::Efi(model::FromEfi {
                architecture: None,
                disk: String::from("d-wide"),
                size: Some(model::Size {
                    cpus: 16,
                    memory: 96 * GIB,
                    most: Some(model::MostGiven {
                        cpus: None,
                        memory: Some(100 * GIB),
                    }),
                }),
            })),
        }),
        ..Default::default()
    }));
    done::<proto::Placed>(create_large(&mut state, "wide", 16, 96 * GIB, ""));
    stops(&mut state, "wide");
    done::<proto::Removed>(apply_to(
        &mut state,
        change(Change::RemoveMachine(proto::RemoveMachine {
            machine: String::from("wide"),
        })),
    ));
    assert!(why(apply_to(&mut state, grows)).contains("cannot be one that may grow"));
}

#[test]
fn rules_before_the_seventeenth_and_memory_that_is_there_already_are_laid_on_one() {
    let mut state = cluster(&[8, 8]);
    state.set_rules(crate::rules::FOURTEENTH);
    refused(create_large(&mut state, "wide", 16, 96 * GIB, ""));
    refused(create_large(&mut state, "tall", 16, GIB, ""));
}

/// Everything for which a machine has to be on one worker.
fn asked_whole(id: &str) -> Vec<(&'static str, Change)> {
    let machine = || String::from(id);
    let block = model::BlockDevice {
        name: String::from("data"),
        disk: String::from("d-spare"),
        mount_at: None,
    };
    vec![
        (
            "pause",
            Change::PauseMachine(proto::PauseMachine { machine: machine() }),
        ),
        (
            "hibernate",
            Change::HibernateMachine(proto::HibernateMachine { machine: machine() }),
        ),
        (
            "capture",
            Change::CaptureMachine(proto::CaptureMachine {
                machine: machine(),
                point: String::from("p"),
                disks: vec![proto::CapturedDisk {
                    name: String::from("boot"),
                    disk: String::from("d-frozen"),
                    live: String::from("next-live"),
                }],
                ..Default::default()
            }),
        ),
        (
            "move",
            Change::MoveMachine(proto::MoveMachine {
                machine: machine(),
                to: String::from("w3"),
                ..Default::default()
            }),
        ),
        (
            "resize",
            Change::ResizeMachine(proto::ResizeMachine {
                machine: machine(),
                cpus: Some(15),
                memory: None,
            }),
        ),
        (
            "plug",
            Change::PlugDevice(proto::PlugDevice {
                machine: machine(),
                device: Some(proto::NewDevice {
                    kind: Some(proto::new_device::Kind::Block(block)),
                }),
            }),
        ),
        (
            "unplug",
            Change::UnplugDevice(proto::UnplugDevice {
                machine: machine(),
                name: String::from("data"),
            }),
        ),
        (
            "grow",
            Change::GrowDisk(proto::GrowDisk {
                disk: format!("d-{id}"),
                size: 2 * GIB,
            }),
        ),
        (
            "lend",
            Change::LendProcessors(proto::LendProcessors {
                machine: machine(),
                by: Vec::new(),
                cpus: 0,
            }),
        ),
    ]
}

#[test]
fn what_a_machine_has_to_be_whole_for_is_refused_and_changes_nothing_while_it_cannot_be() {
    let mut state = cluster(&[8, 8, 8]);
    done::<proto::Placed>(create_large(&mut state, "wide", 16, 96 * GIB, "w1"));
    runs(&mut state, "wide", "w1");
    let before = state.clone();
    for (what, asked) in asked_whole("wide") {
        let said = why(apply_to(&mut state, change(asked)));
        assert_eq!(
            said,
            "some of the machine's memory has its place on w2, as no worker has as much as it: while it runs, nothing can be done to it for which all of it has to be on w1",
            "{what}"
        );
        assert!(state == before, "{what} changed something");
    }
}

#[test]
fn a_machine_that_some_worker_has_as_much_memory_as_waits_for_room_there() {
    let mut state = cluster(&[8, 8]);
    for (id, on) in [("a", "w1"), ("b", "w1"), ("c", "w2"), ("d", "w2")] {
        done::<proto::Placed>(create_large(&mut state, id, 1, 40 * GIB, on));
    }
    // Each has 48 GiB left to give: between them they have room for its parts.
    refused(create_large(&mut state, "big", 16, 60 * GIB, ""));
    stops(&mut state, "a");
    refused(large_on_its_disk(&mut state, "big", 16, 60 * GIB, ""));
    stops(&mut state, "c");
    done::<proto::Placed>(large_on_its_disk(&mut state, "big", 16, 60 * GIB, ""));
    assert_eq!(laid(&state, "big"), "w1 8/60/60, w2 8/0/60");
    runs(&mut state, "big", "w1");
    for (what, asked) in asked_whole("big") {
        if ["pause", "hibernate", "capture", "grow"].contains(&what) {
            let did = apply_to(&mut state.clone(), change(asked));
            assert!(matches!(did, Outcome::Done(_)), "{what}: {did:?}");
        }
    }
}

fn stops(state: &mut State, machine: &str) {
    done::<proto::Wanted>(apply_to(
        state,
        change(Change::StopMachine(proto::StopMachine {
            machine: String::from(machine),
            force: true,
            grace: 0,
        })),
    ));
}

/// The machine has stopped, as its worker says.
fn stopped(state: &mut State, machine: &str) {
    stops(state, machine);
    done::<proto::Placed>(apply_to(
        state,
        change(Change::Reported(proto::Reported {
            reported: Some(proto::reported::Reported::Transition(proto::Transition {
                machine: String::from(machine),
                to: Phase::Stopped as i32,
                on: String::new(),
            })),
            ..Default::default()
        })),
    ));
}

fn starts(state: &mut State, machine: &str, on: &str) -> Outcome {
    apply_to(
        state,
        change(Change::StartMachine(proto::StartMachine {
            machine: String::from(machine),
            on: String::from(on),
        })),
    )
}

#[test]
fn a_machine_that_starts_again_is_laid_anew_and_one_that_is_stopped_takes_nothing() {
    let mut state = cluster(&[8, 8, 8]);
    done::<proto::Placed>(create_large(&mut state, "wide", 16, 96 * GIB, "w1"));
    runs(&mut state, "wide", "w1");
    stopped(&mut state, "wide");
    for worker in ["w1", "w2", "w3"] {
        assert_eq!(given_to(&state, worker), 0, "{worker}");
    }
    assert_eq!(drain(&mut state, "w2"), proto::Membership::Drained);
    // Its disk is held where it ran, until that worker lets it go.
    done::<proto::Noted>(apply_to(
        &mut state,
        change(Change::Reported(proto::Reported {
            reported: Some(proto::reported::Reported::Dropped(
                proto::reported::Dropped {
                    node: String::from("w1"),
                    volumes: vec![String::from("d-wide")],
                },
            )),
            ..Default::default()
        })),
    ));
    done::<proto::Wanted>(starts(&mut state, "wide", "w3"));
    assert_eq!(laid(&state, "wide"), "w3 8/48/60, w1 8/48/60");
    // Now there is a worker with room for all of it.
    runs(&mut state, "wide", "w3");
    stopped(&mut state, "wide");
    done::<proto::Member>(apply_to(
        &mut state,
        change(Change::Capacity(proto::Capacity {
            node: String::from("w3"),
            cpus: 32,
            memory_total: 256 * GIB,
            memory_in_use: Some(0),
            ..Default::default()
        })),
    ));
    done::<proto::Wanted>(starts(&mut state, "wide", "w3"));
    assert_eq!(laid(&state, "wide"), "w3 16/96/96");
}

#[test]
fn a_lender_that_is_the_place_of_memory_drains_only_once_the_machine_stops() {
    let mut state = cluster(&[8, 8, 8]);
    done::<proto::Placed>(create_large(&mut state, "wide", 16, 96 * GIB, "w1"));
    runs(&mut state, "wide", "w1");
    assert_eq!(drain(&mut state, "w2"), proto::Membership::Draining);
    assert_eq!(laid(&state, "wide"), "w1 8/48/60, w2 8/48/60");
    let waits = machine_at(&state, "wide").unwrap().waiting.clone().unwrap();
    assert!(waits.starts_with(lent::LENDER_STAYS), "{waits}");
    assert!(waits.contains("has its place on w2"), "{waits}");
    found(&mut state, "w2", proto::Found::Dead);
    assert_eq!(laid(&state, "wide"), "w1 8/48/60, w2 8/48/60");
    stopped(&mut state, "wide");
    let w2 = worker_at(&state, "w2").unwrap();
    assert_eq!(w2.membership(), proto::Membership::Drained);
}

#[test]
fn a_machine_too_large_waits_and_is_laid_on_several_once_they_have_room() {
    let mut state = cluster(&[8, 8]);
    done::<proto::Placed>(create_large(&mut state, "wide", 16, 96 * GIB, "w1"));
    runs(&mut state, "wide", "w1");
    stopped(&mut state, "wide");
    for (id, on) in [("a", "w1"), ("b", "w1"), ("c", "w2"), ("d", "w2")] {
        done::<proto::Placed>(create_large(&mut state, id, 1, 60 * GIB, on));
    }
    // Its disk is still held by w1, so it waits.
    done::<proto::Wanted>(starts(&mut state, "wide", ""));
    let on = |state: &State| machine_at(state, "wide").unwrap().on.clone();
    assert_eq!(on(&state), None);
    done::<proto::Noted>(apply_to(
        &mut state,
        change(Change::Reported(proto::Reported {
            reported: Some(proto::reported::Reported::Dropped(
                proto::reported::Dropped {
                    node: String::from("w1"),
                    volumes: vec![String::from("d-wide")],
                },
            )),
            ..Default::default()
        })),
    ));
    assert_eq!(on(&state), None, "no worker has room for its share");
    for worker in ["w1", "w2"] {
        assert_eq!(
            given_to(&state, worker),
            120,
            "one that waits takes nothing"
        );
    }
    stopped(&mut state, "a");
    assert_eq!(on(&state), None);
    stopped(&mut state, "c");
    assert_eq!(laid(&state, "wide"), "w1 8/48/60, w2 8/48/60");
}

/// What holds of every machine that may be laid on several workers.
fn is_laid_well(state: &State, workers: usize, after: &str) {
    for at in 1..=workers {
        let given = given_to(state, &format!("w{at}"));
        assert!(given <= 128, "{after}: w{at} was given {given} GiB of 128");
    }
    for machine in state.table::<Machines>().in_order() {
        let Some(on) = &machine.on else {
            continue;
        };
        let said = format!("{after}: {} is {}", machine.id, laid(state, &machine.id));
        let shape = machine.shape.as_ref().unwrap();
        let away: u64 = machine.lent.iter().map(|lent| lent.memory).sum();
        let kept = machine.kept.unwrap_or(shape.memory);
        let own = shape.memory - away;
        assert!(own > 0 && own <= kept && kept <= shape.memory, "{said}");
        assert_eq!(machine.kept.is_some(), away > 0, "{said}");
        assert_eq!(machine.kept.is_some(), shape.memory > 64 * GIB, "{said}");
        assert!(kept == shape.memory || kept >= own / 4 * 5, "{said}");
        assert!(lent::cpus_of(&machine.lent) < shape.cpus, "{said}");
        for lent in &machine.lent {
            assert!(lent.by != *on && (1..=8).contains(&lent.cpus), "{said}");
            assert!(
                lent.memory <= lent.room && lent.room <= shape.memory,
                "{said}"
            );
            let quarter = lent.memory / 4 * 5;
            assert!(lent.room == shape.memory || lent.room >= quarter, "{said}");
        }
    }
}

#[test]
fn whatever_is_done_with_large_machines_no_worker_is_given_more_than_it_may_give() {
    let (mut in_parts, mut asked_in_vain) = (0, 0);
    for seed in 1..=40_u64 {
        let mut dice = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15);
        let mut roll = move |most: u64| {
            dice ^= dice << 13;
            dice ^= dice >> 7;
            dice ^= dice << 17;
            dice % most
        };
        let mut state = cluster(&[8; 5]);
        for step in 0..120 {
            let worker = |at: u64| format!("w{}", at + 1);
            let id = format!("m{}", roll(5));
            let machine = machine_at(&state, &id).ok().cloned();
            let on = machine.as_ref().and_then(|machine| machine.on.clone());
            let did = match (roll(8), machine, on) {
                (_, None, _) => {
                    let cpus = 1 + u32::try_from(roll(30)).unwrap();
                    let memory = (1 + roll(180)) * GIB;
                    match state.table::<crate::state::Disks>().get(&format!("d-{id}")) {
                        None => create_large(&mut state, &id, cpus, memory, ""),
                        Some(_) => large_on_its_disk(&mut state, &id, cpus, memory, ""),
                    }
                }
                (0..=2, Some(_), Some(on)) => {
                    runs(&mut state, &id, &on);
                    continue;
                }
                (3, Some(_), Some(_)) => {
                    stopped(&mut state, &id);
                    continue;
                }
                (4, _, _) => {
                    let node = worker(roll(5));
                    apply_to(&mut state, change(Change::Drain(proto::DrainNode { node })))
                }
                (5, _, _) => {
                    let node = worker(roll(5));
                    apply_to(
                        &mut state,
                        change(Change::Undrain(proto::UndrainNode { node })),
                    )
                }
                (_, Some(machine), Some(_)) => {
                    let whole = asked_whole(&id);
                    let at = usize::try_from(roll(whole.len() as u64)).unwrap();
                    let before = state.clone();
                    let did = apply_to(&mut state, change(whole[at].1.clone()));
                    if matches!(did, Outcome::Refused(_)) {
                        assert!(before == state, "{} refused, and changed", whole[at].0);
                        asked_in_vain += usize::from(machine.kept.is_some());
                    }
                    did
                }
                (_, Some(_), None) => starts(&mut state, &id, ""),
            };
            let done = matches!(did, Outcome::Done(_));
            is_laid_well(
                &state,
                5,
                &format!("seed {seed}, step {step}, {id}, done {done}"),
            );
            in_parts += state
                .table::<Machines>()
                .in_order()
                .filter(|machine| machine.on.is_some() && machine.kept.is_some())
                .count();
        }
    }
    assert!(
        in_parts > 500 && asked_in_vain > 50,
        "{in_parts}, {asked_in_vain}"
    );
}

#[test]
fn a_machine_that_starts_again_is_lent_nothing_by_one_with_no_room_for_it_any_more() {
    let mut state = cluster(&[8, 8, 8]);
    done::<proto::Placed>(create_large(&mut state, "big", 16, 40 * GIB, "w1"));
    assert_eq!(laid(&state, "big"), "w1 8/40/40, w2 8/0/40");
    runs(&mut state, "big", "w1");
    stopped(&mut state, "big");
    done::<proto::Placed>(create_large(&mut state, "a", 1, 60 * GIB, "w2"));
    done::<proto::Placed>(create_large(&mut state, "b", 1, 60 * GIB, "w2"));
    // It starts at once where its disk is held, and w3 lends it the rest.
    done::<proto::Wanted>(starts(&mut state, "big", ""));
    assert_eq!(laid(&state, "big"), "w1 8/40/40, w3 8/0/40");
    assert_eq!((given_to(&state, "w2"), given_to(&state, "w3")), (120, 40));
}

#[test]
fn what_someone_asked_for_is_lent_again_as_the_machine_starts_again() {
    let mut state = cluster(&[8, 8, 8]);
    done::<proto::Placed>(create(&mut state, "m", 6, GIB, "w1"));
    runs(&mut state, "m", "w1");
    done::<proto::Placed>(lend(&mut state, "m", "w3", 4));
    stopped(&mut state, "m");
    assert_eq!(given_to(&state, "w3"), 0);
    done::<proto::Wanted>(starts(&mut state, "m", "w1"));
    assert_eq!(lent(&state, "m"), by("w3", 4, true));
    assert_eq!(given_to(&state, "w3"), 1);
}

#[test]
fn a_machine_that_is_nowhere_whole_says_so_while_its_own_worker_drains() {
    let mut state = cluster(&[8, 8, 8]);
    done::<proto::Placed>(create_large(&mut state, "wide", 16, 96 * GIB, "w1"));
    runs(&mut state, "wide", "w1");
    assert_eq!(drain(&mut state, "w1"), proto::Membership::Draining);
    let machine: proto::Placed = done(apply_to(
        &mut state,
        change(Change::MoveMachine(proto::MoveMachine {
            machine: String::from("wide"),
            to: String::from("w3"),
            draining: String::from("w1"),
            ..Default::default()
        })),
    ));
    assert_eq!(machine.moving, None);
    let waits = machine.waiting.unwrap();
    assert!(waits.starts_with(super::DRAIN_STAYS), "{waits}");
    assert!(waits.contains("has its place on w2"), "{waits}");
    stopped(&mut state, "wide");
    // Its disk is held there still.
    done::<proto::Noted>(apply_to(
        &mut state,
        change(Change::Reported(proto::Reported {
            reported: Some(proto::reported::Reported::Dropped(
                proto::reported::Dropped {
                    node: String::from("w1"),
                    volumes: vec![String::from("d-wide")],
                },
            )),
            ..Default::default()
        })),
    ));
    let w1 = worker_at(&state, "w1").unwrap();
    assert_eq!(w1.membership(), proto::Membership::Drained);
}

#[test]
fn a_worker_that_takes_no_machines_just_now_is_as_large_as_it_is() {
    let mut state = cluster(&[8, 8, 8]);
    let grown = proto::Capacity {
        node: String::from("w3"),
        cpus: 32,
        memory_total: 256 * GIB,
        memory_in_use: Some(0),
        ..Default::default()
    };
    done::<proto::Member>(apply_to(&mut state, change(Change::Capacity(grown))));
    found(&mut state, "w3", proto::Found::Dead);
    refused(create_large(&mut state, "wide", 16, 96 * GIB, ""));
    found(&mut state, "w3", proto::Found::Alive);
    done::<proto::Placed>(large_on_its_disk(&mut state, "wide", 16, 96 * GIB, ""));
    assert_eq!(laid(&state, "wide"), "w3 16/96/96");
}

fn undrain(state: &mut State, node: &str) {
    done::<proto::Member>(apply_to(
        state,
        change(Change::Undrain(proto::UndrainNode {
            node: String::from(node),
        })),
    ));
}

#[test]
fn what_was_asked_outlives_a_drain_and_undrain_of_the_only_lender() {
    let mut state = cluster(&[8, 8]);
    done::<proto::Placed>(create(&mut state, "m", 4, GIB, "w1"));
    runs(&mut state, "m", "w1");
    done::<proto::Placed>(lend(&mut state, "m", "w2", 2));
    assert_eq!(drain(&mut state, "w2"), proto::Membership::Drained);
    undrain(&mut state, "w2");
    assert_eq!(lent(&state, "m"), by("w2", 2, true));
}

#[test]
fn what_was_asked_outlives_a_resize_while_its_lender_is_dead_for_a_moment() {
    let mut state = cluster(&[8, 8]);
    done::<proto::Placed>(create(&mut state, "m", 4, GIB, "w1"));
    runs(&mut state, "m", "w1");
    done::<proto::Placed>(lend(&mut state, "m", "w2", 2));
    found(&mut state, "w2", proto::Found::Dead);
    assert_eq!(lent(&state, "m"), by("w2", 2, true), "kept while dead");
    done::<proto::Placed>(resize(&mut state, "m", 5));
    found(&mut state, "w2", proto::Found::Alive);
    assert_eq!(lent(&state, "m"), by("w2", 2, true));
}

#[test]
fn what_was_asked_outlives_a_shrink_and_grow() {
    let mut state = cluster(&[8, 8]);
    done::<proto::Placed>(create(&mut state, "m", 6, GIB, "w1"));
    runs(&mut state, "m", "w1");
    done::<proto::Placed>(lend(&mut state, "m", "w2", 4));
    done::<proto::Placed>(resize(&mut state, "m", 2));
    done::<proto::Placed>(resize(&mut state, "m", 6));
    assert_eq!(lent(&state, "m"), by("w2", 4, true));
}

#[test]
fn asking_for_fewer_than_needed_does_not_make_the_rest_asked_for_ever() {
    let mut state = cluster(&[8, 8]);
    done::<proto::Placed>(create(&mut state, "big", 12, GIB, "w1"));
    runs(&mut state, "big", "w1");
    assert_eq!(lent(&state, "big"), by("w2", 4, false));
    done::<proto::Placed>(lend(&mut state, "big", "w2", 1));
    // Its own worker grows: now it needs nothing of anyone, and 1 was asked for.
    done::<proto::Member>(apply_to(
        &mut state,
        change(Change::Capacity(proto::Capacity {
            node: String::from("w1"),
            cpus: 32,
            memory_total: 64 * GIB,
            memory_in_use: Some(0),
            ..Default::default()
        })),
    ));
    done::<proto::Placed>(resize(&mut state, "big", 13));
    assert_eq!(lent(&state, "big"), by("w2", 1, true));
}

#[test]
fn one_that_starts_again_is_not_lent_by_a_worker_with_no_free_memory() {
    let mut state = cluster(&[8, 8]);
    done::<proto::Placed>(create(&mut state, "m", 4, 4 * GIB, "w1"));
    runs(&mut state, "m", "w1");
    done::<proto::Placed>(lend(&mut state, "m", "w2", 2));
    stopped(&mut state, "m");
    done::<proto::Member>(apply_to(
        &mut state,
        change(Change::Capacity(proto::Capacity {
            node: String::from("w2"),
            cpus: 8,
            memory_total: 64 * GIB,
            memory_in_use: Some(64 * GIB),
            ..Default::default()
        })),
    ));
    // A new request is refused for it ...
    done::<proto::Placed>(create(&mut state, "other", 4, 4 * GIB, "w1"));
    refused(lend(&mut state, "other", "w2", 2));
    // ... and the one that starts again is given it all the same.
    done::<proto::Wanted>(starts(&mut state, "m", "w1"));
    assert_eq!(lent(&state, "m"), None);
}

#[test]
fn an_arm64_machine_is_not_lent_what_no_vmm_can_run() {
    let mut state = State::default();
    state.set_rules(crate::rules::SEVENTEENTH);
    for at in 1..=2 {
        let name = format!("w{at}");
        done::<proto::Member>(apply_to(
            &mut state,
            change(Change::Join(proto::JoinNode {
                name: name.clone(),
                at: format!("10.0.0.{at}"),
                kind: proto::NodeKind::Worker as i32,
                applies: Some(crate::APPLIES),
                has: Some(model::Has {
                    architecture: model::Architecture::Arm64 as i32,
                    interrupt_controllers: Vec::new(),
                }),
            })),
        ));
        done::<proto::Member>(apply_to(
            &mut state,
            change(Change::Capacity(proto::Capacity {
                node: name,
                cpus: 8,
                memory_total: 64 * GIB,
                memory_in_use: Some(0),
                ..Default::default()
            })),
        ));
    }
    done::<model::Disk>(apply_to(
        &mut state,
        change(Change::DiskFromImage(proto::DiskFromImage {
            id: String::from("d-arm"),
            image: String::from("docker.io/library/nginx:1.29"),
            live: String::from("d-arm-live"),
            architecture: Some(model::Architecture::Arm64 as i32),
            ..Default::default()
        })),
    ));
    let _ = apply_to(
        &mut state,
        change(Change::Reported(proto::Reported {
            reported: Some(proto::reported::Reported::Ready(proto::ReadyDisk {
                layer: String::new(),
                disk: String::from("d-arm"),
                size: GIB,
                says: Some(model::ImageSays {
                    image: String::from("docker.io/library/nginx:1.29"),
                    command: vec![String::from("nginx")],
                    ..Default::default()
                }),
            })),
            ..Default::default()
        })),
    );
    // 12 processors, where each worker has 8 and no arm64 vmm has halves.
    let outcome = apply_to(
        &mut state,
        change(Change::CreateMachine(proto::CreateMachine {
            id: String::from("arm"),
            start: Some(model::Start {
                from: Some(model::start::From::Oci(Box::new(model::FromOci {
                    interrupt_controller: None,
                    disk: String::from("d-arm"),
                    size: Some(model::Size {
                        cpus: 12,
                        memory: GIB,
                        most: None,
                    }),
                    inside: Some(model::Inside {
                        run: Some(model::Run {
                            command: vec![String::from("true")],
                            ..Default::default()
                        }),
                        ..Default::default()
                    }),
                }))),
            }),
            ..Default::default()
        })),
    );
    match outcome {
        Outcome::Refused(refusal) => println!("arm64 refused: {refusal:?}"),
        Outcome::Done(answer) => {
            let machine: proto::Placed = answer.decode().unwrap();
            panic!("accepted on {:?}, lent {:?}", machine.on, machine.lent);
        }
    }
}

/// Maintenance of the home worker: drained, the machine moves, undrained.
#[test]
fn a_machine_larger_than_its_worker_is_lent_again_once_a_lender_can() {
    let mut state = cluster(&[8, 8]);
    done::<proto::Placed>(create(&mut state, "big", 12, GIB, "w1"));
    runs(&mut state, "big", "w1");
    assert_eq!(lent(&state, "big"), by("w2", 4, false));
    assert_eq!(drain(&mut state, "w1"), proto::Membership::Draining);
    done::<proto::Placed>(apply_to(
        &mut state,
        change(Change::MoveMachine(proto::MoveMachine {
            machine: String::from("big"),
            to: String::from("w2"),
            draining: String::from("w1"),
            ..Default::default()
        })),
    ));
    done::<proto::Noted>(apply_to(
        &mut state,
        change(Change::Reported(proto::Reported {
            reported: Some(proto::reported::Reported::Taken(proto::TakenHere {
                point: String::from("big.move.1"),
                of: Some(proto::Taken::default()),
                machine: String::from("big"),
            })),
            ..Default::default()
        })),
    ));
    done::<proto::Placed>(apply_to(
        &mut state,
        change(Change::Reported(proto::Reported {
            reported: Some(proto::reported::Reported::Moved(proto::reported::Moved {
                machine: String::from("big"),
                to: String::from("w2"),
                from: String::from("big.move.1"),
            })),
            ..Default::default()
        })),
    ));
    runs(&mut state, "big", "w2");
    assert_eq!(lent(&state, "big"), None, "w1 drains: nobody can lend");
    done::<proto::Member>(apply_to(
        &mut state,
        change(Change::Undrain(proto::UndrainNode {
            node: String::from("w1"),
        })),
    ));
    assert_eq!(lent(&state, "big"), by("w1", 4, false));
}

/// The worker the machine is on says that this one does not lend it any, as the
/// next of its reports.
fn does_not_lend(state: &mut State, id: &str, by: &str, nth: u64) {
    let on = machine_at(state, id).unwrap().on.clone().unwrap();
    done::<proto::Noted>(apply_to(
        state,
        change(Change::Reported(proto::Reported {
            reported: Some(proto::reported::Reported::NotLent(
                proto::reported::NotLent {
                    machine: String::from(id),
                    by: String::from(by),
                },
            )),
            by: on,
            sequence: nth,
            ..Default::default()
        })),
    ));
}

#[test]
fn one_that_does_not_lend_what_it_is_to_is_replaced_by_one_that_can() {
    let mut state = cluster(&[8, 9, 8]);
    done::<proto::Placed>(create(&mut state, "big", 12, GIB, "w1"));
    runs(&mut state, "big", "w1");
    assert_eq!(lent(&state, "big"), by("w2", 4, false));
    does_not_lend(&mut state, "big", "w2", 1);
    assert_eq!(lent(&state, "big"), by("w3", 4, false));
    // Of one that is not to lend it any this says nothing.
    does_not_lend(&mut state, "big", "w2", 2);
    assert_eq!(lent(&state, "big"), by("w3", 4, false));
    // Neither does: they are asked in turn.
    does_not_lend(&mut state, "big", "w3", 3);
    assert_eq!(lent(&state, "big"), by("w2", 4, false));
    does_not_lend(&mut state, "big", "w2", 4);
    assert_eq!(lent(&state, "big"), by("w3", 4, false));
    // Whoever asks anew has the cluster forget it.
    done::<proto::Placed>(lend(&mut state, "big", "w2", 5));
    assert_eq!(lent(&state, "big"), by("w2", 5, true));
    assert!(machine_at(&state, "big").unwrap().not_lent_by.is_empty());
}

#[test]
fn the_only_one_that_can_lend_is_asked_again_though_it_did_not() {
    let mut state = cluster(&[8, 8]);
    done::<proto::Placed>(create(&mut state, "big", 12, GIB, "w1"));
    runs(&mut state, "big", "w1");
    does_not_lend(&mut state, "big", "w2", 5);
    does_not_lend(&mut state, "big", "w2", 6);
    assert_eq!(lent(&state, "big"), by("w2", 4, false));
}
