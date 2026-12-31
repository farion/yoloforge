//! Durable hosting publication facts in the Runner journal.
//! The helper takes the existing per-review lock across network operations;
//! SQLite transactions cover only local state, never network waits.
use super::{Destination, Identity, Provider, Receipt};
use anyhow::{ensure, Context, Result};
use factory_core::*;
use rusqlite::{
    params, Connection, OpenFlags, OptionalExtension, Transaction, TransactionBehavior,
};
use std::{path::Path, time::Duration};

pub(crate) const DDL: &str = include_str!("hosting.sql");

pub(super) fn open(path: &Path, server: &str, runner: RunnerId) -> Result<Connection> {
    let db = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    let version: u32 = db.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    ensure!(version == crate::journal::SCHEMA_VERSION,
        "Hosting journal schema {version} cannot publish; start the matching Runner to migrate to schema {} before publishing",
        crate::journal::SCHEMA_VERSION);
    let saved: (String, String) =
        db.query_row("SELECT server,runner FROM identity WHERE id=1", [], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })?;
    ensure!(
        saved == (server.trim_end_matches('/').to_owned(), runner.to_string()),
        "Hosting journal belongs to another Factory or Runner; select the original journal"
    );
    db.busy_timeout(Duration::from_secs(3))?;
    db.execute_batch("PRAGMA foreign_keys=ON; PRAGMA synchronous=FULL;")?;
    Ok(db)
}

pub(super) fn load(db: &Connection, command: CommandId) -> Result<Option<Receipt>> {
    Ok(db
        .query_row(
            "SELECT h.request_id,h.provider,h.api_url,h.remote_repository,h.git_remote,
            h.repository_path,h.base_branch,h.commit_oid,h.head_branch,
            h.push_attempted,h.push_connection_failed,h.create_attempted,h.url,i.server,i.runner
         FROM hosting_publications h CROSS JOIN identity i WHERE h.command_id=?1 AND i.id=1",
            [command.to_string()],
            |r| {
                let parse = |s: String| s.parse().map_err(|_| rusqlite::Error::InvalidQuery);
                Ok(Receipt {
                    request_id: parse(r.get(0)?)?,
                    identity: Identity {
                        server: r.get(13)?,
                        runner: r
                            .get::<_, String>(14)?
                            .parse()
                            .map_err(|_| rusqlite::Error::InvalidQuery)?,
                        review: command,
                        destination: Destination {
                            provider: match r.get::<_, String>(1)?.as_str() {
                                "github" => Provider::Github,
                                "forgejo" => Provider::Forgejo,
                                _ => return Err(rusqlite::Error::InvalidQuery),
                            },
                            api_url: r.get(2)?,
                            repository: r.get(3)?,
                            git_remote: r.get(4)?,
                        },
                        repository: r.get::<_, String>(5)?.into(),
                        base: r.get(6)?,
                        commit: r.get(7)?,
                        head: r.get(8)?,
                    },
                    push_attempted: r.get(9)?,
                    push_connection_failed: r.get(10)?,
                    create_attempted: r.get(11)?,
                    url: r.get(12)?,
                })
            },
        )
        .optional()?)
}

fn save_in(tx: &Transaction<'_>, receipt: &Receipt) -> Result<()> {
    let i = &receipt.identity;
    let owner: (String, String) =
        tx.query_row("SELECT server,runner FROM identity WHERE id=1", [], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })?;
    ensure!(
        owner == (i.server.clone(), i.runner.to_string()),
        "Hosting receipt identity differs from journal"
    );
    let runner: String = tx
        .query_row(
            "SELECT runner_id FROM commands WHERE id=?1",
            [i.review.to_string()],
            |r| r.get(0),
        )
        .context(
            "Hosting receipt has no original command; restore its Runner journal before retrying",
        )?;
    ensure!(
        runner == i.runner.to_string(),
        "Hosting command belongs to another Runner"
    );
    if let Some(old) = load(tx, i.review)? {
        ensure!(
            &old.identity == i && old.request_id == receipt.request_id,
            "Hosting publication identity changed; restore the original receipt before retrying"
        );
    }
    tx.execute("INSERT INTO hosting_publications(
        command_id,request_id,provider,api_url,remote_repository,git_remote,repository_path,
        base_branch,commit_oid,head_branch,push_attempted,push_connection_failed,create_attempted,url)
        VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14)
        ON CONFLICT(command_id) DO UPDATE SET push_attempted=excluded.push_attempted,
            push_connection_failed=excluded.push_connection_failed,
            create_attempted=excluded.create_attempted,url=excluded.url",
        params![i.review.to_string(),receipt.request_id.to_string(),
            match i.destination.provider { Provider::Github=>"github", Provider::Forgejo=>"forgejo" },
            i.destination.api_url,i.destination.repository,i.destination.git_remote,
            i.repository.to_str().context("Hosting repository path is not UTF-8")?,
            i.base,i.commit,i.head,receipt.push_attempted,receipt.push_connection_failed,receipt.create_attempted,receipt.url])?;
    Ok(())
}

pub(super) fn save(db: &Connection, receipt: &Receipt) -> Result<()> {
    let tx = Transaction::new_unchecked(db, TransactionBehavior::Immediate)?;
    save_in(&tx, receipt)?;
    tx.commit()?;
    Ok(())
}
