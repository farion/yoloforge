use super::*;

#[derive(Debug, Default, PartialEq, Eq)]
struct Facts {
    measurement: bool,
    decision: bool,
    prompt: bool,
    statistics: bool,
}

fn facts(message: &serde_json::Value) -> Facts {
    let assistant = message["type"] == "assistant";
    let tokens = &message["tokens"];
    let measured = assistant
        && [
            &tokens["input"],
            &tokens["output"],
            &tokens["reasoning"],
            &tokens["cache"]["read"],
            &tokens["cache"]["write"],
        ]
        .into_iter()
        .all(|v| v.as_u64().is_some() || v.as_f64().is_some_and(|n| n >= 0. && n.fract() == 0.));
    let user = message["type"] == "user";
    let decision = assistant
        && message["content"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|part| {
                (part["type"] == "tool"
                    && part["name"] == "factory_turn_signal"
                    && part["state"]["status"] == "completed")
                    || (message["finish"] == "stop"
                        && part["type"] == "text"
                        && part["text"]
                            .as_str()
                            .is_some_and(|text| text.contains("yoloforge://direct/")))
            });
    Facts {
        measurement: measured,
        prompt: user
            && message["id"]
                .as_str()
                .is_some_and(|id| id.starts_with("msg_factory_")),
        decision,
        statistics: measured
            || assistant && (!message["cost"].is_null() || !message["time"]["completed"].is_null())
            || user
                && !message["id"]
                    .as_str()
                    .is_some_and(|id| id.starts_with("msg_factory_")),
    }
}

pub(super) fn dispatch(
    tx: &Transaction<'_>,
    command: &str,
    sequence: u64,
    message: &serde_json::Value,
) -> Result<()> {
    let facts = facts(message);
    if facts.statistics {
        tx.execute(
            "INSERT INTO statistics_work(kind,source) VALUES('archive',$1)
            ON CONFLICT(kind,source) DO UPDATE SET revision=excluded.revision",
            [sequence.to_string()],
        )?;
    }
    if facts.measurement || facts.prompt {
        tx.execute("INSERT INTO token_projection_work(command_id)
            SELECT $1 WHERE $2 OR EXISTS(SELECT 1 FROM archive_messages m JOIN archive_native n ON n.sequence=COALESCE(m.body_sequence,m.sequence)
                WHERE m.command_id=$1 AND n.tokens_input_state<>0)
            ON CONFLICT(command_id) DO UPDATE SET revision=excluded.revision",
            params![command,facts.measurement])?;
    }
    if facts.decision || message["type"] == "user" {
        tx.execute("INSERT INTO direct_decision_work(command_id)
            SELECT c.id FROM commands c WHERE c.id=$1 AND c.state='succeeded'
                AND EXISTS(SELECT 1 FROM directs WHERE current_command_id=c.id AND NOT deleted AND state<>'archived')
            ON CONFLICT(command_id) DO UPDATE SET revision=excluded.revision",[command])?;
    }
    Ok(())
}

#[cfg(test)]
#[path = "../../../tests/unit/store/archive_facts.rs"]
mod tests;
