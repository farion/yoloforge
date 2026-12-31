use super::*;

pub(in super::super) fn load_routing_evaluation(
    db: &Connection,
    ticket_id: TicketId,
    title_only: bool,
) -> Result<Option<super::super::routing::Evaluation>> {
    let (table, cand_table) = if title_only {
        ("task_title_runs", "task_title_candidates")
    } else {
        ("task_routing", "task_routing_candidates")
    };
    let key = ticket_id.to_string();
    let row = db.query_row(
        &format!(
            "SELECT input,COALESCE(max_parallel,0) AS max_parallel,command_id,resolved,
                after_ms::text AS after_ms,attempts,question_id,decision_action,decision_reason,
                decision_session_id,decision_question,decision_worktree_prompt,git_resume,git_commit,
                git_commit_message,git_tag_kind,git_tag_name,git_push,git_remote
             FROM {table} WHERE ticket_id=$1"
        ),
        [&key],
        |r| {
            let decision = match r.get::<_, Option<String>>("decision_action")? {
                None => None,
                Some(act) => {
                    let reason: String = r.get("decision_reason")?;
                    Some(match act.as_str() {
                        "discussion" => super::super::routing::Decision::Discussion { reason },
                        "new" => super::super::routing::Decision::New { reason },
                        "session" => super::super::routing::Decision::Session {
                            session_id: id(r, "decision_session_id")?,
                            reason,
                        },
                        "wait" => super::super::routing::Decision::Wait {
                            reason,
                            question: r.get("decision_question")?,
                        },
                        "defer" => super::super::routing::Decision::Defer { reason },
                        "discard" => super::super::routing::Decision::Discard { reason },
                        "target_git" => {
                            let tag = match r.get::<_, Option<String>>("git_tag_kind")?.as_deref() {
                                None => None,
                                Some("named") => Some(TargetTag::Named { name: r.get("git_tag_name")? }),
                                Some("patch") => Some(TargetTag::Patch),
                                Some("minor") => Some(TargetTag::Minor),
                                Some("major") => Some(TargetTag::Major),
                                _ => return Err(pg::Error::Conversion),
                            };
                            super::super::routing::Decision::TargetGit {
                                reason,
                                worktree_prompt: r.get("decision_worktree_prompt")?,
                                git: TargetGitPlan {
                                    resume: r.get("git_resume")?,
                                    commit: r.get("git_commit")?,
                                    commit_message: r.get("git_commit_message")?,
                                    tag,
                                    push: r.get("git_push")?,
                                    remote: r.get("git_remote")?,
                                },
                            }
                        }
                        _ => return Err(pg::Error::Conversion),
                    })
                }
            };
            let max_parallel: i64 = r.get("max_parallel")?;
            let attempts: i64 = r.get("attempts")?;
            Ok(super::super::routing::Evaluation {
                candidates: Vec::new(),
                input: r.get("input")?,
                max_parallel: u8::try_from(max_parallel).unwrap_or(0),
                command: id(r, "command_id")?,
                decision,
                resolved: r.get("resolved")?,
                after_ms: num(r, "after_ms")?,
                attempts: u32::try_from(attempts).map_err(|_| pg::Error::Conversion)?,
                question_id: opt_id(r, "question_id")?,
            })
        },
    ).optional()?;
    let Some(mut eval) = row else {
        return Ok(None);
    };
    let mut stmt = db.prepare(&format!(
        "SELECT command_id FROM {cand_table} WHERE ticket_id=$1 ORDER BY position"
    ))?;
    eval.candidates = stmt
        .query_map([&key], |r| id(r, "command_id"))?
        .collect::<pg::Result<Vec<_>>>()?;
    Ok(Some(eval))
}

