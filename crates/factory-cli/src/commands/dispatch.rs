use super::*;

pub async fn execute(client: &FactoryClient, command: Command, before: Option<&str>) -> Result<()> {
    match command {
        Command::Scheduler { project } => print(&client.scheduler_policy(project).await?),
        Command::SchedulerSet {
            project,
            expected_revision,
            enabled,
            runner,
            max_parallel,
            request_id,
        } => print(
            &client
                .set_scheduler(
                    project,
                    &SetScheduler {
                        request_id: request_id.unwrap_or_default(),
                        expected_revision: Revision(expected_revision),
                        enabled,
                        runner_ids: runner,
                        max_parallel,
                    },
                )
                .await?,
        ),
        Command::Ticket {
            command:
                TicketCommand::Dependencies {
                    id,
                    expected_revision,
                    depends_on,
                    request_id,
                },
        } => print(
            &client
                .set_dependencies(
                    id,
                    &SetDependencies {
                        request_id: request_id.unwrap_or_default(),
                        expected_revision: Revision(expected_revision),
                        depends_on,
                    },
                )
                .await?,
        ),
        Command::Review { id } => print(&client.review_job(id).await?),
        Command::Stream {
            command:
                StreamCommand::Review {
                    id,
                    expected_revision,
                    checkpoint,
                    expected_target_commit,
                    request_id,
                },
        } => print(
            &client
                .request_review(
                    id,
                    &RequestReview {
                        request_id: request_id.unwrap_or_default(),
                        expected_revision: Revision(expected_revision),
                        checkpoint_command: checkpoint,
                        expected_target_commit,
                    },
                )
                .await?,
        ),
        Command::Stream {
            command:
                StreamCommand::Integrate {
                    id,
                    expected_revision,
                    review,
                    request_id,
                },
        } => print(
            &client
                .request_integration(
                    id,
                    &RequestIntegration {
                        request_id: request_id.unwrap_or_default(),
                        expected_revision: Revision(expected_revision),
                        review_command: review,
                    },
                )
                .await?,
        ),
        Command::Stream {
            command:
                StreamCommand::Handoff {
                    id,
                    expected_revision,
                    checkpoint,
                    runner,
                    reason,
                    request_id,
                },
        } => print(
            &client
                .handoff(
                    id,
                    &HandoffStream {
                        request_id: request_id.unwrap_or_default(),
                        expected_revision: Revision(expected_revision),
                        checkpoint_command: checkpoint,
                        target_runner: runner,
                        reason,
                    },
                )
                .await?,
        ),
        Command::Stream {
            command:
                StreamCommand::Checkpoint {
                    id,
                    expected_revision,
                    request_id,
                },
        } => print(
            &client
                .enqueue(
                    id,
                    &EnqueueCommand {
                        request_id: request_id.unwrap_or_default(),
                        expected_revision: Revision(expected_revision),
                        kind: CommandKind::Checkpoint,
                        prompt: None,
                    },
                )
                .await?,
        ),
        Command::Checkpoint { id } => print(&client.checkpoint(id).await?),
        Command::Terminate {
            id,
            expected_stream_revision,
            container_id,
            started_at,
            reason,
            previous_request,
            request_id,
        } => print(
            &client
                .request_termination(
                    id,
                    &RequestTermination {
                        request_id: request_id.unwrap_or_default(),
                        expected_stream_revision: Revision(expected_stream_revision),
                        runtime: RuntimeRef {
                            container_id,
                            started_at,
                        },
                        previous_request,
                        reason,
                    },
                )
                .await?,
        ),
        Command::Termination { id } => print(&client.termination(id).await?),
        Command::Supervisor { project } => print(&client.supervisor_policy(project).await?),
        Command::SupervisorHistory { project } => {
            print(&client.supervisor_evaluations(project).await?)
        }
        Command::SupervisorSet {
            project,
            stream,
            expected_revision,
            enabled,
            evaluation_budget,
            interval_seconds,
            request_id,
        } => print(
            &client
                .set_supervisor(
                    project,
                    &SetSupervisor {
                        request_id: request_id.unwrap_or_default(),
                        expected_revision: Revision(expected_revision),
                        stream_id: stream,
                        enabled,
                        evaluation_budget,
                        interval_seconds,
                    },
                )
                .await?,
        ),
        Command::CloseSession {
            id,
            expected_stream_revision,
            reason,
            request_id,
        } => print(
            &client
                .close_session(
                    id,
                    &CloseSession {
                        request_id: request_id.unwrap_or_default(),
                        expected_stream_revision: Revision(expected_stream_revision),
                        reason,
                    },
                )
                .await?,
        ),
        Command::SessionClosure { id } => print(&client.session_closure(id).await?),
        Command::Stream {
            command:
                StreamCommand::Continue {
                    id,
                    expected_revision,
                    previous_command,
                    prompt,
                    request_id,
                },
        } => print(
            &client
                .continue_agent(
                    id,
                    &ContinueAgent {
                        request_id: request_id.unwrap_or_default(),
                        expected_revision: Revision(expected_revision),
                        previous_command_id: previous_command,
                        prompt,
                    },
                )
                .await?,
        ),
        Command::Compact {
            id,
            expected_stream_revision,
            reason,
            request_id,
        } => print(
            &client
                .request_compaction(
                    id,
                    &RequestCompaction {
                        request_id: request_id.unwrap_or_default(),
                        expected_stream_revision: Revision(expected_stream_revision),
                        reason,
                    },
                )
                .await?,
        ),
        Command::Compaction { id } => print(&client.compaction(id).await?),
        Command::Archive {
            id,
            output,
            attachments,
        } => {
            use std::io::Write;
            let mut page = client.archive(id, 0, None).await?;
            let mut file = private_file(&output)?;
            let mut files = attachments
                .as_ref()
                .map(|p| archive_files::Export::new(p))
                .transpose()?;
            let status = page.status.clone();
            let termination = page.termination.clone();
            let through = Some(status.as_ref().map_or(0, |v| v.revision));
            writeln!(
                file,
                "{}",
                serde_json::json!({"command_id":id,"status":status,"termination":termination,"format":"yoloforge-archive-v1"})
            )?;
            let mut after = 0;
            let mut count = 0;
            loop {
                if page.entries.is_empty() {
                    break;
                }
                anyhow::ensure!(page.next_after > after, "Archive cursor did not advance");
                for entry in page.entries {
                    if let Some(files) = &mut files {
                        files.entry(&entry)?;
                    }
                    writeln!(file, "{}", serde_json::to_string(&entry)?)?;
                    count += 1;
                }
                after = page.next_after;
                page = client.archive(id, after, through).await?;
            }
            writeln!(
                file,
                "{}",
                serde_json::json!({"export_complete":true,"versions":count,"through_revision":through})
            )?;
            file.sync_all()?;
            if let Some(files) = &mut files {
                files.supplemental(client, id, through, None).await?;
                files.finish()?;
            }
            print(
                &serde_json::json!({"output":output,"versions":count,"attachments":attachments,"files_extracted":files.as_ref().map(|f|f.count),"files_unavailable":files.as_ref().map(|f|f.unavailable),"final_scan_complete":status.is_some_and(|v|v.final_scan_complete) && termination.as_ref().is_none_or(|t|!t.archive_may_be_incomplete),"termination":termination}),
            )
        }
        Command::Usage { project } => print(&client.project_usage(project).await?),
        Command::TokenBudget { command } => match command {
            TokenBudgetCommand::Show { project } => print(&client.token_budget(project).await?),
            TokenBudgetCommand::Set {
                project,
                expected_revision,
                work,
                orchestration,
                memory,
                request_id,
            } => {
                let body = SetTokenBudget {
                    request_id: request_id.unwrap_or_default(),
                    expected_revision: Revision(expected_revision),
                    limits: TokenLimits {
                        work: token_limit(&work)?,
                        orchestration: token_limit(&orchestration)?,
                        memory: token_limit(&memory)?,
                    },
                };
                print(&client.set_token_budget(project, &body).await?)
            }
        },
        Command::Knowledge { command } => match command {
            KnowledgeCommand::Show { id } => print(&client.knowledge_note(id).await?),
            KnowledgeCommand::Add {
                branch,
                supersedes,
                supersedes_revision,
                project,
                ticket,
                title,
                content,
                source,
                source_command,
                priority,
                request_id,
            } => print(
                &client
                    .create_knowledge(&CreateKnowledge {
                        branch,
                        supersedes: supersedes.zip(supersedes_revision).map(|(id, revision)| {
                            SupersedeKnowledge {
                                id,
                                expected_revision: Revision(revision),
                            }
                        }),
                        request_id: request_id.unwrap_or_default(),
                        project_id: project,
                        ticket_id: ticket,
                        title,
                        content,
                        source,
                        source_command,
                        priority,
                    })
                    .await?,
            ),
            KnowledgeCommand::List { project } => print(&client.knowledge(project).await?),
            KnowledgeCommand::Context {
                branch,
                project,
                ticket,
                budget_bytes,
            } => print(
                &client
                    .knowledge_context_for_branch(project, ticket, branch.as_deref(), budget_bytes)
                    .await?,
            ),
            KnowledgeCommand::Retire {
                id,
                expected_revision,
                request_id,
            } => print(
                &client
                    .retire_knowledge(
                        id,
                        &RetireKnowledge {
                            request_id: request_id.unwrap_or_default(),
                            expected_revision: Revision(expected_revision),
                        },
                    )
                    .await?,
            ),
        },
        Command::Repository { command } => repository::execute(client, command).await,
        Command::Device { command } => {
            use std::io::Write;
            match command {
                DeviceCommand::List => print(&client.devices().await?),
                DeviceCommand::Revoke { id } => print(&client.revoke_device(id).await?),
                DeviceCommand::Create {
                    name,
                    role,
                    runner,
                    output,
                } => {
                    let mut file = private_file(&output)?;
                    let role = serde_json::from_value(serde_json::Value::String(role))?;
                    let credential = client
                        .create_device(&CreateDevice {
                            name,
                            role,
                            runner_id: runner,
                        })
                        .await?;
                    writeln!(file, "{}", credential.token)?;
                    file.sync_all()?;
                    print(&credential.device)
                }
            }
        }
        Command::Project {
            command:
                ProjectCommand::Update {
                    id,
                    expected_revision,
                    name,
                    repository,
                    base_branch,
                    request_id,
                },
        } => print(
            &client
                .update_project(
                    id,
                    &UpdateProject {
                        logo: None,
                        runner_mapping: None,
                        key: None,
                        request_id: request(request_id),
                        expected_revision: Revision(expected_revision),
                        name,
                        repository,
                        base_branch,
                    },
                )
                .await?,
        ),
        Command::Stream {
            command:
                StreamCommand::Pause {
                    id,
                    expected_revision,
                    request_id,
                },
        } => print(
            &client
                .set_control(
                    id,
                    &SetControl {
                        request_id: request(request_id),
                        expected_revision: Revision(expected_revision),
                        action: ControlAction::Pause,
                    },
                )
                .await?,
        ),
        Command::Stream {
            command:
                StreamCommand::RetryControl {
                    id,
                    expected_revision,
                    previous_request,
                    proof_file,
                    reason,
                    request_id,
                },
        } => print(
            &client
                .retry_control(
                    id,
                    &RetryControl {
                        request_id: request_id.unwrap_or_default(),
                        expected_revision: Revision(expected_revision),
                        previous_request,
                        expected_proof: serde_json::from_slice(&std::fs::read(proof_file)?)?,
                        reason,
                    },
                )
                .await?,
        ),
        Command::Stream {
            command:
                StreamCommand::Resume {
                    id,
                    expected_revision,
                    request_id,
                },
        } => print(
            &client
                .set_control(
                    id,
                    &SetControl {
                        request_id: request(request_id),
                        expected_revision: Revision(expected_revision),
                        action: ControlAction::Resume,
                    },
                )
                .await?,
        ),
        Command::Question {
            command: QuestionCommand::List { command },
        } => {
            print(&client.list_questions(command,before).await?)
        }
        Command::Question {
            command:
                QuestionCommand::Answer {
                    id,
                    answer_json,
                    decision,
                    request_id,
                },
        } => {
            let answer = if let Some(decision) = decision {
                serde_json::json!({"decision":decision})
            } else {
                serde_json::from_str(&answer_json.unwrap_or_default())?
            };
            print(
                &client
                    .answer_question(
                        id,
                        &AnswerQuestion {
                            request_id: request(request_id),
                            legacy_revision: None,
                            answer,
                        },
                    )
                    .await?,
            )
        }
        Command::Project {
            command:
                ProjectCommand::Configure {
                    id,
                    expected_revision,
                    toolchain,
                    start_command,
                    test_command,
                    provider,
                    model,
                    context_tokenizer,
                    knowledge_tokens,
                    request_id,
                },
        } => print(
            &client
                .update_profile(
                    id,
                    &UpdateProfile {
                        request_id: request(request_id),
                        expected_revision: Revision(expected_revision),
                        profile: ExecutionProfile {
                            context_planning: context_tokenizer
                                .map(|tokenizer| {
                                    Ok::<_, anyhow::Error>(ContextPlanning {
                                        tokenizer: serde_json::from_value(
                                            serde_json::Value::String(tokenizer),
                                        )?,
                                        knowledge_tokens: knowledge_tokens.ok_or_else(|| {
                                            anyhow::anyhow!("Knowledge token budget required")
                                        })?,
                                    })
                                })
                                .transpose()?,
                            toolchain,
                            start_command,
                            test_command,
                            provider_id: provider,
                            model_id: model,
                        },
                    },
                )
                .await?,
        ),
        Command::Stream {
            command:
                StreamCommand::Run {
                    id,
                    expected_revision,
                    prompt,
                    request_id,
                },
        } => print(
            &client
                .enqueue(
                    id,
                    &EnqueueCommand {
                        request_id: request(request_id),
                        expected_revision: Revision(expected_revision),
                        kind: CommandKind::RunAgent,
                        prompt: Some(prompt),
                    },
                )
                .await?,
        ),
        Command::Stream {
            command:
                StreamCommand::Prepare {
                    id,
                    expected_revision,
                    request_id,
                },
        } => print(
            &client
                .enqueue(
                    id,
                    &EnqueueCommand {
                        request_id: request(request_id),
                        expected_revision: Revision(expected_revision),
                        kind: CommandKind::PrepareWorkspace,
                        prompt: None,
                    },
                )
                .await?,
        ),
        Command::Stream {
            command: StreamCommand::List { project },
        } => {
            print(&client.list_streams(project,before).await?)
        }
        Command::Stream {
            command:
                StreamCommand::Create {
                    project,
                    goal,
                    runner,
                    ticket,
                    request_id,
                },
        } => print(
            &client
                .create_stream(&CreateStream {
                    request_id: request(request_id),
                    project_id: project,
                    goal,
                    runner_id: runner,
                    ticket_ids: ticket,
                })
                .await?,
        ),
        Command::Stream {
            command:
                StreamCommand::Check {
                    id,
                    expected_revision,
                    request_id,
                },
        } => print(
            &client
                .enqueue(
                    id,
                    &EnqueueCommand {
                        request_id: request(request_id),
                        expected_revision: Revision(expected_revision),
                        kind: CommandKind::CheckOpenCode,
                        prompt: None,
                    },
                )
                .await?,
        ),
        Command::Commands { stream } => {
            print(&client.list_commands(stream,before).await?)
        }
        Command::Project {
            command: ProjectCommand::List,
        } => print(&client.list_projects(before).await?),
        Command::Project {
            command:
                ProjectCommand::Create {
                    name,
                    repository,
                    base_branch,
                    request_id,
                },
        } => print(
            &client
                .create_project(&CreateProject {
                    logo: None,
                    runner_mapping: None,
                    key: None,
                    request_id: request(request_id),
                    name,
                    repository,
                    base_branch,
                })
                .await?,
        ),
        Command::Ticket {
            command: TicketCommand::List { project },
        } => {
            print(&client.list_tickets(project,before).await?)
        }
        Command::Ticket {
            command:
                TicketCommand::Create {
                    project,
                    title,
                    description,
                    acceptance_criteria,
                    priority,
                    request_id,
                },
        } => print(
            &client
                .create_ticket(&CreateTicket {
                    request_id: request(request_id),
                    project_id: project,
                    title,
                    description,
                    acceptance_criteria,
                    priority,
                })
                .await?,
        ),
        Command::Ticket {
            command:
                TicketCommand::Update {
                    id,
                    expected_revision,
                    title,
                    description,
                    acceptance_criteria,
                    priority,
                    status,
                    request_id,
                },
        } => print(
            &client
                .update_ticket(
                    id,
                    &UpdateTicket {
                        request_id: request(request_id),
                        expected_revision: Revision(expected_revision),
                        title,
                        description,
                        acceptance_criteria,
                        priority,
                        status,
                    },
                )
                .await?,
        ),
        Command::Events { after } => print(&client.events(after).await?),
    }
}
