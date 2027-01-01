use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

use clap::Parser;
use tonic::transport::Server;
use tower::Layer;
use virtax_program::telemetry::grpc::{GrpcServerLayer, GrpcTrust, orders_trace_mode};
use virtax_vmm::orders::Orders;
use virtax_vmm::storage::Storage;
use virtax_vmm::vmm_server::VmmServer;
use virtax_vmm::{CLOSING, ENDING, SHUTTING};

#[derive(Parser)]
struct Flags {
    #[arg(long)]
    orders: PathBuf,
    #[arg(long, default_value = virtax_storage::BLOCKS)]
    storage: PathBuf,
    #[arg(long, default_value = virtax_vmm::assets::CACHE)]
    assets: PathBuf,
    /// Gives up all that a vmm does not need, and is this user from then on.
    #[arg(long)]
    user: Option<u32>,
    /// What a vmm with a user of its own is shown of the host, to read.
    #[arg(long)]
    shows: Vec<PathBuf>,
}

/// What became of the jail, to be said once there is a log.
enum Kept {
    NotAsked,
    In { lacks: Vec<&'static str> },
    Out(anyhow::Error),
}

/// Its orders come here from now on, before it can make no socket any more. Then it gives up what it does not need, while it
/// has one thread.
fn begins(flags: &Flags) -> anyhow::Result<(std::os::unix::net::UnixListener, Kept)> {
    let at = &flags.orders;
    let listener = virtax_program::bind_unix(at)?;
    let (Some(user), Some(over)) = (flags.user, at.parent()) else {
        return Ok((listener, Kept::NotAsked));
    };
    let storage = flags.storage.parent().map(PathBuf::from);
    let writes = virtax_vmm::assets::seen::gained_in(&flags.assets);
    let jail = virtax_vmm::jail::Jail {
        user,
        over: over.to_owned(),
        shows: (storage.into_iter())
            .chain([flags.assets.clone()])
            .chain(flags.shows.iter().cloned())
            .filter(|path| path.exists())
            .collect(),
        writes: Some(writes).filter(|path| path.exists()),
    };
    let kept = match virtax_vmm::jail::is_possible(&jail) {
        Ok(()) => Kept::In {
            lacks: virtax_vmm::jail::enters(&jail)?,
        },
        Err(why) => Kept::Out(why),
    };
    Ok((listener, kept))
}

/// For tests: how long the closing waits before it closes the telemetry (VIRTAX_VMM_TEST_CLOSE_DELAY_MS), so that
/// a test can hold the close open while the vmm ends.
fn close_delay() -> Option<Duration> {
    std::env::var("VIRTAX_VMM_TEST_CLOSE_DELAY_MS")
        .ok()?
        .parse()
        .ok()
        .map(Duration::from_millis)
}

fn main() -> ExitCode {
    let flags = Flags::parse();
    let (listener, kept) = match begins(&flags) {
        Ok(begun) => begun,
        Err(error) => {
            eprintln!("the vmm does not begin: {error:#}");
            return ExitCode::FAILURE;
        }
    };
    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(error) => {
            eprintln!("the vmm's runtime does not start: {error}");
            return ExitCode::FAILURE;
        }
    };
    let code = runtime.block_on(async {
        let telemetry = virtax_program::telemetry::init_vmm();
        match &kept {
            Kept::NotAsked => {}
            Kept::In { lacks } if lacks.is_empty() => {
                tracing::info!(user = flags.user, "the vmm may do nothing but run a machine");
            }
            Kept::In { lacks } => {
                tracing::warn!(user = flags.user, lacks = lacks.join(", "), "the vmm may do little but run a machine: this kernel does not have all that keeps it");
            }
            Kept::Out(why) => {
                tracing::warn!("the vmm runs as root, with all that root may do: {why:#}");
            }
        }
        let (ran, closing) = run(flags, listener, telemetry.clone()).await;
        let code = match ran {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                tracing::error!("{error:#}");
                ExitCode::FAILURE
            }
        };
        if closing == Closing::Closed {
            let shutting = tokio::task::spawn_blocking(move || telemetry.shutdown());
            if tokio::time::timeout(SHUTTING, shutting).await.is_err() {
                tracing::warn!(after = ?SHUTTING, "the vmm's telemetry did not shut down in time; it ends without it");
            }
        }
        code
    });
    runtime.shutdown_timeout(ENDING);
    code
}

/// Whether the vmm's last telemetry was closed in time once it stopped serving.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Closing {
    Closed,
    LeftOpen,
}

/// Serves until stopped, then closes: answers how serving ended, and how its last telemetry's close ended.
async fn run(
    flags: Flags,
    listener: std::os::unix::net::UnixListener,
    telemetry: virtax_program::telemetry::VmmTelemetry,
) -> (anyhow::Result<()>, Closing) {
    let stop = match virtax_program::stop_on_signals() {
        Ok(stop) => stop,
        Err(error) => return (Err(error.into()), Closing::Closed),
    };
    let storage = Storage::new(&flags.storage, tokio::runtime::Handle::current());
    let orders =
        Orders::with_telemetry(storage, flags.assets, stop.clone(), Some(telemetry.sink()));
    // Without it a worker gives the orders one by one, which is right too.
    if let Err(error) = virtax_vmm::holds::serves(&orders, &flags.orders) {
        tracing::warn!(%error, "there is no line for holds");
    }
    let layer = GrpcServerLayer::new(
        GrpcTrust::Internal,
        virtax_vmm::proto::METHODS,
        orders_trace_mode,
    )
    .without_metrics();
    let closing = {
        let (orders, stop) = (orders.clone(), stop.clone());
        tokio::spawn(async move {
            stop.cancelled().await;
            orders.finish().await;
            let delay = close_delay();
            let _ = tokio::task::spawn_blocking(move || {
                if let Some(delay) = delay {
                    std::thread::sleep(delay);
                }
                telemetry.close()
            })
            .await;
        })
    };
    let served = virtax_program::serve_unix_on(
        Server::builder().add_service(layer.layer(virtax_program::passed::CutIsFailure(
            VmmServer::new(orders.clone()),
        ))),
        listener,
        &flags.orders,
        stop.clone(),
    )
    .await;
    // Serving may end without the stop (an error): the stop is given, so that the closing runs. The closing is
    // waited for, never cut off: its flush is answered by the runtime's own tasks, which a runtime that ends while
    // it waits never runs again.
    stop.cancel();
    let closed = match tokio::time::timeout(CLOSING, closing).await {
        Ok(_) => Closing::Closed,
        Err(_) => {
            tracing::warn!(after = ?CLOSING, "the vmm's last telemetry was not closed in time; it ends without it");
            Closing::LeftOpen
        }
    };
    orders.finish().await;
    (served.map_err(Into::into), closed)
}
