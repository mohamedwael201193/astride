use virtax_cluster::proto::{self, Learner, Member, Placed, Worker};

use super::*;

/// Workers w-1 to w-3 on servers 1 to 3.
fn cluster(machines: impl IntoIterator<Item = Placed>) -> State {
    let mut state = crate::machines_held::with(proto::State::default(), machines);
    for n in 1..=3 {
        let Ok(_) = state.put::<Members>(Member {
            node: Some(Learner {
                kind: Some(learner::Kind::Worker(Worker {
                    name: format!("w-{n}"),
                    at: format!("10.0.0.{n}"),
                })),
            }),
            ..Default::default()
        });
    }
    state
}

fn kept(id: &str, home: &str) -> Placed {
    let mut machine = Placed {
        id: id.to_owned(),
        on: Some(home.to_owned()),
        ..Default::default()
    };
    machine.set_wanted(Phase::Running);
    machine.labels.insert(HELD_BACK.into(), "yes".into());
    machine
}

#[test]
fn the_homes_are_those_of_machines_that_are_kept_with_their_connections_and_run() {
    let mut other = kept("other", "w-2");
    other.labels.clear();
    let mut stopped = kept("stopped", "w-2");
    stopped.set_wanted(Phase::Stopped);
    let state = cluster([kept("m", "w-1"), kept("n", "w-1"), other, stopped]);
    assert_eq!(homes(&state), ["10.0.0.1"].into());
    assert_eq!(homes(&cluster([])), BTreeSet::new());
}

#[test]
fn the_lead_comes_by_every_control_node() {
    let all = [7, 3, 9];
    let others = |own: u64| all.into_iter().filter(|id| *id != own).collect::<Vec<_>>();
    let mut at = 7;
    let mut came_by = BTreeSet::new();
    for _ in all {
        at = next(at, &others(at)).expect("there are others");
        came_by.insert(at);
    }
    assert_eq!(came_by, all.into());
    assert_eq!(next(7, &[]), None, "nobody could lead in its place");
}

#[tokio::test]
async fn a_server_knows_its_own_addresses() {
    assert!(is_here("127.0.0.1").await);
    // Kept for documents: no server has it.
    assert!(!is_here("192.0.2.1").await);
}

#[test]
fn a_lead_that_comes_back_is_offered_later_each_time() {
    let (began, mut offers) = (Instant::now(), Offers::default());
    let mut now = began;
    let mut waited = Vec::new();
    for _ in 0..9 {
        assert!(offers.may(now));
        offers.made(now);
        let before = now;
        while !offers.may(now) {
            now += Duration::from_secs(1);
        }
        waited.push((now - before).as_secs());
    }
    assert_eq!(waited, [10, 20, 40, 80, 160, 320, 600, 600, 600]);
    now += 3 * LAST_PAUSE;
    offers.made(now);
    assert!(offers.may(now + FIRST_PAUSE), "that was long ago");
}
