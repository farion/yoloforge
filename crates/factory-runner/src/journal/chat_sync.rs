//! Unfinished-file protection and terminal triggers for the checkout worker.
use super::*;
use factory_platform::checkout as git;

#[derive(Clone, Default)]
pub(crate) struct CheckoutEvents(
    Arc<Mutex<std::collections::BTreeMap<ProjectId, Arc<tokio::sync::Notify>>>>,
);

impl CheckoutEvents {
    pub(crate) fn for_project(&self, id: ProjectId) -> Arc<tokio::sync::Notify> {
        self.0.lock().unwrap().entry(id).or_default().clone()
    }

    pub(super) fn completed(&self, record: &Record) {
        // Compact Windows checkout names are reserved aliases, not project IDs.
        if let Some(spec) = &record.command.workspace_spec {
            self.for_project(spec.project_id).notify_one();
        }
    }
}

pub(super) const DDL: &str = "
CREATE TABLE chat_checkout_turns(
 command_id TEXT PRIMARY KEY REFERENCES agent_executions(command_id) ON DELETE CASCADE,
 before_head TEXT, before_contents TEXT, changed INTEGER CHECK(changed IN (0,1)),
 submission_oid TEXT,
 settled INTEGER NOT NULL DEFAULT 0 CHECK(settled IN (0,1)));
CREATE INDEX chat_checkout_pending ON chat_checkout_turns(settled,command_id);
";

impl Journal {
    /// Registration and the worker's decision share CheckoutLock. A prompt
    /// cannot start between checking active turns and committing their files.
    pub(crate) fn begin_chat_checkout(&self, record: &Record) -> Result<bool> {
        if !factory_protocol::directs::is_chat(&record.command) {
            return Ok(true);
        }
        let execution = record.agent.as_ref().context("Chat execution missing")?;
        let path = execution.workspace.path.as_str();
        let Some(lock) = git::try_lock(path)? else {
            return Ok(false);
        };
        let key = factory_platform::git_path(Path::new(path))?;
        capture_completed(&self.db, path, &key)?;
        if !self.db.query_row(
            "SELECT EXISTS(SELECT 1 FROM chat_checkout_turns WHERE command_id=?1)",
            [record.command.id.to_string()],
            |r| r.get::<_, bool>(0),
        )? {
            let head = git::current(path)?;
            let contents = git::changes(path)?.map(|value| value.to_string());
            self.write(|tx| {
                tx.execute(
                    "INSERT INTO chat_checkout_turns(command_id,before_head,before_contents)
                    VALUES(?1,?2,?3)",
                    params![record.command.id.to_string(), head, contents],
                )?;
                Ok(())
            })?;
        }
        factory_platform::checkout_claims::reconcile(&lock, &self.path.to_string_lossy(), true)?;
        Ok(true)
    }
}

#[derive(Default, Debug, PartialEq, Eq)]
pub(crate) struct CheckoutTurns {
    pub active: bool,
    pub completed: Vec<CommandId>,
}

