//! Scoped operator repair; defaults to validation without writes.
use anyhow::{Context, Result};
use clap::Parser;
use factory_core::CommandId;
use factoryd::store::Store;
use std::path::PathBuf;

#[derive(Parser)]
struct Args {
    #[arg(long)]
    database: PathBuf,
    #[arg(long)]
    apply: bool,
    #[arg(required = true)]
    commands: Vec<CommandId>,
}

fn main() -> Result<()> {
    let args = Args::parse();
    let store = Store::open_maintenance(&args.database)?;
    let selected = store
        .retire_superseded_orchestrators(&args.commands, args.apply)
        .map_err(|error| anyhow::anyhow!("{error:?}"))
        .context("Orchestrator retirement guards")?;
    for id in selected {
        println!("{id} {}", if args.apply { "retired" } else { "eligible" });
    }
    Ok(())
}
