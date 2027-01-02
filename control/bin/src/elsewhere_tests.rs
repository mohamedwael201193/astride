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

fn kept(id: &str, home: &str, follower: Option<&str>) -> Placed {
    let mut machine = Placed {
        id: id.to_owned(),
        on: Some(home.to_owned()),
        ..Default::default()
    };
    machine.set_wanted(Phase::Running);
    machine.labels.insert(HELD_BACK.into(), "yes".into());
    if let Some(follower) = follower {
        machine.labels.insert(FOLLOWED_BY.into(), follower.into());
    }
    machine
}

fn from(own: u8, state: &State) -> Option<u64> {
    let at: Vec<String> = (1..=3).map(|n| format!("10.0.0.{n}")).collect();
    let others = (1..=3u64).zip(&at).filter(|(n, _)| *n != u64::from(own));
    better(
        state,
        &format!("10.0.0.{own}"),
        others.map(|(n, at)| (n, at.as_str())),
    )
}

#[test]
fn the_lead_leaves_a_home_for_the_server_that_no_kept_machine_needs() {
    let state = cluster([kept("m", "w-1", Some("w-2"))]);
    assert_eq!(from(1, &state), Some(3));
    assert_eq!(from(2, &state), Some(3));
    assert_eq!(from(3, &state), None);
}

#[test]
fn a_server_that_follows_one_is_better_than_its_home() {
    let state = cluster([kept("m", "w-1", Some("w-2")), kept("n", "w-3", None)]);
    assert_eq!(from(1, &state), Some(2));
    assert_eq!(from(2, &state), None, "no other one is better");
}

#[test]
fn a_server_that_is_home_and_follower_is_a_home() {
    let state = cluster([kept("m", "w-1", Some("w-2")), kept("n", "w-2", Some("w-1"))]);
    assert_eq!((from(1, &state), from(2, &state)), (Some(3), Some(3)));
}

#[test]
fn nothing_moves_where_every_server_is_a_home_or_no_machine_is_kept_so() {
    let homes = ["w-1", "w-2", "w-3"].map(|home| kept(home, home, None));
    assert_eq!(from(1, &cluster(homes)), None);
    let mut other = kept("m", "w-1", None);
    other.labels.clear();
    assert_eq!(from(1, &cluster([other])), None);
    let mut stopped = kept("m", "w-1", None);
    stopped.set_wanted(Phase::Stopped);
    assert_eq!(from(1, &cluster([stopped])), None);
}

#[test]
fn nobody_to_lead_in_its_place_is_no_offer() {
    assert_eq!(
        better(&cluster([kept("m", "w-1", None)]), "10.0.0.1", []),
        None
    );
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
