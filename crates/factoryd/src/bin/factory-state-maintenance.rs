//! Explicit operator maintenance; no service startup or automatic execution.
use anyhow::{Context, Result};
use clap::Parser;
use factoryd::store::{LegacyCompletionProof, Store};
use std::{
    io::{self, BufRead},
    path::PathBuf,
};

#[derive(Parser)]
struct Args {
    #[arg(long)]
    database: PathBuf,
    /// Input is one independently audited proof per line. Default is read-only.
    #[arg(long)]
    apply: bool,
}

fn main() -> Result<()> {
    let args = Args::parse();
    let store = Store::open_maintenance(&args.database)?;
    for (index, line) in io::stdin().lock().lines().enumerate() {
        let line = line?;
        anyhow::ensure!(
            line.len() <= 16_384,
            "Proof {} exceeds size limit",
            index + 1
        );
        let proof: LegacyCompletionProof =
            serde_json::from_str(&line).with_context(|| format!("Invalid proof {}", index + 1))?;
        let result = store.adopt_legacy_completion(&proof, args.apply);
        match result {
            Ok(sequence) => println!(
                "{} {} {:?}",
                proof.ticket,
                if args.apply { "adopted" } else { "verified" },
                sequence
            ),
            Err(error) => {
                anyhow::bail!("{}: {error:?}; stopped before the next proof", proof.ticket)
            }
        }
    }
    Ok(())
}
