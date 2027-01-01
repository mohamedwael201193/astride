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
        /// What this worker's host module keeps in memory, in MiB, before it puts away
        /// what is used least, where its file has room for the rest of the machine's
        /// memory: then the machine goes on without any of the others.
        #[arg(long, default_value_t = 0)]
        keep: u64,
    },
    /// Send these of its processors over, while the others run. From now on
    /// none is moved but by such an order.
    Send { machine: String, cpus: Vec<u32> },
    /// Fetch these of its processors back.
    Fetch { machine: String, cpus: Vec<u32> },
    /// Bring all of it back to this worker.
    Gather { machine: String },
    /// Say where its processors are, what has crossed, and what would come of
    /// it if one of the other workers were lost now.
    Look {
        machine: String,
        /// Say so again and again, for so many seconds.
        #[arg(long = "for")]
        seconds: Option<f64>,
        /// How many milliseconds after one another.
        #[arg(long, default_value_t = 100)]
        every: u64,
    },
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
    say(&asked(&mut vmm, order).await?);
    Ok(())
}

/// A line for each look, until the machine is gone.
async fn watch(vmms: &Path, machine: &str, seconds: f64, every: u64) -> anyhow::Result<()> {
    let mut vmm = find(vmms, machine).await?;
    let mut next = tokio::time::interval(std::time::Duration::from_millis(every.max(1)));
    let since = std::time::Instant::now();
    while since.elapsed().as_secs_f64() < seconds {
        next.tick().await;
        say(&asked(&mut vmm, Order::Look(proto::HalvesLook {})).await?);
    }
    Ok(())
}

fn say(answer: &proto::HalvesAnswer) {
    // Which lender each is, by its place among those of the record: those that are lost since
    // are left out.
    let places = (1..).filter(|place| !answer.lost.contains(&(place - 1)));
    let if_lost: Vec<String> = answer
        .if_lost
        .iter()
        .zip(places)
        .map(|(one, place)| match one.ends.as_str() {
            "" => format!("{{\"lender\":{place},\"programs\":0}}"),
            why => format!("{{\"lender\":{place},\"ends\":{why:?}}}"),
        })
        .collect();
    println!(
        "{{\"parted\":{},\"lenders\":{},\"away\":{:?},\"took_us\":{},\"asked\":{},\"lent\":{},\"interrupts\":{},\"accesses\":{},\"twins\":{},\"lost\":{:?},\"if_lost\":[{}]}}",
        answer.parted,
        answer.lenders,
        answer.away,
        answer.took_us,
        answer.asked,
        answer.lent,
        answer.interrupts,
        answer.accesses,
        answer.twins,
        answer.lost,
        if_lost.join(",")
    );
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
            keep,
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
            let part = proto::HalvesPart {
                lenders,
                room: room << 20,
                keep: keep << 20,
            };
            (machine, Order::Part(part))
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
        What::Look {
            machine,
            seconds: None,
            ..
        } => (machine, Order::Look(proto::HalvesLook {})),
        What::Look {
            machine,
            seconds: Some(seconds),
            every,
        } => return runs(watch(&flags.vmms, &machine, seconds, every)),
    };
    runs(order(&flags.vmms, &machine, what))
}

fn runs(what: impl Future<Output = anyhow::Result<()>>) -> anyhow::Result<()> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(what)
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
