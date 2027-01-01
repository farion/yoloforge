//! Store snapshot_reads.
use super::*;

#[cfg(test)]
#[path = "../../tests/unit/store/snapshot_reads.rs"]
mod tests;

fn line_count_ids(tickets: &[Ticket]) -> Vec<String> {
    tickets
        .iter()
        .filter(|ticket| {
            ticket.status.permits("accept")
                || matches!(ticket.status, TicketState::Done | TicketState::Accepted)
        })
        .map(|ticket| ticket.id.to_string())
        .collect()
}

pub(super) fn intent_lines(
    tx: &Transaction<'_>,
    tickets: &[Ticket],
) -> Result<std::collections::BTreeMap<TicketId, IntentLineCounts>> {
    let ids = line_count_ids(tickets);
    if ids.is_empty() {
        return Ok(Default::default());
    }
    let mut statement = tx.prepare("SELECT a.scope_id,a.amount::text,r.amount::text
        FROM statistics_totals a JOIN statistics_totals r
        USING (scope_kind,scope_id,section,dimension)
        WHERE a.scope_kind='intent' AND a.scope_id=ANY($1::text[])
        AND a.section='files' AND a.dimension='' AND a.metric='net_added' AND r.metric='net_removed'")?;
    let rows = statement.query_map([ids], |row| {
        Ok((
            row.get::<_, String>(0)?,
            IntentLineCounts {
                added: row.get(1)?,
                removed: row.get(2)?,
            },
        ))
    })?;
    rows.map(|row| {
        let (id, counts) = row?;
        Ok((id.parse().map_err(|_| StoreError::Internal)?, counts))
    })
    .collect()
}

impl Store {
    pub(super) fn snapshot_with_usage(
        &self,
        include_usage: bool,
        paged_intents: bool,
    ) -> Result<DurableSnapshot> {
        let mut timing = DbTiming::new(if include_usage {
            "desktop_snapshot"
        } else {
            "snapshot"
        });
        let mut db = self.0.read().map_err(|_| StoreError::Internal)?;
        timing.acquired();
        let tx = db.read_transaction()?;
        let cursor = tx.query_row(
            "SELECT value FROM factory_event_cursor WHERE singleton",
            [],
            |r| r.get(0),
        )?;
        let projects = relational::query_projects(&tx, "WHERE NOT p.deleted ORDER BY p.rowid", [])?;
        let (tickets, intent_archive_context, intent_archive) = if paged_intents {
            let (tickets, context, summary) = snapshots::paged_intent_tickets(&tx)?;
            (tickets, context, Some(summary))
        } else if include_usage {
            (relational::select_tickets_without_blobs(
                &tx,
                "SELECT t.id FROM tickets t WHERE NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id) ORDER BY t.rowid NULLS FIRST",
                [],
            )?, Vec::new(), None)
        } else {
            (relational::select_tickets(
                &tx,
                "SELECT t.id FROM tickets t WHERE NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id) ORDER BY t.rowid NULLS FIRST",
                [],
            )?, Vec::new(), None)
        };
        let intent_problems = desktop::intent_problems(&tx)?;
        let draft_resets = workflow_storage::query_draft_resets(
            &tx,
            "SELECT request_id,ticket_id,command_id,root_id,stream_id,ownership_epoch::text AS ownership_epoch,completed<>0 AS is_completed
             FROM draft_resets WHERE completed=0 ORDER BY rowid NULLS FIRST",
            [],
        )?.into_iter().map(|(d, _)| d).collect();
        let mut editable_tasks = std::collections::BTreeMap::new();
        for ticket in &tickets {
            if tasks::editable(&tx, ticket)? {
                editable_tasks.insert(ticket.id, ticket.revision);
            }
        }
        let streams = relational::query_streams(&tx, "ORDER BY s.rowid,s.id", [])?;
        let commands: Vec<RunnerCommand> = if include_usage {
            command_storage::list_select(
                &tx,
                "SELECT id FROM commands ORDER BY rowid NULLS FIRST",
                [],
            )?
        } else {
            command_storage::select(
                &tx,
                "SELECT id FROM commands ORDER BY rowid NULLS FIRST",
                [],
            )?
        };
        let questions = structured_storage::query_questions(
            &tx,
            &format!(
                "SELECT {} FROM questions q ORDER BY q.rowid NULLS FIRST",
                structured_storage::QUESTION_HEADER_COLS
            ),
            [],
        )?;
        let controls = controls::query(&tx, "ORDER BY rowid NULLS FIRST", [])?;
        let scheduler_policies = scheduler_policy::query(&tx, "ORDER BY p.rowid NULLS FIRST", [])?;
        let token_budgets = token_budgets::query(&tx, "ORDER BY rowid NULLS FIRST", [])?;
        let session_closures = tx
            .prepare(&format!(
                "SELECT {} FROM session_closures ORDER BY rowid NULLS FIRST",
                sessions::CLOSURE_COLUMNS
            ))?
            .query_map([], sessions::closure_row)?
            .collect::<pg::Result<Vec<_>>>()?;
        let session_models = session_options::models(&tx, None)?;
        let session_reasoning = session_options::reasonings(&tx, None)?;
        let compactions = compaction::query(&tx, "ORDER BY rowid NULLS FIRST", [])?;
        let runtime_terminations =
            termination_storage::query(&tx, "ORDER BY t.rowid NULLS FIRST", [])?;
        let session_titles = {
            let mut stmt=tx.prepare("SELECT e.session_id,e.session_title FROM excerpts e JOIN commands c ON c.id=e.command_id WHERE e.session_title IS NOT NULL ORDER BY c.created_ms NULLS FIRST,e.captured_ms NULLS FIRST")?;
            let rows = stmt.query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })?;
            let mut titles = std::collections::BTreeMap::new();
            for row in rows {
                let (id, title) = row?;
                if !title.trim().is_empty() {
                    titles.insert(id, title);
                }
            }
            titles.extend(directs::session_titles(&tx, None)?);
            titles
        };
        let session_activity_unix_ms = {
            let mut statement=tx.prepare(
                "SELECT c.id,MAX(e.created_unix_ms) FROM commands c JOIN events e ON e.aggregate_id=c.id AND e.kind IN ('command.created','command.updated') GROUP BY c.id
                 UNION ALL
                 SELECT q.command_id,MAX(e.created_unix_ms) FROM questions q JOIN events e ON e.aggregate_id=q.id AND e.kind IN ('question.created','question.updated') GROUP BY q.command_id")?;
            let rows = statement.query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, u64>(1)?))
            })?;
            let mut by_command = std::collections::BTreeMap::<String, u64>::new();
            for row in rows {
                let (id, time) = row?;
                by_command
                    .entry(id)
                    .and_modify(|value| *value = (*value).max(time))
                    .or_insert(time);
            }
            let mut activity = std::collections::BTreeMap::<String, u64>::new();
            for command in commands.iter().filter(|c| c.kind == CommandKind::RunAgent) {
                let time = by_command
                    .get(&command.id.to_string())
                    .copied()
                    .unwrap_or(command.created_unix_ms)
                    .max(command.created_unix_ms);
                activity
                    .entry(command.session_id())
                    .and_modify(|value| *value = (*value).max(time))
                    .or_insert(time);
            }
            activity
        };
        let command_failed_unix_ms = {
            let mut stmt = tx.prepare(
                "SELECT c.id,MIN(e.created_unix_ms) FROM commands c
                 JOIN events e ON e.aggregate_id=c.id AND e.kind='command.updated'
                  WHERE c.state='failed' AND e.entity_state='failed'
                 GROUP BY c.id",
            )?;
            let rows = stmt.query_map([], |row| Ok((row.get::<_, String>(0)?, row.get(1)?)))?;
            let mut failed = std::collections::BTreeMap::new();
            for row in rows {
                let (id, time) = row?;
                failed.insert(id.parse().map_err(|_| StoreError::Internal)?, time);
            }
            failed
        };
        let intent_line_counts = if include_usage {
            intent_lines(&tx, &tickets)?
        } else {
            Default::default()
        };
        let token_totals = if include_usage {
            self.cached_token_totals()?
        } else {
            ObservedTokenTotals::default()
        };
        let intent_session_activity = if include_usage {
            let current = paged_intents.then(|| tickets.iter().map(|t| t.id).collect::<Vec<_>>());
            excerpts::intent_activity(&tx, current.as_deref())?
        } else {
            Default::default()
        };
        let directs = directs::list(&tx, None)?;
        let intent_routing_commands = {
            let mut stmt = tx.prepare(
                "SELECT r.ticket_id,r.command_id
                FROM task_routing r JOIN tickets t ON t.id=r.ticket_id
                WHERE NOT r.resolved
                AND r.input NOT LIKE 'title-only:%'
                AND t.status IN ('backlog','ready')
                AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id)",
            )?;
            let rows =
                stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
            rows.map(|row| {
                let (ticket, command) = row?;
                Ok((
                    ticket.parse().map_err(|_| StoreError::Internal)?,
                    command.parse().map_err(|_| StoreError::Internal)?,
                ))
            })
            .collect::<Result<_>>()?
        };
        let manual_sessions = manual_sessions::list(&tx)?;
        let prompt_deliveries = session_prompt_queue::delivery_states(&tx, None)?;
        let deferred_manual_turns = manual_sessions::deferred_turns(&tx)?;
        let release_failures = releases::failure_notices(&tx)?;
        let project_sync = project_sync::states(&tx)?;
        let runner_names = runner_identities::names(&tx)?;
        tx.commit()?;
        Ok(DurableSnapshot {
            execution_workspaces: Default::default(),
            runner_names,
            intent_archive,
            intent_archive_context,
            project_sync,
            release_failures,
            intent_routing_commands,
            intent_integration_activity: Default::default(),
            manual_sessions,
            prompt_deliveries,
            deferred_manual_turns,
            draft_resets,
            intent_problems,
            directs,
            token_totals,
            intent_line_counts,
            session_activity_unix_ms,
            command_failed_unix_ms,
            editable_tasks,
            session_titles,
            intent_session_activity,
            session_closures,
            session_models,
            session_reasoning,
            compactions,
            runtime_terminations,
            token_budgets,
            scheduler_policies,
            projects,
            tickets,
            cursor,
            streams,
            commands,
            questions,
            controls,
        })
    }
}
