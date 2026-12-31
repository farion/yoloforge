use super::*;
use factory_protocol::subagents::*;

pub(super) const LATEST_SUBAGENTS: &str =
    "WITH latest AS (SELECT DISTINCT ON (s.session_id) s.* FROM archive_subagents s
    JOIN commands c ON c.id=s.command_id WHERE s.command_id=ANY($1::text[])
    ORDER BY s.session_id,s.observed_ms DESC,c.created_ms DESC,c.id DESC)";
pub(super) fn subagent_row(r: &pg::Row) -> pg::Result<Subagent> {
    Ok(Subagent {
        session_id: r.get(0)?,
        parent_session_id: r.get(1)?,
        title: r.get(2)?,
        complete: r.get(3)?,
        status: r.get(4)?,
        started_unix_ms: r.get(5)?,
        ended_unix_ms: r.get(6)?,
    })
}

pub(super) fn family_sources(
    tx: &Transaction<'_>,
    id: CommandId,
) -> Result<(CommandId, Vec<String>)> {
    let root: Option<String> = tx
        .query_row(
            "SELECT continuation_root FROM command_agents WHERE command_id=$1",
            [id.to_string()],
            |r| r.get(0),
        )
        .optional()?
        .flatten();
    let root = root
        .map(|root| root.parse().map_err(|_| StoreError::Internal))
        .transpose()?
        .unwrap_or(id);
    Ok((root, sources_for_root(tx, root)?))
}

pub(super) fn sources_for_root(tx: &Transaction<'_>, root: CommandId) -> Result<Vec<String>> {
    let mut stmt = tx.prepare(
        "SELECT c.id FROM (
        SELECT $1::text AS id UNION SELECT command_id FROM command_agents WHERE continuation_root=$1
        ) family JOIN commands c ON c.id=family.id ORDER BY c.created_ms,c.id",
    )?;
    let sources = stmt
        .query_map([root.to_string()], |r| r.get(0))?
        .collect::<pg::Result<Vec<String>>>()?;
    Ok(sources)
}

