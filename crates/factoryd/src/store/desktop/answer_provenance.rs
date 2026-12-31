//! Read-only conversation annotation, derived from the existing evaluation and
//! answer-request relation. Never persist a second copy of the answer's author
//! or change native inputs, answers or output.
use super::*;
use serde_json::Value;

const ANSWER_AGENT: &str = "factory_answer_agent";
const ANSWER_REASON: &str = "factory_answer_reason";

fn agent_name(
    answer_request: Option<&str>,
    evaluation_request: &str,
    outcome: &str,
    role: &str,
) -> Option<&'static str> {
    if answer_request != Some(evaluation_request)
        || evaluation_request.is_empty()
        || !outcome.starts_with("answer queued: ")
    {
        return None;
    }
    match role {
        "orchestrator-question" => Some("Orchestrator"),
        _ if outcome.starts_with("answer queued: approved project FAQ ") => Some("Factory"),
        _ => None,
    }
}

fn parts_mut(message: &mut Value) -> Option<&mut Vec<Value>> {
    let key = if message["content"].is_array() {
        "content"
    } else {
        "parts"
    };
    message.get_mut(key)?.as_array_mut()
}

pub(super) fn project(
    messages: &mut BTreeMap<u64, Value>,
    authors: &BTreeMap<(String, String), (String, String)>,
) {
    for message in messages.values_mut() {
        let Some(id) = message["id"].as_str().map(str::to_owned) else {
            continue;
        };
        let Some(parts) = parts_mut(message) else {
            continue;
        };
        for part in parts {
            if part["name"].as_str().or_else(|| part["tool"].as_str()) != Some("question") {
                continue;
            }
            let author = ["id", "callID"]
                .iter()
                .filter_map(|key| part[*key].as_str())
                .find_map(|call| authors.get(&(id.clone(), call.to_owned())));
            if let Some((author, reason)) = author {
                part[ANSWER_AGENT] = Value::String(author.clone());
                part[ANSWER_REASON] = Value::String(reason.clone());
            }
        }
    }
}

pub(super) fn attach(
    db: &Connection,
    sources: &[String],
    messages: &mut BTreeMap<u64, Value>,
) -> Result<()> {
    let ids = messages
        .values()
        .filter(|message| {
            message["content"]
                .as_array()
                .or_else(|| message["parts"].as_array())
                .is_some_and(|parts| {
                    parts.iter().any(|part| {
                        part["name"].as_str().or_else(|| part["tool"].as_str()) == Some("question")
                    })
                })
        })
        .filter_map(|message| message["id"].as_str().map(str::to_owned))
        .collect::<Vec<_>>();
    project(messages, &authors(db, sources, ids)?);
    Ok(())
}

pub(super) fn authors(
    db: &Connection,
    sources: &[String],
    ids: Vec<String>,
) -> Result<BTreeMap<(String, String), (String, String)>> {
    if ids.is_empty() {
        return Ok(BTreeMap::new());
    }
    // Native message/call identities survive continuation ownership changes.
    // Scope the join to the selected projects, not the current archive owner.
    let rows=db.prepare("SELECT
            convert_from(n.metadata_tool_message_id,'UTF8'),
            convert_from(n.metadata_tool_id,'UTF8'),
            q.answer_request,e.request_id,e.outcome,a.role
        FROM question_native n JOIN questions q ON q.id=n.question_id
        JOIN question_evaluations e ON e.question_id=q.id
        JOIN command_agents a ON a.command_id=e.command_id
        JOIN commands owner ON owner.id=q.command_id JOIN streams scope ON scope.id=owner.stream_id
        WHERE n.metadata_tool_message_id=ANY(
            SELECT convert_to(id,'UTF8') FROM unnest($1::text[]) id)
            AND n.metadata_tool_id IS NOT NULL AND q.answer_present
            AND scope.project_id IN (SELECT s.project_id FROM commands c JOIN streams s ON s.id=c.stream_id
                WHERE c.id=ANY($2::text[]))")?
        .query_map(params![ids,sources.to_vec()],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,
            r.get::<_,Option<String>>(2)?,r.get::<_,String>(3)?,r.get::<_,String>(4)?,r.get::<_,String>(5)?)))?
        .collect::<pg::Result<Vec<_>>>()?;
    let mut authors = BTreeMap::new();
    for (message, call, answer, request, outcome, role) in rows {
        if let Some(name) = agent_name(answer.as_deref(), &request, &outcome, &role) {
            authors.insert(
                (message, call),
                (
                    name.to_owned(),
                    outcome["answer queued: ".len()..].to_owned(),
                ),
            );
        }
    }
    Ok(authors)
}

#[cfg(test)]
#[path = "../../../tests/unit/store/desktop/answer_provenance.rs"]
mod tests;
