//! One log at the fifteenth rules, then a raise to the sixteenth: applied by a
//! build of the fifteenth rules (0.1.27's) and by this one. Below the raise the
//! two must leave the same outcome and the same state after every change,
//! and at the raise the build of the fifteenth holds, as a node of it would.
//!
//! The log is a seed's log at the fifteenth rules (`generator::generated`),
//! kept as bytes, a change a line, in sixteenth-replay/seed-N.log, so that
//! the build of the fifteenth reads the very log this one made. What that build
//! came to on it is in sixteenth-replay/seed-N.rules-15, written by the
//! commit sixteenth-replay/written-by names (sixteenth-replay/make BASE).
//!
//! A change to the generator changes the log: it is written again by this
//! test with VIRTAX_WRITE_SIXTEENTH_REPLAY set (a change that reads as the
//! one kept keeps its bytes, as maps are written in no fixed order), and the chain of the fifteenth
//! again by `make`. A piece of the sixteenth rules that adds a field to a
//! change sets it here, as a newer node sets it below the sixteenth, and
//! clears it in `without_sixteenth_fields`.

#![allow(deprecated, reason = "tests build and read agreed states whole")]
#![allow(
    dead_code,
    reason = "the generator and the adapter are shared with same_state, which uses the rest of them"
)]

#[path = "same_state/adapter.rs"]
mod adapter;
#[path = "same_state/canonical.rs"]
mod canonical;
#[path = "same_state/generator.rs"]
mod generator;
#[path = "ninth_replay/run.rs"]
mod run;

use prost::Message;
use std::path::PathBuf;
use virtax_cluster::proto;
use virtax_cluster::proto::change::Change;
use virtax_machine::proto as model;

const SEEDS: [u64; 2] = [3, 6];
const STEPS: usize = 300;
const WRITE: &str = "VIRTAX_WRITE_SIXTEENTH_REPLAY";
/// The generator's control nodes: what the raise names as its leader's
/// configuration, and who say their own builds of themselves.
const CONTROLS: [&str; 2] = ["ctl-0", "ctl-1"];

fn here() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/sixteenth-replay")
}

/// The fields of the sixteenth rules set in `change`, as a newer node sets
/// them below the sixteenth: none yet.
fn with_sixteenth_fields(change: proto::Change) -> proto::Change {
    change
}

/// `change` with the fields of the sixteenth cleared, as a node of the fifteenth
/// sends it.
fn without_sixteenth_fields(change: proto::Change) -> proto::Change {
    change
}

/// The seed's log with the fields of the sixteenth set, each node it names
/// then found alive and saying a build of the sixteenth, as a raise needs,
/// and where its raise to the sixteenth is: its last change.
fn made(seed: u64) -> (Vec<proto::Change>, usize) {
    let mut log: Vec<proto::Change> = generator::generated(seed, STEPS, 15)
        .into_iter()
        .map(with_sixteenth_fields)
        .collect();
    let mut named: Vec<String> = Vec::new();
    for change in &log {
        let node = match &change.change {
            Some(Change::Join(join)) => &join.name,
            Some(Change::Built(built)) => &built.node,
            _ => continue,
        };
        if !named.contains(node) {
            named.push(node.clone());
        }
    }
    for node in named {
        log.push(proto::Change {
            change: Some(Change::Health(proto::FoundHealth {
                node: node.clone(),
                found: proto::Found::Alive as i32,
            })),
        });
        log.push(proto::Change {
            change: Some(Change::Built(proto::Built {
                of_itself: CONTROLS.contains(&node.as_str()),
                node,
                build: String::from("build15"),
                applies: Some(proto::Applies { from: 5, to: 16 }),
                size: None,
            })),
        });
    }
    let raised = log.len();
    log.push(proto::Change {
        change: Some(Change::RaiseRules(proto::RaiseRules {
            to: 16,
            judged: Vec::new(),
            controls: CONTROLS.map(String::from).to_vec(),
        })),
    });
    (log, raised)
}