impl Store {
    pub fn navigation_inventory(
        &self,
        runner: RunnerId,
        body: NavigationInventory,
    ) -> Result<std::collections::BTreeMap<CommandId, NavigationPresence>> {
        if body.commands.len() > 1024 {
            return Err(StoreError::Invalid(
                "Navigation inventory exceeds 1024 commands",
            ));
        }
        let db = self.0.read().map_err(|_| StoreError::Internal)?;
        let (ids, epochs): (Vec<_>, Vec<_>) = body
            .commands
            .iter()
            .map(|(id, epoch)| (id.to_string(), epoch.to_string()))
            .unzip();
        let purge = super::input_purges::requested_sql("chosen.root");
        let sql=format!("WITH chosen AS MATERIALIZED (
            SELECT c.id,COALESCE(a.continuation_root,c.id) AS root
            FROM unnest($1::text[],$2::text[]) requested(id,epoch)
            JOIN commands c ON c.id=requested.id JOIN streams s ON s.id=c.stream_id
            JOIN command_agents a ON a.command_id=c.id
            WHERE c.runner_id=$3 AND s.runner_id=c.runner_id AND c.kind='run_agent'
              AND c.ownership_epoch::text=requested.epoch AND s.ownership_epoch=c.ownership_epoch
        ), authorized AS MATERIALIZED (
            SELECT id,root FROM chosen WHERE NOT {purge}
        ), family AS (
            SELECT id,root,root AS member FROM authorized UNION ALL
            SELECT authorized.id,authorized.root,a.command_id FROM authorized JOIN command_agents a ON a.continuation_root=authorized.root
        ), flags AS (
            SELECT f.id,f.root,bool_or(EXISTS(SELECT 1 FROM archive_subagents x WHERE x.command_id=f.member)) AS navigation,
                bool_or(EXISTS(SELECT 1 FROM questions q WHERE q.command_id=f.member
                    AND q.state IN ('pending','answer_queued','unknown','rejected'))) AS questions
            FROM family f GROUP BY f.id,f.root
        ) SELECT flags.id,flags.navigation OR EXISTS(SELECT 1 FROM native_shells n
            WHERE n.root_command_id=flags.root COLLATE \"default\" AND (n.status='running' OR n.output_cursor<n.output_size)),
            flags.questions, (SELECT json_object_agg(n.id,json_build_array(n.started_ms,n.status,n.ended_ms,n.output_cursor))::text
                FROM native_shells n WHERE n.root_command_id=flags.root COLLATE \"default\"
                AND n.status IN ('exited','timeout','killed') AND n.output_cursor=n.output_size)
            FROM flags");
        let mut stmt = db.prepare(&sql)?;
        let rows = stmt.query_map(params![ids, epochs, runner.to_string()], |r| {
            Ok((
                r.get::<_, String>(0)?
                    .parse()
                    .map_err(|_| pg::Error::Conversion)?,
                NavigationPresence {
                    navigation: r.get(1)?,
                    questions: r.get(2)?,
                    completed_shells: r
                        .get::<_, Option<String>>(3)?
                        .map(|s| serde_json::from_str(&s))
                        .transpose()
                        .map_err(|_| pg::Error::Conversion)?
                        .unwrap_or_default(),
                },
            ))
        })?;
        Ok(rows.collect::<pg::Result<_>>()?)
    }

    pub fn navigation_cache(
        &self,
        runner: RunnerId,
        id: CommandId,
        epoch: u64,
    ) -> Result<SubagentPage> {
        let mut db = self.0.read().map_err(|_| StoreError::Internal)?;
        let (command, present) = super::work::inventory_access(
            &db,
            id,
            runner,
            epoch,
            super::work::Inventory::Navigation,
        )?;
        if !present {
            return Ok(SubagentPage {
                main_session_id: command.session_id(),
                count: 0,
                working: 0,
                entries: vec![],
                next_after: None,
                shells: vec![],
            });
        }
        // A nonempty read spans multiple statements. Reauthorize in its own snapshot.
        let tx = db.read_transaction()?;
        let root = super::work::command_access(&tx, id, runner, epoch, true)?.session_root();
        let sources=tx.prepare("SELECT $1::text UNION SELECT command_id FROM command_agents WHERE continuation_root=$1")?
            .query_map([root.to_string()],|r|r.get(0))?.collect::<pg::Result<Vec<String>>>()?;
        let mut stmt = tx.prepare(&format!(
            "{LATEST_SUBAGENTS} SELECT session_id,parent_session_id,title,complete,
            native_status,started_ms,ended_ms FROM latest ORDER BY session_id"
        ))?;
        let entries = stmt
            .query_map(params![sources], subagent_row)?
            .collect::<pg::Result<Vec<_>>>()?;
        let mut stmt=tx.prepare("SELECT id,session_id,command,status,''::bytea AS output,started_ms,ended_ms,directory,output_cursor,output_size,observed_ms,revision
            FROM native_shells WHERE root_command_id=$1 AND (status='running' OR output_cursor<output_size) ORDER BY id")?;
        let shells = stmt
            .query_map([root.to_string()], shell_row)?
            .collect::<pg::Result<Vec<_>>>()?;
        Ok(SubagentPage {
            main_session_id: agent_session_id(root),
            count: entries.len() as u64,
            working: entries
                .iter()
                .filter(|s| s.status.as_deref() == Some("working"))
                .count() as u64,
            entries,
            next_after: None,
            shells,
        })
    }

    pub fn report_navigation(
        &self,
        runner: RunnerId,
        id: CommandId,
        body: NavigationReport,
    ) -> Result<bool> {
        validate(&body)?;
        if body.sessions.is_empty() && body.shells.is_empty() {
            let db = self.0.read().map_err(|_| StoreError::Internal)?;
            let (command, deleting) = super::work::inventory_access(
                &db,
                id,
                runner,
                body.ownership_epoch,
                super::work::Inventory::Deleting,
            )?;
            if command.kind != CommandKind::RunAgent || deleting {
                return Err(StoreError::WorkConflict);
            }
            return Ok(true);
        }
        let mut db = self.0.get().map_err(|_| StoreError::Internal)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let command = super::work::command_access(&tx, id, runner, body.ownership_epoch, true)?;
        if command.kind != CommandKind::RunAgent
            || super::project_agents::deleting(&tx, command.session_root())?
        {
            return Err(StoreError::WorkConflict);
        }
        let (root, parents) = navigation_scope(command.session_root(), &body.sessions)?;
        let mut changed = false;
        for child in &body.sessions {
            changed|=tx.execute("INSERT INTO archive_subagents(command_id,session_id,parent_session_id,title,
                native_status,started_ms,ended_ms,observed_ms) VALUES($1,$2,$3,$4,$5,$6,$7,$8)
                ON CONFLICT(command_id,session_id) DO UPDATE SET title=EXCLUDED.title,native_status=EXCLUDED.native_status,
                    started_ms=EXCLUDED.started_ms,ended_ms=EXCLUDED.ended_ms,observed_ms=EXCLUDED.observed_ms
                WHERE archive_subagents.observed_ms<=EXCLUDED.observed_ms AND
                  (archive_subagents.title,archive_subagents.native_status,archive_subagents.started_ms,archive_subagents.ended_ms)
                    IS DISTINCT FROM (EXCLUDED.title,EXCLUDED.native_status,EXCLUDED.started_ms,EXCLUDED.ended_ms)",
                params![root,child.session_id,child.parent_session_id,child.title,child.status,
                    child.started_unix_ms,child.ended_unix_ms,body.observed_unix_ms])?>0;
            tx.execute("UPDATE archive_subagents SET observed_ms=$3 WHERE command_id=$1 AND session_id=$2 AND observed_ms<$3",
                params![root,child.session_id,body.observed_unix_ms])?;
        }
        for shell in &body.shells {
            if !parents.contains(&shell.session_id) {
                // A finished child may already have been deleted natively. Its
                // durable membership still authorizes the final process receipt.
                let known:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM archive_subagents s
                    JOIN commands c ON c.id=s.command_id LEFT JOIN command_agents a ON a.command_id=c.id
                    WHERE (c.id=$1 OR a.continuation_root=$1) AND s.session_id=$2)",
                    params![root,shell.session_id],|r|r.get(0))?;
                if !known {
                    return Err(StoreError::Invalid("Foreign native shell"));
                }
            }
            let prior:Option<(u64,String,String,String,u64,u64)>=tx.query_row(
                "SELECT output_cursor,session_id,command,directory,started_ms,observed_ms FROM native_shells
                 WHERE root_command_id=$1 AND id=$2 FOR UPDATE",params![root,shell.id],
                |r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?,r.get(5)?))).optional()?;
            if let Some((_, session, command, directory, started, observed)) = &prior {
                if *observed > body.observed_unix_ms {
                    continue;
                }
                if session != &shell.session_id
                    || command != &shell.command
                    || directory != &shell.directory
                    || *started != shell.started_unix_ms
                {
                    return Err(StoreError::Invalid("Native shell identity changed"));
                }
            }
            let (delta, cursor) = shell_delta(prior.as_ref().map(|p| p.0), shell)?;
            changed|=tx.execute("INSERT INTO native_shells(root_command_id,id,session_id,command,status,output,
                started_ms,ended_ms,observed_ms,directory,output_cursor,output_size) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12)
                ON CONFLICT(root_command_id,id) DO UPDATE SET status=EXCLUDED.status,
                    output=CASE WHEN native_shells.output_cursor=$13 THEN native_shells.output||EXCLUDED.output ELSE native_shells.output END,
                    ended_ms=EXCLUDED.ended_ms,observed_ms=EXCLUDED.observed_ms,
                    output_cursor=GREATEST(native_shells.output_cursor,EXCLUDED.output_cursor),
                    output_size=GREATEST(native_shells.output_cursor,EXCLUDED.output_size),revision=native_shells.revision+1
                WHERE native_shells.observed_ms<=EXCLUDED.observed_ms AND
                    (native_shells.output_cursor=$13 OR EXCLUDED.output_cursor<=native_shells.output_cursor) AND
                    ((native_shells.status,native_shells.ended_ms,native_shells.output_cursor,native_shells.output_size)
                        IS DISTINCT FROM (EXCLUDED.status,EXCLUDED.ended_ms,EXCLUDED.output_cursor,EXCLUDED.output_size)
                        OR (native_shells.output_cursor=$13 AND EXCLUDED.output<>''::bytea))",
                params![root,shell.id,shell.session_id,shell.command,shell.status,delta.as_bytes(),
                    shell.started_unix_ms,shell.ended_unix_ms,body.observed_unix_ms,shell.directory,cursor,shell.output_size,shell.output_start])?>0;
            tx.execute("UPDATE native_shells SET observed_ms=$3 WHERE root_command_id=$1 AND id=$2 AND observed_ms<$3",
                params![root,shell.id,body.observed_unix_ms])?;
        }
        // Navigation belongs to the whole session, not the reporting turn.
        // Chat snapshots need not contain that continuation's command header.
        if changed {
            event(&tx, "archive.subagents", root, &Revision(1))?;
        }
        tx.commit()?;
        Ok(true)
    }

    pub fn native_shell(&self, id: CommandId, shell: &str) -> Result<NativeShell> {
        let mut db = self.0.read().map_err(|_| StoreError::Internal)?;
        let tx = db.read_transaction()?;
        let (root, _) = family_sources(&tx, id)?;
        tx.query_row("SELECT id,session_id,command,status,output,started_ms,ended_ms,directory,output_cursor,output_size,observed_ms,revision FROM native_shells
            WHERE root_command_id=$1 AND id=$2",params![root.to_string(),shell],shell_row)
            .optional()?.ok_or(StoreError::NotFound)
    }
}

