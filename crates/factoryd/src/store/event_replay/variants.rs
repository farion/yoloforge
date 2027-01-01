// Closed historical event and request variant selection, in the existing module context.
/// Selection uses an explicit event contract; variants sharing a kind must
/// match exactly one closed schema. Unknown/ambiguous histories are blocked.
fn event_schema(kind: &str, value: &V) -> Result<&'static Schema> {
    let names: &[&str] = match kind {
        "project.created"
        | "project.updated"
        | "project.mirror"
        | "project.deleted"
        | "project.session_limit"
        | "project.paused"
        | "project.automatic_setup"
        | "project.setup" => &["Project"],
        "ticket.created"
        | "ticket.updated"
        | "task.deleted"
        | "task.delete_stop_requested"
        | "task.edit_started"
        | "task.saved"
        | "task.routing"
        | "intent.returned_to_draft" => &["Ticket"],
        "command.created"
        | "command.updated"
        | "scheduler.project_return"
        | "scheduler.project_mirror"
        | "scheduler.started" => &["RunnerCommand"],
        "stream.created" | "stream.updated" | "scheduler.runner_failover" => &["Workstream"],
        "question.created" | "question.updated" => &["Question"],
        "chat.admin.grant" => &["ChatAdminGrantEvent"],
        "chat.admin.mutated" => &["ChatAdminMutationEvent"],
        "intent.cancelled" => &["Ticket"],
        "models.factory_changed" => &["FactoryModelSettings"],
        "models.project_changed" => &["ProjectModelSettings"],
        "models.access_bound" if value.get("access_id").is_some() => &["AccessBoundEvidence"],
        "models.access_bound" => &["ModelAccess"],
        "intent.attention_required" | "intent.solution_accepted" => &["IntentProblem"],
        "orchestrator.question" => &["QuestionOrchestratorEvaluation"],
        "runtime.bound" => &["RuntimeBinding"],
        "runtime.termination" => &["RuntimeTermination"],
        "skills.factory.imported" => &["FactorySkillSummary"],
        "knowledge.created" | "knowledge.superseded" | "knowledge.retired" => &["KnowledgeNote"],
        "task.workspace_requeued" => &["WorkspaceRequeueEvidence"],
        "task.workspace_continuation_requeued" | "task.workspace_continuation_reprepared" => {
            &["LegacyWorkspaceContinuation"]
        }
        "task.session_worktree" => &["LegacySessionWorktree"],
        "publication.recovered" => &["ReportRecoveredPublication"],
        "publication.recovery_failed" => &["String"],
        "validation.snapshot_recovered" => &["ReportRecoveredReviewSnapshot"],
        "publication.reconciled" => &["ReconcilePublication"],
        "task.session_recovered" | "task.retried" => &["TaskRetryEvidence"],
        "mcp.catalog" | "project.sync" | "project.checkout" | "statistics.updated"
        | "desktop.aggregates" | "direct.attention" | "archive.subagents" | "archive.updated" => {
            &["Revision"]
        }
        "project.mcp.local" => &["ProjectLocalMcps"],
        "intent.draft_reset_requested" => &["DraftReset"],
        "memory.evaluation" => &["MemoryEvaluation"],
        "supervisor.policy" => &["SupervisorPolicy"],
        "supervisor.evaluation" => &["SupervisorEvaluation"],
        "mcp.remote" | "mcp.remote.removed" => &["RemoteMcpRef"],
        "archive.file" => &["ArchiveBlob"],
        "session.compaction" => &["Compaction"],
        "project.skills" => &["ProjectSkills"],
        "scheduler.policy" => &["SchedulerPolicy"],
        "scheduler.native_reboot_recovery"
        | "session.manual_prompt"
        | "session.manual_prompt_queued"
        | "session.handoff_superseded"
        | "intent.input_accepted" => &["String"],
        "project.folder_retry" => &["FolderRetryEvidence"],
        "scheduler.assigned" => &["SchedulerAssignmentEvidence"],
        "publication.manually_approved" => &["PublicationApprovalEvidence"],
        "intent.action" => &["IntentActionEvidence"],
        "session.handoff_requested" => &["HandoffEvidence"],
        "session.manual" | "session.followup_pending" | "runner.connection" => &["bool"],
        "checkpoint.requested" => &["CheckpointSpec"],
        "agent.native_start_boot" => &["NativeRunnerBoot"],
        "agent.user_requested" | "agent.repair_authorized" => &["Unit"],
        "agent.policy_stopped" => &["String"],
        "checkpoint.bundle" => &["BundleReceipt"],
        "stream.handoff" => &["StreamHandoffEvidence"],
        "project.token_budget" => &["TokenBudget"],
        "device.created" | "device.revoked" | "device.enrolled" => &["Device"],
        "orchestrator.workspace_recovery" => &["WorkspaceRecoveryEvidence"],
        "direct.created" | "direct.state" | "direct.prompted" | "direct.deleted" => &["Direct"],
        "release.started" | "release.finished" => &["Release"],
        // All three events use the same normalized session follow-up storage.
        "discussion.restart" | "discussion.implement" | "implementation.restart" => {
            &["DiscussionEvidence"]
        }
        "discussion.state" => &["Unit"],
        "orchestrator.title_result" | "orchestrator.decision" => &["RoutingDecisionEvidence"],
        "scheduler.blocked" => &["SchedulerBlockedEvidence"],
        "task.title_run" | "task.routing_run" => &["RoutingRunEvidence"],
        "attachments.purge_blocked" => &["PurgeBlockedEvidence"],
        "session.closed" => &["SessionClosure"],
        "attachments.purged" | "attachments.scope_confirmed" => &["PurgeEvidence"],
        "stream.control" | "stream.control.retry" => &["StreamControl"],
        "review.requested" => &["ReviewJob"],
        "review.published" => &["HostedReview"],
        "publication.retry_queued" => &["PublicationRetryEvidence"],
        "task.merger_recovered" => &["MergerRecoveryEvidence"],
        "session.reopened" => &["SessionReopenedEvidence"],
        "task.reallocated" => &["TaskReallocatedEvidence"],
        "validation.pending"
        | "validation.retry_queued"
        | "validation.retry_exhausted"
        | "validation.rework_exhausted"
        | "validation.approved"
        | "validation.rework_queued"
        | "validation.rework_started"
        | "validation.uncertain" => {
            if value.is_string() {
                &["String"]
            } else if value.is_null() {
                &["Unit"]
            } else {
                &["ValidationEvidence"]
            }
        }
        "validation.rework_limit_reached" => &["LegacyValidationApproval"],
        _ => return Err(invalid(kind, "unknown event kind")),
    };
    let mut selected = None;
    for name in names {
        let schema = find(name)?;
        if *name == "ModelAccess"
            && serde_json::from_value::<factory_protocol::models::ModelAccess>(value.clone())
                .is_err()
        {
            continue;
        }
        if *name == "ChatAdminGrantEvent"
            && serde_json::from_value::<super::chat_admin::ChatAdminGrantEvent>(value.clone())
                .is_err()
        {
            continue;
        }
        if *name == "ChatAdminMutationEvent"
            && serde_json::from_value::<super::chat_admin::ChatAdminMutationEvent>(value.clone())
                .is_err()
        {
            continue;
        }
        if prepare(schema, value).is_ok() {
            if selected.is_some() {
                return Err(invalid(kind, "ambiguous event variants"));
            }
            selected = Some(schema);
        }
    }
    selected.ok_or_else(|| invalid(kind, format_args!("expected one of {names:?}")))
}

