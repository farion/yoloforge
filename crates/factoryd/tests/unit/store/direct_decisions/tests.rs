#[test]
fn stateless_decisions_are_background_only_and_revision_checked_before_publish() {
    let reads=include_str!("../../../../src/store/directs.rs").split("pub(super) fn completed_decisions(").nth(1).unwrap()
        .split("pub(super) fn evaluate_decisions(").next().unwrap();
    assert!(reads.contains("FROM direct_decision_cache"));
    assert!(reads.contains("NOT EXISTS(SELECT 1 FROM direct_decision_cache"));
    assert!(reads.contains("c.kind='run_agent'"));
    assert!(reads.contains("c.state='succeeded'"));
    assert!(reads.contains("FROM direct_decision_work dirty"));
    assert!(!reads.contains("DECISION_FACTS_SQL"));
    let worker=include_str!("../../../../src/store/direct_decisions.rs").split("#[cfg(test)]").next().unwrap()
        .replace("\r\n", "\n");
    assert!(worker.find("tx.commit()?;\n        drop(db);").unwrap()<worker.rfind("self.0.background(\"decisions\")").unwrap());
    assert!(worker.contains("LIMIT 16"));
    assert!(worker.contains("w.command_id=batch.id AND w.revision=batch.rev::bigint"));
    assert!(worker.contains("FROM accepted WHERE command_id=ANY($3::text[])"));
    assert!(worker.contains("USING accepted a"));
    assert!(worker.contains("NOT (a.command_id=ANY($3::text[]))"));
    assert!(worker.contains("if *changed {event("));
    assert!(worker.contains("decisions.get(*id)==Some(&false)"));
    let migration=include_str!("../../../../postgres/current/decisions.sql");
    for table in ["archive_messages","command_progress","commands","directs"] {
        assert!(migration.contains(&format!("ON {table}")));
    }
}
use super::*;

#[test]
fn stateless_release_deferral_only_accepts_the_idle_completed_current_chat_turn() {
    use factory_protocol::directs::{Direct,DirectState};
    let command = CommandId::new();
    let mut direct: Direct = serde_json::from_value(serde_json::json!({
        "id":CommandId::new(), "project_id":ProjectId::new(), "state":"open",
        "created_unix_ms":1, "stream_id":null, "selection":null,
        "root_command_id":command, "current_command_id":command, "preparation_failed":false
    })).unwrap();
    assert!(can_defer_release(&direct,command,CommandState::Succeeded,false));
    for state in [CommandState::Pending,CommandState::Accepted,CommandState::Failed] {
        assert!(!can_defer_release(&direct,command,state,false));
    }
    assert!(!can_defer_release(&direct,command,CommandState::Succeeded,true));
    assert!(!can_defer_release(&direct,CommandId::new(),CommandState::Succeeded,false));
    direct.deferred_release_command_id = Some(command);
    let reloaded: Direct = serde_json::from_value(serde_json::to_value(&direct).unwrap()).unwrap();
    assert!(reloaded.release_deferred());
    assert!(can_defer_release(&reloaded,command,CommandState::Succeeded,false));
    direct.current_command_id = Some(CommandId::new());
    assert!(!direct.release_deferred());
    direct.current_command_id = Some(command);
    for state in [DirectState::Archiving,DirectState::Archived] {
        direct.state = state;
        assert!(!can_defer_release(&direct,command,CommandState::Succeeded,false));
    }
    direct.state = DirectState::Open;
    direct.release_agent = true;
    assert!(!can_defer_release(&direct,command,CommandState::Succeeded,false));
}

#[test]
fn stateless_release_deferral_is_relational_and_filters_attention_without_rewriting_history() {
    let ddl = include_str!("../../../../postgres/current/deferred_releases.sql");
    assert!(ddl.contains("REFERENCES commands(id)"));
    let reads = include_str!("../../../../src/store/directs.rs")
        .split("pub(super) fn completed_decisions(").nth(1).unwrap()
        .split("pub(super) fn evaluate_decisions(").next().unwrap();
    assert!(reads.contains("d.deferred_release_command_id=c.id"));
    let mutation = include_str!("../../../../src/store/direct_decisions.rs")
        .split("pub fn defer_direct_release(").nth(1).unwrap()
        .split("pub fn refresh_direct_decisions(").next().unwrap();
    for forbidden in ["enqueue", "set_direct_archived", "UPDATE archive", "DELETE FROM archive"] {
        assert!(!mutation.contains(forbidden));
    }
    assert!(mutation.contains("release_offered(rows)"));
    assert!(mutation.contains("params![vec![command.id.to_string()],true]"));
}

#[test]
fn stateless_release_deferral_validates_explicit_and_plain_rollout_offers_only() {
    for text in [
        "Bereit.\n\n[Release vorbereiten](yoloforge://direct/release)",
        "Noch nicht ausgerollt: Factory und Runner benötigen die neue Version.",
    ] {
        assert!(release_offered(vec![(None,Some(text.into()))]));
        assert!(release_offered(vec![(Some(text.as_bytes().to_vec()),None)]));
    }
    for text in [
        "Fertig.",
        "Factory und Runner sind ausgerollt.",
        "Weiter.\n\n[Folge-Intent erstellen](yoloforge://direct/follow-up)",
        "```md\nBereit.\n\n[Release vorbereiten](yoloforge://direct/release)",
    ] {
        assert!(!release_offered(vec![(None,Some(text.into()))]));
    }
}
