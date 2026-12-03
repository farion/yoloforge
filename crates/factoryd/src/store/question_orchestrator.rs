//! One durable evaluation per eligible agent question.
use super::*;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
struct Evaluation {
    question_id: QuestionId,
    command_id: CommandId,
    request_id: RequestId,
    outcome: String,
}
#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
enum Decision {
    Answer {
        answer: serde_json::Value,
        reason: String,
    },
    Escalate {
        reason: String,
    },
}
fn save(tx: &Transaction<'_>, e: &Evaluation) -> Result<()> {
    tx.execute("INSERT INTO question_evaluations(question_id,data) VALUES($1,$2) ON CONFLICT(question_id) DO UPDATE SET data=excluded.data",params![e.question_id.to_string(),serde_json::to_string(e)?])?;
    if e.outcome != "pending" {
        let mut q = super::questions::load(tx, e.question_id)?;
        q.orchestration_note = e.outcome.clone();
        super::questions::save(tx, &mut q)?;
    }
    event(tx, "orchestrator.question", e.question_id.to_string(), e)
}
fn command(tx: &Transaction<'_>, id: CommandId) -> Result<RunnerCommand> {
    let raw: String = tx.query_row(
        "SELECT data FROM commands WHERE id=$1",
        [id.to_string()],
        |r| r.get(0),
    )?;
    Ok(serde_json::from_str(&raw)?)
}

const APPROVED_FAQ_SOURCE: &str = "orchestrator-approved-faq";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ApprovedAnswer {
    form: serde_json::Value,
    answer: serde_json::Value,
}

fn form_schema(q: &Question) -> Option<serde_json::Value> {
    let mut schema = q.external.payload.as_object()?.clone();
    for key in ["id", "sessionID", "state"] {
        schema.remove(key);
    }
    schema.get("title")?.as_str().filter(|s| !s.trim().is_empty())?;
    Some(schema.into())
}

fn approved_form_answer(schema: &serde_json::Value, content: &str) -> Option<serde_json::Value> {
    let note: ApprovedAnswer = serde_json::from_str(content).ok()?;
    if note.form != *schema || note.answer.to_string().len() > 1024 {
        return None;
    }
    let [field] = schema["fields"].as_array()?.as_slice() else { return None; };
    if field["type"] != "string" || field["custom"] == true {
        return None;
    }
    let key = field["key"].as_str()?;
    let answer = note.answer.as_object()?;
    let value = answer.get(key)?.as_str()?;
    if answer.len() != 1 || value.trim().is_empty()
        || !field["options"].as_array()?.iter().any(|option| option["value"].as_str() == Some(value))
    {
        return None;
    }
    Some(note.answer)
}

