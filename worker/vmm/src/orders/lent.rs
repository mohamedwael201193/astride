//! Has the processors of a machine that is on two workers go to the other one
//! and come back, as [`Judge`] finds that it helps, until the machine is whole
//! again; and tells the machine's init before each does.

use std::sync::Arc;
use std::time::{Duration, Instant};

use tokio::sync::watch;
use tokio_stream::StreamExt as _;

use super::{Holding, Shared, lock};
use crate::proto;
use crate::vm::Vm;
use crate::vm::halves::Half;
use crate::vm::halves::need::{Judge, Move};

/// How often what the processors do is looked at.
const LOOK: Duration = Duration::from_millis(100);
/// How long init is given to take the kernel's work off lent processors: one
/// that does not know of them, or does not answer, holds nothing up.
const TOLD_WITHIN: Duration = Duration::from_secs(2);
/// How soon one that could not be told, as the machine's init is not up yet,
/// is told again.
const TOLD_AGAIN: Duration = Duration::from_millis(100);

/// What init is told: virtax.init.LentRequest.
#[derive(Clone, PartialEq, prost::Message)]
struct Lent {
    #[prost(uint32, repeated, tag = "1")]
    processors: Vec<u32>,
    #[prost(bool, tag = "2")]
    split: bool,
    #[prost(uint32, repeated, tag = "3")]
    may_go: Vec<u32>,
}

/// Until the machine of `run` is whole again, or gone.
pub(super) async fn keeps(shared: Arc<Shared>, run: u64, half: Arc<Half>) {
    let since = Instant::now();
    let mut judge = Judge::default();
    // Init is told beside the judging: it takes its time over it when the
    // machine is busy, and the last word is the one that counts.
    let (said, mut says) = watch::channel(half.away());
    let asked = Arc::clone(&shared);
    let goes = Arc::clone(&half);
    let teller = tokio::spawn(async move {
        loop {
            let away = says.borrow_and_update().clone();
            let next = match tell(&shared, run, away, Some(goes.may_go())).await {
                true => {
                    goes.is_up();
                    says.changed().await
                }
                false => tokio::time::timeout(TOLD_AGAIN, says.changed())
                    .await
                    .unwrap_or(Ok(())),
            };
            if next.is_err() {
                break;
            }
        }
        is_whole(&shared, run).await;
    });
    while half.is_split() {
        tokio::time::sleep(LOOK).await;
        let judged = half.clone();
        let looked = tokio::task::spawn_blocking(move || {
            let moves = judged.judged(&mut judge, judged.most(), since);
            (judge, moves)
        });
        let Ok((back, moves)) = looked.await else {
            break;
        };
        judge = back;
        // Some may have been moved by order meanwhile.
        let is_so = |away: &mut Vec<u32>| {
            let now = half.away();
            let changed = *away != now;
            *away = now;
            changed
        };
        if moves.is_empty() {
            said.send_if_modified(is_so);
            continue;
        }
        // The kernel's own work is to leave a processor that goes, and may come
        // back to one that does.
        let mut away = half.away();
        for step in &moves {
            match step {
                Move::Send(cpu) => away.extend(u32::try_from(*cpu).ok()),
                Move::Fetch(cpu) => away.retain(|gone| usize::try_from(*gone).ok() != Some(*cpu)),
            }
        }
        said.send_replace(away);
        let moved = half.clone();
        let made = tokio::task::spawn_blocking(move || moved.moves(&moves)).await;
        for (step, took) in made.unwrap_or_default() {
            let (what, cpu) = match step {
                Move::Send(cpu) => ("goes to the other worker", cpu),
                Move::Fetch(cpu) => ("comes back", cpu),
            };
            match took {
                Ok(took) => tracing::info!(cpu, ?took, "a processor {what}"),
                // Gathered meanwhile, or ending: said where it matters.
                Err(error) => tracing::debug!(cpu, "no processor {what}: {error:#}"),
            }
        }
        said.send_if_modified(is_so);
    }
    drop(said);
    if half.is_alone() {
        let whole = tokio::task::spawn_blocking(move || {
            let holding = lock(&asked.holding);
            match &*holding {
                // Whoever let the others go has it whole by now, and it may be on new ones.
                Holding::Busy(held) if held.run == run => held
                    .vm
                    .as_ref()
                    .filter(|vm| vm.half().is_some_and(|now| Arc::ptr_eq(&now, &half)))
                    .map(Vm::gather),
                _ => None,
            }
        });
        if let Ok(Some(Err(error))) = whole.await {
            tracing::error!("the machine is whole, and its vmm does not have it so: {error:#}");
        }
    }
    let _ = teller.await;
}

/// The machine is on one worker alone: its kernel hears so before whoever asked for
/// that goes on. It may be paused next, and put away: what it believes then is what
/// it wakes with, on a worker that lends it nothing perhaps.
pub(super) async fn is_whole(shared: &Arc<Shared>, run: u64) {
    for _ in 0..3 {
        if tell(shared, run, Vec::new(), None).await {
            return;
        }
    }
    tracing::warn!("init did not hear that its machine is on one worker alone");
}

/// Whether init heard it, or never will. `may_go`: the processors that may go
/// over, while the machine is on two workers.
async fn tell(
    shared: &Arc<Shared>,
    run: u64,
    processors: Vec<u32>,
    may_go: Option<Vec<u32>>,
) -> bool {
    let _telling = shared.telling.lock().await;
    // It may have been brought together while this waited: what it hears of that
    // goes for all that was to be said before.
    let is_split = may_go.is_some();
    // What holds it may wait for this very runtime: a machine that starts
    // again does, for its disks.
    let (asked, runtime) = (Arc::clone(shared), tokio::runtime::Handle::current());
    let channel = tokio::task::spawn_blocking(move || {
        let _entered = runtime.enter();
        let mut holding = lock(&asked.holding);
        let Holding::Busy(held) = &mut *holding else {
            return None;
        };
        let vm = held.vm.as_ref().filter(|_| held.run == run)?;
        if is_split && vm.half().is_none() {
            return None;
        }
        let (connector, paused, patience) = (vm.connector(), vm.paused(), vm.patience());
        let open = || crate::call::channel(connector, paused, patience);
        Some(held.connections.of(false, run, open))
    });
    // The machine is being changed this moment, or is gone.
    let Ok(Some(channel)) = channel.await else {
        return false;
    };
    let said = tokio_stream::once(Ok(proto::CallRequest {
        method: "/virtax.init.Init/Lent".into(),
        said: Some(proto::Characters {
            bytes: prost::Message::encode_to_vec(&Lent {
                processors,
                split: may_go.is_some(),
                may_go: may_go.unwrap_or_default(),
            }),
        }),
    }));
    let told = async {
        let mut answer = crate::call::call_with_parent(channel, said, None)
            .await?
            .into_inner();
        while answer.next().await.transpose()?.is_some() {}
        Ok::<_, tonic::Status>(())
    };
    match tokio::time::timeout(TOLD_WITHIN, told).await {
        Ok(Ok(())) => true,
        Ok(Err(status)) => {
            tracing::debug!(
                why = status.message(),
                "init keeps nothing off the lent processors"
            );
            // One from before this was asked never does.
            status.code() == tonic::Code::Unimplemented
        }
        Err(_) => {
            tracing::debug!("init did not say in time that it keeps off the lent processors");
            false
        }
    }
}