const REQUEST_VARIANTS: &[&str] = &[
    "Project",
    "Ticket",
    "RunnerCommand",
    "Workstream",
    "Question",
    "StreamControl",
    "QueuedPromptReceipt",
    "SteerSessionPrompt",
    "InterruptSession",
    "RuntimeTermination",
    "FactoryModelSettings",
    "ProjectModelSettings",
    "ProjectSetupResult",
    "HostedReview",
    "Direct",
    "DirectFollowUpRun",
    "Compaction",
    "DraftReset",
    "TaskEdit",
    "SessionClosure",
    "Release",
    "SchedulerPolicy",
    "ManualPromptReceipt",
    "TokenBudget",
    "ProjectSkills",
    "SupervisorPolicy",
    "LocalMcpCatalog",
    "ProjectLocalMcps",
    "KnowledgeNote",
    "FactorySkillSummary",
    "ProjectSyncState",
    "bool",
    "Unit",
    "ChatAdminGrant",
    "ChatAdminMutationReceipt",
    "TaskModels",
];

fn request_wire_accepts(name: &str, value: &V) -> bool {
    fn accepts<T: serde::de::DeserializeOwned>(value: &V) -> bool {
        serde_json::from_value::<T>(value.clone()).is_ok()
    }
    match name {
        "Project" => accepts::<Project>(value),
        "Ticket" => accepts::<Ticket>(value),
        // A flattened ManualPromptReceipt is a distinct immutable response,
        // even though RunnerCommand's serde decoder ignores its extra field.
        "RunnerCommand" => {
            value.get("waiting_for_previous").is_none() && accepts::<RunnerCommand>(value)
        }
        "Workstream" => accepts::<Workstream>(value),
        "Question" => accepts::<Question>(value),
        "StreamControl" => accepts::<StreamControl>(value),
        "QueuedPromptReceipt" => accepts::<QueuedPromptReceipt>(value),
        "SteerSessionPrompt" => accepts::<SteerSessionPrompt>(value),
        "InterruptSession" => accepts::<InterruptSession>(value),
        "RuntimeTermination" => accepts::<RuntimeTermination>(value),
        "FactoryModelSettings" => {
            (value.get("default_model").is_some() || value.get("accesses").is_some())
                && accepts::<factory_protocol::models::FactoryModelSettings>(value)
        }
        "ProjectModelSettings" => accepts::<factory_protocol::models::ProjectModelSettings>(value),
        "TaskModels" => accepts::<factory_protocol::models::TaskModels>(value),
        "ProjectSetupResult" => accepts::<ProjectSetupResult>(value),
        "HostedReview" => accepts::<HostedReview>(value),
        "Direct" => accepts::<factory_protocol::directs::Direct>(value),
        "DirectFollowUpRun" => accepts::<factory_protocol::directs::DirectFollowUpRun>(value),
        "Compaction" => accepts::<Compaction>(value),
        "DraftReset" => accepts::<DraftReset>(value),
        "TaskEdit" => accepts::<TaskEdit>(value),
        "SessionClosure" => accepts::<SessionClosure>(value),
        "Release" => accepts::<factory_protocol::releases::Release>(value),
        "SchedulerPolicy" => accepts::<SchedulerPolicy>(value),
        // The extra receipt attribute is the only original distinction from
        // RunnerCommand. Never infer a different historical response by
        // silently supplying its default.
        "ManualPromptReceipt" => {
            value.get("waiting_for_previous").is_some() && accepts::<ManualPromptReceipt>(value)
        }
        "TokenBudget" => accepts::<TokenBudget>(value),
        "ProjectSkills" => accepts::<ProjectSkills>(value),
        "SupervisorPolicy" => accepts::<SupervisorPolicy>(value),
        "LocalMcpCatalog" => accepts::<factory_protocol::mcp::LocalMcpCatalog>(value),
        "ProjectLocalMcps" => accepts::<factory_protocol::mcp::ProjectLocalMcps>(value),
        "KnowledgeNote" => accepts::<KnowledgeNote>(value),
        "FactorySkillSummary" => accepts::<factory_protocol::skills::FactorySkillSummary>(value),
        "ProjectSyncState" => accepts::<factory_protocol::project_sync::State>(value),
        "ChatAdminGrant" => accepts::<factory_protocol::chat_admin::ChatAdminGrant>(value),
        "ChatAdminMutationReceipt" => accepts::<super::chat_admin::ChatAdminMutationReceipt>(value),
        "bool" => value.is_boolean(),
        "Unit" => value.is_null(),
        _ => false,
    }
}

