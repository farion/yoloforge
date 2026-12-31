//! Extract project-wide observations only from a successfully integrated main commit.
use super::*;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
pub(super) struct Evaluation {
    pub source_command_id: CommandId,
    pub command_id: CommandId,
    pub outcome: String,
    pub knowledge_id: Option<KnowledgeId>,
    #[serde(default)]
    pub candidates: Vec<SupersedeKnowledge>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Extraction {
    memory: String,
    // Optional for results created before the history started showing a headline.
    #[serde(default, rename = "summary")]
    _summary: Option<String>,
    #[serde(default)]
    supersedes: Option<KnowledgeId>,
}
fn load(tx: &Transaction<'_>, id: CommandId) -> Result<RunnerCommand> {
    super::command_storage::load(tx, id)
}
fn save(tx: &Transaction<'_>, e: &Evaluation) -> Result<()> {
    super::workflow_storage::save_memory_evaluation(tx, e)?;
    event(tx, "memory.evaluation", e.source_command_id.to_string(), e)
}
fn clip(s: &str, max: usize) -> String {
    let mut end = s.len().min(max);
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    s[..end].into()
}
pub(super) struct Input {
    source: CommandId,
    integrated: String,
    base: String,
    details: String,
}

pub(super) fn inputs_in(
    store: &Store,
    project: Option<ProjectId>,
) -> Result<std::collections::BTreeMap<ProjectId, Input>> {
    let rows = {
        let mut db_lease = store.0.read().map_err(|_| StoreError::Internal)?;
        let db = db_lease
            .read_transaction()
            .map_err(|_| StoreError::Internal)?;
        let confirmed = super::project_integrations::FACTORY_INTEGRATED_SQL;
        let source_allowed =
            super::agent_policy::postprocessing_sql("COALESCE(origin.merge_source,c.id)");
        let scope = crate::background::project_scope(project, "p.id");
        let mut stmt = db.prepare(&format!("SELECT p.id,i.command_id,i.base_oid,i.result_oid
            FROM active_projects p JOIN scheduler_policies policy ON policy.project_id=p.id AND policy.enabled
            JOIN LATERAL (SELECT i.command_id,i.base_oid,i.result_oid FROM project_integrations i
                 JOIN commands c ON c.id=i.command_id AND c.state='succeeded'
                 JOIN command_agents origin ON origin.command_id=c.id
                JOIN archive_status a ON a.command_id=c.id AND a.final_scan_complete
                WHERE i.project_id=p.id AND i.status='integrated' AND i.command_id IS NOT NULL
                     AND i.base_oid IS NOT NULL AND i.base_oid<>i.result_oid AND ({confirmed})
                     AND ({source_allowed})
                     AND NOT EXISTS(SELECT 1 FROM memory_evaluations e
                         JOIN command_agents recorded ON recorded.command_id=e.source_command_id
                         WHERE COALESCE(recorded.merge_source,recorded.command_id)=COALESCE(origin.merge_source,origin.command_id))
                ORDER BY i.sequence LIMIT 1) i ON true
            WHERE {scope} AND NOT p.paused AND p.base_branch='main'
                AND NOT EXISTS(SELECT 1 FROM memory_evaluations e JOIN commands c ON c.id=e.command_id
                    JOIN streams s ON s.id=c.stream_id WHERE s.project_id=p.id AND e.outcome='pending')
            ORDER BY p.id LIMIT 4"))?;
        stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
            ))
        })?
        .collect::<pg::Result<Vec<_>>>()?
    };
    let mut inputs = std::collections::BTreeMap::new();
    for (project, source, base, integrated) in rows {
        if !valid_git_oid(&base) || !valid_git_oid(&integrated) {
            continue;
        }
        let project: ProjectId = project.parse().map_err(|_| StoreError::Internal)?;
        let source: CommandId = source.parse().map_err(|_| StoreError::Internal)?;
        if !super::agent_policy::memory_source(
            &*store
                .0
                .read()
                .map_err(|_| StoreError::Internal)?
                .read_transaction()
                .map_err(|_| StoreError::Internal)?,
            source,
        )? {
            continue;
        }
        let repo = store.2.join(project.to_string());
        let Ok(details) = super::project_sync::checked(
            &repo,
            &[
                "diff",
                "--no-ext-diff",
                "--no-textconv",
                "--stat=120,90,100",
                &base,
                &integrated,
                "--",
            ],
        ) else {
            continue;
        };
        inputs.insert(
            project,
            Input {
                source,
                base,
                integrated,
                details: clip(&details, 8192),
            },
        );
    }
    Ok(inputs)
}

