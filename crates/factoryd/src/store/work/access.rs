use super::*;
use std::borrow::Cow;

/// Authorization metadata, not a partially populated execution payload.
pub(in crate::store) struct CommandAccess {
    pub stream_id: StreamId,
    pub root: CommandId,
    pub kind: CommandKind,
    pub state: CommandState,
}

impl CommandAccess {
    pub fn session_root(&self) -> CommandId {
        self.root
    }
    pub fn session_id(&self) -> String {
        agent_session_id(self.root)
    }
}

fn ownership_matches(
    command_runner: RunnerId,
    command_epoch: u64,
    owner_runner: Option<RunnerId>,
    owner_epoch: Option<u64>,
    runner: RunnerId,
    epoch: u64,
    current: bool,
) -> bool {
    command_runner == runner
        && command_epoch == epoch
        && (!current || owner_runner == Some(runner) && owner_epoch == Some(epoch))
}

pub(in crate::store) fn command_access(
    db: &Connection,
    id: CommandId,
    runner: RunnerId,
    epoch: u64,
    current: bool,
) -> Result<CommandAccess> {
    authorized(db, id, runner, epoch, Scope::Command { current }).map(|(access, _)| access)
}

pub(in crate::store) enum Inventory {
    Navigation,
    Questions,
    Deleting,
    Control,
    Termination,
    Interrupt,
    Selection,
}

// Empty inventories are common on reconnect. Check membership in the same
// statement as ownership and purge fences; no writer or extra snapshot needed.
pub(in crate::store) fn inventory_access(
    db: &Connection,
    id: CommandId,
    runner: RunnerId,
    epoch: u64,
    inventory: Inventory,
) -> Result<(CommandAccess, bool)> {
    authorized(db, id, runner, epoch, Scope::Inventory(inventory))
}

const ROOT: &str = "COALESCE(a.continuation_root,c.id)";

enum Scope {
    Command { current: bool },
    Inventory(Inventory),
}

fn probe_sql(inventory: Inventory) -> Cow<'static, str> {
    let family = || {
        format!(
            "SELECT {ROOT} UNION ALL SELECT child.command_id FROM command_agents child
             WHERE child.continuation_root={ROOT}"
        )
    };
    match inventory {
        Inventory::Interrupt => Cow::Borrowed(
            "EXISTS(SELECT 1 FROM session_interrupts i WHERE i.command_id=c.id AND NOT i.settled)",
        ),
        Inventory::Selection => Cow::Owned(format!(
            "EXISTS(SELECT 1 FROM session_selection_delivery d
             WHERE d.root_id={ROOT} COLLATE \"default\" AND d.command_id=c.id AND NOT d.settled)"
        )),
        Inventory::Control => Cow::Borrowed(
            "EXISTS(SELECT 1 FROM controls ctrl WHERE ctrl.stream_id=c.stream_id)",
        ),
        Inventory::Termination => Cow::Borrowed(
            "EXISTS(SELECT 1 FROM runtime_terminations t WHERE t.command_id=c.id)",
        ),
        Inventory::Navigation => Cow::Owned(format!(
            "EXISTS(SELECT 1 FROM archive_subagents x WHERE x.command_id IN ({}))
             OR EXISTS(SELECT 1 FROM native_shells n WHERE n.root_command_id={ROOT} COLLATE \"default\"
                 AND (n.status='running' OR n.output_cursor<n.output_size))",
            family()
        )),
        Inventory::Questions => Cow::Owned(format!(
            "EXISTS(SELECT 1 FROM questions q WHERE q.command_id IN ({}))",
            family()
        )),
        Inventory::Deleting => Cow::Owned(format!(
            "EXISTS(SELECT 1 FROM project_agent_session_deletions d
             WHERE d.root_id={ROOT} COLLATE \"default\")"
        )),
    }
}

struct AccessRow {
    access: CommandAccess,
    command_runner: RunnerId,
    command_epoch: u64,
    owner_runner: Option<RunnerId>,
    owner_epoch: Option<u64>,
    purging: bool,
    present: bool,
}