fn request_schema(identity: &str, value: &V, hint: Option<&str>) -> Result<&'static Schema> {
    if let Some(hint) = hint {
        let name = hint.rsplit("::").next().unwrap_or(hint);
        let name = match name {
            "()" => "Unit",
            "State" => "ProjectSyncState",
            other => other,
        };
        if !REQUEST_VARIANTS.contains(&name) {
            return Err(invalid(
                identity,
                format_args!("unknown response type {hint}"),
            ));
        }
        if !request_wire_accepts(name, value) {
            return Err(invalid(
                identity,
                format_args!("incompatible {name} response contract"),
            ));
        }
        let schema = find(name)?;
        prepare(schema, value)?;
        return Ok(schema);
    }
    let matches = REQUEST_VARIANTS
        .iter()
        .filter_map(|name| {
            if !request_wire_accepts(name, value) {
                return None;
            }
            let schema = find(name).ok()?;
            prepare(schema, value).is_ok().then_some(schema)
        })
        .collect::<Vec<_>>();
    if matches.len() != 1 {
        return Err(invalid(identity,format_args!("legacy response has {} matching contracts: {:?}; supply an operation-specific migration adapter",
            matches.len(),matches.iter().map(|s|s.name).collect::<Vec<_>>())));
    }
    Ok(matches[0])
}

