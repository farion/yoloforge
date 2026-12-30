use super::*;

#[test]
fn stateless_log_access_defaults_off_on_install_and_upgrade() {
    let bridge = include_str!("../../../src/store/bootstrap/bridge.rs");
    let upgrade = bridge.split("if version == 200 {").nth(1).unwrap().split("version = 201").next().unwrap();
    for sql in [current::SQL, upgrade] {
        assert!(sql.contains("cross_project_logs boolean NOT NULL DEFAULT false"));
    }
}

#[test]
fn stateless_follow_up_identity_is_unique_per_answer_on_install_and_upgrade() {
    let bridge = include_str!("../../../src/store/bootstrap/bridge.rs");
    let upgrade = bridge.split("if version == 197 {").nth(1).unwrap().split("version = 198").next().unwrap();
    for sql in [current::SQL.split("CREATE TABLE direct_result_intents(").nth(1).unwrap()
        .split(");").next().unwrap(), upgrade] {
        assert!(sql.contains("message_id text"));
        assert!(sql.contains("UNIQUE(direct_id,message_id)"));
    }
}

#[test]
fn stateless_postgres_bridge_accepts_only_inclusive_supported_versions() {
    for version in 0..=204 {
        assert_eq!(validate_existing(version).is_ok(), (166..=203).contains(&version), "{version}");
    }
    assert!(validate_existing(-1).is_err());
    for version in [i64::MIN,0,60,165,204,i64::MAX] {
        let error=validate_existing(version).unwrap_err().to_string();
        assert!(error.contains(&version.to_string()));
        assert!(error.contains("166..=203"));
    }
    assert_eq!(CURRENT_SCHEMA, super::super::SCHEMA_VERSION);
}

#[test]
fn stateless_schema_197_adds_chat_sync_after_targeted_background_work() {
    let bridge=include_str!("../../../src/store/bootstrap/bridge.rs");
    let step=bridge.split("if version == 196 {").nth(1).unwrap()
        .split("version = 197").next().unwrap();
    assert!(step.contains("/current/chat_checkout_sync.sql"));
    assert!(step.contains("structured_storage::migrate_event_replay_contracts(tx)?;"));
    assert!(bridge.find("196_targeted_work.sql").unwrap()<bridge.find("if version == 196 {").unwrap());
}

#[test]
fn stateless_postgres_fresh_schema_is_direct_and_relational() {
    let sql=current::SQL;
    for relation in ["factory_schema","projects","tickets","commands","events","requests",
        "archive_messages","archive_conversation_order","intent_inputs","background_work","chat_admin_grants",
         "session_selection_delivery","session_prompt_selections","model_reasoning_variants",
         "chat_checkout_sync","chat_checkout_deliveries"] {
        assert!(sql.contains(&format!("CREATE TABLE {relation}(")) ||
            sql.contains(&format!("CREATE TABLE {relation} (")) ||
            sql.contains(&format!("CREATE TABLE IF NOT EXISTS {relation} (")), "{relation}");
    }
    assert!(sql.contains("INSERT INTO factory_schema VALUES(203)"));
    for retired in [" IS JSON", "::jsonb", "CREATE TABLE event_nodes", "CREATE TABLE request_nodes",
        "CREATE TABLE archive_message_nodes", "CREATE TABLE archive_order_repairs",
        "UPDATE tickets SET", "UPDATE commands SET", "version=60"] {
        assert!(!sql.contains(retired), "{retired}");
    }
    let install=include_str!("../../../src/store/bootstrap/current.rs");
    assert!(!install.contains("/postgres/001_"));
    assert!(!install.contains("bridge::"));
    assert!(install.contains("native::SQL"));
    assert!(install.contains("history::SQL"));
}

#[test]
fn stateless_postgres_fresh_schema_keeps_current_pointer_and_native_header_contracts() {
    let sql=current::SQL;
    let tickets=sql.split_once("CREATE TABLE tickets(").unwrap().1.split_once("CREATE TABLE streams(").unwrap().0;
    assert!(tickets.contains("title_input_event bigint"));
    assert!(sql.contains("FOREIGN KEY(title_input_event) REFERENCES events(sequence) ON DELETE SET NULL"));
    let questions=sql.split_once("CREATE TABLE questions(").unwrap().1.split_once("CREATE TABLE archive_status(").unwrap().0;
    for column in ["clarification_answer","answer_decision","first_field_title","has_attachment",
        "clarification_ticket_id","direct_intent_title"] {
        assert!(!questions.contains(column),"{column} is owned by current typed native relations");
    }
    assert!(questions.contains("answer_present boolean NOT NULL DEFAULT false"));
    let messages=sql.split_once("CREATE TABLE archive_messages(").unwrap().1.split_once("CREATE TABLE archive_blobs(").unwrap().0;
    for column in ["tokens_input","tokens_output","cost_usd","provider_id","model_id","has_inline_attachment"] {
        assert!(!messages.contains(column),"{column} is owned by archive_native");
    }
    assert!(!sql.contains("CREATE TABLE archive_message_file_refs"));
    assert!(messages.contains("child_session_id text"));
    assert!(messages.contains("native_fingerprint text"));
}

#[test]
fn stateless_postgres_version_fence_precedes_every_installation_write() {
    let source=include_str!("../../../src/store/bootstrap.rs");
    let initialized=source.find("if initialized {").unwrap();
    let fence=source[initialized..].find("validate_existing(version)?").unwrap()+initialized;
    for write in ["bridge::upgrade(&tx", "current::install(&tx", "releases::fail_active(&tx",
        "std::fs::create_dir_all(parent)?"] {
        assert!(source.find(write).unwrap()>fence, "{write}");
    }
    let bridge=include_str!("../../../src/store/bootstrap/bridge.rs");
    assert!(!bridge.contains("/postgres/165_"));
    assert!(bridge.contains("(166,"));
    assert!(bridge.contains("(185,"));
    assert!(bridge.contains("if version == 186"));
    assert!(bridge.contains("if version == 187"));
    assert!(!bridge.contains("clock_timestamp"));
}
