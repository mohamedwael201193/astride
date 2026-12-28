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
fn one_that_no_two_workers_can_hold_is_refused_as_before() {
    let mut state = cluster(&[8, 16, 12]);
    refused(create(&mut state, "big", 29, GIB, ""));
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