fn save(
    db: &Connection,
    schema: &Schema,
    event: Option<u64>,
    request: Option<&str>,
    value: &V,
    sources: Option<&BTreeMap<&'static str, V>>,
) -> Result<()> {
    let groups = prepare(schema, value)?;
    let (owner_table, key, id) = match (event, request) {
        (Some(seq), None) => ("events", "sequence", seq.to_string()),
        (None, Some(id)) => ("requests", "id", id.to_owned()),
        _ => return Err(StoreError::Internal),
    };
    if db.execute(
        &format!(
            "UPDATE {owner_table} SET history_kind=$2 WHERE {key}=$1
        AND (history_kind IS NULL OR history_kind=$2)"
        ),
        params![id, schema.name],
    )? != 1
    {
        return Err(StoreError::RequestConflict);
    }
    let root = &TABLES[schema.start];
    let version: u64 = db.query_row(
        &format!(
            "INSERT INTO {}(event_sequence,request_id) VALUES($1,$2) RETURNING version_id",
            root.name
        ),
        params![event, request],
        |r| r.get(0),
    )?;
    for (offset, rows) in groups.into_iter().enumerate() {
        let table = &TABLES[schema.start + offset];
        if table.parent.is_none() {
            let row = &rows[0];
            let mut values = Vec::<pg::Value>::new();
            use pg::ToValue;
            values.push(version.to_value());
            let mut assignments = Vec::new();
            for column in table.columns {
                let original = at(&row.value, column.path);
                let mut encoded = encode(column, original)?;
                if let Some(source) = column.source {
                    let linked = original.is_some_and(|v| {
                        !v.is_null() && sources.and_then(|m| m.get(source)) == Some(v)
                    });
                    if linked {
                        encoded[1] = None;
                    }
                    assignments.push(format!(
                        "{}_event_source=${}::boolean",
                        column.name,
                        values.len() + 1
                    ));
                    values.push(linked.to_value());
                }
                for ((name, ty), value) in cells(column).into_iter().zip(encoded) {
                    let parameter = values.len() + 1;
                    assignments.push(format!("{name}=${parameter}::{ty}"));
                    values.push(if ty == "bytea" {
                        value.as_deref().map(str::as_bytes).to_value()
                    } else {
                        value.to_value()
                    });
                }
            }
            db.execute(
                &format!(
                    "UPDATE {} SET {} WHERE version_id=$1",
                    table.name,
                    assignments.join(",")
                ),
                values,
            )?;
            continue;
        }
        // Bound both row count and parameter bytes. A single original text is
        // never truncated; an oversized scalar gets its own batch.
        let mut start = 0;
        while start < rows.len() {
            let mut end = start;
            let mut bytes = 0usize;
            while end < rows.len() && end - start < 128 {
                let next = serde_json::to_vec(&rows[end].value)?
                    .len()
                    .saturating_mul(2)
                    .saturating_add(1024);
                if end > start && bytes.saturating_add(next) > 1_048_576 {
                    break;
                }
                bytes = bytes.saturating_add(next);
                end += 1;
            }
            let mut names = vec!["version_id".to_owned()];
            let mut types = vec!["bigint"];
            for n in 0..table.depth {
                names.push(format!("ordinal_{n}"));
                types.push("bigint");
            }
            if table.named {
                names.push("member_key".into());
                types.push("bytea");
            }
            for column in table.columns {
                for (name, ty) in cells(column) {
                    names.push(name);
                    types.push(ty);
                }
            }
            let mut arrays = vec![Vec::<Option<String>>::new(); names.len()];
            for row in &rows[start..end] {
                let mut values = vec![Some(version.to_string())];
                values.extend(row.ordinals.iter().map(|v| Some(v.to_string())));
                if table.named {
                    values.push(row.key.clone());
                }
                for column in table.columns {
                    values.extend(encode(column, at(&row.value, column.path))?);
                }
                for (array, value) in arrays.iter_mut().zip(values) {
                    array.push(value);
                }
            }
            let parameters = arrays
                .iter()
                .zip(&types)
                .map(|(array, ty)| {
                    if *ty == "bytea" {
                        pg::bytea_array(array.iter().map(|v| v.as_deref().map(str::as_bytes)))
                    } else {
                        pg::ToValue::to_value(array)
                    }
                })
                .collect::<Vec<_>>();
            let casts = types
                .iter()
                .enumerate()
                .map(|(i, ty)| format!("${i}::{ty}[]", i = i + 1))
                .collect::<Vec<_>>();
            let columns = (0..names.len())
                .map(|i| format!("c{i}"))
                .collect::<Vec<_>>();
            let selections = columns.clone();
            db.execute(
                &format!(
                    "INSERT INTO {}({}) SELECT {} FROM unnest({}) AS u({})",
                    table.name,
                    names.join(","),
                    selections.join(","),
                    casts.join(","),
                    columns.join(",")
                ),
                parameters,
            )?;
            start = end;
        }
    }
    Ok(())
}

pub(super) fn save_event(db: &Connection, sequence: u64, kind: &str, value: &V) -> Result<()> {
    let schema = event_schema(kind, value).map_err(|e| {
        invalid(
            &format!("event/{sequence}/{kind}"),
            "contract validation failed",
        );
        e
    })?;
    let sources = write_event_metadata(db, sequence, kind, value)?;
    save(db, schema, Some(sequence), None, value, Some(&sources))
}
