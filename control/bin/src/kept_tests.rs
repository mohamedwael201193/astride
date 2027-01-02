use virtax_cluster::proto::{self, Placed};

use super::*;

fn machine(id: &str, says: Option<&str>) -> Placed {
    let mut machine = Placed {
        id: id.to_owned(),
        on: Some("w-1".into()),
        ..Default::default()
    };
    machine.set_wanted(Phase::Running);
    if let Some(says) = says {
        machine.labels.insert(BY_CLUSTER.into(), says.into());
    }
    machine
}

fn cluster(machines: impl IntoIterator<Item = Placed>) -> State {
    crate::machines_held::with(proto::State::default(), machines)
}

fn id(id: &str) -> MachineId {
    id.parse().expect("an id")
}

#[test]
fn those_are_kept_that_say_how_and_no_others() {
    let state = cluster([
        machine("a", Some("hold")),
        machine("b", Some("hold-outside")),
        machine("c", Some("something of a later build")),
        machine("d", None),
    ]);
    let mut told: Vec<_> = told(&state)
        .into_iter()
        .map(|(seen, how)| (seen.id.as_str().to_owned(), how.hold, how.outside))
        .collect();
    told.sort();
    assert_eq!(told, [("a".into(), true, false), ("b".into(), true, true)]);
}

#[test]
fn a_machine_is_let_go_once_nobody_wants_it_kept_and_not_while_it_goes_on() {
    let how = How::by_cluster("hold").expect("known");
    let over = |machines: Vec<Placed>| {
        let state = cluster(machines);
        is_over(&id("a"), how, &told(&state), &state)
    };
    assert!(!over(vec![machine("a", Some("hold"))]));
    assert!(over(vec![machine("a", None)]), "its label was taken away");
    assert!(
        over(vec![machine("a", Some("hold-outside"))]),
        "in another way"
    );
    assert!(
        !over(vec![]),
        "it is gone, and the one that it becomes is being made"
    );
    let mut goes = machine("a", None);
    goes.labels.insert(GOES.into(), "w-1".into());
    assert!(
        !over(vec![goes]),
        "its home died, and it is being done just now"
    );
}

#[test]
fn a_node_hears_itself_where_it_listens() {
    let here = |at: &str| here(at.parse().expect("an address")).to_string();
    assert_eq!(here("0.0.0.0"), "127.0.0.1");
    assert_eq!(here("::"), "::1");
    assert_eq!(here("10.0.0.1"), "10.0.0.1");
}