pub(in super::super) fn save_routing_evaluation(
    tx: &Transaction<'_>,
    ticket_id: TicketId,
    e: &super::super::routing::Evaluation,
    title_only: bool,
) -> Result<()> {
    let (table, cand_table) = if title_only {
        ("task_title_runs", "task_title_candidates")
    } else {
        ("task_routing", "task_routing_candidates")
    };
    let (mut d_act, mut d_reason, mut d_sess, mut d_q, mut d_wp) = (None, None, None, None, None);
    let (mut g_res, mut g_com, mut g_msg, mut g_tk, mut g_tn, mut g_push, mut g_rem) =
        (None, None, None, None, None, None, None);
    if let Some(d) = &e.decision {
        match d {
            super::super::routing::Decision::Discussion { reason } => {
                d_act = Some("discussion");
                d_reason = Some(reason.clone());
            }
            super::super::routing::Decision::New { reason } => {
                d_act = Some("new");
                d_reason = Some(reason.clone());
            }
            super::super::routing::Decision::Session { session_id, reason } => {
                d_act = Some("session");
                d_reason = Some(reason.clone());
                d_sess = Some(session_id.to_string());
            }
            super::super::routing::Decision::Wait { reason, question } => {
                d_act = Some("wait");
                d_reason = Some(reason.clone());
                d_q = question.clone();
            }
            super::super::routing::Decision::Defer { reason } => {
                d_act = Some("defer");
                d_reason = Some(reason.clone());
            }
            super::super::routing::Decision::Discard { reason } => {
                d_act = Some("discard");
                d_reason = Some(reason.clone());
            }
            super::super::routing::Decision::TargetGit {
                reason,
                worktree_prompt,
                git,
            } => {
                d_act = Some("target_git");
                d_reason = Some(reason.clone());
                d_wp = worktree_prompt.clone();
                g_res = Some(git.resume);
                g_com = Some(git.commit);
                g_msg = git.commit_message.clone();
                match &git.tag {
                    None => {}
                    Some(TargetTag::Named { name }) => {
                        g_tk = Some("named");
                        g_tn = Some(name.clone());
                    }
                    Some(TargetTag::Patch) => g_tk = Some("patch"),
                    Some(TargetTag::Minor) => g_tk = Some("minor"),
                    Some(TargetTag::Major) => g_tk = Some("major"),
                }
                g_push = Some(git.push);
                g_rem = git.remote.clone();
            }
        }
    }
    let key = ticket_id.to_string();
    tx.execute(
        &format!(
            "INSERT INTO {table}(ticket_id,input,max_parallel,command_id,resolved,after_ms,attempts,question_id,
                decision_action,decision_reason,decision_session_id,decision_question,decision_worktree_prompt,
                git_resume,git_commit,git_commit_message,git_tag_kind,git_tag_name,git_push,git_remote)
             VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18,$19,$20)
             ON CONFLICT(ticket_id) DO UPDATE SET input=EXCLUDED.input,max_parallel=EXCLUDED.max_parallel,
                command_id=EXCLUDED.command_id,resolved=EXCLUDED.resolved,after_ms=EXCLUDED.after_ms,
                attempts=EXCLUDED.attempts,question_id=EXCLUDED.question_id,decision_action=EXCLUDED.decision_action,
                decision_reason=EXCLUDED.decision_reason,decision_session_id=EXCLUDED.decision_session_id,
                decision_question=EXCLUDED.decision_question,decision_worktree_prompt=EXCLUDED.decision_worktree_prompt,
                git_resume=EXCLUDED.git_resume,git_commit=EXCLUDED.git_commit,git_commit_message=EXCLUDED.git_commit_message,
                git_tag_kind=EXCLUDED.git_tag_kind,git_tag_name=EXCLUDED.git_tag_name,git_push=EXCLUDED.git_push,
                git_remote=EXCLUDED.git_remote"
        ),
        params![
            key, e.input, i16::from(e.max_parallel), e.command.to_string(), e.resolved, e.after_ms,
            i64::from(e.attempts), e.question_id.map(|q| q.to_string()), d_act, d_reason, d_sess, d_q, d_wp,
            g_res, g_com, g_msg, g_tk, g_tn, g_push, g_rem,
        ],
    )?;
    tx.execute(
        &format!("DELETE FROM {cand_table} WHERE ticket_id=$1"),
        [&key],
    )?;
    for (pos, cid) in e.candidates.iter().enumerate() {
        tx.execute(
            &format!("INSERT INTO {cand_table}(ticket_id,position,command_id) VALUES($1,$2,$3)"),
            params![key, pos, cid.to_string()],
        )?;
    }
    Ok(())
}

pub(in super::super) fn save_question_evaluation(
    tx: &Transaction<'_>,
    e: &super::super::question_orchestrator::Evaluation,
) -> Result<()> {
    tx.execute(
        "INSERT INTO question_evaluations(question_id,command_id,request_id,outcome) VALUES($1,$2,$3,$4)
         ON CONFLICT(question_id) DO UPDATE SET command_id=EXCLUDED.command_id,request_id=EXCLUDED.request_id,outcome=EXCLUDED.outcome",
        params![e.question_id.to_string(), e.command_id.to_string(), e.request_id.to_string(), e.outcome],
    )?;
    Ok(())
}

