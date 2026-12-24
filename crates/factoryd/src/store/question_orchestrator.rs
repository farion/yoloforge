//! One durable evaluation per eligible agent question.
use super::*;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
pub(super) struct Evaluation {
    pub question_id: QuestionId,
    pub command_id: CommandId,
    pub request_id: RequestId,
    pub outcome: String,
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
    super::workflow_storage::save_question_evaluation(tx, e)?;
    if e.outcome != "pending" {
        let mut q = super::questions::load(tx, e.question_id)?;
        q.orchestration_note = e.outcome.clone();
        super::questions::save(tx, &mut q)?;
    }
    event(tx, "orchestrator.question", e.question_id.to_string(), e)
}
fn command(tx: &Transaction<'_>, id: CommandId) -> Result<RunnerCommand> {
    super::command_storage::load(tx,id)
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
            WHERE s.id=$1 AND policy.enabled
            AND NOT p.paused
            AND NOT EXISTS(SELECT 1 FROM directs d WHERE d.stream_id=s.id))",
        [target.stream_id.to_string()], |row| row.get::<_, bool>(0),
    )?;
    Ok(enabled && !super::controls::load(tx, target.stream_id)?.is_some_and(|c| c.state != PauseState::Released))
}

fn interview_requested(tx: &Connection, target: &RunnerCommand) -> Result<bool> {
    if target.agent_spec.as_ref().is_some_and(|spec| requests_interview(&spec.prompt)) {
        return Ok(true);
    }
    Ok(tx.query_row("SELECT EXISTS(SELECT 1 FROM tickets t
        JOIN intent_interviews i ON i.ticket_id=t.id
        WHERE t.execution_command=$1)", [target.id.to_string()], |row| row.get(0))?)
}

pub(super) fn can_check_form(tx: &Connection, target: &RunnerCommand, payload: &serde_json::Value) -> Result<bool> {
    Ok(target.agent_spec.is_some()
        && payload["fields"].as_array().is_some_and(|fields| !fields.is_empty())
        && !interview_requested(tx, target)?)
}

pub(super) fn expire_checks(tx: &Transaction<'_>, now: u64,project:Option<ProjectId>) -> Result<()> {
    let scope=project.map_or_else(||"TRUE".into(),|id|format!(
        "EXISTS(SELECT 1 FROM commands scoped JOIN streams s ON s.id=scoped.stream_id WHERE scoped.id=q.command_id AND s.project_id='{id}')"));
    let rows = super::structured_storage::query_questions(
        tx,
        &format!(
            "SELECT {} FROM questions q JOIN events e ON e.kind='question.created' AND e.aggregate_id=q.id
             WHERE {scope} AND q.state='pending' AND q.orchestration_note=$1 AND e.created_unix_ms<=$2",
            super::structured_storage::QUESTION_HEADER_COLS,
        ),
        params![QUESTION_AUTOMATION_PENDING, now.saturating_sub(120_000)],
    )?;
    for mut q in rows {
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
        || target.agent_spec.is_none() || interview_requested(tx, &target)?
        || target.agent_progress.as_ref().is_some_and(|a| matches!(a.phase, AgentPhase::Unknown | AgentPhase::Finalizing))
        || super::controls::load(tx, owner.id)?.is_some_and(|c| c.state != PauseState::Released)
        || super::tasks::deletion_stop_requested(tx, target.id)?
    {
        return Ok(());
    }
    let mut active=tx.prepare("SELECT COALESCE(prompt,description) FROM tickets
        WHERE project_id=$1 AND execution_command=$2")?;
    for prompt in active.query_map(params![owner.project_id.to_string(),target.id.to_string()],|r|r.get::<_,String>(0))? {
        if requests_interview(&prompt?) {
            return Ok(());
        }
    }
    let notes = super::catalog_storage::query_knowledge(
        tx,
        "WHERE k.project_id=$1 AND k.retired=0
            AND k.source=$2
            AND k.source_command IS NULL
            AND (k.branch IS NULL OR k.branch=$3)
            AND (k.ticket_id IS NULL OR k.ticket_id IN (
                SELECT id FROM tickets WHERE project_id=$1 AND execution_command=$4
            )) LIMIT 65",
        params![
            owner.project_id.to_string(),
            APPROVED_FAQ_SOURCE,
            target.workspace_spec.as_ref().map(|s| s.base_branch.as_str()).unwrap_or(&owner.branch),
            target.id.to_string(),
        ],
    )?;
    if notes.len() > 64 {
        return Ok(());
    }
    let mut selected = None;
    for note in notes {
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

fn needs_tick(state: QuestionState, outcome: Option<&str>) -> bool {
    match outcome {
        Some("pending") => true, // Also settle evaluations whose question was answered meanwhile.
        Some(_) => false,
        None => state==QuestionState::Pending,
    }
}

pub(super) fn tick(tx: &Transaction<'_>, p: &SchedulerPolicy) -> Result<()> {
    let questions = super::structured_storage::query_questions(
        tx,
        &format!(
            "SELECT {} FROM questions q JOIN commands c ON c.id=q.command_id
             LEFT JOIN command_agents ca ON ca.command_id=c.id JOIN streams s ON s.id=c.stream_id
              WHERE s.project_id=$1 AND NOT COALESCE(ca.read_only,false) AND COALESCE(ca.role,'')<>'merger'
                AND NOT EXISTS(SELECT 1 FROM directs d WHERE d.stream_id=c.stream_id)
                AND NOT EXISTS(SELECT 1 FROM question_evaluations e
                    WHERE e.question_id=q.id AND e.outcome<>'pending')
                AND (q.state='pending' OR EXISTS(SELECT 1 FROM question_evaluations e
                    WHERE e.question_id=q.id AND e.outcome='pending'))
             ORDER BY q.rowid NULLS FIRST",
            super::structured_storage::QUESTION_HEADER_COLS,
        ),
        [p.project_id.to_string()],
    )?;
    let qids = questions.iter().map(|q| q.id.to_string()).collect::<Vec<_>>();
    let mut evals = std::collections::BTreeMap::new();
    if !qids.is_empty() {
        let mut stmt = tx.prepare(
            "SELECT question_id,command_id,request_id,outcome FROM question_evaluations WHERE question_id=ANY($1::text[])"
        )?;
        for row in stmt.query_map([qids], |r| {
            let qid: String = r.get(0)?;
            Ok((
                qid.clone(),
                Evaluation {
                    question_id: qid.parse().map_err(|_| pg::Error::Conversion)?,
                    command_id: r.get::<_, String>(1)?.parse().map_err(|_| pg::Error::Conversion)?,
                    request_id: r.get::<_, String>(2)?.parse().map_err(|_| pg::Error::Conversion)?,
                    outcome: r.get(3)?,
                },
            ))
        })? {
            let (qid, ev) = row?;
            evals.insert(qid, ev);
        }
    }
    for q in questions {
        let mut previous = evals.remove(&q.id.to_string());
        if let Some(evaluation) = previous.as_ref().filter(|e|e.outcome=="pending") {
            let old = command(tx,evaluation.command_id)?;
            if !super::factory_orchestrator::is_command(&old) {
                if matches!(old.state,CommandState::Pending|CommandState::Accepted) {
                    super::tasks::stop_closed_command(tx,old)?;
                }
                previous = None;
            }
        }
        if !needs_tick(q.state,previous.as_ref().map(|evaluation|evaluation.outcome.as_str())) {
            continue;
        }
        let target=command(tx,q.command_id)?;
        // Fixed auxiliary postprocessing and question evaluators must never
        // recursively launch other model jobs through their own questions.
        if !target.agent_spec.as_ref().is_some_and(|spec|super::agent_policy::question_source(&spec.role)) {
            continue;
        }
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
        if let Some(mut e) = previous {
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
        let pins = super::models::for_command(tx, &target)?;
        let pinned = pins.as_ref().and_then(|m| m.orchestrator.as_ref());
        let selected = match pinned {
            Some(model) => Some(model.clone()),
            None => super::models::role_selection(tx, p.project_id, "orchestrator")?,
        };
        let controller = super::factory_orchestrator::controller(tx, p.project_id)?;
        let evidence = serde_json::json!({"goal":owner.goal,"task":target.agent_spec.as_ref().map(|a|clip(a.user_prompt.as_deref().unwrap_or(&a.prompt),3000)),"question":q.external});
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
            selected.as_ref(),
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

#[test]
fn stateless_question_tick_skips_finished_history_but_settles_pending_evaluations() {
    for state in [QuestionState::Pending,QuestionState::AnswerQueued,QuestionState::Answered,
        QuestionState::Unknown,QuestionState::Rejected] {
        assert_eq!(needs_tick(state,None),state==QuestionState::Pending);
        assert!(needs_tick(state,Some("pending")));
        for outcome in ["human: approval required","discarded: permission no longer pending","answer queued"] {
            assert!(!needs_tick(state,Some(outcome)));
        }
    }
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
    controller_on(tx, p, None)
}

pub(super) fn controller_for_model(
    tx: &Transaction<'_>, p: &SchedulerPolicy, model: Option<&factory_protocol::models::ModelSelection>,
    preferred: Option<RunnerId>,
) -> Result<Option<Workstream>> {
    let Some(model) = model.filter(|m| m.access_id == factory_protocol::models::CLAUDE_AGENT_ACCESS) else {
        return controller(tx, p);
    };
    for runner in preferred.into_iter().chain(p.runner_ids.iter().copied()) {
        if super::controller_lifecycle::runner_online(tx, runner)?
            && super::models::claude_model_ready(tx, runner, &model.model_id)? {
            return controller_on(tx, p, Some(runner));
        }
    }
    Ok(None)
}

fn controller_on(tx: &Transaction<'_>, p: &SchedulerPolicy, local_runner: Option<RunnerId>) -> Result<Option<Workstream>> {
    let id: Option<String> = tx
        .query_row(
            "SELECT stream_id FROM orchestrators WHERE project_id=$1",
            [p.project_id.to_string()],
            |r| r.get(0),
        )
        .optional()?;
    let existing = id.map(|id| super::work::stream(tx, id.parse().map_err(|_| StoreError::Internal)?)).transpose()?;
    let existing = match existing {
        Some(owner) if super::controller_lifecycle::runner_online(tx, owner.runner_id)? => Some(owner),
        _ => None,
    };
    let owner = if let Some(owner) = existing.filter(|owner| local_runner.is_none_or(|runner| owner.runner_id == runner)) {
        owner
    } else {
        let owner = Store::create_stream_in(
            tx,
            &CreateStream {
                request_id: RequestId::new(),
                project_id: p.project_id,
                runner_id: local_runner.or_else(|| p.runner_ids.first().copied()).ok_or(StoreError::WorkConflict)?,
                goal: "Orchestrator".into(),
                ticket_ids: vec![],
            },
        )?;
        tx.execute(
            "INSERT INTO orchestrators(project_id,stream_id) VALUES($1,$2)
             ON CONFLICT(project_id) DO UPDATE SET stream_id=excluded.stream_id",
            params![p.project_id.to_string(), owner.id.to_string()],
        )?;
        owner
    };
    let busy:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM commands WHERE stream_id=$1 AND state IN ('pending','accepted'))",[owner.id.to_string()],|r|r.get(0))?;
    super::supervisor::ensure_automatic(tx, p.project_id, owner.id)?;
    if busy || (local_runner.is_some() && super::controls::load(tx, owner.id)?.is_some_and(|c| c.state != PauseState::Released)) {
        return Ok(None);
    }
    let prepared:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM commands WHERE stream_id=$1 AND state='succeeded' AND kind='prepare_workspace' AND ownership_epoch=$2)",params![owner.id.to_string(),owner.ownership_epoch],|r|r.get(0))?;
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
    #[test]
    fn stateless_yolo720_automation_does_not_queue_the_corrupted_option() {
        let fixture:serde_json::Value=serde_json::from_str(include_str!(
            "../../../../shared/question-answer-utf8.json")).unwrap();
        let question:Question=serde_json::from_value(fixture["question"].clone()).unwrap();
        let intact=json!({"q0":question.external.payload["fields"][0]["options"][0]["value"]});
        let summary=json!({"action":"answer","answer":intact,"reason":"Test fixture"}).to_string();
        let Decision::Answer {answer,..}=serde_json::from_str::<Decision>(&summary).unwrap()
            else {panic!("Expected answer decision");};
        assert!(valid_answer(&question,&answer));
        assert_eq!(answer,intact);
        assert!(!valid_answer(&question,question.answer.as_ref().unwrap()));
        // Documented FAQ automation also cannot choose a value for this
        // custom-enabled question, and thus cannot recode its option.
        let schema=form_schema(&question).unwrap();
        let note=json!({"form":schema,"answer":intact}).to_string();
        assert!(approved_form_answer(&schema,&note).is_none());
    }

    fn question(kind: QuestionKind, payload: serde_json::Value) -> Question {
        Question {
            observed_unix_ms: None,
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
