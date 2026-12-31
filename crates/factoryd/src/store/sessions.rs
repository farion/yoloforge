use super::*;

pub(super) const CLOSURE_COLUMNS: &str =
    "root_command_id,request_id,last_command_id,session_id,reason,closed_unix_ms";

pub(super) fn closure_row(row: &pg::Row) -> pg::Result<SessionClosure> {
    Ok(SessionClosure {
        root_command_id: row
            .get::<_, String>(0)?
            .parse()
            .map_err(|_| pg::Error::Conversion)?,
        request_id: row
            .get::<_, String>(1)?
            .parse()
            .map_err(|_| pg::Error::Conversion)?,
        last_command_id: row
            .get::<_, String>(2)?
            .parse()
            .map_err(|_| pg::Error::Conversion)?,
        session_id: row.get(3)?,
        reason: row.get(4)?,
        closed_unix_ms: row.get(5)?,
    })
}

pub(super) enum ClosureConflict {
    Reject,
    Keep,
    Replace,
}

pub(super) fn write_closure(
    tx: &Transaction<'_>,
    closure: &SessionClosure,
    conflict: ClosureConflict,
) -> Result<usize> {
    let suffix = match conflict {
        ClosureConflict::Reject => "",
        ClosureConflict::Keep => " ON CONFLICT(root_command_id) DO NOTHING",
        ClosureConflict::Replace => " ON CONFLICT(root_command_id) DO UPDATE SET
            request_id=EXCLUDED.request_id,last_command_id=EXCLUDED.last_command_id,
            session_id=EXCLUDED.session_id,reason=EXCLUDED.reason,closed_unix_ms=EXCLUDED.closed_unix_ms",
    };
    let changed = tx.execute(
        &format!(
            "INSERT INTO session_closures({CLOSURE_COLUMNS}) VALUES($1,$2,$3,$4,$5,$6){suffix}"
        ),
        params![
            closure.root_command_id.to_string(),
            closure.request_id.to_string(),
            closure.last_command_id.to_string(),
            closure.session_id,
            closure.reason,
            closure.closed_unix_ms
        ],
    )?;
    if changed > 0 {
        wake_presence(tx, closure.root_command_id)?;
    }
    Ok(changed)
}

fn wake_presence(tx: &Transaction<'_>, root: CommandId) -> Result<()> {
    let mut statement = tx.prepare(
        "SELECT runner_id FROM commands WHERE id=$1
        UNION SELECT c.runner_id FROM command_agents a JOIN commands c ON c.id=a.command_id
            WHERE a.continuation_root=$1",
    )?;
    for runner in statement.query_map([root.to_string()], |r| r.get::<_, String>(0))? {
        tx.wake_runner_on_commit(runner?.parse().map_err(|_| StoreError::Internal)?);
    }
    Ok(())
}

pub(super) fn closed(tx: &Transaction<'_>, root: CommandId) -> Result<bool> {
    Ok(super::project_agents::deleting(tx, root)?
        || super::input_purges::requested(tx, root)?
        || tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM session_closures WHERE root_command_id=$1)",
            [root.to_string()],
            |r| r.get(0),
        )?)
}

