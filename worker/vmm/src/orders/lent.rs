//! Has the processors of a machine that is on two workers go to the other one
//! and come back, as [`Judge`] finds that it helps, until the machine is whole
//! again; and tells the machine's init before each does.

use std::sync::Arc;
use std::time::{Duration, Instant};

use tokio_stream::StreamExt as _;

use super::{Holding, Shared, lock};
use crate::proto;
use crate::vm::halves::Half;
use crate::vm::halves::need::{Judge, Move};

/// How often what the processors do is looked at.
const LOOK: Duration = Duration::from_millis(250);
/// How long init is given to take the kernel's work off lent processors: one
/// that does not know of them, or does not answer, holds nothing up.
const TOLD_WITHIN: Duration = Duration::from_secs(2);

/// What init is told: virtax.init.LentRequest.
#[derive(Clone, PartialEq, prost::Message)]
struct Lent {
    #[prost(uint32, repeated, tag = "1")]
    processors: Vec<u32>,
}

/// Until the machine of `run` is whole again, or gone.
pub(super) async fn keeps(shared: Arc<Shared>, run: u64, half: Arc<Half>) {
    let since = Instant::now();
    let mut judge = Judge::default();
    while half.is_split() {
        tokio::time::sleep(LOOK).await;
        let judged = half.clone();
        let looked = tokio::task::spawn_blocking(move || {
            let moves = judged.judged(&mut judge, judged.most(), since);
            (judge, moves)
        });
        let Ok((back, moves)) = looked.await else {
            return;
        };
        judge = back;
        if moves.is_empty() {
            continue;
        }
        // The kernel's own work leaves a processor before it goes, and comes
        // back to one after it did.
        let mut away = half.away();
        let sends: Vec<u32> = moves
            .iter()
            .filter_map(|step| match step {
                Move::Send(cpu) => u32::try_from(*cpu).ok(),
                Move::Fetch(_) => None,
            })
            .collect();
        if !sends.is_empty() {
            away.extend(sends);
            tell(&shared, run, away).await;
        }
        let moved = half.clone();
        let done = tokio::task::spawn_blocking(move || {
            for step in moves {
                let (what, cpu, took) = match step {
                    Move::Send(cpu) => ("goes to the other worker", cpu, moved.send(cpu)),
                    Move::Fetch(cpu) => ("comes back", cpu, moved.fetch(cpu)),
                };
                match took {
                    Ok(took) => tracing::info!(cpu, ?took, "a processor {what}"),
                    // Gathered meanwhile, or ending: said where it matters.
                    Err(error) => tracing::debug!(cpu, "no processor {what}: {error:#}"),
                }
            }
        });
        if done.await.is_err() || !half.is_split() {
            break;
        }
        tell(&shared, run, half.away()).await;
    }
    tell(&shared, run, Vec::new()).await;
}

async fn tell(shared: &Arc<Shared>, run: u64, processors: Vec<u32>) {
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
        let (connector, paused) = (vm.connector(), vm.paused());
        let open = || crate::call::channel(connector, paused);
        Some(held.connections.of(false, run, open))
    });
    let Ok(Some(channel)) = channel.await else {
        return;
    };
    let said = tokio_stream::once(Ok(proto::CallRequest {
        method: "/virtax.init.Init/Lent".into(),
        said: Some(proto::Characters {
            bytes: prost::Message::encode_to_vec(&Lent { processors }),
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
        Ok(Ok(())) => {}
        Ok(Err(status)) => {
            tracing::debug!(why = status.message(), "init keeps nothing off the lent processors");
        }
        Err(_) => tracing::debug!("init did not say in time that it keeps off the lent processors"),
    }
}
