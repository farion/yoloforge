//! Scheduler workflow pass and admission.
use super::*;

impl Store {
    pub(super) fn scheduler_tick_in(&self, project: Option<ProjectId>) -> Result<()> {
        // Inspect immutable Git objects outside the scheduler's write transaction.
        let memory_inputs = super::memory::inputs_in(self, project)?;
        let policies = self.dispatch_policies(project)?;
        // Each policy is reloaded in its own transaction before admission.
        for policy in policies {
            let mut db = self.0.background("scheduler")?;
            let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let Some(mut p) = super::scheduler_policy::load(&tx, policy)? else {
                continue;
            };
            let since = crate::unix_ms().saturating_sub(RUNNER_LEASE_MS);
            if !p.enabled {
                continue;
            }
            let paused: bool = tx.query_row(
                "SELECT paused FROM active_projects WHERE id=$1",
                [p.project_id.to_string()],
                |r| r.get(0),
            )?;
            if paused {
                continue;
            }
            // Control-plane metadata is independent of Runner availability,
            // synchronization, workspace preparation and implementation slots.
            super::routing::advance_queued_titles(&tx, &p)?;
            // Admission needs head, conflicts and runner blockers, not desktop
            // validation, integrator and checkout activity.
            let sync = super::project_sync_storage::query_base(
                &tx,
                "WHERE p.project_id=$1",
                [p.project_id.to_string()],
            )?
            .remove(&p.project_id);
            let automatic = sync.is_none();
            if let Some(sync) = &sync {
                p.runner_ids = if let Some(head) = &sync.head {
                    super::project_sync::ready(&tx, p.project_id, None, head)?
                } else {
                    Vec::new()
                };
                // A new project head affects only new assignments. Existing
                // commands retain their Runner and their immutable source pin.
            }
            let mut allowed = Vec::new();
            for runner in &p.runner_ids {
                if super::runner_identities::accepts_intents(&tx, *runner)? {
                    allowed.push(*runner);
                }
            }
            p.runner_ids = allowed;
            super::validation::recover_interrupted_snapshots(&tx, p.project_id)?;
            super::tasks::recover_stopped(&tx, p.project_id)?;
            super::validation::resume_legacy_snapshots(&tx, p.project_id)?;
            super::validation::resolve(&tx, p.project_id)?;
            tx.execute_batch("SAVEPOINT validation_start")?;
            match super::validation::start(&tx, &p) {
                Ok(()) => {}
                Err(
                    StoreError::WorkConflict
                    | StoreError::Invalid(_)
                    | StoreError::RevisionConflict(_),
                ) => tx.execute_batch("ROLLBACK TO validation_start")?,
                Err(error) => return Err(error),
            }
            tx.execute_batch("RELEASE validation_start")?;
            let priority = super::intent_actions::priority_implementations(&tx, p.project_id)?;
            let live = live_runner_hardware(&tx, since)?;
            if sync.is_none() {
                // Question handling and project controllers need a live source
                // even when all Intents are already running or waiting for input.
                refresh_automatic_runner(&tx, &mut p, &live)?;
            }
            tx.execute_batch("SAVEPOINT question_orchestration")?;
            match super::question_orchestrator::tick(&tx, &p) {
                Ok(()) => {}
                Err(
                    StoreError::WorkConflict
                    | StoreError::Invalid(_)
                    | StoreError::RevisionConflict(_),
                ) => tx.execute_batch("ROLLBACK TO question_orchestration")?,
                Err(error) => return Err(error),
            }
            tx.execute_batch("RELEASE question_orchestration")?;
            tx.execute_batch("SAVEPOINT workspace_recovery")?;
            match super::workspace_recovery::tick(&tx, &p) {
                Ok(()) => {}
                Err(
                    StoreError::WorkConflict
                    | StoreError::Invalid(_)
                    | StoreError::RevisionConflict(_),
                ) => tx.execute_batch("ROLLBACK TO workspace_recovery")?,
                Err(error) => return Err(error),
            }
            tx.execute_batch("RELEASE workspace_recovery")?;
            if automatic {
                if sync.is_none() {
                    export_portable_results(&tx, p.project_id, since)?;
                    return_portable_result(&tx, p.project_id, since)?;
                }
            }
            // Recovery may update the execution command or commission a repair.
            // Advance only our own prepared streams; never adopt a manual assignment.
            let mut preparing_cursor: Option<(i64, String)> = None;
            loop {
                let mut stmt=tx.prepare(&format!("SELECT r.ticket_id,r.stream_id,r.prepare_id,r.prompt,r.discussion,
                COALESCE(r.rowid,-1) AS run_order FROM scheduler_runs r JOIN tickets t ON t.id=r.ticket_id
                 WHERE t.project_id=$1 AND r.agent_id IS NULL
                     AND (factory_intent_lifecycle(t.status)='in_progress' OR t.status='waiting_source')
                    AND {DEPENDENCIES_READY_SQL}
                    AND ($2::bigint IS NULL OR (COALESCE(r.rowid,-1),r.ticket_id)>($2::bigint,$3::text))
                ORDER BY COALESCE(r.rowid,-1),r.ticket_id LIMIT $4"))?;
                let preparing = stmt
                    .query_map(
                        params![
                            p.project_id.to_string(),
                            preparing_cursor.as_ref().map(|c| c.0),
                            preparing_cursor.as_ref().map(|c| c.1.clone()),
                            WORK_PAGE_SIZE
                        ],
                        |r| {
                            Ok((
                                r.get::<_, String>(0)?,
                                r.get::<_, String>(1)?,
                                r.get::<_, String>(2)?,
                                r.get::<_, String>(3)?,
                                r.get::<_, bool>(4)?,
                                r.get::<_, i64>(5)?,
                            ))
                        },
                    )?
                    .collect::<std::result::Result<Vec<_>, _>>()?;
                drop(stmt);
                let Some(last) = preparing.last() else {
                    break;
                };
                preparing_cursor = Some((last.5, last.0.clone()));
                let ids = preparing
                    .iter()
                    .map(|r| r.0.parse().map_err(|_| StoreError::Internal))
                    .collect::<Result<Vec<TicketId>>>()?;
                let tickets = super::relational::tickets_for_ids(&tx, &ids)?;
                for ((_, sid, cid, prompt, discussion, _), ticket) in
                    preparing.into_iter().zip(tickets)
                {
                    let tid = ticket.id;
                    let sid: StreamId = sid.parse().map_err(|_| StoreError::Internal)?;
                    let t = &ticket;
                    let owner = super::work::stream(&tx, sid)?;
                    if !super::checkpoints::offline_seed_is_current(&tx, &owner)? {
                        let mut ticket = t.clone();
                        ticket.status = TicketState::WaitingSource;
                        super::routing::note(&tx, &mut ticket, "Vorbereiteter Auftrag benötigt einen aktuellen Projekt-Checkpoint. Quell-Runner verbinden und den aktuellen Projektstand in Synchronisation prüfen oder sichern.")?;
                        continue;
                    }
                    let latest = latest_command(&tx, sid)?;
                    let baseline = if latest.kind == CommandKind::Checkpoint {
                        super::checkpoints::load(&tx, latest.id)?
                            .is_some_and(|spec| spec.committed_only)
                    } else {
                        false
                    };
                    if !logic::preparation_complete(
                        latest.id.to_string() == cid,
                        latest.state,
                        baseline,
                    ) {
                        continue;
                    }
                    let target_git = super::routing::assigned_git(&tx, tid)?;
                    let source_ready =
                        automatic && checkpoint_runner_ready(&tx, owner.runner_id, since)?;
                    if automatic && baseline && !source_ready {
                        continue;
                    }
                    if automatic
                        && !baseline
                        && target_git.is_none()
                        && source_ready
                        && latest
                            .workspace_spec
                            .as_ref()
                            .and_then(|spec| spec.setup.as_ref())
                            .is_some()
                    {
                        tx.execute_batch("SAVEPOINT automatic_checkpoint")?;
                        match Self::enqueue_in(
                            &tx,
                            sid,
                            &EnqueueCommand {
                                request_id: RequestId::new(),
                                expected_revision: owner.revision,
                                kind: CommandKind::Checkpoint,
                                prompt: None,
                            },
                            None,
                            false,
                        ) {
                            Ok(checkpoint) => {
                                super::checkpoints::mark_committed_only(&tx, checkpoint.id)?
                            }
                            Err(
                                StoreError::WorkConflict
                                | StoreError::Invalid(_)
                                | StoreError::RevisionConflict(_),
                            ) => tx.execute_batch("ROLLBACK TO automatic_checkpoint")?,
                            Err(error) => return Err(error),
                        }
                        tx.execute_batch("RELEASE automatic_checkpoint")?;
                        continue;
                    }
                    let local_mcps = super::mcp::for_ticket(&tx, tid, t.project_id)?;
                    // A rejected transition must not prevent other projects from advancing.
                    tx.execute_batch("SAVEPOINT scheduled_start")?;
                    let pins = super::models::ticket(&tx, tid)?;
                    let repo_skills = super::skills::for_ticket(&tx, tid, t.project_id)?;
                    let followup = if discussion {
                        None
                    } else {
                        super::intent_actions::implementation_followup(&tx, tid)?
                    };
                    let has_followup = followup.is_some();
                    let prompt = if let Some(followup) = &followup {
                        format!("Continue this Intent from the current project state. The original request below is context; follow the latest user request where it differs.\n\nOriginal request:\n{prompt}\n\nLatest user request (including any attached files):\n{}", followup.prompt)
                    } else {
                        prompt
                    };
                    match Self::enqueue_with_pins(
                        &tx,
                        sid,
                        &EnqueueCommand {
                            request_id: RequestId::new(),
                            expected_revision: owner.revision,
                            kind: CommandKind::RunAgent,
                            prompt: Some(prompt),
                        },
                        None,
                        "",
                        pins.as_ref().and_then(|m| m.implementer.as_ref()),
                        Some((&repo_skills, &local_mcps)),
                        target_git,
                        discussion,
                        Some(&t.key),
                    ) {
                        Ok(mut c) => {
                            // Routing, discussion handoffs and recovery may have already
                            // augmented or rewritten the user's input before enqueueing.
                            let spec = c.agent_spec.as_mut().ok_or(StoreError::Internal)?;
                            let has_routed_context = t.prompt.as_ref().is_some_and(|original| {
                                spec.user_prompt.as_ref().unwrap_or(&spec.prompt) != original
                            });
                            if has_routed_context {
                                spec.user_prompt = t.prompt.clone();
                            }
                            if discussion {
                                if let Some(followup) =
                                    super::manual_sessions::queued_discussion_prompt(&tx, tid)?
                                {
                                    spec.user_prompt = Some(followup.prompt);
                                    spec.images.extend(followup.images);
                                    spec.files.extend(followup.files);
                                }
                                super::manual_sessions::start_discussion(&tx, &mut c, tid)?;
                            } else {
                                if let Some(followup) = followup {
                                    spec.user_prompt = Some(followup.prompt);
                                    spec.images.extend(followup.images);
                                    spec.files.extend(followup.files);
                                }
                                super::validation::defer_publication(&tx, &mut c)?;
                                if has_routed_context || has_followup {
                                    super::work::save_command(&tx, &c, "pending")?;
                                }
                            }
                            let mut ticket = t.clone();
                            if discussion {
                                ticket.status = TicketState::DiscussionPreparing;
                                ticket.routing_note = DISCUSSION_OPEN_NOTE.into();
                            } else {
                                ticket.routing_note.clear();
                            }
                            ticket.execution_command = Some(c.id);
                            save_ticket(&tx, &mut ticket)?;
                            tx.execute(
                                "UPDATE scheduler_runs SET agent_id=$1 WHERE ticket_id=$2",
                                params![c.id.to_string(), tid.to_string()],
                            )?;
                            event(&tx, "scheduler.started", tid.to_string(), &c)?;
                        }
                        Err(StoreError::Invalid(reason))
                            if super::token_budgets::budget_reason(reason) =>
                        {
                            tx.execute_batch("ROLLBACK TO scheduled_start")?;
                            let mut ticket = t.clone();
                            super::routing::note(&tx,&mut ticket,"Tokenbudget blockiert: Limit erreicht oder Verbrauch unvollstaendig. Projektverbrauch (u) und Tokenlimits (b) pruefen.")?;
                        }
                        Err(StoreError::Invalid(reason)) if has_followup => {
                            tx.execute_batch("ROLLBACK TO scheduled_start")?;
                            let mut ticket = t.clone();
                            super::routing::note(
                                &tx,
                                &mut ticket,
                                &format!("Implementer kann nicht starten: {reason}"),
                            )?;
                        }
                        Err(
                            StoreError::WorkConflict
                            | StoreError::Invalid(_)
                            | StoreError::RevisionConflict(_),
                        ) => {
                            tx.execute_batch("ROLLBACK TO scheduled_start")?;
                        }
                        Err(e) => return Err(e),
                    }
                    tx.execute_batch("RELEASE scheduled_start")?;
                }
            }
            if let Some(mut active) =
                capacity_for_pending_work(admission_needed(&tx, p.project_id)?, || {
                    capacity(&tx, p.project_id)
                })?
            {
                if p.runner_ids.is_empty() {
                    let any_runner=tx.query_row("SELECT EXISTS(SELECT 1 FROM live_automatic_runners l
                         WHERE l.seen_ms>=$1 AND NOT EXISTS(
                             SELECT 1 FROM runner_identities i WHERE i.id=l.runner_id AND i.no_intents))",
                         [since],|r|r.get::<_,bool>(0))?;
                    let (state, note) = assignment_blocker(
                        sync.as_ref(),
                        any_runner,
                        active >= p.max_parallel as usize,
                    );
                    // Report a real Git conflict, including one that appears while
                    // intents already wait. Normal synchronization needs no log line.
                    let mut cursor: Option<String> = None;
                    loop {
                        let mut statement=tx.prepare("SELECT t.id FROM tickets t WHERE t.project_id=$1
                            AND NOT t.draft AND factory_intent_lifecycle(t.status) IN ('backlog','ready')
                            AND t.status IN ('backlog','ready','waiting_source','waiting_synchronization',
                                'waiting_runner','waiting_capacity','source_unavailable','source_git_conflict')
                            AND (t.status<>$2 OR t.routing_note<>$5)
                            AND ($3::text IS NULL OR t.id>$3) ORDER BY t.id LIMIT $4")?;
                        let ids = statement
                            .query_map(
                                params![
                                    p.project_id.to_string(),
                                    state.code(),
                                    cursor,
                                    WORK_PAGE_SIZE,
                                    note
                                ],
                                |r| r.get::<_, String>(0),
                            )?
                            .collect::<pg::Result<Vec<_>>>()?;
                        let Some(last) = ids.last() else {
                            break;
                        };
                        cursor = Some(last.clone());
                        let ids = ids
                            .into_iter()
                            .map(|id| id.parse().map_err(|_| StoreError::Internal))
                            .collect::<Result<Vec<TicketId>>>()?;
                        for mut ticket in super::relational::tickets_for_ids(&tx, &ids)? {
                            ticket.status = state;
                            super::routing::note(&tx, &mut ticket, &note)?;
                        }
                    }
                    tx.commit()?;
                    continue;
                }
                active += super::validation::dispatch(
                    &tx,
                    p.project_id,
                    (p.max_parallel as usize).saturating_sub(active),
                )?;
                let mut counts = runner_load(&tx)?;
                let mut cursor = None;
                loop {
                    // Keep queued Intents' capacity status current even while every
                    // slot is occupied. These are metadata-only, bounded pages.
                    let slots = (p.max_parallel as usize).saturating_sub(active);
                    let ready = ready_page(
                        &tx,
                        p.project_id,
                        &priority,
                        cursor.as_ref(),
                        if slots == 0 { WORK_PAGE_SIZE } else { slots },
                    )?;
                    let Some(last) = ready.last() else {
                        break;
                    };
                    cursor = Some(last.clone());
                    let ids = ready
                        .iter()
                        .map(|candidate| candidate.id)
                        .collect::<Vec<_>>();
                    let tickets = super::relational::tickets_for_ids(&tx, &ids)?;
                    for (candidate, mut t) in ready.into_iter().zip(tickets) {
                        if t.execution_command.is_none() && t.session_prompt_request.is_some() {
                            t.requested_session = None;
                            t.session_prompt_request = None;
                            t.status = TicketState::Ready;
                            super::routing::note(&tx, &mut t, "")?;
                        }
                        if candidate.assigned {
                            continue;
                        }
                        if !capacity_available(&tx, p.project_id, None)? {
                            if logic::capacity_wait(t.status) {
                                t.status = TicketState::WaitingCapacity;
                                super::routing::note(&tx,&mut t,&format!(
                             "Alle {} parallelen Ausführungsplätze dieses Projekts sind belegt; die Factory startet den Intent automatisch, sobald ein Platz frei wird.",
                             p.max_parallel))?;
                            }
                            continue;
                        }
                        let conversion_seed = super::directs::conversion_seed(&tx, t.id)?;
                        let local_only = super::models::ticket_requires_local(&tx, &t)?;
                        let portable = if sync.is_none()
                            && conversion_seed.is_none()
                            && (automatic || t.requested_runner.is_some())
                        {
                            portable_source(&tx, p.project_id, since)?
                        } else {
                            None
                        };
                        let (runner, seed) = if let Some(runner) = t.requested_runner {
                            if !super::runner_identities::accepts_intents(&tx, runner)? {
                                t.status = TicketState::RunnerIncompatible;
                                super::routing::note(&tx,&mut t,
                              "Der fest zugeordnete Runner nimmt keine neuen Intents an. Einen Ausführungsrunner oder Auto Runner wählen.")?;
                                continue;
                            }
                            if local_only
                                && live.contains_key(&runner)
                                && !super::models::claude_ticket_ready(&tx, &t, runner)?
                            {
                                t.status = TicketState::ModelProblem;
                                super::routing::note(&tx,&mut t,"Das ausgewählte Claude-Modell ist auf dem fest zugeordneten Runner nicht verfügbar.")?;
                                continue;
                            }
                            let ready: bool = tx.query_row(
                                "SELECT EXISTS(SELECT 1 FROM live_automatic_runners r
                         JOIN runner_identities i ON i.id=r.runner_id AND NOT i.removed
                          WHERE r.runner_id=$1 AND r.seen_ms>=$2)",
                                params![runner.to_string(), since],
                                |r| r.get(0),
                            )?;
                            if !ready {
                                let removed:bool=tx.query_row("SELECT NOT EXISTS(SELECT 1 FROM runner_identities WHERE id=$1 AND NOT removed)",
                               [runner.to_string()],|r|r.get(0))?;
                                t.status = if removed {
                                    TicketState::RunnerUnavailable
                                } else {
                                    TicketState::WaitingRunner
                                };
                                let note = if removed {
                                    "Der fest zugeordnete Runner wurde entfernt; einen anderen Runner oder Auto Runner wählen.".into()
                                } else {
                                    format!("Die Ausführung wartet auf die Verbindung mit Runner {runner}.")
                                };
                                super::routing::note(&tx, &mut t, &note)?;
                                continue;
                            }
                            let project = super::relational::load_project(&tx, p.project_id)?;
                            let seed = if sync.is_some() {
                                if !p.runner_ids.contains(&runner) {
                                    t.status = TicketState::WaitingSource;
                                    super::routing::note(&tx, &mut t, "")?;
                                    continue;
                                }
                                conversion_seed
                            } else if conversion_seed.is_some() {
                                conversion_seed
                            } else if let Some((project, source, _)) = portable {
                                let Some(seed) = super::checkpoints::offline_project_seed(
                                    &tx, &project, &source,
                                )?
                                else {
                                    t.status = TicketState::SourceUnavailable;
                                    super::routing::note(&tx,&mut t,"Der benötigte Projekt-Checkpoint fehlt; die Factory prüft die gespeicherte Projektquelle erneut.")?;
                                    continue;
                                };
                                Some(seed)
                            } else {
                                if (project.setup.is_some()
                                    && !project.runner_bindings.contains_key(&runner))
                                    || !has_runner_repository_source(&tx, &project, runner)?
                                {
                                    t.status = TicketState::SourceUnavailable;
                                    super::routing::note(&tx,&mut t,"Die gespeicherte Projektquelle ist dem gewählten Runner nicht zugeordnet; die Factory prüft die Zuordnung erneut.")?;
                                    continue;
                                }
                                None
                            };
                            if seed.is_some() && !checkpoint_runner_ready(&tx, runner, since)? {
                                t.status = TicketState::RunnerIncompatible;
                                super::routing::note(&tx,&mut t,"Der gewählte Runner kann den Projekt-Checkpoint noch nicht laden. Runner aktualisieren oder eine andere Zuordnung wählen.")?;
                                continue;
                            }
                            (runner, seed)
                        } else if let Some((project, source, offline)) = portable {
                            let Some(seed) =
                                super::checkpoints::offline_project_seed(&tx, &project, &source)?
                            else {
                                t.status = TicketState::SourceUnavailable;
                                super::routing::note(&tx, &mut t, "Der benötigte Projekt-Checkpoint fehlt; die Factory prüft die gespeicherte Projektquelle erneut.")?;
                                continue;
                            };
                            let runner = automatic_target(
                                &tx,
                                offline.then_some(source.runner_id),
                                &t,
                                &live,
                                &counts,
                            )?;
                            let Some(runner) = runner else {
                                t.status = TicketState::WaitingRunner;
                                super::routing::note(&tx, &mut t, "")?;
                                continue;
                            };
                            (runner, Some(seed))
                        } else {
                            let mut eligible = Vec::new();
                            let source_project = if sync.is_none() && conversion_seed.is_none() {
                                Some(super::relational::load_project(&tx, p.project_id)?)
                            } else {
                                None
                            };
                            let candidates = if automatic && conversion_seed.is_none() {
                                live.keys().copied().collect()
                            } else {
                                p.runner_ids.clone()
                            };
                            let mut missing_source = false;
                            for runner in candidates {
                                if !super::runner_identities::accepts_intents(&tx, runner)? {
                                    continue;
                                }
                                // Old fixed policies may have no presence record yet. A
                                // known runner that went away must not win on stale data.
                                if !live.contains_key(&runner) && (sync.is_some() || automatic || tx.query_row(
                             "SELECT EXISTS(SELECT 1 FROM automatic_runner_contacts WHERE runner_id=$1)",
                             [runner.to_string()], |r| r.get::<_, bool>(0))?) {
                             continue;
                         }
                                if (local_only
                                    && !super::models::claude_ticket_ready(&tx, &t, runner)?)
                                    || (conversion_seed.is_some()
                                        && !checkpoint_runner_ready(&tx, runner, since)?)
                                {
                                    continue;
                                }
                                if let Some(project) = &source_project {
                                    if (project.setup.is_some()
                                        && (!automatic || is_local_repository(&project.repository))
                                        && !project.runner_bindings.contains_key(&runner))
                                        || !has_runner_repository_source(&tx, project, runner)?
                                    {
                                        missing_source = true;
                                        continue;
                                    }
                                }
                                eligible.push(runner);
                            }
                            let Some(runner) = strongest_runner(eligible, &live, &counts) else {
                                t.status = if missing_source {
                                    TicketState::SourceUnavailable
                                } else if live.is_empty() {
                                    TicketState::WaitingRunner
                                } else if local_only {
                                    TicketState::ModelProblem
                                } else {
                                    TicketState::WaitingRunner
                                };
                                let note = if missing_source {
                                    "Projektquelle für die verfügbaren Runner fehlt. Repository in den Projekteinstellungen anbinden.".into()
                                } else if local_only {
                                    "Wartet auf einen Runner mit dem ausgewählten Claude-Modell."
                                        .into()
                                } else {
                                    String::new()
                                };
                                super::routing::note(&tx, &mut t, &note)?;
                                continue;
                            };
                            (runner, conversion_seed)
                        };
                        let mut prompt = t.prompt.clone().unwrap_or_else(|| {
                            embedded_prompt!(
                                "implementer/work-on-ticket.md",
                                id = t.id,
                                title = t.title,
                                description = t.description,
                                acceptance_criteria = t.acceptance_criteria
                            )
                        });
                        if t.session_prompt_request.is_none()
                            && prompt.trim().is_empty()
                            && (!t.images.is_empty() || !t.files.is_empty())
                        {
                            prompt = embedded_prompt!("implementer/attachment-task.md").into();
                        }
                        let goal = t.title.chars().take(60).collect::<String>();
                        if seed.is_none() && sync.is_none() {
                            let project = super::relational::load_project(&tx, p.project_id)?;
                            if !has_runner_repository_source(&tx, &project, runner)? {
                                t.status = TicketState::WaitingSource;
                                super::routing::note(&tx, &mut t,
                            "Projektquelle fehlt. Runner-Zuordnung und Repositorypfad des ausgewählten Runners in den Projekteinstellungen prüfen und korrigieren.")?;
                                continue;
                            }
                        }
                        let before_routing = t.clone();
                        tx.execute_batch("SAVEPOINT routing_evaluation")?;
                        let route = (|| super::routing::route(&tx, &mut t))();
                        let routed = match route {
                            Ok(route) => route,
                            Err(StoreError::Invalid(reason))
                                if super::token_budgets::budget_reason(reason) =>
                            {
                                tx.execute_batch("ROLLBACK TO routing_evaluation")?;
                                t = before_routing.clone();
                                t.status = TicketState::TokenLimit;
                                super::routing::note(&tx,&mut t,"Orchestrierungs-Tokenbudget blockiert: Projektverbrauch (u) und Tokenlimits (b) pruefen.")?;
                                super::routing::Route::Pending
                            }
                            Err(StoreError::Invalid(reason)) => {
                                tx.execute_batch("ROLLBACK TO routing_evaluation")?;
                                t = before_routing.clone();
                                t.status = TicketState::DispatchBlocked;
                                super::routing::note(&tx, &mut t, reason)?;
                                super::routing::Route::Pending
                            }
                            Err(StoreError::WorkConflict | StoreError::RevisionConflict(_)) => {
                                tx.execute_batch("ROLLBACK TO routing_evaluation")?;
                                t = before_routing;
                                t.status = TicketState::DispatchRetry;
                                super::routing::note(&tx, &mut t, "")?;
                                super::routing::Route::Pending
                            }
                            Err(e) => return Err(e),
                        };
                        tx.execute_batch("RELEASE routing_evaluation")?;
                        let mut direct_git = None;
                        match routed {
                            super::routing::Route::Pending => continue,
                            super::routing::Route::Session(root) => {
                                if seed.is_some() {
                                    t.status = TicketState::WaitingSession;
                                    super::routing::note(&tx, &mut t, "Ursprünglichen Runner verbinden und dessen native Session fortsetzen oder ausdrücklich eine andere Session wählen lassen. Native Sessions werden nicht auf andere Runner umgeleitet.")?;
                                    continue;
                                }
                                if super::routing::continue_task(&tx, &mut t, root, &prompt)?
                                    .is_some()
                                {
                                    active = capacity(&tx, p.project_id)?;
                                    // A continuation reuses its stream reservation. Reload
                                    // facts instead of treating every prompt as a new slot.
                                    counts = runner_load(&tx)?;
                                }
                                continue;
                            }
                            super::routing::Route::New | super::routing::Route::Discussion => {}
                            super::routing::Route::TargetGit {
                                worktree_prompt,
                                git,
                            } => {
                                let project = super::relational::load_project(&tx, t.project_id)?;
                                if seed.is_some()
                                    || !project.setup.as_ref().is_some_and(|s| {
                                        std::path::Path::new(&s.repository_source).is_absolute()
                                    })
                                    || !project
                                        .runner_bindings
                                        .get(&runner)
                                        .is_some_and(|b| b.repository_path.is_empty())
                                {
                                    t.status = TicketState::WaitingSource;
                                    super::routing::note(&tx, &mut t, "Git-Schritte benötigen einen lokalen Ziel-Checkout. Auf dem zugeordneten Runner einen Checkout einrichten und dessen Repositorypfad in den Projekteinstellungen korrigieren.")?;
                                    continue;
                                }
                                if let Some(work) = worktree_prompt {
                                    prompt = work;
                                } else {
                                    direct_git = Some(git);
                                }
                                super::routing::note(
                                    &tx,
                                    &mut t,
                                    "Orchestrator: Git-Schritte laufen im Ziel-Checkout",
                                )?;
                            }
                        }
                        let resumed_seq: Option<u64> = tx
                            .query_row(
                                "SELECT e.sequence
                    FROM events e WHERE e.aggregate_id=$1 AND e.kind='task.workspace_requeued'
                    AND NOT EXISTS(SELECT 1 FROM events n WHERE n.aggregate_id=e.aggregate_id
                     AND n.kind IN ('scheduler.started','intent.action','task.saved') AND n.sequence>e.sequence)
                    ORDER BY sequence DESC NULLS LAST LIMIT 1",
                                [t.id.to_string()],
                                |row| row.get(0),
                            )
                            .optional()?;
                        if let Some(seq) = resumed_seq {
                            if let Some(val) =
                                super::structured_storage::event_payloads_by_sequences(&tx, &[seq])?
                                    .remove(&seq)
                            {
                                if let Some(resumed_prompt) =
                                    val.get("prompt").and_then(|v| v.as_str())
                                {
                                    prompt = resumed_prompt.to_owned();
                                }
                            }
                        }
                        let context_kind = match t.status {
                            TicketState::DiscussionQueued => Some("discussion.restart"),
                            TicketState::ImplementationQueued => Some("discussion.implement"),
                            _ => None,
                        };
                        if let Some(kind) = context_kind {
                            if let Some(context) =
                                super::manual_sessions::queued_discussion_context(&tx, t.id, kind)?
                            {
                                prompt = if kind == "discussion.implement" {
                                    embedded_prompt!(
                                        "implementer/discussion-handoff.md",
                                        prompt = prompt,
                                        context = context
                                    )
                                } else {
                                    embedded_prompt!(
                                        "discussion/restart.md",
                                        prompt = prompt,
                                        context = context
                                    )
                                };
                                if kind == "discussion.restart" {
                                    if let Some(followup) =
                                        super::manual_sessions::queued_discussion_prompt(&tx, t.id)?
                                    {
                                        prompt.push_str("\n\nNew user message:\n");
                                        prompt.push_str(&followup.prompt);
                                    }
                                }
                            }
                        }
                        let mut stream = Self::create_stream_in(
                            &tx,
                            &CreateStream {
                                request_id: RequestId::new(),
                                project_id: p.project_id,
                                runner_id: runner,
                                goal,
                                ticket_ids: vec![t.id],
                            },
                        )?;
                        super::checkpoints::seed_stream(&tx, &mut stream, seed.as_ref())?;
                        let direct = direct_git.is_some();
                        let c = Self::enqueue_with_pins(
                            &tx,
                            stream.id,
                            &EnqueueCommand {
                                request_id: RequestId::new(),
                                expected_revision: stream.revision,
                                kind: if direct {
                                    CommandKind::TargetGit
                                } else {
                                    CommandKind::PrepareWorkspace
                                },
                                prompt: None,
                            },
                            None,
                            "",
                            None,
                            None,
                            direct_git,
                            false,
                            direct.then_some(t.key.as_str()),
                        )?;
                        let discussion = t.status.is_discussion();
                        tx.execute("INSERT INTO scheduler_runs(ticket_id,stream_id,prepare_id,prompt,agent_id,discussion) VALUES($1,$2,$3,$4,$5,$6)",params![t.id.to_string(),stream.id.to_string(),c.id.to_string(),prompt,direct.then(|| c.id.to_string()),discussion])?;
                        t.status = if discussion {
                            TicketState::DiscussionPreparing
                        } else {
                            TicketState::ImplementationPreparing
                        };
                        t.execution_command = Some(c.id);
                        if !discussion && !direct {
                            t.routing_note.clear();
                        }
                        save_ticket(&tx, &mut t)?;
                        active += 1;
                        counts.entry(runner).or_default().intents += 1;
                        event(
                            &tx,
                            "scheduler.assigned",
                            t.id.to_string(),
                            &serde_json::json!({"ticket":t.id,"stream":stream.id,"runner":runner,"policy_revision":p.revision}),
                        )?;
                    }
                }
            }
            // Same tick as dispatch, including when all Implementer slots are full.
            tx.execute_batch("SAVEPOINT memory_extraction")?;
            match super::memory::tick(&tx, &p, memory_inputs.get(&p.project_id)) {
                Ok(()) => {}
                Err(
                    StoreError::WorkConflict
                    | StoreError::Invalid(_)
                    | StoreError::RevisionConflict(_),
                ) => tx.execute_batch("ROLLBACK TO memory_extraction")?,
                Err(error) => return Err(error),
            }
            tx.execute_batch("RELEASE memory_extraction")?;
            tx.commit()?;
        }
        Ok(())
    }
}
