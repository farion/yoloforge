use super::*;

pub(in crate::store) fn resolve(tx: &Transaction<'_>, project: ProjectId) -> Result<()> {
    recover_offline_pending_reviews(tx, project)?;
    recover_exhausted(tx, project)?;
    let mut stmt = tx.prepare(
        "SELECT t.id,c.id,v.source_id,
            EXISTS(SELECT 1 FROM questions q WHERE q.command_id=v.source_id
                    AND q.state IN ('pending','rejected')),
            sr.agent_summary_utf8
         FROM validations v JOIN tickets t ON t.id=v.ticket_id JOIN commands source ON source.id=v.source_id
         LEFT JOIN command_results sr ON sr.command_id=source.id AND sr.kind='agent'
         JOIN commands c ON c.id=v.reviewer_id
         LEFT JOIN command_results cr ON cr.command_id=c.id
          WHERE t.project_id=$1 AND v.retired=0
            AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id)
            AND NOT EXISTS(SELECT 1 FROM controls control WHERE control.stream_id=c.stream_id
                AND control.state<>'released' AND (control.command_id IS NULL OR control.command_id=c.id))
           AND (factory_intent_lifecycle(t.status)='validating'
             OR (t.status='done' AND c.state='succeeded'
               AND cr.reviewer_action='approve_decision'
               AND EXISTS(SELECT 1 FROM events approval
                   WHERE approval.aggregate_id=t.id AND approval.kind='validation.approved'
                     AND approval.command_id=c.id
                     AND approval.source_command_id=source.id
                     AND EXISTS(SELECT 1 FROM events request WHERE request.aggregate_id=t.id
                         AND request.kind='discussion.implement' AND request.sequence<approval.sequence))))
           AND t.execution_command=v.source_id
           AND c.state IN ('succeeded','failed') ORDER BY v.rowid NULLS FIRST",
    )?;
    let rows = stmt
        .query_map([project.to_string()], |r| {
            let report = r
                .get::<_, Option<Vec<u8>>>(4)?
                .map(|bytes| String::from_utf8(bytes).map_err(|_| pg::Error::Conversion))
                .transpose()?
                .unwrap_or_default();
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, bool>(3)?,
                report,
            ))
        })?
        .collect::<pg::Result<Vec<_>>>()?;
    let ids = rows
        .iter()
        .map(|(id, _, _, _, _)| id.parse().map_err(|_| StoreError::Internal))
        .collect::<Result<Vec<TicketId>>>()?;
    let rev_ids = rows
        .iter()
        .map(|(_, id, _, _, _)| id.parse().map_err(|_| StoreError::Internal))
        .collect::<Result<Vec<CommandId>>>()?;
    let reviewers = super::super::command_storage::for_ids(tx, &rev_ids)?;
    for (((_, _, source, unresolved, report), reviewer), mut ticket) in rows
        .into_iter()
        .zip(reviewers)
        .zip(super::super::relational::tickets_for_ids(tx, &ids)?)
    {
        let original = super::super::command_storage::load(
            tx,
            source.parse().map_err(|_| StoreError::Internal)?,
        )?;
        if resume_incomplete(tx, &mut ticket, &original)? {
            continue;
        }
        if !implementation_complete(&original) {
            continue;
        }
        if !current_review(&reviewer) {
            retry_review(
                tx,
                &mut ticket,
                &reviewer,
                "Der Review verwendet veraltete Prüfvorgaben.",
            )?;
            continue;
        }
        if ticket.status == TicketState::Done {
            // Repair a legacy decision-only closure without recreating or
            // discarding the saved Implementer snapshot.
            tx.execute(
                "UPDATE validations SET retired=1 WHERE source_id=$1 AND reviewer_id=$2",
                params![source, reviewer.id.to_string()],
            )?;
            super::super::delivery::clear(tx, ticket.id, "review")?;
            transition(
                tx,
                &mut ticket,
                TicketState::Validating,
                "validation.retry_queued",
                Some(reviewer.id),
            )?;
            continue;
        }
        let strict = reviewer
            .agent_spec
            .as_ref()
            .is_some_and(|spec| spec.prompt.contains(DEFECT_POLICY));
        let decision = response(&reviewer).and_then(|text| parse_decision(text, strict));
        let implementation_requested = super::super::manual_sessions::queued_discussion_context(
            tx,
            ticket.id,
            "discussion.implement",
        )?
        .is_some();
        let decision =
            decision::for_review(decision, implementation_requested, &original, |quote| {
                Ok(decision::user_quote(
                    &user_directions(tx, &original)?,
                    quote,
                ))
            })?;
        match decision {
            _ if unresolved => retry_review(
                tx,
                &mut ticket,
                &reviewer,
                "Die Umsetzung enthält eine offene Rückfrage.",
            )?,
            Some(
                Decision::ApproveDecision { no_change_reason }
                | Decision::ApproveStop { no_change_reason },
            ) if !report.trim().is_empty() && valid_followup(&no_change_reason) => {
                // This approves the decision itself, never the workspace tree.
                // Earlier changes may still be present in a manual worktree.
                transition(
                    tx,
                    &mut ticket,
                    TicketState::WaitingAcceptance,
                    "validation.approved",
                    Some(reviewer.id),
                )?;
                super::super::delivery::clear(tx, ticket.id, "review")?;
                super::super::delivery::clear(tx, ticket.id, "rework")?;
                super::super::delivery::clear(tx, ticket.id, "integration")?;
            }
            Some(Decision::RequestSnapshot {}) => {
                decision::resume_snapshot(tx, &mut ticket, reviewer.id)?;
            }
            Some(Decision::Approve { no_change_reason })
                if !report.trim().is_empty()
                    && (!unchanged_git_tree(&report)
                        || no_change_reason.as_deref().is_some_and(valid_followup)) =>
            {
                if unchanged_git_tree(&report) {
                    // A justified no-change result publishes no Git changes.
                    // It is a real decision-only completion, not a forged
                    // receipt for a changed target-main tree.
                    transition(
                        tx,
                        &mut ticket,
                        TicketState::WaitingAcceptance,
                        "validation.approved",
                        Some(reviewer.id),
                    )?;
                    super::super::delivery::clear(tx, ticket.id, "review")?;
                    super::super::delivery::clear(tx, ticket.id, "rework")?;
                    continue;
                }
                let legacy_snapshot = legacy_dirty_checkout(&original);
                let deferred = original
                    .agent_spec
                    .as_ref()
                    .is_some_and(|spec| spec.defer_publication)
                    || (implementer_needs_review_snapshot(&original)
                        && report.lines().next() == Some(PUBLICATION_PREPARED_PREFIX));
                if deferred && report.lines().next() != Some(PUBLICATION_PREPARED_PREFIX) {
                    retry_review(
                        tx,
                        &mut ticket,
                        &reviewer,
                        "Der erwartete Review-Snapshot fehlt.",
                    )?;
                    continue;
                }
                if legacy_snapshot || report.lines().next() == Some(PUBLICATION_PREPARED_PREFIX) {
                    if !legacy_snapshot && !deferred {
                        retry_review(
                            tx,
                            &mut ticket,
                            &reviewer,
                            "Der Snapshot passt nicht zum Veröffentlichungsauftrag.",
                        )?;
                        continue;
                    }
                    let owner = super::super::work::stream(tx, original.stream_id)?;
                    if owner.runner_id != original.runner_id
                        || owner.ownership_epoch != original.ownership_epoch
                    {
                        retry_review(
                            tx,
                            &mut ticket,
                            &reviewer,
                            "Die Runner-Zuordnung der Umsetzung hat sich geändert.",
                        )?;
                        continue;
                    }
                    tx.execute_batch("SAVEPOINT approved_publication")?;
                    transition(
                        tx,
                        &mut ticket,
                        TicketState::IntegrationQueued,
                        "validation.approved",
                        Some(reviewer.id),
                    )?;
                    let queued = Store::enqueue_reviewed_delivery(
                        tx,
                        &owner,
                        &EnqueueCommand {
                            request_id: RequestId::new(),
                            expected_revision: owner.revision,
                            kind: CommandKind::RunAgent,
                            prompt: Some(format!("{DIRECT_MERGE_PREFIX}{source}")),
                        },
                        None,
                        &original,
                        &ticket.key,
                    );
                    let command = match queued {
                        Ok(command) => command,
                        Err(
                            error @ (StoreError::WorkConflict
                            | StoreError::RevisionConflict(_)
                            | StoreError::Invalid(_)),
                        ) => {
                            tx.execute_batch(
                                "ROLLBACK TO approved_publication; RELEASE approved_publication",
                            )?;
                            eprintln!(
                                "Approved publication deferred for {} ({}): {error:?}",
                                ticket.key, original.id
                            );
                            continue;
                        }
                        Err(error) => return Err(error),
                    };
                    tx.execute(
                        "UPDATE scheduler_runs SET agent_id=$1 WHERE ticket_id=$2 AND agent_id=$3",
                        params![command.id.to_string(), ticket.id.to_string(), source],
                    )?;
                    ticket.execution_command = Some(command.id);
                    super::super::scheduler::save_ticket(tx, &mut ticket)?;
                    tx.execute_batch("RELEASE approved_publication")?;
                } else {
                    let owner = super::super::work::stream(tx, original.stream_id)?;
                    transition(
                        tx,
                        &mut ticket,
                        TicketState::InProgress,
                        "validation.approved",
                        Some(reviewer.id),
                    )?;
                    super::super::tasks::set_publication_state(
                        tx,
                        &owner,
                        original.id,
                        TicketState::Done,
                        "Ergebnis auf dem Zielbranch bestätigt.",
                    )?;
                }
                super::super::delivery::clear(tx, ticket.id, "review")?;
                super::super::delivery::clear(tx, ticket.id, "rework")?;
            }
            Some(Decision::Rework { followup, .. }) if valid_followup(&followup) => {
                tx.execute(
                    "UPDATE validations SET followup=$1 WHERE source_id=$2 AND retired=0",
                    params![followup.trim(), source],
                )?;
                transition(
                    tx,
                    &mut ticket,
                    TicketState::ReworkQueued,
                    "validation.rework_queued",
                    Some(reviewer.id),
                )?;
            }
            _ => retry_review(
                tx,
                &mut ticket,
                &reviewer,
                "Der Reviewer hat keine gültige Entscheidung geliefert.",
            )?,
        }
    }
    Ok(())
}

