//! SSH terminal entry. Read the live journal without taking the runner's process lock.
use crate::{journal::Record, Args};
use anyhow::{ensure, Context, Result};
use factory_core::*;
use factory_opencode::OpenCodeClient;
use rusqlite::{Connection, OpenFlags};
use std::path::PathBuf;

pub async fn fetch_repository(args: &Args, id: CommandId) -> Result<()> {
    let path = args
        .journal
        .clone()
        .unwrap_or_else(|| PathBuf::from(format!(".factory-data/runner-{}.sqlite3", args.id)));
    let record = read_record(&path, &args.server, args.id, id)?;
    ensure!(
        record.command.kind == CommandKind::PrepareWorkspace,
        "Fetch requires a confirmed workspace preparation"
    );
    let Some(CommandOutput::Workspace { workspace }) = &record.result else {
        anyhow::bail!("Workspace preparation is not complete");
    };
    let directory = std::fs::canonicalize(&workspace.path)?;
    async fn git(path: &std::path::Path, args: &[&str]) -> Result<String> {
        let output = tokio::time::timeout(
            std::time::Duration::from_secs(90),
            tokio::process::Command::from(factory_platform::background_command("git"))
                .current_dir(path)
                .env("GIT_TERMINAL_PROMPT", "0")
                .args(args)
                .kill_on_drop(true)
                .output(),
        )
        .await
        .context("Git fetch timed out; inspect remote refs before retrying")??;
        ensure!(output.status.success(),"Git operation failed; check repository origin and runner Git authentication (output withheld)");
        Ok(String::from_utf8(output.stdout)?.trim().into())
    }
    let root =
        PathBuf::from(git(&directory, &["rev-parse", "--show-toplevel"]).await?).canonicalize()?;
    ensure!(
        root == directory,
        "Recorded workspace is not a repository root"
    );
    ensure!(
        git(&directory, &["symbolic-ref", "--short", "HEAD"]).await? == workspace.branch,
        "Recorded workspace branch changed"
    );
    git(
        &directory,
        &[
            "fetch",
            "--no-prune",
            "--no-prune-tags",
            "--no-tags",
            "--no-recurse-submodules",
            "--no-write-fetch-head",
            "--refmap=",
            "origin",
            "+refs/heads/*:refs/remotes/origin/*",
        ],
    )
    .await?;
    println!("Origin remote-tracking refs fetched for prepared command {id}. Worktree and local branches retained.");
    Ok(())
}

pub async fn open(args: &Args, id: CommandId) -> Result<()> {
    ensure!(
        args.managed_opencode.is_none() || args.session_readiness,
        "Verwaltetes OpenCode unterstützt hier nur --session-readiness"
    );
    let path = args
        .journal
        .clone()
        .unwrap_or_else(|| PathBuf::from(format!(".factory-data/runner-{}.sqlite3", args.id)));
    let record = read_record(&path, &args.server, args.id, id)?;
    if record.command.kind == CommandKind::PrepareWorkspace {
        let Some(CommandOutput::Workspace { workspace }) = &record.result else {
            anyhow::bail!("Project workspace has not been prepared successfully");
        };
        let effective = crate::setup::effective(args, &record.command)?;
        let registration = effective
            .opencode_registration
            .context("OpenCode registration missing")?;
        let client = OpenCodeClient::from_registration(&registration)?;
        if args.session_readiness {
            let (provider, model) = args
                .inspect_model
                .as_deref()
                .map(|s| {
                    s.split_once('/')
                        .context("Expected provider/model technical IDs")
                })
                .transpose()?
                .unwrap_or(("", ""));
            println!("Recorded workspace: {}", record.command.id);
            println!(
                "{}",
                client.readiness(&workspace.path, provider, model).await?
            );
            return Ok(());
        }
        let status = client
            .project_terminal_command(std::path::Path::new(&workspace.path))
            .await?
            .status()
            .context("Could not launch OpenCode project terminal on runner")?;
        ensure!(status.success(), "OpenCode terminal exited with {status}");
        return Ok(());
    }
    let execution = record
        .agent
        .as_ref()
        .context("OpenCode session has not been prepared on this runner")?;
    let effective = crate::setup::effective(args, &record.command)?;
    let registration = effective
        .opencode_registration
        .context("OpenCode registration missing; use --opencode-registration")?;
    let client = OpenCodeClient::from_registration(&registration)?;
    ensure!(
        client.endpoint() == execution.endpoint,
        "Recorded OpenCode endpoint changed"
    );
    let mut terminal = client
        .terminal_command(
            &record.command.session_id(),
            std::path::Path::new(&execution.workspace.path),
        )
        .await?;
    if args.session_readiness {
        let profile = &record
            .command
            .agent_spec
            .as_ref()
            .context("Session model profile missing")?
            .profile;
        let (provider, model) = args
            .inspect_model
            .as_deref()
            .map(|s| {
                s.split_once('/')
                    .context("Expected provider/model technical IDs")
            })
            .transpose()?
            .unwrap_or((&profile.provider_id, &profile.model_id));
        println!("Recorded execution: {}", record.command.id);
        println!(
            "{}",
            client
                .readiness(&execution.workspace.path, provider, model)
                .await?
        );
        return Ok(());
    }
    let status = terminal
        .status()
        .context("Could not launch OpenCode terminal on runner")?;
    ensure!(status.success(), "OpenCode terminal exited with {status}");
    Ok(())
}
pub(crate) fn read_record(
    path: &std::path::Path,
    server: &str,
    runner: RunnerId,
    id: CommandId,
) -> Result<Record> {
    let mut db = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    db.busy_timeout(std::time::Duration::from_secs(3))?;
    let tx = db.transaction()?;
    let version: u32 = tx.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    ensure!(
        version == crate::journal::SCHEMA_VERSION,
        "Runner journal schema {version} cannot be read by this client; start the matching Runner to migrate to schema {} before attaching",
        crate::journal::SCHEMA_VERSION
    );
    let (origin, owner): (String, String) =
        tx.query_row("SELECT server,runner FROM identity WHERE id=1", [], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })?;
    ensure!(
        origin == server.trim_end_matches('/') && owner == runner.to_string(),
        "Journal belongs to a different Factory or runner"
    );
    let record: Record = crate::journal::Journal::read_record_from_conn(&tx, id)?
        .context("Command missing from runner journal")?;
    ensure!(
        record.command.id == id
            && record.command.runner_id == runner
            && matches!(
                record.command.kind,
                CommandKind::RunAgent
                    | CommandKind::ReviewCheckpoint
                    | CommandKind::PrepareWorkspace
            ),
        "Journal command identity mismatch"
    );
    tx.commit()?;
    Ok(record)
}

#[cfg(test)]
#[path = "../tests/unit/attach/tests.rs"]
mod tests;