/// Called only inside the successful prompt admission transaction. Invalid
/// prompts and replayed requests therefore never reopen a session.
pub(super) fn reopen_for_prompt(
    tx: &Transaction<'_>,
    root: CommandId,
    ticket: TicketId,
) -> Result<()> {
    if super::project_agents::deleting(tx, root)? || super::input_purges::requested(tx, root)? {
        return Err(StoreError::WorkConflict);
    }
    if tx.execute(
        "DELETE FROM session_closures WHERE root_command_id=$1",
        [root.to_string()],
    )? == 0
    {
        return Ok(());
    }
    wake_presence(tx, root)?;
    let stream: String = tx.query_row(
        "SELECT stream_id FROM commands WHERE id=$1",
        [root.to_string()],
        |r| r.get(0),
    )?;
    let mut owner = super::work::stream(tx, stream.parse().map_err(|_| StoreError::Internal)?)?;
    let status = owner.status;
    super::work::save_stream(tx, &mut owner, status)?;
    event(
        tx,
        "session.reopened",
        root.to_string(),
        &serde_json::json!({
            "root_command_id": root, "ticket_id": ticket, "session_id": agent_session_id(root),
        }),
    )?;
    Ok(())
}
impl Store {
    /// Retire future scheduling of a successfully completed session, never an interrupt.
    pub fn close_session(&self, id: CommandId, body: CloseSession) -> Result<SessionClosure> {
        self.mutate(
            body.request_id,
            &format!("session.close/{id}"),
            &body,
            |tx| Self::close_session_in(tx, id, &body),
        )
    }
    pub(super) fn close_session_in(
        tx: &Transaction<'_>,
        id: CommandId,
        body: &CloseSession,
    ) -> Result<SessionClosure> {
        line(&body.reason, 512)?;
        let command = super::command_storage::load(tx, id)?;
        if command.kind != CommandKind::RunAgent
            || command.state != CommandState::Succeeded
            || command_publication_blocked(&command)
        {
            return Err(StoreError::WorkConflict);
        }
        let mut owner = super::work::stream(tx, command.stream_id)?;
        if owner.revision != body.expected_stream_revision {
            return Err(StoreError::RevisionConflict(owner.revision));
        }
        let busy:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM commands WHERE stream_id=$1 AND state IN ('pending','accepted'))",[owner.id.to_string()],|r|r.get(0))?;
        let latest:String=tx.query_row(
             "SELECT c.id FROM commands c LEFT JOIN command_agents a ON a.command_id=c.id
              LEFT JOIN command_results r ON r.command_id=c.id WHERE c.stream_id=$1 AND c.kind='run_agent'
              AND NOT ((COALESCE(a.role,'')=$2 OR COALESCE(a.direct_merge_prompt,false))
                  AND c.state='succeeded' AND COALESCE(r.publication_confirmed_prefix,false))
              ORDER BY c.rowid DESC NULLS LAST,c.id DESC LIMIT 1",
              params![owner.id.to_string(), APPROVED_PUBLICATION_ROLE], |r|r.get(0))?;
        let archived:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM archive_status WHERE command_id=$1 AND final_scan_complete)",[id.to_string()],|r|r.get(0))?;
        if latest != id.to_string()
            || busy
            || super::validation::awaiting(tx, owner.id)?
            || !archived
            || closed(tx, command.session_root())?
            || super::controls::load(tx, owner.id)?.is_some_and(|c| c.state != PauseState::Released)
        {
            return Err(StoreError::WorkConflict);
        }
        let closure = SessionClosure {
            request_id: body.request_id,
            root_command_id: command.session_root(),
            last_command_id: id,
            session_id: command.session_id(),
            reason: body.reason.clone(),
            closed_unix_ms: super::super::unix_ms(),
        };
        write_closure(tx, &closure, ClosureConflict::Reject)?;
        let status = owner.status;
        super::work::save_stream(tx, &mut owner, status)?;
        event(
            tx,
            "session.closed",
            closure.root_command_id.to_string(),
            &closure,
        )?;
        Ok(closure)
    }
    pub fn session_closure(&self, id: CommandId) -> Result<Option<SessionClosure>> {
        let mut db_lease = self.0.read().map_err(|_| StoreError::Internal)?;
        let db = db_lease
            .read_transaction()
            .map_err(|_| StoreError::Internal)?;
        let root: String = db
            .query_row(
                "SELECT COALESCE(a.continuation_root,c.id) FROM commands c
            LEFT JOIN command_agents a ON a.command_id=c.id WHERE c.id=$1",
                [id.to_string()],
                |row| row.get(0),
            )
            .optional()?
            .ok_or(StoreError::NotFound)?;
        Ok(db
            .query_row(
                &format!("SELECT {CLOSURE_COLUMNS} FROM session_closures WHERE root_command_id=$1"),
                [root],
                closure_row,
            )
            .optional()?)
    }
}