pub(in crate::store) fn start(tx: &Transaction<'_>, policy: &SchedulerPolicy) -> Result<()> {
    let candidate: Option<(String, String)> = tx.query_row(
         "SELECT t.id,c.id FROM tickets t JOIN commands c ON c.id=t.execution_command
          WHERE t.project_id=$1 AND factory_intent_lifecycle(t.status)='validating'
           AND NOT EXISTS(SELECT 1 FROM manual_sessions m WHERE m.stream_id=c.stream_id AND m.held=1)
           AND NOT EXISTS(SELECT 1 FROM controls k WHERE k.stream_id=c.stream_id AND k.state<>'released')
           AND NOT EXISTS(SELECT 1 FROM questions q WHERE q.command_id=c.id AND q.state IN ('pending','answer_queued','rejected'))
           AND NOT EXISTS(SELECT 1 FROM delivery_retries d WHERE d.ticket_id=t.id AND d.step='review' AND d.next_ms>$2)
           AND NOT EXISTS(SELECT 1 FROM validations v WHERE v.source_id=c.id AND v.retired=0)
          ORDER BY (t.status='validation_manual_queued') DESC NULLS LAST,
            t.updated_ms NULLS FIRST,t.rowid NULLS FIRST LIMIT 1",
        params![policy.project_id.to_string(), crate::unix_ms()], |r| Ok((r.get(0)?, r.get(1)?)),
    ).optional()?;
    let Some((ticket, source)) = candidate else {
        return Ok(());
    };
    let mut ticket = super::super::relational::load_ticket(
        tx,
        ticket.parse().map_err(|_| StoreError::Internal)?,
    )?;
    let source =
        super::super::command_storage::load(tx, source.parse().map_err(|_| StoreError::Internal)?)?;
    if resume_incomplete(tx, &mut ticket, &source)? || !implementation_complete(&source) {
        return Ok(());
    }
    let Some(controller) = controller(tx, policy, &source, &mut ticket)? else {
        return Ok(());
    };
    super::super::delivery::clear(tx, ticket.id, "review_workspace")?;
    let mut stmt = tx.prepare(
        "SELECT cr.agent_summary_utf8, v.followup FROM validations v
         JOIN commands c ON c.id=v.source_id
         LEFT JOIN command_results cr ON cr.command_id=c.id AND cr.kind='agent'
         WHERE v.ticket_id=$1 AND v.rework_id IS NOT NULL ORDER BY v.rowid NULLS FIRST",
    )?;
    let prior = stmt
        .query_map([ticket.id.to_string()], |r| {
            let summary = r
                .get::<_, Option<Vec<u8>>>(0)?
                .map(|bytes| String::from_utf8(bytes).map_err(|_| pg::Error::Conversion))
                .transpose()?
                .unwrap_or_default();
            Ok((summary, r.get::<_, String>(1)?))
        })?
        .collect::<pg::Result<Vec<_>>>()?;
    // Automatic rework turns are not manual_session_turns. Their answered
    // questions must still reach the reviewer, especially for user interviews.
    let answered = super::super::structured_storage::query_questions(
        tx,
        &format!(
            "SELECT {} FROM questions q WHERE q.command_id=$1 AND q.state='answered'
            ORDER BY q.rowid DESC NULLS LAST,q.id DESC LIMIT 4",
            super::super::structured_storage::QUESTION_HEADER_COLS
        ),
        [source.id.to_string()],
    )?;
    let answered = answered
        .into_iter()
        .map(|question| {
            serde_json::json!({
                "question": question.external.payload, "answer": question.answer,
            })
        })
        .collect::<Vec<_>>();
    let evidence = serde_json::json!({
        "original_request": ticket.prompt.as_deref().unwrap_or(&ticket.description),
        "implementation_followup": super::super::intent_actions::implementation_followup(tx, ticket.id)?.map(|p| p.prompt),
        "title": ticket.title, "acceptance_criteria": ticket.acceptance_criteria,
        "prior_report_and_requested_rework": prior,
        "latest_implementer_report": response(&source),
        "snapshot_pending": decision::snapshot_pending(&source),
        "latest_implementer_answered_questions": answered,
        "user_directions": user_directions(tx, &source)?,
        "user_clarification": super::super::questions::clarification_answer(tx, &ticket, "Review")?,
        "runner_reports_unchanged_git_tree": response(&source).is_some_and(unchanged_git_tree),
        "implementation_explicitly_started": super::super::manual_sessions::queued_discussion_context(tx, ticket.id, "discussion.implement")?.is_some(),
        "manual_handoff": super::super::manual_sessions::review_context(tx, &source, ticket.id)?.or(
            super::super::manual_sessions::queued_discussion_context(tx, ticket.id, "discussion.implement")?
                .and_then(|context| serde_json::from_str::<serde_json::Value>(&context).ok())),
    });
    let prompt = reviewer_prompt(&evidence);
    let pins = super::super::models::ticket(tx, ticket.id)?;
    // Classify model errors at their source. An unrelated enqueue validation
    // failure must not tell the user to change an otherwise valid model.
    let model = (|| {
        let selection = match pins.as_ref().and_then(|models| models.reviewer.as_ref()) {
            Some(model) => Some(model.clone()),
            None => super::super::models::role_selection(tx, ticket.project_id, "reviewer")?,
        };
        if let Some(model) = &selection {
            super::super::models::require_available(tx, model)?;
            super::super::models::require_runner(tx, controller.runner_id, &model.access_id)?;
        }
        Ok(selection)
    })();
    let model = match model {
        Ok(model) => model,
        Err(StoreError::Invalid(reason)) => {
            ticket.status = TicketState::ValidationModelProblem;
            ticket.routing_note = reason.into();
            super::super::delivery::defer(tx, ticket.id, "review")?;
            super::super::scheduler::save_ticket(tx, &mut ticket)?;
            return Ok(());
        }
        Err(error) => return Err(error),
    };
    let queued = Store::enqueue_with_model(
        tx,
        controller.id,
        &EnqueueCommand {
            request_id: RequestId::new(),
            expected_revision: controller.revision,
            kind: CommandKind::RunAgent,
            prompt: Some(prompt),
        },
        None,
        "reviewer",
        model.as_ref(),
    );
    let mut cmd = match queued {
        Ok(command) => command,
        Err(StoreError::Invalid(reason)) => {
            ticket.status = enqueue_error_state(super::super::token_budgets::budget_reason(reason));
            ticket.routing_note = reason.into();
            super::super::delivery::defer(tx, ticket.id, "review")?;
            super::super::scheduler::save_ticket(tx, &mut ticket)?;
            return Ok(());
        }
        Err(StoreError::WorkConflict | StoreError::RevisionConflict(_)) => {
            super::super::delivery::defer(tx, ticket.id, "review")?;
            return Ok(());
        }
        Err(error) => return Err(error),
    };
    configure_review(&mut cmd, ticket.id, source.id)?;
    super::super::work::save_command(tx, &cmd, "pending")?;
    tx.execute(
        "INSERT INTO validations(source_id,ticket_id,reviewer_id) VALUES($1,$2,$3)",
        params![
            source.id.to_string(),
            ticket.id.to_string(),
            cmd.id.to_string()
        ],
    )?;
    super::super::intent_state::observe(tx, cmd.id)?;
    Ok(())
}