pub(super) fn can_check(tx: &Transaction<'_>, target: &RunnerCommand) -> Result<bool> {
    if super::manual_sessions::held(tx, target.stream_id)? {
        return Ok(false);
    }
    if target.agent_spec.as_ref().is_none_or(|spec| spec.read_only || spec.role == MERGER_ROLE || factory_protocol::directs::is_manual_role(&spec.role)) {
        return Ok(false);
    }
    let enabled = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM streams s JOIN active_projects p ON p.id=s.project_id
            JOIN scheduler_policies policy ON policy.project_id=p.id
            WHERE s.id=$1 AND (((policy.data)::jsonb #>> ARRAY['enabled'])::boolean::integer)=1
            AND COALESCE((((p.data)::jsonb #>> ARRAY['paused'])::boolean::integer),0)=0
            AND NOT EXISTS(SELECT 1 FROM directs d WHERE d.stream_id=s.id))",
        [target.stream_id.to_string()], |row| row.get::<_, bool>(0),
    )?;
    Ok(enabled && !super::controls::load(tx, target.stream_id)?.is_some_and(|c| c.state != PauseState::Released))
}

pub(super) fn can_check_form(target: &RunnerCommand, payload: &serde_json::Value) -> bool {
    target.agent_spec.as_ref().is_some_and(|spec| !requests_interview(&spec.prompt))
        && payload["fields"].as_array().is_some_and(|fields| !fields.is_empty())
}

pub(super) fn expire_checks(tx: &Transaction<'_>, now: u64) -> Result<()> {
    let mut query = tx.prepare(
        "SELECT q.data FROM questions q JOIN events e ON e.kind='question.created' AND e.aggregate_id=q.id
          WHERE ((q.data)::jsonb #>> ARRAY['state'])='pending' AND ((q.data)::jsonb #>> ARRAY['orchestration_note'])=$1
            AND e.created_unix_ms<=$2",
    )?;
    let rows = query.query_map(params![QUESTION_AUTOMATION_PENDING, now.saturating_sub(120_000)],
        |row| row.get::<_, String>(0))?.collect::<pg::Result<Vec<_>>>()?;
    for raw in rows {
        let mut q: Question = serde_json::from_str(&raw)?;
        q.orchestration_note = "human: automatic question evaluation timed out".into();
        super::questions::save(tx, &mut q)?;
    }
    Ok(())
}

pub(super) fn try_documented_form(tx: &Transaction<'_>, q: &Question) -> Result<()> {
    let Some(schema) = form_schema(q) else { return Ok(()); };
    let target = command(tx, q.command_id)?;
    let owner = super::work::stream(tx, target.stream_id)?;
    if target.state != CommandState::Accepted || target.runner_id != owner.runner_id
        || target.ownership_epoch != owner.ownership_epoch
        || target.agent_spec.as_ref().is_none_or(|spec| requests_interview(&spec.prompt))
        || target.agent_progress.as_ref().is_some_and(|a| matches!(a.phase, AgentPhase::Unknown | AgentPhase::Finalizing))
        || super::controls::load(tx, owner.id)?.is_some_and(|c| c.state != PauseState::Released)
        || super::tasks::deletion_stop_requested(tx, target.id)?
    {
        return Ok(());
    }
    let mut active = tx.prepare("SELECT data FROM tickets WHERE project_id=$1 AND ((data)::jsonb #>> ARRAY['execution_command'])=$2")?;
    let tickets = active.query_map(params![owner.project_id.to_string(), target.id.to_string()], |row| row.get::<_, String>(0))?;
    for row in tickets {
        let ticket: Ticket = serde_json::from_str(&row?)?;
        if requests_interview(ticket.prompt.as_deref().unwrap_or(&ticket.description)) {
            return Ok(());
        }
    }
    let mut query = tx.prepare(
        "SELECT data FROM knowledge WHERE project_id=$1 AND retired=0
            AND ((data)::jsonb #>> ARRAY['source'])=$2
            AND ((data)::jsonb #>> ARRAY['source_command']) IS NULL
            AND (((data)::jsonb #>> ARRAY['branch']) IS NULL OR ((data)::jsonb #>> ARRAY['branch'])=$3)
            AND (ticket_id IS NULL OR ticket_id IN (
                SELECT id FROM tickets WHERE project_id=$1 AND ((data)::jsonb #>> ARRAY['execution_command'])=$4
            )) LIMIT 65",
    )?;
    let rows = query.query_map(params![owner.project_id.to_string(), APPROVED_FAQ_SOURCE,
        target.workspace_spec.as_ref().map(|s| s.base_branch.as_str()).unwrap_or(&owner.branch),
        target.id.to_string()], |row| row.get::<_, String>(0))?.collect::<pg::Result<Vec<_>>>()?;
    if rows.len() > 64 {
        return Ok(());
    }
    let mut selected = None;
    for row in rows {
        let note: KnowledgeNote = serde_json::from_str(&row)?;
        if let Some(answer) = approved_form_answer(&schema, &note.content) {
            match &selected {
                Some((_, _, prior)) if prior != &answer => return Ok(()),
                Some(_) => (),
                None => selected = Some((note.id, note.revision, answer)),
            }
        }
    }
    let Some((source, revision, answer)) = selected else { return Ok(()); };
    let request_id = RequestId::new();
    match Store::queue_answer(tx, q.id, &AnswerQuestion { request_id, legacy_revision: None, answer }) {
        Ok(_) => save(tx, &Evaluation {
            question_id: q.id,
            command_id: target.id,
            request_id,
            outcome: format!("answer queued: approved project FAQ {source} revision {}", revision.0),
        }),
        Err(StoreError::WorkConflict | StoreError::Invalid(_)) => Ok(()),
        Err(error) => Err(error),
    }
}

pub(super) fn tick(tx: &Transaction<'_>, p: &SchedulerPolicy) -> Result<()> {
    let mut stmt=tx.prepare("SELECT q.data,e.data FROM questions q JOIN commands c ON c.id=q.command_id JOIN streams s ON s.id=c.stream_id LEFT JOIN question_evaluations e ON e.question_id=q.id WHERE s.project_id=$1 AND COALESCE((((c.data)::jsonb #>> ARRAY['agent_spec','read_only'])::boolean::integer),0)=0 AND COALESCE(((c.data)::jsonb #>> ARRAY['agent_spec','role']),'')<>'merger' AND NOT EXISTS(SELECT 1 FROM directs d WHERE d.stream_id=c.stream_id) ORDER BY q.rowid NULLS FIRST")?;
    let rows = stmt
        .query_map([p.project_id.to_string()], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?))
        })?
        .collect::<std::result::Result<Vec<_>, _>>()?;
    drop(stmt);
    for (raw, previous) in rows {
        let q: Question = serde_json::from_str(&raw)?;
        if super::agent_handoff::is_request(&q.external) { continue; }
        if q.orchestration_note == "human: automatic question evaluation timed out" {
            continue;
        }
        if q.external.kind == QuestionKind::Form {
            if q.orchestration_note != QUESTION_AUTOMATION_PENDING {
                continue;
            }
            if previous.is_none() && q.state == QuestionState::Pending {
                try_documented_form(tx, &q)?;
                if super::questions::load(tx, q.id)?.state != QuestionState::Pending {
                    continue;
                }
            }
        }
        if let Some(raw) = previous {
            let mut e: Evaluation = serde_json::from_str(&raw)?;
            if e.outcome != "pending" {
                continue;
            }
            let c = command(tx, e.command_id)?;
            if matches!(c.state, CommandState::Pending | CommandState::Accepted) {
                continue;
            }
            if q.state != QuestionState::Pending {
                e.outcome = "discarded: permission no longer pending".into();
                save(tx, &e)?;
                continue;
            }
            let decision = match &c.result {
                Some(CommandOutput::Agent { agent }) if agent.phase == AgentPhase::Succeeded => {
                    serde_json::from_str::<Decision>(agent.summary.trim()).ok()
                }
                _ => None,
            };
            e.outcome = match decision {
                Some(Decision::Escalate { reason }) if valid_reason(&reason) => {
                    format!("human: {reason}")
                }
                Some(Decision::Answer { answer, reason })
                    if valid_reason(&reason) && valid_answer(&q, &answer) =>
                {
                    tx.execute_batch("SAVEPOINT automatic_answer")?;
                    let result = Store::queue_answer(
                        tx,
                        q.id,
                        &AnswerQuestion {
                            request_id: e.request_id,
                            legacy_revision: None,
                            answer,
                        },
                    );
                    let outcome = match result {
                        Ok(_) => format!("answer queued: {reason}"),
                        Err(
                            StoreError::WorkConflict
                            | StoreError::Invalid(_),
                        ) => {
                            tx.execute_batch("ROLLBACK TO automatic_answer")?;
                            "discarded: execution or question no longer eligible".into()
                        }
                        Err(error) => return Err(error),
                    };
                    tx.execute_batch("RELEASE automatic_answer")?;
                    outcome
                }
                _ => "human: model failed or returned an invalid answer".into(),
            };
            save(tx, &e)?;
            continue;
        }
        if q.state != QuestionState::Pending {
            continue;
        }
        let target = command(tx, q.command_id)?;
        if target.state != CommandState::Accepted
            || target
                .agent_progress
                .as_ref()
                .is_some_and(|a| matches!(a.phase, AgentPhase::Unknown | AgentPhase::Finalizing))
        {
            continue;
        }
        let owner = super::work::stream(tx, target.stream_id)?;
        if super::controls::load(tx, owner.id)?.is_some_and(|c| c.state != PauseState::Released) {
            continue;
        }
        let Some(controller) = controller(tx, p)? else {
            return Ok(());
        };
        let knowledge = Store::select_knowledge(
            tx,
            p.project_id,
            &owner.ticket_ids,
            Some(&owner.branch),
            3000,
        )?;
        let evidence = serde_json::json!({"goal":owner.goal,"task":target.agent_spec.as_ref().map(|a|clip(&a.prompt,3000)),"question":q.external,"knowledge":knowledge.text});
        let evidence = serde_json::to_string(&evidence)?;
        if evidence.len() > 12000 {
            // Preserve the whole form rather than silently dropping fields or choices.
            continue;
        }
        let prompt = if q.external.kind == QuestionKind::Form {
            embedded_prompt!("orchestrator/evaluate-form.md", evidence = evidence)
        } else {
            embedded_prompt!("orchestrator/evaluate-permission.md", evidence = evidence)
        };
        let pins = super::models::for_command(tx, &target)?;
        let mut c = Store::enqueue_with_model(
            tx,
            controller.id,
            &EnqueueCommand {
                request_id: RequestId::new(),
                expected_revision: controller.revision,
                kind: CommandKind::RunAgent,
                prompt: Some(prompt),
            },
            None,
            "orchestrator-question",
            pins.as_ref().and_then(|m| m.orchestrator.as_ref()),
        )?;
        c.agent_spec.as_mut().ok_or(StoreError::Internal)?.role = "orchestrator-question".into();
        super::work::save_command(tx, &c, "pending")?;
        save(
            tx,
            &Evaluation {
                question_id: q.id,
                command_id: c.id,
                request_id: RequestId::new(),
                outcome: "pending".into(),
            },
        )?;
        return Ok(());
    }
    Ok(())
}
fn valid_reason(reason: &str) -> bool {
    !reason.trim().is_empty() && reason.len() <= 512 && !reason.chars().any(|c| c.is_control())
}
pub(super) fn requests_interview(prompt: &str) -> bool {
    let prompt = prompt
        .split("\n\nProject execution profile:")
        .next()
        .unwrap_or(prompt)
        .to_lowercase();
    ["grill me", "interview me", "interview mich", "befrage mich"]
        .iter()
        .any(|phrase| prompt.contains(phrase))
}
fn clip(s: &str, max: usize) -> String {
    let mut end = max.min(s.len());
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    s[..end].into()
}

pub(super) fn controller(tx: &Transaction<'_>, p: &SchedulerPolicy) -> Result<Option<Workstream>> {
    let id: Option<String> = tx
        .query_row(
            "SELECT stream_id FROM orchestrators WHERE project_id=$1",
            [p.project_id.to_string()],
            |r| r.get(0),
        )
        .optional()?;
    let owner = if let Some(id) = id {
        super::work::stream(tx, id.parse().map_err(|_| StoreError::Internal)?)?
    } else {
        let owner = Store::create_stream_in(
            tx,
            &CreateStream {
                request_id: RequestId::new(),
                project_id: p.project_id,
                runner_id: *p.runner_ids.first().ok_or(StoreError::WorkConflict)?,
                goal: "Orchestrator".into(),
                ticket_ids: vec![],
            },
        )?;
        tx.execute(
            "INSERT INTO orchestrators(project_id,stream_id) VALUES($1,$2)",
            params![p.project_id.to_string(), owner.id.to_string()],
        )?;
        owner
    };
    let busy:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM commands WHERE stream_id=$1 AND state IN ('pending','accepted'))",[owner.id.to_string()],|r|r.get(0))?;
    super::supervisor::ensure_automatic(tx, p.project_id, owner.id)?;
    if busy {
        return Ok(None);
    }
    let prepared:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM commands WHERE stream_id=$1 AND state='succeeded' AND ((data)::jsonb #>> ARRAY['kind'])='prepare_workspace' AND (((data)::jsonb #>> ARRAY['ownership_epoch'])::bigint)=$2)",params![owner.id.to_string(),owner.ownership_epoch],|r|r.get(0))?;
    if prepared {
        return Ok(Some(owner));
    }
    let attempted: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM commands WHERE stream_id=$1)",
        [owner.id.to_string()],
        |r| r.get(0),
    )?;
    if !attempted {
        Store::enqueue_in(
            tx,
            owner.id,
            &EnqueueCommand {
                request_id: RequestId::new(),
                expected_revision: owner.revision,
                kind: CommandKind::PrepareWorkspace,
                prompt: None,
            },
            None,
            true,
        )?;
    }
    Ok(None)
}

fn valid_answer(q: &Question, answer: &serde_json::Value) -> bool {
    let Some(values) = answer.as_object() else {
        return false;
    };
    if answer.to_string().len() > 32768 {
        return false;
    }
    if q.external.kind == QuestionKind::Form {
        let Some(fields) = q.external.payload["fields"].as_array() else { return false; };
        return !values.is_empty() && fields.iter().all(|field| {
            let Some(key) = field["key"].as_str() else { return false; };
            match values.get(key) {
                None => field["required"] != true,
                Some(value) => field["type"] == "string" && value.as_str().is_some_and(|text| {
                    !text.trim().is_empty() && !text.chars().any(char::is_control)
                        && field["options"].as_array().is_none_or(|options|
                            options.iter().any(|option| option["value"].as_str() == Some(text)))
                }),
            }
        }) && values.keys().all(|key| fields.iter().any(|field| field["key"].as_str() == Some(key)));
    }
    if q.external.kind != QuestionKind::Permission || values.len() != 1 {
        return false;
    }
    match answer["decision"].as_str() {
        Some("reject") => true,
        Some("once") => {
            let payload = &q.external.payload;
            matches!(payload["action"].as_str(), Some("read" | "grep" | "glob" | "list"))
                && payload["resources"].as_array().is_some_and(|resources| !resources.is_empty()
                    && resources.iter().all(|resource| resource.as_str().is_some_and(|path| {
                        !path.trim().is_empty() && path.trim() == path && !path.starts_with(['/', '~'])
                            && !path.contains(['\\', ':', '*', '?', '[', ']', '{', '}'])
                            && !path.chars().any(char::is_control)
                            && path.split('/').all(|part| !part.is_empty() && !part.starts_with('.'))
                    })))
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn question(kind: QuestionKind, payload: serde_json::Value) -> Question {
        Question {
            orchestration_note: String::new(),
            id: QuestionId::new(),
            command_id: CommandId::new(),
            session_id: "session".into(),
            update_seq: Revision(1),
            state: QuestionState::Pending,
            answer: None,
            answer_request: None,
            external: ExternalQuestion {
                kind,
                external_id: "test-question".into(),
                payload,
            },
        }
    }

    #[test]
    fn model_form_answers_must_match_the_form_schema() {
        let form = question(QuestionKind::Form, json!({"fields":[
            {"key":"choice","type":"string","required":true,"options":[{"value":"keep"}]}
        ]}));
        assert!(valid_answer(&form, &json!({"choice":"keep"})));
        assert!(!valid_answer(&form, &json!({"decision":"once"})));
        assert!(!valid_answer(&form, &json!({"choice":"keep","decision":"once"})));
        assert!(!valid_answer(&form, &json!({"choice":"not an option"})));

        // A form may legitimately declare this field. Its answer is still
        // delivered as form data, not as a reply to a permission request.
        let form = question(QuestionKind::Form, json!({"fields":[{"key":"decision","type":"string"}]}));
        assert!(valid_answer(&form, &json!({"decision":"once"})));
    }

    #[test]
    fn model_cannot_grant_broad_or_sensitive_permissions() {
        let mut q = question(QuestionKind::Permission, json!({"action":"read","resources":["src/lib.rs"]}));
        assert!(valid_answer(&q, &json!({"decision":"once"})));
        assert!(!valid_answer(&q, &json!({"choice":"keep"})));
        assert!(!valid_answer(&q, &json!({"decision":"always"})));
        for resource in ["/etc/hosts", "../private", ".env", "src/**", "C:/temp"] {
            q.external.payload["resources"] = json!([resource]);
            assert!(!valid_answer(&q, &json!({"decision":"once"})));
        }
        q.external.payload = json!({"action":"bash","resources":["git status"]});
        assert!(!valid_answer(&q, &json!({"decision":"once"})));
    }
}