fn kept_log(seed: u64) -> Vec<Vec<u8>> {
    let path = here().join(format!("seed-{seed}.log"));
    std::fs::read_to_string(&path)
        .unwrap_or_else(|_| panic!("{} is there", path.display()))
        .lines()
        .map(run::unhex)
        .collect()
}

fn starts() -> String {
    SEEDS
        .iter()
        .map(|seed| format!("{seed} {}\n", run::hex(&generator::start(15, *seed))))
        .collect()
}

#[test]
fn the_kept_log_is_the_one_the_generator_makes() {
    let writing = std::env::var_os(WRITE).is_some();
    if writing {
        std::fs::write(here().join("starts"), starts()).expect("the starts are written");
    } else {
        assert_eq!(
            std::fs::read_to_string(here().join("starts")).expect("the starts are kept"),
            starts(),
            "the generator makes other starts than the ones kept: write them again with {WRITE} set"
        );
    }
    for seed in SEEDS {
        let (made, _) = made(seed);
        if writing {
            let kept = std::fs::read_to_string(here().join(format!("seed-{seed}.log")))
                .map(|kept| kept.lines().map(run::unhex).collect::<Vec<_>>())
                .unwrap_or_default();
            let unchanged = |at: usize, change: &proto::Change| {
                kept.get(at).filter(|bytes| {
                    proto::Change::decode(bytes.as_slice()).is_ok_and(|kept| kept == *change)
                })
            };
            let lines: String = made
                .iter()
                .enumerate()
                .map(|(at, change)| {
                    let bytes = unchanged(at, change)
                        .cloned()
                        .unwrap_or_else(|| change.encode_to_vec());
                    run::hex(&bytes) + "\n"
                })
                .collect();
            std::fs::write(here().join(format!("seed-{seed}.log")), lines)
                .expect("the log is written");
            continue;
        }
        let kept: Vec<proto::Change> = kept_log(seed)
            .iter()
            .map(|bytes| proto::Change::decode(bytes.as_slice()).expect("a kept change reads"))
            .collect();
        let at = made.iter().zip(&kept).position(|(made, kept)| made != kept);
        assert!(
            at.is_none() && made.len() == kept.len(),
            "seed {seed}: the generator makes another log than the one kept (change {at:?}): write it again with {WRITE} set, then the chain of the fifteenth with sixteenth-replay/make"
        );
    }
}

/// This build leaves the same outcome and state after every change below the
/// raise whether the fields of the sixteenth are set or cleared: below the
/// sixteenth it keeps nothing of them.
#[test]
fn below_the_raise_the_fields_of_the_sixteenth_change_nothing_this_build_leaves() {
    let pool = canonical::descriptors();
    let shape = canonical::Shape::of(&pool);
    for seed in SEEDS {
        let start = generator::start(15, seed);
        let (set, raised) = made(seed);
        let unset: Vec<Vec<u8>> = set[..raised]
            .iter()
            .cloned()
            .map(without_sixteenth_fields)
            .map(|change| change.encode_to_vec())
            .collect();
        let set: Vec<Vec<u8>> = set[..raised].iter().map(Message::encode_to_vec).collect();
        let with = run::run(&shape, &start, &set, |_, _, _| {});
        let without = run::run(&shape, &start, &unset, |_, _, _| {});
        if let Some(at) = (0..raised).find(|at| with.marks[*at] != without.marks[*at]) {
            panic!(
                "seed {seed}: change {at} leaves another state or outcome with the fields of the sixteenth set: {:?}",
                proto::Change::decode(set[at].as_slice()).expect("it reads")
            );
        }
    }
}

