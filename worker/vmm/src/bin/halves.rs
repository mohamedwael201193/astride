//! Puts a running machine of this worker on other workers too, one processor at
//! a time, and brings it back.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use virtax_vmm::proto::halves_request::Order;
use virtax_vmm::proto::{self, vmm_client::VmmClient};

#[derive(Parser)]
struct Flags {
    /// Where this worker's vmms take their orders.
    #[arg(long, default_value = "/run/virtax/vmm")]
    vmms: PathBuf,
    #[command(subcommand)]
    order: What,
}

/// Another worker, and how many processors and how many MiB may be there.
#[derive(Clone)]
struct Other {
    with: String,
    most: u32,
    room: u64,
}

impl std::str::FromStr for Other {
    type Err = std::num::ParseIntError;

    fn from_str(given: &str) -> Result<Self, Self::Err> {
        let (with, may) = given.split_once('=').unwrap_or((given, "0"));
        let (most, room) = may.split_once(',').unwrap_or((may, "0"));
        Ok(Self {
            with: with.to_owned(),
            most: most.parse()?,
            room: room.parse()?,
        })
    }
}

#[derive(Subcommand)]
enum What {
    /// Lend this worker's processors to a machine of another worker.
    Host {
        /// The address its home reaches this worker at.
        #[arg(default_value = "0.0.0.0:7410")]
        listen: String,
        /// Go on with the next machine once one has left.
        #[arg(long)]
        again: bool,
    },
    /// Have a machine of this worker be on others too.
    Part {
        machine: String,
        /// Where each of them waits, as ADDRESS:PORT, or as ADDRESS:PORT=MOST
        /// for how many of the machine's processors may go there: its last
        /// ones, those that go to the first worker before the others. And as
        /// ADDRESS:PORT=MOST,MIB for how much of its memory at the most.
        #[arg(required = true)]
        with: Vec<Other>,
        /// How much of its memory this worker is to hold at the most, in MiB,
        /// for a machine with more than it has room for.
        #[arg(long, default_value_t = 0)]
        room: u64,
    },
    /// Send these of its processors over, while the others run. From now on
    /// none is moved but by such an order.
    Send { machine: String, cpus: Vec<u32> },
    /// Fetch these of its processors back.
    Fetch { machine: String, cpus: Vec<u32> },
    /// Bring all of it back to this worker.
    Gather { machine: String },
    /// Say where its processors are, and what has crossed.
    Look { machine: String },
}

async fn find(vmms: &Path, machine: &str) -> anyhow::Result<VmmClient<tonic::transport::Channel>> {
    for entry in std::fs::read_dir(vmms)? {
        let at = entry?.path();
        if at.extension().is_none_or(|end| end != "sock") {
            continue;
        }
        let mut vmm = VmmClient::new(virtax_program::unix_channel(&at));
        let Ok(answer) = vmm.holding(proto::HoldingRequest { msrs: false }).await else {
            continue;
        };
        if let Some(proto::holding_answer::Holding::Busy(busy)) = answer.into_inner().holding
            && busy.holding.is_some_and(|held| held.id == machine)
        {
            return Ok(vmm);
        }
    }
    anyhow::bail!("this worker has no machine {machine}")
}

/// What init is told: virtax.init.LentRequest.
#[derive(Clone, PartialEq, prost::Message)]
struct Lent {
    #[prost(uint32, repeated, tag = "1")]
    processors: Vec<u32>,
}

/// Tells the machine's init which of its processors are lent, so that what the
/// kernel does for the machine stays off them. An init of a build before this
/// one does not know the question, and the machine is slower for it.
async fn tell(vmm: &mut VmmClient<tonic::transport::Channel>, processors: Vec<u32>) {
    let said = tokio_stream::iter([proto::CallRequest {
        method: "/virtax.init.Init/Lent".into(),
        said: Some(proto::Characters {
            bytes: prost::Message::encode_to_vec(&Lent { processors }),
        }),
    }]);
    let told = async {
        let mut answer = vmm.call(said).await?.into_inner();
        while answer.message().await?.is_some() {}
        Ok::<_, tonic::Status>(())
    };
    match tokio::time::timeout(std::time::Duration::from_secs(5), told).await {
        Ok(Ok(())) => {}
        Ok(Err(status)) => eprintln!("the machine's init keeps no house: {}", status.message()),
        Err(_) => eprintln!("the machine's init did not answer in time"),
    }
}