impl AccessRow {
    fn decode(row: &pg::Row) -> pg::Result<Self> {
        Ok(Self {
            access: CommandAccess {
                stream_id: row
                    .get::<_, String>(0)?
                    .parse()
                    .map_err(|_| pg::Error::Conversion)?,
                root: row
                    .get::<_, String>(1)?
                    .parse()
                    .map_err(|_| pg::Error::Conversion)?,
                kind: super::super::command_storage::read_kind(&row.get::<_, String>(2)?)?,
                state: super::super::command_storage::read_state(&row.get::<_, String>(3)?)?,
            },
            command_runner: row
                .get::<_, String>(4)?
                .parse()
                .map_err(|_| pg::Error::Conversion)?,
            command_epoch: row
                .get::<_, String>(5)?
                .parse()
                .map_err(|_| pg::Error::Conversion)?,
            owner_runner: row
                .get::<_, Option<String>>(6)?
                .map(|s| s.parse().map_err(|_| pg::Error::Conversion))
                .transpose()?,
            owner_epoch: row
                .get::<_, Option<String>>(7)?
                .map(|s| s.parse().map_err(|_| pg::Error::Conversion))
                .transpose()?,
            purging: row.get(8)?,
            present: row.get(9)?,
        })
    }
}

trait AccessQueries {
    fn workflow(&self) -> bool;
    fn lock_members(&self, sql: &str, id: CommandId) -> Result<()>;
    fn lock_command(&self, sql: &str, id: CommandId) -> Result<Option<()>>;
    fn metadata(&self, sql: &str, id: CommandId) -> Result<Option<AccessRow>>;
}

impl AccessQueries for Connection<'_> {
    fn workflow(&self) -> bool {
        self.workflow
    }

    fn lock_members(&self, sql: &str, id: CommandId) -> Result<()> {
        self.prepare(sql)?
            .query_map([id.to_string()], |_| Ok(()))?
            .collect::<pg::Result<()>>()?;
        Ok(())
    }

    fn lock_command(&self, sql: &str, id: CommandId) -> Result<Option<()>> {
        Ok(self
            .query_row(sql, [id.to_string()], |_| Ok(()))
            .optional()?)
    }

    fn metadata(&self, sql: &str, id: CommandId) -> Result<Option<AccessRow>> {
        Ok(self
            .query_row(sql, [id.to_string()], AccessRow::decode)
            .optional()?)
    }
}

fn authorized(
    db: &impl AccessQueries,
    id: CommandId,
    runner: RunnerId,
    epoch: u64,
    scope: Scope,
) -> Result<(CommandAccess, bool)> {
    if db.workflow() {
        // The scheduler already owns tickets when it takes the stream lock.
        // Command events can transition those same tickets during admission.
        db.lock_members(
            "SELECT t.id FROM commands c
            JOIN stream_memberships m ON m.stream_id=c.stream_id
            JOIN tickets t ON t.id=m.ticket_id
            WHERE c.id=$1 ORDER BY t.id FOR NO KEY UPDATE OF t",
            id,
        )?;
        db.lock_command(
            "SELECT c.id FROM commands c JOIN streams s ON s.id=c.stream_id
            WHERE c.id=$1 FOR NO KEY UPDATE OF s,c",
            id,
        )?
        .ok_or(StoreError::NotFound)?;
    }
    let (current, probe) = match scope {
        Scope::Command { current } => (current, Cow::Borrowed("false")),
        Scope::Inventory(inventory) => (true, probe_sql(inventory)),
    };
    let purging = super::super::input_purges::requested_sql(ROOT);
    let row = db.metadata(
        &format!("SELECT c.stream_id,{ROOT},c.kind,c.state,
            c.runner_id,c.ownership_epoch::text,s.runner_id,s.ownership_epoch::text,{purging},({probe})
         FROM commands c LEFT JOIN command_agents a ON a.command_id=c.id
         LEFT JOIN streams s ON s.id=c.stream_id WHERE c.id=$1"), id,
    )?.ok_or(StoreError::NotFound)?;
    if row.purging {
        return Err(StoreError::SessionPurging);
    }
    if !ownership_matches(
        row.command_runner,
        row.command_epoch,
        row.owner_runner,
        row.owner_epoch,
        runner,
        epoch,
        current,
    ) {
        return Err(StoreError::WorkOwnership(
            "Command or stream ownership changed; wait for the current runner assignment and epoch",
        ));
    }
    Ok((row.access, row.present))
}

#[cfg(test)]
#[path = "../../../tests/unit/store/work/access_tests.rs"]
mod tests;
