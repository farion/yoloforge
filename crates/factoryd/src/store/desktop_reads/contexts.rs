use super::*;
use std::collections::BTreeMap;

pub(super) fn session_metadata(
    tx: &Transaction<'_>,
    roots: Vec<String>,
    snapshot: &mut DurableSnapshot,
) -> Result<()> {
    // One row per distinct requested root. All three joins use unique keys;
    // a missing override never suppresses a hold or a closure.
    let mut statement = tx.prepare(&format!(
        "SELECT {},r.id,m.access_id,m.model_id,h.held=1
        FROM unnest($1::text[]) r(id)
        LEFT JOIN session_closures c ON c.root_command_id=r.id
        LEFT JOIN session_model_overrides m ON m.root_id=r.id
        LEFT JOIN manual_sessions h ON h.root_id=r.id
        ORDER BY r.id",
        super::super::sessions::CLOSURE_COLUMNS
    ))?;
    for row in statement.query_map([roots], |row| {
        let closure = row
            .get::<_, Option<String>>(0)?
            .map(|_| super::super::sessions::closure_row(row))
            .transpose()?;
        let root = relational::parsed::<CommandId>(row, 6)?;
        let model = catalog_storage::read_selection(row, 7, 8)?;
        Ok((
            root,
            closure,
            model,
            row.get::<_, Option<bool>>(9)?.unwrap_or(false),
        ))
    })? {
        let (root, closure, model, held) = row?;
        if let Some(closure) = closure {
            snapshot.session_closures.push(closure);
        }
        if let Some(model) = model {
            snapshot.session_models.insert(root, model);
        }
        if held {
            snapshot.manual_sessions.push(root);
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "../../../tests/unit/store/desktop_reads/snapshot_tests.rs"]
mod snapshot_tests;

#[derive(serde::Serialize)]
struct ContextHead {
    ticket: IntentRow,
    integration: Option<IntentIntegration>,
    integration_pending: bool,
    runner_offline: bool,
}

impl ContextHead {
    fn snapshot_key(&self, snapshot: &str) -> Result<[u8; 32]> {
        use sha2::{Digest, Sha256};
        let mut digest = Sha256::new();
        serde_json::to_writer(&mut digest, &(snapshot, self))?;
        Ok(digest.finalize().into())
    }
}

pub(super) fn execution_workspaces(
    tx: &Transaction<'_>,
    commands: &[RunnerCommand],
) -> Result<BTreeMap<CommandId, String>> {
    let ids = command_ids(commands);
    // Native runners have no container binding. Reuse the actual directory
    // reported by workspace preparation for the same Runner, stream and epoch.
    // Never derive an execution path from a Runner root or a personal checkout.
    let mut statement = tx.prepare(
        "SELECT c.id,b.workspace,e.workspace_path,n.directory
        FROM commands c LEFT JOIN runtime_bindings b ON b.command_id=c.id
        LEFT JOIN factory_merger_executions e ON e.command_id=c.id
        LEFT JOIN LATERAL (
            SELECT result.workspace_path AS directory
            FROM commands prepared JOIN command_results result ON result.command_id=prepared.id
            WHERE prepared.stream_id=c.stream_id AND prepared.runner_id=c.runner_id
                AND prepared.ownership_epoch=c.ownership_epoch AND prepared.rowid<=c.rowid
                AND prepared.kind='prepare_workspace' AND prepared.state='succeeded'
                AND result.kind='workspace'
                AND COALESCE(NULLIF(b.workspace,''),NULLIF(e.workspace_path,'')) IS NULL
            ORDER BY prepared.rowid DESC LIMIT 1
        ) n ON true
        WHERE c.id=ANY($1::text[])",
    )?;
    Ok(statement
        .query_map([ids], |row| {
            let id = relational::parsed(row, 0)?;
            Ok(execution_workspace(row.get(1)?, row.get(2)?, row.get(3)?).map(|path| (id, path)))
        })?
        .collect::<pg::Result<Vec<_>>>()?
        .into_iter()
        .flatten()
        .collect())
}

fn execution_workspace(
    binding: Option<String>,
    merger: Option<String>,
    native: Option<String>,
) -> Option<String> {
    [binding, merger, native]
        .into_iter()
        .flatten()
        .find(|path| !path.is_empty())
}

impl Store {
    pub fn session_context(&self, root: CommandId, before: Option<u64>) -> Result<SessionContext> {
        if before.is_some_and(|id| id > i64::MAX as u64) {
            return Err(StoreError::Invalid("Invalid session cursor"));
        }
        let mut db = self.0.read().map_err(|_| StoreError::Internal)?;
        let tx = db.read_transaction()?;
        let mut statement=tx.prepare("SELECT c.rowid,c.id FROM commands c
            JOIN streams s ON s.id=c.stream_id JOIN active_projects p ON p.id=s.project_id
            WHERE c.id IN (SELECT root.id FROM commands root LEFT JOIN command_agents a ON a.command_id=root.id
                WHERE root.id=$1 AND (a.continuation_root IS NULL OR a.continuation_root=$1)
                UNION SELECT command_id FROM command_agents WHERE continuation_root=$1)
            AND c.rowid<$2 ORDER BY c.rowid DESC LIMIT 26")?;
        let rows = statement
            .query_map(
                params![root.to_string(), before.unwrap_or(i64::MAX as u64)],
                |row| Ok((row.get::<_, u64>(0)?, row.get::<_, String>(1)?)),
            )?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        let (selected, next_before) = ContextSelection::Session.select(rows)?;
        let commands = super::super::command_storage::list_for_ids(&tx, &selected)?;
        let workspaces = execution_workspaces(&tx, &commands)?;
        let ids = command_ids(&commands);
        let streams = command_streams(&tx, &commands)?;
        let mut questions=super::super::structured_storage::query_questions(
            &tx,
            &format!("SELECT {} FROM questions q WHERE q.command_id=ANY($1::text[]) ORDER BY q.rowid DESC LIMIT 25",
                super::super::structured_storage::QUESTION_HEADER_COLS),
            [ids],
        )?;
        super::super::structured_storage::attach_question_receipt_times(&tx, &mut questions)?;
        tx.commit()?;
        Ok(SessionContext {
            workspaces,
            commands,
            streams,
            questions,
            next_before,
        })
    }

    pub fn intent_context(&self, ticket: TicketId, before: Option<u64>) -> Result<IntentContext> {
        let mut db = self.0.read().map_err(|_| StoreError::Internal)?;
        let tx = db.read_transaction()?;
        let head = self.intent_head(&tx, ticket, before)?;
        self.intent_context_read(&tx, head, before, false)
    }

    pub(crate) fn intent_document(
        &self,
        ticket: TicketId,
    ) -> Result<super::super::prepared_intents::Prepared> {
        // All sections must see the same command ownership, visibility and
        // ticket revision even if the runner publishes during this read.
        let mut db = self.0.read().map_err(|_| StoreError::Internal)?;
        let tx = db.read_transaction()?;
        // Repeatable Read fixes visibility for every relational section.
        // Include running transactions, not just xmax: an older writer can
        // commit a correction without advancing xmax. Refresh time-sensitive
        // leases and the independent integration projection on every request.
        let head = self.intent_head(&tx, ticket, None)?;
        let snapshot: String =
            tx.query_row("SELECT pg_current_snapshot()::text", [], |row| row.get(0))?;
        let key = head.snapshot_key(&snapshot)?;
        let cache = self
            .4
            .lock()
            .map_err(|_| StoreError::Internal)?
            .documents
            .clone();
        if let Some(hit) = cache.same_snapshot(key) {
            return Ok(hit);
        }
        let context = self.intent_context_read(&tx, head, None, true)?;
        let ids = context
            .commands
            .iter()
            .filter(|c| c.kind == CommandKind::RunAgent && c.state != CommandState::Pending)
            .map(|c| c.id)
            .collect::<Vec<_>>();
        let settings = Self::intent_settings_in(&tx, ticket)?;
        let document = IntentDocument {
            context,
            archives: Default::default(),
            payload: Self::task_payload_in(&tx, ticket)?,
            inputs: Self::intent_inputs_read(&tx, ticket, None, true)?,
            history: Self::history_in(&tx, ticket, None, "", true)?,
            settings,
        };
        let prepared = self.complete_intent_conversations(&tx, &ids, document)?;
        cache.remember(key, &prepared);
        Ok(prepared)
    }

    fn intent_head(
        &self,
        tx: &Transaction<'_>,
        ticket: TicketId,
        before: Option<u64>,
    ) -> Result<ContextHead> {
        if before.is_some_and(|id| id > i64::MAX as u64) {
            return Err(StoreError::Invalid("Invalid intent cursor"));
        }
        let ticket = intent_rows(
            &tx,
            "SELECT t.id FROM tickets t
            JOIN active_projects p ON p.id=t.project_id
            WHERE t.id=$1 AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id)",
            [ticket.to_string()],
        )?
        .pop()
        .ok_or(StoreError::NotFound)?;
        let (integration, integration_pending) = if before.is_none() {
            match intent_integration_source(&tx, &ticket)? {
                Some((sequence, paused, revision)) => self.observed_intent_integration(
                    &tx,
                    ticket.project_id,
                    sequence,
                    paused,
                    revision,
                )?,
                None => (None, false),
            }
        } else {
            (None, false)
        };
        let runner_offline = super::super::scheduler::offline_restart_available(&tx, &ticket)?;
        Ok(ContextHead {
            ticket,
            integration,
            integration_pending,
            runner_offline,
        })
    }

    fn intent_context_read(
        &self,
        tx: &Transaction<'_>,
        head: ContextHead,
        before: Option<u64>,
        complete: bool,
    ) -> Result<IntentContext> {
        let ContextHead {
            ticket,
            integration,
            integration_pending,
            runner_offline,
        } = head;
        // Controller runs belong to the reviewed Intent, not to the controller
        // stream's input ownership. UNION also deduplicates any owned review.
        let mut statement = tx.prepare(
            "SELECT c.rowid,c.id FROM intent_input_commands own
            JOIN commands c ON c.id=own.command_id WHERE own.ticket_id=$1 AND c.rowid<$2
            UNION
            SELECT c.rowid,c.id FROM command_agents a JOIN commands c ON c.id=a.command_id
            WHERE a.review_of=$1 AND a.role='reviewer' AND c.kind='run_agent' AND c.rowid<$2
            ORDER BY rowid DESC LIMIT $3",
        )?;
        let records = statement
            .query_map(
                params![
                    ticket.id.to_string(),
                    before.unwrap_or(i64::MAX as u64),
                    if complete { i64::MAX } else { 26 }
                ],
                |row| Ok((row.get::<_, u64>(0)?, row.get::<_, String>(1)?)),
            )?
            .collect::<pg::Result<Vec<_>>>()?;
        let selection = if complete {
            ContextSelection::Document
        } else {
            ContextSelection::Intent
        };
        let (mut selected, next_before) = selection.select(records)?;
        // Resolve all known owners before loading the relational command graph.
        // Legacy tickets may have only a pinned execution; several integration
        // tasks can also refer to the same command.
        let pinned = ticket.execution_command.filter(|_| before.is_none());
        let timeline = integration
            .iter()
            .filter_map(|i| i.timeline.as_ref())
            .flat_map(|timeline| timeline.tasks.iter().flat_map(|task| &task.commands))
            .copied();
        extend_command_selection(&mut selected, pinned.into_iter().chain(timeline));
        let load = |ids: &[CommandId]| {
            if complete {
                super::super::command_storage::for_ids(&tx, ids)
            } else {
                super::super::command_storage::list_for_ids(&tx, ids)
            }
        };
        let mut commands = load(&selected)?;
        append_publication_sources(&mut commands, |id| Ok(load(&[id])?.pop()))?;
        commands.sort_by_key(|c| (c.created_unix_ms, c.id));
        // A successful OpenCode turn can still request rework. Read the actual
        // scheduler decision, not the (possibly truncated) Reviewer response.
        let reviewers = commands
            .iter()
            .filter(|c| c.agent_spec.as_ref().is_some_and(|a| a.role == "reviewer"))
            .map(|c| c.id.to_string())
            .collect::<Vec<_>>();
        let review_outcomes = if reviewers.is_empty() {
            Default::default()
        } else {
            let mut statement = tx.prepare("SELECT DISTINCT ON (command_id) command_id,kind FROM events
                WHERE aggregate_id=$1 AND command_id=ANY($2::text[])
                  AND kind IN ('validation.approved','validation.rework_queued','validation.rework_exhausted',
                               'validation.retry_queued','validation.failed','validation.uncertain','validation.limit')
                ORDER BY command_id,sequence DESC")?;
            let rows = statement
                .query_map(params![ticket.id.to_string(), reviewers], |row| {
                    let id = relational::parsed(row, 0)?;
                    let outcome = if row.get::<_, String>(1)? == "validation.approved" {
                        ReviewOutcome::Approved
                    } else {
                        ReviewOutcome::NotApproved
                    };
                    Ok((id, outcome))
                })?
                .collect::<pg::Result<_>>()?;
            rows
        };
        let ids = command_ids(&commands);
        let streams = command_streams(&tx, &commands)?;
        let mut questions = super::super::structured_storage::query_questions(
            &tx,
            &format!("SELECT {} FROM questions q WHERE q.command_id=ANY($1::text[]) ORDER BY q.rowid DESC {}",
                super::super::structured_storage::QUESTION_HEADER_COLS,if complete {""}else{"LIMIT 50"}),
            [ids],
        )?;
        for question in super::super::questions::pending_intent_clarifications(
            &tx,
            ticket.id,
            ticket.execution_command,
        )? {
            questions.retain(|q| q.id != question.id);
            questions.push(question);
        }
        super::super::structured_storage::attach_question_receipt_times(&tx, &mut questions)?;
        let problem = super::super::desktop::intent_problems_for(&tx, Some(ticket.id))?
            .into_iter()
            .next();
        let workspaces = execution_workspaces(&tx, &commands)?;
        Ok(IntentContext {
            workspaces,
            intent: ticket,
            streams,
            commands,
            questions,
            next_before,
            problem,
            runner_offline,
            integration,
            integration_pending,
            review_outcomes,
        })
    }

    pub fn intent_list(&self, project: ProjectId, query: IntentQuery) -> Result<IntentPage> {
        let mut db = self.0.read().map_err(|_| StoreError::Internal)?;
        let tx = db.read_transaction()?;
        Self::intent_list_selected(&tx, Some(project), query, PAGE_SIZE, false, false, None)
    }

    pub(super) fn intent_list_selected(
        tx: &Transaction<'_>,
        project: Option<ProjectId>,
        query: IntentQuery,
        limit: usize,
        reverse: bool,
        overview: bool,
        overview_counts: Option<&mut OverviewCounts>,
    ) -> Result<IntentPage> {
        validate_query(&query)?;
        if let Some(project) = project {
            let exists: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM active_projects WHERE id=$1)",
                [project.to_string()],
                |row| row.get(0),
            )?;
            if !exists {
                return Err(StoreError::NotFound);
            }
        }
        // Separate query shapes keep the keyset index usable for the common
        // no-search case; there is no OFFSET and no optional-filter OR.
        let (filter, mut values) = intent_list_membership(project, &query, overview);
        if let Some(counts) =
            overview_counts.filter(|_| !query.q.trim().is_empty() || query.bucket != Bucket::Active)
        {
            use factory_core::IntentOverviewColumn::*;
            // Use the same membership predicate for the page and its totals.
            let mut statement = tx.prepare(&format!(
                "SELECT t.status,count(*) {filter} GROUP BY t.status"
            ))?;
            for row in statement.query_map(values.clone(), |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, usize>(1)?))
            })? {
                let (status, count) = row?;
                match super::super::relational::read_status(&status)?.visible_overview_column() {
                    Some(Orchestrator) => counts.orchestrator += count,
                    Some(Implementer) => counts.implementer += count,
                    Some(Validation) => counts.validation += count,
                    Some(Completed) => counts.acceptance += count,
                    _ => return Err(StoreError::Internal),
                }
            }
        }
        let sql = intent_selection_sql(&filter, &query, &mut values, limit, reverse, overview);
        let rows = intent_rows(tx, &sql, values)?;
        Ok(if overview {
            IntentPage { rows, next: None }
        } else {
            intent_page(rows, limit, reverse)
        })
    }

    pub fn intent_list_counts(&self, project: ProjectId) -> Result<IntentCounts> {
        if let Some(counts) = self
            .observed_desktop()
            .and_then(|value| value.aggregates.intent_counts(project))
        {
            return Ok(counts);
        }
        let mut db_lease = self.0.read().map_err(|_| StoreError::Internal)?;
        let db = db_lease
            .read_transaction()
            .map_err(|_| StoreError::Internal)?;
        let exists: bool = db.query_row(
            "SELECT EXISTS(SELECT 1 FROM active_projects WHERE id=$1)",
            [project.to_string()],
            |r| r.get(0),
        )?;
        Err(if exists {
            StoreError::ReadProjectionPending
        } else {
            StoreError::NotFound
        })
    }
}