async fn asked(
    vmm: &mut VmmClient<tonic::transport::Channel>,
    order: Order,
) -> anyhow::Result<proto::HalvesAnswer> {
    Ok(vmm
        .halves(proto::HalvesRequest { order: Some(order) })
        .await
        .map_err(|status| anyhow::anyhow!("{}", status.message().to_owned()))?
        .into_inner())
}

async fn order(vmms: &Path, machine: &str, order: Order) -> anyhow::Result<()> {
    let mut vmm = find(vmms, machine).await?;
    let sends = match &order {
        Order::Moves(moves) => moves.send.clone(),
        _ => Vec::new(),
    };
    if !sends.is_empty() {
        let look = Order::Look(proto::HalvesLook {});
        let mut lent = asked(&mut vmm, look).await?.away;
        lent.extend(
            sends
                .iter()
                .filter(|cpu| !lent.contains(cpu))
                .copied()
                .collect::<Vec<_>>(),
        );
        tell(&mut vmm, lent).await;
    }
    let back = sends.is_empty() && matches!(order, Order::Moves(_) | Order::Gather(_));
    let answer = asked(&mut vmm, order).await?;
    if back {
        tell(&mut vmm, answer.away.clone()).await;
    }
    println!(
        "{{\"parted\":{},\"lenders\":{},\"away\":{:?},\"took_us\":{},\"asked\":{},\"lent\":{},\"interrupts\":{},\"accesses\":{},\"twins\":{}}}",
        answer.parted,
        answer.lenders,
        answer.away,
        answer.took_us,
        answer.asked,
        answer.lent,
        answer.interrupts,
        answer.accesses,
        answer.twins
    );
    Ok(())
}

/// The key both workers were given, from the environment: a command line is
/// read by every user of a worker.
fn key() -> anyhow::Result<String> {
    match std::env::var("HALVES_KEY") {
        Ok(key) if key.len() >= 16 => Ok(key),
        _ => anyhow::bail!("HALVES_KEY is the same 16 letters or more on both workers"),
    }
}

fn run(flags: Flags) -> anyhow::Result<()> {
    let (machine, what) = match flags.order {
        What::Host { listen, again } => {
            virtax_program::logs();
            let key = key()?;
            let listener = std::net::TcpListener::bind(&listen)?;
            loop {
                let guest = virtax_vmm::vm::halves::far::Guest {
                    key: key.clone(),
                    memory: u64::MAX,
                    room: 0,
                };
                match virtax_vmm::vm::halves::far::lend(&listener, &guest) {
                    Ok(()) => println!("the machine is whole at home again"),
                    Err(error) if again => eprintln!("{error:#}"),
                    Err(error) => return Err(error),
                }
                if !again {
                    return Ok(());
                }
            }
        }
        What::Part {
            machine,
            with,
            room,
        } => {
            let key = key()?;
            let lenders = with
                .into_iter()
                .map(|other| proto::HalvesLender {
                    with: other.with,
                    key: key.clone(),
                    most: other.most,
                    room: other.room << 20,
                })
                .collect();
            let room = room << 20;
            (machine, Order::Part(proto::HalvesPart { lenders, room }))
        }
        What::Send { machine, cpus } => (
            machine,
            Order::Moves(proto::HalvesMoves {
                send: cpus,
                fetch: Vec::new(),
            }),
        ),
        What::Fetch { machine, cpus } => (
            machine,
            Order::Moves(proto::HalvesMoves {
                send: Vec::new(),
                fetch: cpus,
            }),
        ),
        What::Gather { machine } => (machine, Order::Gather(proto::HalvesGather {})),
        What::Look { machine } => (machine, Order::Look(proto::HalvesLook {})),
    };
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(order(&flags.vmms, &machine, what))
}

fn main() -> ExitCode {
    match run(Flags::parse()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("halves: {error:#}");
            ExitCode::FAILURE
        }
    }
}