pub(super) fn tick(tx: &Transaction<'_>, p: &SchedulerPolicy, input: Option<&Input>) -> Result<()> {
    let pending = super::workflow_storage::pending_memory_evaluations(tx, p.project_id)?;
    for mut e in pending {
        let c = load(tx, e.command_id)?;
        if matches!(c.state, CommandState::Pending | CommandState::Accepted) {
            return Ok(());
        }
        e.outcome = "invalid_or_failed".into();
        if let Some(CommandOutput::Agent { agent }) = &c.result {
            if agent.phase == AgentPhase::Succeeded {
                if let Ok(extraction) = serde_json::from_str::<Extraction>(agent.summary.trim()) {
                    if extraction.memory.trim().is_empty() {
                        e.outcome = "no_reusable_observations".into();
                    } else if extraction.memory.len() <= 3500
                        && !extraction
                            .memory
                            .chars()
                            .any(|c| c.is_control() && !matches!(c, '\n' | '\t' | '\r'))
                    {
                        let source = load(tx, e.source_command_id)?;
                        if let Some(integrated) = integrated_commit(tx, p.project_id, source.id)? {
                            let replacement = if let Some(id) = extraction.supersedes {
                                let candidate = e.candidates.iter().find(|n| n.id == id);
                                let old = super::catalog_storage::load_knowledge(tx, id)?;
                                if !matches!((candidate,old.as_ref()),(Some(candidate),Some(old)) if old.revision==candidate.expected_revision && !old.retired && old.superseded_by.is_none() && old.project_id==p.project_id && old.branch.is_none() && old.ticket_id.is_none() && old.priority==1)
                                {
                                    e.outcome = "stale_or_unoffered_knowledge_replacement".into();
                                    save(tx, &e)?;
                                    continue;
                                }
                                candidate.cloned()
                            } else {
                                None
                            };
                            let note=Store::create_knowledge_in(tx,&CreateKnowledge{
                                request_id:RequestId::new(),project_id:p.project_id,ticket_id:None,branch:None,
                                title:format!("Erkenntnisse aus main · {}",&integrated[..12]),
                                content:format!("Modellabgeleitete Beobachtungen, keine verbindlichen Projektvorgaben.\n{}",extraction.memory),
                                source:format!("Memorizer {}; integrated main commit {}",e.command_id,integrated),source_command:Some(source.id),priority:1,supersedes:replacement,
                            })?;
                            e.knowledge_id = Some(note.id);
                            e.outcome = "stored_project_observation".into();
                        }
                    }
                }
            }
        }
        save(tx, &e)?;
    }
    // New prompts and pending questions get the shared controller first.
    let waiting:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM tickets t WHERE t.project_id=$1 AND factory_intent_lifecycle(t.status) IN ('backlog','ready') AND NOT EXISTS(SELECT 1 FROM stream_tickets st WHERE st.ticket_id=t.id)) OR EXISTS(SELECT 1 FROM questions q JOIN commands c ON c.id=q.command_id JOIN streams s ON s.id=c.stream_id WHERE s.project_id=$1 AND q.state='pending')",[p.project_id.to_string()],|r|r.get(0))?;
    if waiting {
        return Ok(());
    }
    let working:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM commands c JOIN streams s ON s.id=c.stream_id LEFT JOIN command_agents ca ON ca.command_id=c.id WHERE s.project_id=$1 AND c.state IN ('pending','accepted') AND NOT COALESCE(ca.read_only,false) AND NOT EXISTS(SELECT 1 FROM directs d WHERE d.stream_id=c.stream_id))",[p.project_id.to_string()],|r|r.get(0))?;
    if working {
        return Ok(());
    }
    let Some(input) = input else {
        return Ok(());
    };
    if !super::agent_policy::memory_source(tx, input.source)? {
        return Ok(());
    }
    if integrated_commit(tx, p.project_id, input.source)?.as_deref() != Some(&input.integrated)
        || tx.query_row("SELECT EXISTS(SELECT 1 FROM memory_evaluations e
            JOIN command_agents recorded ON recorded.command_id=e.source_command_id
            JOIN command_agents source ON source.command_id=$1
            WHERE COALESCE(recorded.merge_source,recorded.command_id)=COALESCE(source.merge_source,source.command_id))",
            [input.source.to_string()], |r| r.get::<_, bool>(0))? { return Ok(()); }
    let source = load(tx, input.source)?;
    let pins = super::models::for_command(tx, &source)?;
    let pinned = pins.as_ref().and_then(|m| m.memorizer.as_ref());
    let selected = match pinned {
        Some(model) => Some(model.clone()),
        None => super::models::role_selection(tx, p.project_id, "memorizer")?,
    };
    let Some(controller) = super::question_orchestrator::controller_for_model(
        tx,
        p,
        selected.as_ref(),
        Some(source.runner_id),
    )?
    else {
        return Ok(());
    };
    let summary = match &source.result {
        Some(CommandOutput::Agent { agent }) => agent.summary.as_str(),
        _ => "",
    };
    let candidates = super::catalog_storage::query_knowledge(
        tx,
        "WHERE k.project_id=$1 AND k.ticket_id IS NULL AND k.priority=1 AND k.branch IS NULL AND k.retired=0 AND k.superseded_by IS NULL
         AND EXISTS(SELECT 1 FROM memory_evaluations e WHERE e.knowledge_id=k.id AND e.outcome='stored_project_observation')
         ORDER BY k.rowid DESC NULLS LAST LIMIT 8",
        params![p.project_id.to_string()],
    )?;
    let evidence = serde_json::json!({"command":source.id,"base_commit":input.base,"integrated_main_commit":input.integrated,"verified_change_stat":input.details,"reported_result":clip(summary,4000)});
    let prompt = embedded_prompt!("memorizer/extract-observations.md", evidence = evidence);
    let c = Store::enqueue_with_model(
        tx,
        controller.id,
        &EnqueueCommand {
            request_id: RequestId::new(),
            expected_revision: controller.revision,
            kind: CommandKind::RunAgent,
            prompt: Some(prompt),
        },
        None,
        "memorizer",
        pinned,
    )?;
    save(
        tx,
        &Evaluation {
            source_command_id: source.id,
            command_id: c.id,
            outcome: "pending".into(),
            knowledge_id: None,
            candidates: candidates
                .into_iter()
                .map(|n| SupersedeKnowledge {
                    id: n.id,
                    expected_revision: n.revision,
                })
                .collect(),
        },
    )
}

fn integrated_commit(
    tx: &Transaction<'_>,
    project: ProjectId,
    source: CommandId,
) -> Result<Option<String>> {
    let confirmed = super::project_integrations::FACTORY_INTEGRATED_SQL;
    Ok(tx.query_row(&format!("SELECT i.result_oid FROM project_integrations i JOIN active_projects p ON p.id=i.project_id
        WHERE i.project_id=$1 AND i.command_id=$2 AND i.status='integrated' AND i.base_oid<>i.result_oid
            AND p.base_branch='main' AND ({confirmed})"), params![project.to_string(), source.to_string()], |r| r.get(0)).optional()?)
}
