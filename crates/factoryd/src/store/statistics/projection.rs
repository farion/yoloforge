use super::*;

impl Store {
    /// Dedicated background consumer. Bounded source pages, no external calls,
    /// no request-time computation. Queue removal and projection commit together.
    pub fn refresh_statistics_step(&self) -> Result<usize> {
        let mut db = self.0.background("statistics")?;
        let tx = db.projection_transaction()?;
        let locked: bool = tx.query_row("SELECT pg_try_advisory_xact_lock(74320152)", [], |r| {
            r.get(0)
        })?;
        if !locked {
            return Err(StoreError::WorkConflict);
        }
        prepare_projection(&tx)?;
        let live_work = tx.prepare("SELECT kind,source,revision FROM statistics_work ORDER BY
            CASE kind WHEN 'intent_prompt' THEN 0 WHEN 'chat_prompt' THEN 0 WHEN 'command' THEN 1 ELSE 2 END,
            CASE WHEN kind='archive' THEN source::bigint ELSE 0 END DESC,source LIMIT 16")?
            .query_map([], |r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,u64>(2)?)))?
            .collect::<pg::Result<Vec<_>>>()?;
        let mut work = live_work
            .iter()
            .map(|(kind, key, _)| (kind.clone(), key.clone()))
            .collect::<Vec<_>>();
        backfill_page(&tx, &mut work)?;
        let mut changed = BTreeSet::new();
        for (kind, key) in &work {
            if kind == "archive" {
                let sequence: u64 = key.parse().map_err(|_| StoreError::Internal)?;
                let header: Option<(String,String,Option<String>,u64)> = tx.query_row(
                    "SELECT command_id,message_id,child_session_id,sample_revision FROM archive_messages WHERE sequence=$1",
                    [sequence], |r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?))).optional()?;
                if let Some((command_id, message_id, child, revision)) = header {
                    let id = command_id.parse().map_err(|_| StoreError::Internal)?;
                    let header:Option<(u64,String,u64,String,String)>=tx.query_row(
                        "SELECT c.rowid,c.stream_id,c.created_ms::text,COALESCE(NULLIF(a.role,''),'work'),
                            COALESCE(a.continuation_root,c.id) FROM commands c
                         LEFT JOIN command_agents a ON a.command_id=c.id WHERE c.id=$1",
                        [command_id],|r|Ok((r.get(0)?,r.get(1)?,
                            r.get::<_,String>(2)?.parse().map_err(|_|pg::Error::Conversion)?,r.get(3)?,r.get(4)?))).optional()?;
                    if let Some((order, stream, created, role, root_command)) = header {
                        let mut messages =
                            super::super::structured_storage::archive_messages_by_sequences(
                                &tx,
                                &[sequence],
                            )?;
                        if let Some(message) = messages.remove(&sequence) {
                            let factory = if child.is_some() {
                                None
                            } else {
                                // The native message identity binds the original prompt to
                                // its originating execution, not the latest archive owner.
                                let origin = if let Some(id) = message_id
                                    .strip_prefix("msg_factory_")
                                    .and_then(|id| id.parse::<CommandId>().ok())
                                {
                                    tx.query_row("SELECT EXISTS(SELECT 1 FROM command_agents WHERE command_id=$1)",
                                        [id.to_string()],|r|r.get::<_,bool>(0))?
                                } else {
                                    false
                                };
                                // Initial prompts are counted on input receipt,
                                // before an archive or LLM result exists.
                                let received = if let Some(request) = message_id
                                    .strip_prefix("msg_factory_queue_")
                                    .and_then(|id| id.parse::<RequestId>().ok())
                                {
                                    tx.query_row("SELECT EXISTS(SELECT 1 FROM statistics_intent_prompts WHERE request_id=$1
                                        UNION ALL SELECT 1 FROM statistics_chat_prompts WHERE request_id=$1)",
                                        [request.to_string()],|r|r.get::<_,bool>(0))?
                                } else {
                                    false
                                };
                                if origin || received {
                                    None
                                } else {
                                    Some(false)
                                }
                            };
                            let mut observation = observe_message(&message, &role, factory);
                            let root:Option<String>=tx.query_row("SELECT r.workspace_path FROM commands c
                                JOIN command_results r ON r.command_id=c.id WHERE c.stream_id=$1
                                AND c.kind='prepare_workspace' AND c.created_ms<=$2 AND r.workspace_path IS NOT NULL
                                ORDER BY c.rowid DESC LIMIT 1",params![stream,created],
                                |r|r.get(0)).optional()?;
                            let native_root = agent_session_id(
                                root_command.parse().map_err(|_| StoreError::Internal)?,
                            );
                            let native_session = child.as_deref().unwrap_or(&native_root);
                            let tool_ids = message["content"]
                                .as_array()
                                .into_iter()
                                .flatten()
                                .chain(message["parts"].as_array().into_iter().flatten())
                                .filter(|p| p["type"] == "tool")
                                .filter_map(|p| p["id"].as_str().map(str::to_owned))
                                .collect::<BTreeSet<_>>();
                            let captured = tx
                                .prepare(
                                    "SELECT DISTINCT tool_id FROM statistics_native_events
                                WHERE session_id=$1 AND tool_id=ANY($2::text[])",
                                )?
                                .query_map(
                                    params![
                                        native_session,
                                        tool_ids.into_iter().collect::<Vec<_>>()
                                    ],
                                    |r| r.get::<_, String>(0),
                                )?
                                .collect::<pg::Result<BTreeSet<_>>>()?;
                            factory_core::statistics_native::captured_file_coverage(
                                &message,
                                &captured,
                                &mut observation,
                            );
                            let files = file_observations(&message, root.as_deref())
                                .into_iter()
                                .filter(|f| !captured.contains(&f.tool_id))
                                .collect::<Vec<_>>();
                            for file in &files {
                                if !file.binary() {
                                    let ty = file_type(&file.path, false);
                                    let (added, removed) = file.delta();
                                    for dimension in ["", ty.as_str()] {
                                        observation.count(
                                            "files",
                                            "volume_added",
                                            dimension,
                                            added,
                                        );
                                        observation.count(
                                            "files",
                                            "volume_removed",
                                            dimension,
                                            removed,
                                        );
                                    }
                                }
                            }
                            let source =
                                message_source(&native_root, child.as_deref(), &message_id);
                            for scope in scopes(&tx, id)? {
                                if replace(&tx, &scope, &source, order, revision, &observation)? {
                                    replace_files(
                                        &tx,
                                        &scope,
                                        &source,
                                        Some(sequence),
                                        None,
                                        &files,
                                    )?;
                                    changed.insert(scope);
                                }
                            }
                        }
                    }
                }
            } else if matches!(kind.as_str(), "intent_prompt" | "chat_prompt") {
                let (table, column, scope_kind) = if kind == "intent_prompt" {
                    ("statistics_intent_prompts", "ticket_id", "intent")
                } else {
                    ("statistics_chat_prompts", "direct_id", "chat")
                };
                let ids = tx
                    .prepare(&format!("SELECT {column} FROM {table} WHERE request_id=$1"))?
                    .query_map([key], |r| r.get::<_, String>(0))?
                    .collect::<pg::Result<Vec<_>>>()?;
                for id in ids {
                    let scope = (scope_kind.to_owned(), id);
                    let mut observation = Observation::default();
                    observation.count("workflow", "user_prompts", "", 1);
                    if replace(&tx, &scope, &format!("prompt/{key}"), 0, 0, &observation)? {
                        changed.insert(scope);
                    }
                }
            } else {
                let id = key.parse().map_err(|_| StoreError::Internal)?;
                if let Some(command) =
                    super::super::command_storage::list_for_ids(&tx, &[id])?.pop()
                {
                    let implementation: bool = tx.query_row(
                        "SELECT EXISTS(SELECT 1 FROM validations WHERE source_id=$1)",
                        [key],
                        |r| r.get(0),
                    )?;
                    let review: Option<(Option<String>, u64)> = tx
                        .query_row(
                            "SELECT followup,retired FROM validations WHERE reviewer_id=$1",
                            [key],
                            |r| Ok((r.get(0)?, r.get(1)?)),
                        )
                        .optional()?;
                    let observation = workflow_observation(&command, review);
                    for scope in scopes(&tx, command.id)? {
                        if replace(&tx, &scope, &format!("execution/{key}"), 0, 0, &observation)? {
                            changed.insert(scope.clone());
                        }
                        if implementation {
                            let mut round = Observation::default();
                            round.count("workflow", "implementation_rounds", "", 1);
                            if replace(
                                &tx,
                                &scope,
                                &format!("workflow/implementation/{key}"),
                                0,
                                0,
                                &round,
                            )? {
                                changed.insert(scope);
                            }
                        }
                    }
                    if command.kind == CommandKind::RunAgent {
                        let after = tx
                            .query_row(
                                "SELECT sequence FROM statistics_activity WHERE command_id=$1",
                                [command.id.to_string()],
                                |r| r.get::<_, u64>(0),
                            )
                            .optional()?
                            .unwrap_or(0);
                        for event in event_headers(&tx, after, Some(command.id))? {
                            process_statistic_event(&tx, &event, &mut changed)?;
                        }
                    }
                }
            }
        }
        let mut activity_commands = consume_events(&tx, &mut changed)?;
        activity_commands.extend(
            work.iter()
                .filter(|(kind, _)| kind == "command")
                .map(|(_, id)| id.clone()),
        );
        activity_commands.sort();
        activity_commands.dedup();
        update_open_activity(&tx, &mut changed, &activity_commands)?;
        super::super::statistics_native::consume(&tx, &mut changed, &activity_commands)?;
        consume_file_work(&tx, &mut changed)?;
        // Commit observations before acknowledging their source generations.
        // Busy source rows cannot invalidate this long-lived MVCC snapshot.
        for scope in changed {
            summarize(&tx, &scope)?;
        }
        tx.commit()?;
        if !live_work.is_empty() {
            let (kinds, ids, revisions) = acknowledgements(live_work);
            let ack = db.projection_ack_transaction()?;
            ack.execute("DELETE FROM statistics_work w USING unnest($1::text[],$2::text[],$3::text[]) AS observed(kind,source,revision)
                WHERE w.kind=observed.kind AND w.source=observed.source AND w.revision=observed.revision::bigint",
                params![kinds,ids,revisions])?;
            ack.commit()?;
        }
        Ok(work.len())
    }
}
