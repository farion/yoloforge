use super::*;

#[test]
fn stateless_postgres_bridge_accepts_only_inclusive_supported_versions() {
    for version in 0..=212 {
        assert_eq!(
            validate_existing(version).is_ok(),
            (166..=211).contains(&version),
            "{version}"
        );
    }
    assert!(validate_existing(-1).is_err());
    for version in [i64::MIN, 0, 60, 165, 212, i64::MAX] {
        let error = validate_existing(version).unwrap_err().to_string();
        assert!(error.contains(&version.to_string()));
        assert!(error.contains("166..=211"));
    }
    assert_eq!(CURRENT_SCHEMA, super::super::SCHEMA_VERSION);
}

#[test]
fn stateless_postgres_fresh_schema_is_direct_and_relational() {
    let sql = current::SQL;
    for relation in [
        "factory_schema",
        "projects",
        "tickets",
        "commands",
        "events",
        "requests",
        "archive_messages",
        "archive_conversation_order",
        "intent_inputs",
        "background_work",
        "chat_admin_grants",
        "session_selection_delivery",
        "session_prompt_selections",
        "model_reasoning_variants",
        "chat_checkout_sync",
        "chat_checkout_deliveries",
    ] {
        assert!(
            sql.contains(&format!("CREATE TABLE {relation}("))
                || sql.contains(&format!("CREATE TABLE {relation} ("))
                || sql.contains(&format!("CREATE TABLE IF NOT EXISTS {relation} (")),
            "{relation}"
        );
    }
    assert!(sql.contains("INSERT INTO factory_schema VALUES(211)"));
    for retired in [
        " IS JSON",
        "::jsonb",
        "CREATE TABLE event_nodes",
        "CREATE TABLE request_nodes",
        "CREATE TABLE archive_message_nodes",
        "CREATE TABLE archive_order_repairs",
        "UPDATE tickets SET",
        "UPDATE commands SET",
        "version=60",
    ] {
        assert!(!sql.contains(retired), "{retired}");
    }
    assert_eq!(current::INSTALL[0], current::SQL);
    assert!(current::INSTALL
        .iter()
        .any(|batch| batch.contains("CREATE TABLE IF NOT EXISTS archive_native (")));
    assert!(current::INSTALL
        .iter()
        .any(|batch| batch.contains("CREATE TABLE history_project (")));
}

#[test]
fn stateless_postgres_fresh_schema_keeps_current_pointer_and_native_header_contracts() {
    let sql = current::SQL;
    let tickets = sql
        .split_once("CREATE TABLE tickets(")
        .unwrap()
        .1
        .split_once("CREATE TABLE streams(")
        .unwrap()
        .0;
    assert!(tickets.contains("title_input_event bigint"));
    assert!(sql
        .contains("FOREIGN KEY(title_input_event) REFERENCES events(sequence) ON DELETE SET NULL"));
    let questions = sql
        .split_once("CREATE TABLE questions(")
        .unwrap()
        .1
        .split_once("CREATE TABLE archive_status(")
        .unwrap()
        .0;
    for column in [
        "clarification_answer",
        "answer_decision",
        "first_field_title",
        "has_attachment",
        "clarification_ticket_id",
        "direct_intent_title",
    ] {
        assert!(
            !questions.contains(column),
            "{column} is owned by current typed native relations"
        );
    }
    assert!(questions.contains("answer_present boolean NOT NULL DEFAULT false"));
    let messages = sql
        .split_once("CREATE TABLE archive_messages(")
        .unwrap()
        .1
        .split_once("CREATE TABLE archive_blobs(")
        .unwrap()
        .0;
    for column in [
        "tokens_input",
        "tokens_output",
        "cost_usd",
        "provider_id",
        "model_id",
        "has_inline_attachment",
    ] {
        assert!(
            !messages.contains(column),
            "{column} is owned by archive_native"
        );
    }
    assert!(!sql.contains("CREATE TABLE archive_message_file_refs"));
    assert!(messages.contains("child_session_id text"));
    assert!(messages.contains("native_fingerprint text"));
}

#[test]
fn stateless_postgres_version_fence_rejects_missing_ambiguous_and_invalid_markers() {
    for (count, value) in [
        (0, None),
        (2, Some(166)),
        (1, None),
        (1, Some(-1)),
        (1, Some(212)),
    ] {
        assert!(existing_version(count, value).is_err());
    }
    for version in [166, 193, 206, 207, 208, 209, 210, 211] {
        assert_eq!(existing_version(1, Some(version)).unwrap(), version as u32);
    }
}