#[test]
fn below_the_raise_a_build_of_the_fifteenth_leaves_what_this_one_leaves_and_holds_at_the_raise() {
    let pool = canonical::descriptors();
    let shape = canonical::Shape::of(&pool);
    for seed in SEEDS {
        let (_, raised) = made(seed);
        let log = kept_log(seed);
        let mut raise = None;
        let sixteenth = run::run(
            &shape,
            &generator::start(15, seed),
            &log,
            |at, outcome, state| {
                if at == raised {
                    raise = Some((
                        matches!(outcome, virtax_cluster::apply::Outcome::Done(_)),
                        virtax_cluster::rules::sixteenth(state),
                    ));
                }
            },
        );
        assert_eq!(
            sixteenth.held, None,
            "seed {seed}: this build applies the sixteenth rules"
        );
        assert_eq!(
            raise,
            Some((true, true)),
            "seed {seed}: this build takes the raise with its verdicts, and is at the sixteenth rules"
        );
        let path = here().join(format!("seed-{seed}.rules-15"));
        let fifteenth = std::fs::read_to_string(&path)
            .unwrap_or_else(|_| panic!("{} is there", path.display()));
        let (marks, held): (Vec<&str>, Vec<&str>) = fifteenth
            .lines()
            .partition(|line| !line.starts_with("held at "));
        assert_eq!(
            held,
            [format!(
                "held at {raised}: a raise to rules 16, past the rules 15 this build applies"
            )],
            "seed {seed}: the build of the fifteenth holds at the raise and nowhere else"
        );
        assert_eq!(marks.len(), raised, "seed {seed}");
        if let Some(at) = (0..raised).find(|at| sixteenth.marks[*at] != marks[*at]) {
            panic!(
                "seed {seed}: change {at} of {raised} before the raise leaves another state or outcome than the build of the fifteenth left ({} here, {} there): {:?}",
                sixteenth.marks[at],
                marks[at],
                proto::Change::decode(log[at].as_slice()).expect("it reads")
            );
        }
    }
}

/// At the sixteenth the generator's machines are lent processors by several
/// workers at once, and what each worker was given of them is the same in a
/// state read back from its bytes as in the one that applied every change.
#[test]
fn at_the_sixteenth_several_workers_lend_and_a_state_read_back_gives_them_the_same() {
    use virtax_cluster::apply::memory_given;
    use virtax_cluster::state::{MachineLentBy, Machines, Members, member_name};
    for seed in SEEDS {
        let mut state = adapter::hold_whole(&generator::start(16, seed));
        let (mut done, mut refused, mut several) = (0, 0, 0);
        for change in generator::generated(seed, STEPS, 16) {
            let lending = match &change.change {
                Some(Change::LendProcessors(lending)) => Some(lending.machine.clone()),
                _ => None,
            };
            let outcome = adapter::apply(&mut state, change);
            let Some(machine) = lending else {
                continue;
            };
            match outcome {
                virtax_cluster::apply::Outcome::Done(_) => done += 1,
                virtax_cluster::apply::Outcome::Refused(_) => refused += 1,
            }
            let machine = state
                .table::<Machines>()
                .get(&machine)
                .expect("the machine is there");
            several += usize::from(machine.lent.len() > 1);
            let again = virtax_cluster::state::State::decode(&state.encode())
                .expect("the state reads back");
            for member in state.table::<Members>().in_order() {
                let Some(worker) = member_name(member) else {
                    continue;
                };
                assert_eq!(
                    memory_given(&again, worker),
                    memory_given(&state, worker),
                    "seed {seed}: {worker} is given another sum"
                );
                let lent_by = |state: &virtax_cluster::state::State| {
                    let worker = String::from(worker);
                    state.table::<Machines>().count::<MachineLentBy>(&worker)
                };
                assert_eq!(lent_by(&again), lent_by(&state), "seed {seed}: {worker}");
            }
        }
        // Of what each of the log's three rounds asks, four times it is lent
        // and three times refused, and each time but one that it is not lent
        // any two lend.
        assert_eq!(
            (done, refused, several),
            (12, 9, 21),
            "seed {seed}: what the log asks of lenders"
        );
    }
}