pub(super) fn shell_row(r: &pg::Row) -> pg::Result<NativeShell> {
    Ok(NativeShell {
        id: r.get(0)?,
        session_id: r.get(1)?,
        command: r.get(2)?,
        status: r.get(3)?,
        output: String::from_utf8(r.get(4)?).map_err(|_| pg::Error::Conversion)?,
        started_unix_ms: r.get(5)?,
        ended_unix_ms: r.get(6)?,
        directory: r.get(7)?,
        output_cursor: r.get(8)?,
        output_start: 0,
        output_size: r.get(9)?,
        observed_unix_ms: r.get(10)?,
        revision: r.get(11)?,
    })
}

fn shell_delta(prior: Option<u64>, shell: &NativeShell) -> Result<(&str, u64)> {
    let prior = prior.unwrap_or(0);
    if shell.output_start == prior {
        return Ok((&shell.output, shell.output_cursor));
    }
    if shell.output_cursor <= prior {
        return Ok(("", prior));
    }
    Err(StoreError::WorkConflict)
}

fn validate(body: &NavigationReport) -> Result<()> {
    if body.observed_unix_ms > i64::MAX as u64
        || body.sessions.len() > 4096
        || body.shells.len() > 4096
        || serde_json::to_vec(body)?.len() > 8 * 1024 * 1024
    {
        return Err(StoreError::Invalid("Native navigation report too large"));
    }
    for child in &body.sessions {
        if !super::archive::valid_child_session_id(&child.session_id)
            || !super::archive::valid_child_session_id(&child.parent_session_id)
            || child.title.len() > 2048
            || !matches!(
                child.status.as_deref(),
                Some(
                    "working"
                        | "needs_input"
                        | "idle"
                        | "succeeded"
                        | "failed"
                        | "interrupted"
                        | "removed"
                )
            )
            || child
                .started_unix_ms
                .into_iter()
                .chain(child.ended_unix_ms)
                .any(|time| time > i64::MAX as u64)
            || child
                .started_unix_ms
                .zip(child.ended_unix_ms)
                .is_some_and(|(start, end)| end < start)
            || child.ended_unix_ms.is_some()
                && matches!(
                    child.status.as_deref(),
                    Some("working" | "needs_input" | "idle")
                )
        {
            return Err(StoreError::Invalid("Invalid native session state"));
        }
    }
    for shell in &body.shells {
        if shell.id.is_empty()
            || shell.id.len() > 200
            || !shell
                .id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_')
            || !matches!(
                shell.status.as_str(),
                "running" | "exited" | "timeout" | "killed" | "removed"
            )
            || shell.started_unix_ms > i64::MAX as u64
            || shell
                .ended_unix_ms
                .is_some_and(|time| time > i64::MAX as u64 || time < shell.started_unix_ms)
            || shell.output_cursor > i64::MAX as u64
            || shell.output_start > shell.output_cursor
            || shell.output_cursor > shell.output_size
            || shell.output_size > i64::MAX as u64
            || shell.output.len() > 512 * 1024
            || shell.status == "running" && shell.ended_unix_ms.is_some()
        {
            return Err(StoreError::Invalid("Invalid native shell state"));
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "../../tests/unit/store/session_navigation.rs"]
mod tests;

fn navigation_scope(
    command: CommandId,
    sessions: &[Subagent],
) -> Result<(String, std::collections::BTreeSet<String>)> {
    let root = command.to_string();
    let mut parents = std::collections::BTreeSet::from([agent_session_id(command)]);
    for child in sessions {
        if !parents.contains(&child.parent_session_id) || !parents.insert(child.session_id.clone())
        {
            return Err(StoreError::Invalid("Invalid native session tree"));
        }
    }
    Ok((root, parents))
}