pub(in crate::store) fn dispatch(
    tx: &Transaction<'_>,
    project: ProjectId,
    slots: usize,
) -> Result<usize> {
    if slots == 0 {
        return Ok(0);
    }
    let mut stmt = tx.prepare(
        "SELECT t.id,c.id,v.followup FROM validations v JOIN tickets t ON t.id=v.ticket_id
         JOIN commands c ON c.id=v.source_id WHERE t.project_id=$1 AND v.rework_id IS NULL AND v.retired=0
            AND v.followup IS NOT NULL AND t.status='rework_queued'
            AND t.execution_command=v.source_id ORDER BY v.rowid NULLS FIRST",
    )?;
    let rows = stmt
        .query_map([project.to_string()], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        })?
        .collect::<pg::Result<Vec<_>>>()?;
    let mut started = 0;
    let ids = rows
        .iter()
        .map(|(id, _, _)| id.parse().map_err(|_| StoreError::Internal))
        .collect::<Result<Vec<TicketId>>>()?;
    let cmd_ids = rows
        .iter()
        .map(|(_, id, _)| id.parse().map_err(|_| StoreError::Internal))
        .collect::<Result<Vec<CommandId>>>()?;
    let commands = super::super::command_storage::for_ids(tx, &cmd_ids)?;
    for (((_, _, followup), previous), mut ticket) in rows
        .into_iter()
        .zip(commands)
        .zip(super::super::relational::tickets_for_ids(tx, &ids)?)
    {
        if resume_incomplete(tx, &mut ticket, &previous)? || !implementation_complete(&previous) {
            continue;
        }
        if !super::super::delivery::ready(tx, ticket.id, "rework")? {
            continue;
        }
        // resolve() validated the policy before committing this followup. A
        // deployment while waiting for capacity must not reopen that decision.
        let owner = super::super::work::stream(tx, previous.stream_id)?;
        if !super::super::scheduler::capacity_available(tx, project, Some(owner.id))? {
            continue;
        }
        if owner.ticket_ids.as_slice() != [ticket.id] {
            ticket.status = TicketState::RecoveryQueued;
            let reason = "Diese historische Session gehört mehreren Intents. Den Verlauf prüfen und den Auftrag ausdrücklich in einer eigenen Session neu starten.";
            super::super::routing::note(tx, &mut ticket, reason)?;
            super::super::desktop::require_intent_attention(tx, &ticket, reason)?;
            continue;
        }
        let goal = format!(
            "{}\nChronologische Nutzervorgaben (spätere Korrekturen haben Vorrang):\n{}",
            embedded_prompt!("implementer/rework-current-goal.md"),
            user_directions(tx, &previous)?
        );
        let (model, skills, mcps) =
            super::super::session_options::implementation_continuation(tx, &ticket, &previous)?;
        tx.execute_batch("SAVEPOINT priority_rework")?;
        // Release the session fence only inside this savepoint. No other task
        // can slip in between the review decision and its exact continuation.
        ticket.status = TicketState::InProgress;
        super::super::scheduler::save_ticket(tx, &mut ticket)?;
        let result = Store::enqueue_with_pins(
            tx,
            owner.id,
            &rework_request(owner.revision, &goal, &followup),
            Some(previous.id),
            "",
            Some(&model),
            Some((&skills, &mcps)),
            None,
            false,
            Some(&ticket.key),
        );
        match result {
            Ok(mut command) => {
                command
                    .agent_spec
                    .as_mut()
                    .ok_or(StoreError::Internal)?
                    .user_prompt = Some(String::new());
                defer_publication(tx, &mut command)?;
                super::super::work::save_command(tx, &command, "pending")?;
                tx.execute(
                    "UPDATE validations SET rework_id=$1 WHERE source_id=$2 AND retired=0",
                    params![command.id.to_string(), previous.id.to_string()],
                )?;
                tx.execute(
                    "UPDATE scheduler_runs SET agent_id=$1 WHERE ticket_id=$2 AND agent_id=$3",
                    params![
                        command.id.to_string(),
                        ticket.id.to_string(),
                        previous.id.to_string()
                    ],
                )?;
                ticket.execution_command = Some(command.id);
                transition(
                    tx,
                    &mut ticket,
                    TicketState::InProgress,
                    "validation.rework_started",
                    None,
                )?;
                started += 1;
            }
            Err(
                StoreError::WorkConflict | StoreError::Invalid(_) | StoreError::RevisionConflict(_),
            ) => {
                tx.execute_batch("ROLLBACK TO priority_rework")?;
            }
            Err(error) => return Err(error),
        }
        tx.execute_batch("RELEASE priority_rework")?;
        if started == slots {
            break;
        }
    }
    Ok(started)
}
