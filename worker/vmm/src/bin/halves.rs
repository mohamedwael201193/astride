//! Puts a running machine of this worker on a second worker too, one
//! processor at a time, and brings it back.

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
    /// Have a machine of this worker be on the other one too.
    Part { machine: String, with: String },
    /// Send one of its processors over, while the others run.
    Send { machine: String, cpu: u32 },
    /// Fetch one of its processors back.
    Fetch { machine: String, cpu: u32 },
    /// Bring all of it back to this worker.
    Gather { machine: String },
    /// Say where its processors are, and what has crossed.
    Look {
        machine: String,
        /// Have both halves write where each processor is to their logs.
        #[arg(long)]
        places: bool,
        /// And how each holds the page at this address of the machine, in hexadecimal.
        #[arg(long, value_parser = |at: &str| u64::from_str_radix(at.trim_start_matches("0x"), 16), default_value = "0")]
        at: u64,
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

async fn order(vmms: &Path, machine: &str, order: Order) -> anyhow::Result<()> {
    let answer = find(vmms, machine)
        .await?
        .halves(proto::HalvesRequest { order: Some(order) })
        .await
        .map_err(|status| anyhow::anyhow!("{}", status.message().to_owned()))?
        .into_inner();
    println!(
        "{{\"parted\":{},\"away\":{:?},\"took_us\":{},\"asked\":{},\"lent\":{},\"interrupts\":{},\"accesses\":{},\"twins\":{}}}",
        answer.parted, answer.away, answer.took_us, answer.asked, answer.lent, answer.interrupts, answer.accesses, answer.twins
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
            let key = key()?;
            let listener = std::net::TcpListener::bind(&listen)?;
            loop {
                match virtax_vmm::vm::halves::far::host(&listener, &key) {
                    Ok(()) => println!("the machine is whole at home again"),
                    Err(error) if again => eprintln!("{error:#}"),
                    Err(error) => return Err(error),
                }
                if !again {
                    return Ok(());
                }
            }
        }
        What::Part { machine, with } => (
            machine,
            Order::Part(proto::HalvesPart {
                with,
                key: key()?,
            }),
        ),
        What::Send { machine, cpu } => (machine, Order::Send(cpu)),
        What::Fetch { machine, cpu } => (machine, Order::Fetch(cpu)),
        What::Gather { machine } => (machine, Order::Gather(proto::HalvesGather {})),
        What::Look { machine, places, at } => (machine, Order::Look(proto::HalvesLook { places, at })),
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