pub(in super::super) fn save_memory_evaluation(
    tx: &Transaction<'_>,
    e: &super::super::memory::Evaluation,
) -> Result<()> {
    let key = e.source_command_id.to_string();
    tx.execute(
        "INSERT INTO memory_evaluations(source_command_id,command_id,outcome,knowledge_id) VALUES($1,$2,$3,$4)
         ON CONFLICT(source_command_id) DO UPDATE SET command_id=EXCLUDED.command_id,outcome=EXCLUDED.outcome,knowledge_id=EXCLUDED.knowledge_id",
        params![key, e.command_id.to_string(), e.outcome, e.knowledge_id.map(|k| k.to_string())],
    )?;
    tx.execute(
        "DELETE FROM memory_evaluation_candidates WHERE source_command_id=$1",
        [&key],
    )?;
    for (pos, c) in e.candidates.iter().enumerate() {
        tx.execute(
            "INSERT INTO memory_evaluation_candidates(source_command_id,position,knowledge_id,expected_revision) VALUES($1,$2,$3,$4)",
            params![key, pos, c.id.to_string(), c.expected_revision.0],
        )?;
    }
    Ok(())
}

pub(in super::super) fn pending_memory_evaluations(
    db: &Connection,
    project_id: ProjectId,
) -> Result<Vec<super::super::memory::Evaluation>> {
    let mut stmt = db.prepare(
        "SELECT e.source_command_id,e.command_id,e.outcome,e.knowledge_id
         FROM memory_evaluations e JOIN commands c ON c.id=e.source_command_id JOIN streams s ON s.id=c.stream_id
         WHERE s.project_id=$1 AND e.outcome='pending' ORDER BY e.rowid NULLS FIRST",
    )?;
    let mut items = stmt
        .query_map([project_id.to_string()], |r| {
            Ok(super::super::memory::Evaluation {
                source_command_id: id(r, "source_command_id")?,
                command_id: id(r, "command_id")?,
                outcome: r.get("outcome")?,
                knowledge_id: opt_id(r, "knowledge_id")?,
                candidates: Vec::new(),
            })
        })?
        .collect::<pg::Result<Vec<_>>>()?;
    let ids = items
        .iter()
        .map(|e| e.source_command_id.to_string())
        .collect::<Vec<_>>();
    if ids.is_empty() {
        return Ok(items);
    }
    let mut idx = BTreeMap::new();
    for (i, e) in items.iter().enumerate() {
        idx.insert(e.source_command_id.to_string(), i);
    }
    let mut stmt = db.prepare(
        "SELECT source_command_id,knowledge_id,expected_revision::text AS expected_revision
         FROM memory_evaluation_candidates WHERE source_command_id=ANY($1::text[]) ORDER BY source_command_id,position",
    )?;
    for row in stmt.query_map([ids], |r| {
        Ok((
            r.get::<_, String>(0)?,
            SupersedeKnowledge {
                id: id(r, "knowledge_id")?,
                expected_revision: Revision(num(r, "expected_revision")?),
            },
        ))
    })? {
        let (sc, cand) = row?;
        if let Some(&i) = idx.get(&sc) {
            items[i].candidates.push(cand);
        }
    }
    Ok(items)
}

pub(in super::super) fn load_workspace_recovery(
    db: &Connection,
    command_id: CommandId,
    ticket_id: TicketId,
) -> Result<Option<super::super::workspace_recovery::Evaluation>> {
    Ok(db
        .query_row(
            "SELECT revision::text AS revision,controller_id,repair_ticket_id,outcome
         FROM workspace_recoveries WHERE command_id=$1 AND ticket_id=$2",
            params![command_id.to_string(), ticket_id.to_string()],
            |r| {
                Ok(super::super::workspace_recovery::Evaluation {
                    revision: Revision(num(r, "revision")?),
                    controller: id(r, "controller_id")?,
                    repair: opt_id(r, "repair_ticket_id")?,
                    outcome: r.get("outcome")?,
                })
            },
        )
        .optional()?)
}

pub(in super::super) fn save_workspace_recovery(
    tx: &Transaction<'_>,
    command_id: CommandId,
    ticket_id: TicketId,
    e: &super::super::workspace_recovery::Evaluation,
) -> Result<()> {
    tx.execute(
        "INSERT INTO workspace_recoveries(command_id,ticket_id,revision,controller_id,repair_ticket_id,outcome)
         VALUES($1,$2,$3,$4,$5,$6)
         ON CONFLICT(command_id) DO UPDATE SET ticket_id=EXCLUDED.ticket_id,revision=EXCLUDED.revision,
            controller_id=EXCLUDED.controller_id,repair_ticket_id=EXCLUDED.repair_ticket_id,outcome=EXCLUDED.outcome",
        params![
            command_id.to_string(),
            ticket_id.to_string(),
            e.revision.0,
            e.controller.to_string(),
            e.repair.map(|t| t.to_string()),
            e.outcome,
        ],
    )?;
    Ok(())
}
