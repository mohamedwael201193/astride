//! The memory of a machine that may have to go on here at any moment, brought before it does.
//!
//! A machine that is held back (`vx machine keep --hold`) goes on from its last point as soon as
//! its home says nothing, and then it waits for its memory: all of that lies in the pool, and the
//! larger the machine, the longer it takes. So the worker that follows it save by save has the
//! memory of its points all along, or, as long as none does, the first of those that lend to it. Of each point only what changed since the one before has to
//! come. Whoever has the machine go on asks that worker first (`cli/src/keep.rs`).
//!
//! It is a copy and no more: the machine goes on without it, and where it would take more than
//! half of what the worker has left, there is none.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use super::{Cluster, Processes, Shared, lock};
use crate::names::{MachineId, MemoryLayerName, NodeName};
use crate::state::{Machine, Phase, State};

/// For how long the layers stay once the machine is not there any more. It is removed just
/// before it goes on, as another one under the same address, and that one needs them.
const STAYS: Duration = Duration::from_secs(60);

#[derive(Debug, Default)]
pub(crate) struct Ahead(Mutex<BTreeMap<MachineId, Copy>>);

#[derive(Debug)]
struct Copy {
    layers: BTreeSet<MemoryLayerName>,
    wanted: Instant,
    /// Why there is none, once that was said.
    lacks: bool,
}

impl Ahead {
    /// The layers that are here for this, or are on their way.
    pub(super) fn layers(&self) -> BTreeSet<MemoryLayerName> {
        let known = lock(&self.0);
        known
            .values()
            .flat_map(|copy| copy.layers.iter().cloned())
            .collect()
    }

    pub(super) fn needs(&self, layer: &MemoryLayerName) -> bool {
        lock(&self.0)
            .values()
            .any(|copy| copy.layers.contains(layer))
    }
}

/// Whether `here` is the one that has the memory of this machine ahead: the one that follows it, as
/// it goes on there and nowhere else, whether that lends to it or not.
fn is_first(machine: &Machine, here: &NodeName, follower: Option<&NodeName>) -> bool {
    let first = follower.or_else(|| machine.lent.first().map(|lent| &lent.by));
    machine.wanted == Phase::Running && machine.on.as_ref() != Some(here) && first == Some(here)
}

/// The layers of the points that the machine could go on from, without those that only an older
/// one needs, which `stays` for something else.
fn of_points(
    state: &State,
    id: &MachineId,
    stays: impl Fn(&crate::names::PointId) -> bool,
) -> BTreeSet<MemoryLayerName> {
    let of_it = state.points.iter().filter(|(_, point)| point.of == *id);
    let ready: Vec<_> = of_it.filter(|(_, point)| point.ready).collect();
    let others = || ready.iter().filter(|(id, _)| !stays(id));
    let all = match others().next() {
        Some(_) => others().collect::<Vec<_>>(),
        None => ready.iter().collect(),
    };
    all.into_iter()
        .flat_map(|(_, point)| point.memory().cloned())
        .collect()
}

impl<C: Cluster, P: Processes> Shared<C, P> {
    /// Has the memory of each such machine come, as far as the pool has it by now. At each pass,
    /// beside it.
    pub(super) fn bring_ahead(&self) {
        let (state, here) = (self.parts.cluster.state(), self.node());
        let mine = state.machines.iter().filter(|(id, machine)| {
            let cluster = &self.parts.cluster;
            cluster.is_held_back(id) && is_first(machine, &here, cluster.follower(id).as_ref())
        });
        for (id, machine) in mine {
            let layers = of_points(&state, id, |point| self.parts.cluster.stays(point));
            if layers.is_empty() {
                continue;
            }
            let is_new = !lock(&self.ahead.0).contains_key(id);
            let has_room = !is_new
                || crate::measure::memory_available()
                    .is_none_or(|left| machine.shape.memory <= left / 2);
            {
                let mut known = lock(&self.ahead.0);
                let copy = known.entry(id.clone()).or_insert_with(|| Copy {
                    layers: BTreeSet::new(),
                    wanted: Instant::now(),
                    lacks: false,
                });
                copy.wanted = Instant::now();
                if !has_room {
                    copy.lacks = true;
                    tracing::info!(%id, memory = machine.shape.memory, "the machine's memory is not brought here before its home is lost: it would take more than half of what this worker has left");
                }
                if copy.lacks {
                    continue;
                }
                copy.layers.clone_from(&layers);
            }
            if let Err(error) = self.bring_lacking(id, &layers, &mut BTreeSet::new()) {
                tracing::info!(%id, "the machine's memory is not all here before its home is lost: {error:#}");
            }
        }
        lock(&self.ahead.0).retain(|_, copy| copy.wanted.elapsed() < STAYS);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::Lent;

    #[test]
    fn what_is_here_for_a_machine_stays_for_a_while_and_is_known_as_needed() {
        let ahead = Ahead::default();
        let layer = |name: &str| MemoryLayerName(name.into());
        lock(&ahead.0).insert(
            MachineId("m".into()),
            Copy {
                layers: [layer("a"), layer("b")].into(),
                wanted: Instant::now(),
                lacks: false,
            },
        );
        assert!(ahead.needs(&layer("a")) && !ahead.needs(&layer("c")));
        assert_eq!(ahead.layers().len(), 2);
    }

    #[test]
    fn whoever_follows_it_has_it_or_the_first_that_lends_and_never_its_home() {
        let lent = |by: &str| Lent {
            by: NodeName(by.into()),
            cpus: 1,
            memory: 0,
            room: 0,
        };
        let mut machine = Machine {
            interrupt_controller: crate::state::InterruptController::GicV3,
            most: None,
            shape: crate::state::Shape {
                cpus: 3,
                memory: 1 << 20,
                boot: "root".into(),
                nets: Vec::new(),
            },
            boot: crate::state::Boot::Kernel {
                kernel: "/kernel".into(),
                command_line: String::new(),
                assets: None,
            },
            disks: Vec::new(),
            on: Some(NodeName::from("home")),
            phase: Phase::Running,
            wanted: Phase::Running,
            from: None,
            regions: Vec::new(),
            moving: None,
            gently: None,
            lent: vec![lent("one"), lent("two")],
            kept: None,
            held_still_at_most: None,
            ended: None,
            arriving: None,
            begin: None,
        };
        let has = |machine: &Machine, follower: Option<&str>| {
            let follower = follower.map(NodeName::from);
            ["one", "two", "three", "home"]
                .into_iter()
                .filter(|here| is_first(machine, &NodeName::from(*here), follower.as_ref()))
                .collect::<Vec<_>>()
        };
        assert_eq!(has(&machine, None), ["one"]);
        assert_eq!(has(&machine, Some("two")), ["two"]);
        assert_eq!(has(&machine, Some("home")), [""; 0]);
        machine.lent.clear();
        assert_eq!(has(&machine, Some("three")), ["three"]);
        assert_eq!(has(&machine, None), [""; 0]);
        machine.wanted = Phase::Stopped;
        assert_eq!(has(&machine, Some("three")), [""; 0]);
    }
}
