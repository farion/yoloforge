use anyhow::Result;
use clap::Parser;
use factory_protocol::client::FactoryClient;

mod commands;

#[derive(Parser)]
#[command(name = "yoloforge", version, about = "YoloForge command-line client")]
struct Args {
    #[arg(long, global = true, default_value = "http://127.0.0.1:7432")]
    server: String,
    /// Print bounded global metadata (not a full history snapshot).
    #[arg(long)]
    snapshot: bool,
    /// Exclusive cursor from a list response's `next` field. Fetches one page.
    #[arg(long, global = true)]
    before: Option<String>,
    #[command(subcommand)]
    command: Option<commands::Command>,
}

#[cfg(test)]
#[path = "../tests/unit/args.rs"]
mod args_tests;

#[tokio::main]
async fn main() -> Result<()> {
    let args = Args::parse();
    if !args.snapshot && args.command.is_none() {
        use clap::CommandFactory;
        Args::command().print_help()?;
        return Ok(());
    }
    let client = FactoryClient::from_env(&args.server)?;
    if let Some(command) = args.command {
        Box::pin(commands::execute(&client, command, args.before.as_deref())).await?;
    } else {
        println!(
            "{}",
            client
                .management_request(
                    "POST",
                    "/v1/desktop/view",
                    &serde_json::json!({"view":"metadata"})
                )
                .await?
        );
    }
    Ok(())
}
