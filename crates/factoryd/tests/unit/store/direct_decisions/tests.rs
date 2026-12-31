#[test]
fn stateless_only_explicitly_completed_turns_without_decisions_clear_attention() {
    let fact = |id: &str, needs_input, completed| {
        Ok((id.to_string(), None, true, None, needs_input, completed))
    };
    let decisions = super::super::decision_facts([
        fact("clear", false, true),
        fact("pending", true, false),
        fact("pending", false, true),
        fact("incomplete", false, false),
    ])
    .unwrap();
    let ids = ["missing", "pending", "clear", "incomplete"].map(str::to_string);
    assert_eq!(clear_decisions(&ids, &decisions), ["clear"]);
    assert!(super::super::decision_facts([Ok((
        "bad".into(),
        Some(vec![0xff]),
        true,
        None,
        false,
        true
    ))])
    .is_err());
    let migration = include_str!("../../../../postgres/current/decisions.sql");
    for table in [
        "archive_messages",
        "command_progress",
        "commands",
        "directs",
    ] {
        assert!(migration.contains(&format!("ON {table}")));
    }
}
use super::*;

#[test]
fn stateless_release_deferral_only_accepts_the_idle_completed_current_chat_turn() {
    use factory_protocol::directs::{Direct, DirectState};
    let command = CommandId::new();
    let mut direct: Direct = serde_json::from_value(serde_json::json!({
        "id":CommandId::new(), "project_id":ProjectId::new(), "state":"open",
        "created_unix_ms":1, "stream_id":null, "selection":null,
        "root_command_id":command, "current_command_id":command, "preparation_failed":false
    }))
    .unwrap();
    assert!(can_defer_release(
        &direct,
        command,
        CommandState::Succeeded,
        false
    ));
    for state in [
        CommandState::Pending,
        CommandState::Accepted,
        CommandState::Failed,
    ] {
        assert!(!can_defer_release(&direct, command, state, false));
    }
    assert!(!can_defer_release(
        &direct,
        command,
        CommandState::Succeeded,
        true
    ));
    assert!(!can_defer_release(
        &direct,
        CommandId::new(),
        CommandState::Succeeded,
        false
    ));
    direct.deferred_release_command_id = Some(command);
    let reloaded: Direct = serde_json::from_value(serde_json::to_value(&direct).unwrap()).unwrap();
    assert!(reloaded.release_deferred());
    assert!(can_defer_release(
        &reloaded,
        command,
        CommandState::Succeeded,
        false
    ));
    direct.current_command_id = Some(CommandId::new());
    assert!(!direct.release_deferred());
    direct.current_command_id = Some(command);
    for state in [DirectState::Archiving, DirectState::Archived] {
        direct.state = state;
        assert!(!can_defer_release(
            &direct,
            command,
            CommandState::Succeeded,
            false
        ));
    }
    direct.state = DirectState::Open;
    direct.release_agent = true;
    assert!(!can_defer_release(
        &direct,
        command,
        CommandState::Succeeded,
        false
    ));
}

#[test]
fn stateless_release_offers_keep_attention_even_after_turn_completion() {
    let ddl = include_str!("../../../../postgres/current/deferred_releases.sql");
    assert!(ddl.contains("REFERENCES commands(id)"));
    let offer = "Bereit.\n\n[Release vorbereiten](yoloforge://direct/release)";
    for (summary, text) in [
        (Some(offer.as_bytes().to_vec()), None),
        (None, Some(offer.to_string())),
    ] {
        let decisions =
            super::super::decision_facts([Ok(("offer".into(), summary, true, text, false, true))])
                .unwrap();
        assert_eq!(decisions.get("offer"), Some(&true));
        assert!(clear_decisions(&["offer".into()], &decisions).is_empty());
    }
}

#[test]
fn stateless_release_deferral_validates_explicit_and_plain_rollout_offers_only() {
    for text in [
        "Bereit.\n\n[Release vorbereiten](yoloforge://direct/release)",
        "Noch nicht ausgerollt: Factory und Runner benötigen die neue Version.",
    ] {
        assert!(release_offered(vec![(None, Some(text.into()))]));
        assert!(release_offered(vec![(
            Some(text.as_bytes().to_vec()),
            None
        )]));
    }
    for text in [
        "Fertig.",
        "Factory und Runner sind ausgerollt.",
        "Weiter.\n\n[Folge-Intent erstellen](yoloforge://direct/follow-up)",
        "```md\nBereit.\n\n[Release vorbereiten](yoloforge://direct/release)",
    ] {
        assert!(!release_offered(vec![(None, Some(text.into()))]));
    }
}