pub(crate) fn checkout_turns(
    journal: &Path,
    path: &str,
    lock: &git::CheckoutLock,
    manual: bool,
) -> Result<CheckoutTurns> {
    // Sync also maintains provisioned projects before any command journal exists.
    // Do not create an empty SQLite database just to observe an idle checkout.
    if !journal.try_exists()? {
        return Ok(CheckoutTurns {
            active: factory_platform::checkout_claims::reconcile(
                lock,
                &journal.to_string_lossy(),
                false,
            )?,
            completed: Vec::new(),
        });
    }
    let db = Connection::open(journal)?;
    db.busy_timeout(Duration::from_secs(3))?;
    // Chat workspaces use Git spelling. Also match existing native entries
    // without transforming the indexed workspace_path column.
    let key = factory_platform::git_path(Path::new(path))?;
    capture_completed(&db, path, &key)?;
    let mut statement = db.prepare(
        "SELECT t.command_id,t.changed,r.phase,c.state,t.unfinished_contents
        FROM chat_checkout_turns t JOIN commands c ON c.id=t.command_id
        JOIN agent_executions a ON a.command_id=t.command_id
        LEFT JOIN command_agent_results r ON r.command_id=t.command_id AND r.source='local'
        WHERE a.workspace_path IN (?1,?2) AND t.settled=0",
    )?;
    let rows = statement
        .query_map([key.as_ref(), path], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, Option<bool>>(1)?,
                r.get::<_, Option<String>>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, Option<String>>(4)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut turns = CheckoutTurns::default();
    let mut unfinished = Vec::new();
    for (command, changed, phase, state, partial) in rows {
        let terminal = matches!(
            phase.as_deref(),
            Some("succeeded" | "failed" | "interrupted")
        ) || matches!(state.as_str(), "succeeded" | "failed");
        if !terminal {
            turns.active = true;
        } else if phase.as_deref() == Some("succeeded") && changed == Some(true) {
            turns.completed.push(command.parse()?);
        } else if let Some(partial) = partial {
            unfinished.push((command, partial));
        }
    }
    // Older sessions have no baseline; protect their open files too.
    turns.active |= db.query_row("SELECT EXISTS(SELECT 1 FROM agent_executions a
        JOIN commands c ON c.id=a.command_id JOIN command_inputs i ON i.command_id=c.id
        LEFT JOIN command_agent_results r ON r.command_id=c.id AND r.source='local'
        WHERE a.workspace_path IN (?1,?2) AND i.agent_role='direct' AND a.prompt_attempted=1
        AND c.state NOT IN ('succeeded','failed') AND COALESCE(r.phase,'') NOT IN ('succeeded','failed','interrupted'))",
        [key.as_ref(),path],|r|r.get::<_,bool>(0))?;
    // A stopped writer is gone, but its exact partial snapshot must not be
    // published by the quiet timer or a simultaneous successful turn.
    if !turns.active && !unfinished.is_empty() {
        let contents = git::changes(path)?.map(|value| value.to_string());
        for (command, partial) in unfinished {
            if !manual && contents.as_ref() == Some(&partial) {
                turns.active = true;
            } else {
                db.execute("UPDATE chat_checkout_turns SET settled=1,unfinished_contents=NULL WHERE command_id=?1",[command])?;
            }
        }
    }
    turns.active = factory_platform::checkout_claims::reconcile(
        lock,
        &journal.to_string_lossy(),
        turns.active,
    )?;
    Ok(turns)
}

fn capture_completed(db: &Connection, path: &str, key: &str) -> Result<()> {
    let rows=db.prepare("SELECT t.command_id,t.before_contents,r.phase='succeeded' FROM chat_checkout_turns t
        JOIN agent_executions a ON a.command_id=t.command_id
        JOIN command_agent_results r ON r.command_id=t.command_id AND r.source='local'
        WHERE a.workspace_path IN (?1,?2) AND t.changed IS NULL AND r.phase IN ('succeeded','failed','interrupted')")?
        .query_map([key,path],|r|Ok((r.get::<_,String>(0)?,r.get::<_,Option<String>>(1)?,
            r.get::<_,bool>(2)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
    if rows.is_empty() {
        return Ok(());
    }
    let contents = git::changes(path)?.map(|v| v.to_string());
    for (command, before_contents, succeeded) in rows {
        // A concurrent Factory fast-forward changes HEAD, not the Chat's edits.
        let changed = contents.is_some() && contents != before_contents;
        db.execute(
            "UPDATE chat_checkout_turns SET changed=?2,settled=NOT ?2,
            unfinished_contents=CASE WHEN ?2 AND NOT ?3 THEN ?4 END
            WHERE command_id=?1 AND changed IS NULL",
            params![command, changed, succeeded, contents],
        )?;
    }
    Ok(())
}

pub(crate) fn settle_checkout_turns(journal: &Path, commands: &[CommandId]) -> Result<()> {
    let mut db = Connection::open(journal)?;
    db.busy_timeout(Duration::from_secs(3))?;
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    for command in commands {
        tx.execute(
            "UPDATE chat_checkout_turns SET settled=1 WHERE command_id=?1",
            [command.to_string()],
        )?;
    }
    tx.commit()?;
    Ok(())
}

/// Pin the actual submitted tip before reporting telemetry. Retries after
/// integration, new turns and lost HTTP replies must not rebind an old receipt.
pub(crate) fn pin_submissions(
    journal: &Path,
    commands: &[CommandId],
    oid: &str,
) -> Result<std::collections::BTreeMap<String, Vec<CommandId>>> {
    let mut db = Connection::open(journal)?;
    db.busy_timeout(Duration::from_secs(3))?;
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let mut groups = std::collections::BTreeMap::<String, Vec<CommandId>>::new();
    for command in commands {
        let pinned: String = tx.query_row(
            "UPDATE chat_checkout_turns SET submission_oid=COALESCE(submission_oid,?2)
            WHERE command_id=?1 RETURNING submission_oid",
            params![command.to_string(), oid],
            |r| r.get(0),
        )?;
        groups.entry(pinned).or_default().push(*command);
    }
    tx.commit()?;
    Ok(groups)
}

#[cfg(test)]
#[path = "../../tests/unit/journal/chat_sync_tests.rs"]
mod tests;
