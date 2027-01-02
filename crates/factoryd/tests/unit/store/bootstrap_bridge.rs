use super::*;

#[test]
fn stateless_chat_receipt_upgrade_repairs_existing_tables_before_publishing_schema_211() {
    // Schema evolution is an architectural contract: an IF NOT EXISTS CREATE
    // cannot add the missing collection column on a deployed receipt table.
    let repair = include_str!("../../../postgres/211_chat_admin_intent_order_history.sql");
    let (version, step) = pending_steps(210).next().unwrap();
    assert_eq!(version, 210);
    assert_eq!(step.batches(false), &[repair]);
    let statements = repair
        .lines()
        .filter(|line| !line.trim_start().starts_with("--"))
        .collect::<Vec<_>>()
        .join(" ");
    assert_eq!(
        statements.split_whitespace().collect::<Vec<_>>().join(" "),
        "ALTER TABLE history_chat_admin_mutation_receipt ADD COLUMN IF NOT EXISTS result_intent_order_present boolean;"
    );
    assert!(pending_steps(211).next().is_none());
}

#[test]
fn stateless_task_model_receipts_are_installed_when_upgrading_the_deployed_schema() {
    let (version, step) = pending_steps(206).next().unwrap();
    assert_eq!(version, 206);
    assert_eq!(step.batches(false), &[TASK_MODEL_HISTORY]);
    for (fresh, upgrade) in [
        (
            include_str!("../../../postgres/current/history/history_task_models.sql"),
            include_str!("../../../postgres/event_replay_history/187_history_task_models.sql"),
        ),
        (
            include_str!("../../../postgres/current/history/history_task_models_reasoning.sql"),
            include_str!(
                "../../../postgres/event_replay_history/187_history_task_models_reasoning.sql"
            ),
        ),
    ] {
        assert_eq!(
            fresh.trim(),
            upgrade
                .replace("CREATE TABLE IF NOT EXISTS", "CREATE TABLE")
                .trim()
        );
    }
}

#[test]
fn stateless_postgres_bridge_has_a_contiguous_plan_for_every_supported_entry() {
    for entry in MINIMUM_SCHEMA..=CURRENT_SCHEMA {
        let plan = pending_steps(entry).collect::<Vec<_>>();
        let versions = plan.iter().map(|(from, _)| *from).collect::<Vec<_>>();
        assert_eq!(
            versions,
            (entry..CURRENT_SCHEMA).collect::<Vec<_>>(),
            "entry {entry}"
        );
    }
    for (_, sql) in STEPS {
        for forbidden in [
            "INSERT INTO commands",
            "INSERT INTO tickets",
            "UPDATE commands",
            "UPDATE tickets",
            "DELETE FROM events",
            "DELETE FROM requests",
            "DROP TABLE history_",
        ] {
            assert!(!sql.contains(forbidden), "{forbidden}");
        }
    }
}

#[test]
fn stateless_divergent_statistics_versions_install_the_assignment_index() {
    let activity = include_str!("../../../postgres/168_statistics_activity_lookup.sql");
    let assignment = include_str!("../../../postgres/169_token_assignment_event_lookup.sql");
    let purge = include_str!("../../../postgres/170_purge_history_lookup.sql");
    for version in 168..=170 {
        let (from, step) = pending_steps(version).next().unwrap();
        assert_eq!(from, version);
        let batches = step.batches(false).concat();
        assert!(batches.contains(activity));
        assert!(batches.contains(assignment));
        assert_eq!(batches.contains(purge), version >= 169);
    }
}

#[test]
fn stateless_history_contracts_are_registered_at_their_upgrade_boundaries() {
    let mut baseline = pending_steps(186);
    assert_eq!(
        baseline.next().unwrap().1.batches(false),
        &[structured_storage::EVENT_REPLAY_MIGRATION]
    );
    assert!(baseline.next().unwrap().1.batches(false).is_empty());
    let chat_admin = include_str!("../../../postgres/204_chat_admin_history.sql");
    let mut upgrade = pending_steps(203);
    assert_eq!(upgrade.next().unwrap().1.batches(false), &[chat_admin]);
    assert!(upgrade.all(|(_, step)| !step.batches(false).contains(&chat_admin)));
}

#[test]
fn stateless_postgres_193_converges_both_shipped_schema_variants() {
    let (_, step) = pending_steps(193).next().unwrap();
    let reasoning = include_str!("../../../postgres/current/model_reasoning.sql");
    let purge = include_str!("../../../postgres/current/purge_events.sql");
    assert_eq!(step.batches(false), &[reasoning, HISTORY, purge]);
    assert_eq!(step.batches(true), &[HISTORY, purge]);
    assert_eq!(
        pending_steps(192).next().unwrap().1.batches(false),
        &[purge]
    );
}

#[test]
fn stateless_schema_197_adds_chat_sync_after_targeted_background_work() {
    let mut plan = pending_steps(195);
    assert_eq!(
        plan.next().unwrap().1.batches(false),
        &[
            include_str!("../../../postgres/196_targeted_work.sql"),
            include_str!("../../../postgres/196_purge_inputs.sql"),
        ]
    );
    assert_eq!(
        plan.next().unwrap().1.batches(false),
        &[
            include_str!("../../../postgres/current/chat_checkout_sync.sql"),
            HISTORY,
        ]
    );
}

#[test]
fn stateless_log_access_and_answer_identity_match_fresh_installation() {
    let upgrade = |version| pending_steps(version).next().unwrap().1.batches(false)[0];
    for sql in [current::SQL, upgrade(200)] {
        assert!(sql.contains("cross_project_logs boolean NOT NULL DEFAULT false"));
    }
    let fresh = current::SQL
        .split_once("CREATE TABLE direct_result_intents(")
        .unwrap()
        .1
        .split_once(");")
        .unwrap()
        .0;
    for sql in [fresh, upgrade(197)] {
        assert!(sql.contains("message_id text"));
        assert!(sql.contains("UNIQUE(direct_id,message_id)"));
    }
}

#[test]
fn stateless_postgres_188_repairs_only_missing_attachment_relationships_without_rewriting_history()
{
    let sql = include_str!("../../../postgres/188_history_attachments.sql");
    assert!(sql.contains("AND NOT EXISTS(SELECT 1 FROM information_schema.columns d"));
    assert!(sql.contains("d.column_name='data_digest'"));
    assert!(sql.contains("REFERENCES history_attachment_blobs(digest)"));
    assert!(sql.contains("history_attachment_single_copy"));
    assert!(sql.contains("factory_history_attachment_intern()"));
    assert!(sql.contains("factory_history_attachment_collect()"));
    for forbidden in [
        "UPDATE history_",
        "DELETE FROM history_",
        "INSERT INTO commands",
        "INSERT INTO events",
        "DROP COLUMN data_value",
        "clock_timestamp",
    ] {
        assert!(!sql.contains(forbidden), "{forbidden}");
    }
}

#[test]
fn stateless_postgres_interrupt_history_upgrade_matches_the_generated_fresh_contract() {
    let fresh = include_str!("../../../postgres/current/history/history_interrupt_session.sql");
    let additive =
        include_str!("../../../postgres/event_replay_history/187_history_interrupt_session.sql");
    assert!(fresh.starts_with("CREATE TABLE history_interrupt_session ("));
    assert_eq!(
        fresh.split_once("CREATE FUNCTION").unwrap().0,
        additive.replace("CREATE TABLE IF NOT EXISTS", "CREATE TABLE")
    );
    for sql in [fresh, INTERRUPT_HISTORY] {
        assert!(sql.contains("REFERENCES requests(id) ON DELETE CASCADE"));
        assert!(sql.contains("history_kind='InterruptSession'"));
        assert!(sql.contains("request_id_value bytea"));
        assert!(sql.contains("command_id_value bytea"));
        assert!(sql.contains("history_interrupt_session_sources_valid()"));
    }
    assert!(INTERRUPT_HISTORY.contains("CREATE OR REPLACE FUNCTION factory_guard_event_sources()"));
    for forbidden in [
        "UPDATE commands",
        "DELETE FROM requests",
        "DROP TABLE",
        " jsonb",
        " json",
    ] {
        assert!(!INTERRUPT_HISTORY.contains(forbidden));
    }
}

#[test]
fn stateless_fresh_schema_installs_factory_merger_constraints() {
    assert!(super::super::current::SQL
        .contains(include_str!("../../../postgres/current/factory_merger.sql")));
}

#[test]
fn stateless_supported_upgrades_never_replay_retired_history_rewrites() {
    let retired = [
        include_str!("../../../postgres/136_queued_prompt_receipt_cells.sql"),
        include_str!("../../../postgres/137_direct_decision_history.sql"),
        include_str!("../../../postgres/144_direct_queue_wait_history.sql"),
    ];
    for (version, step) in pending_steps(MINIMUM_SCHEMA) {
        for sql in step.batches(false) {
            for old in retired {
                assert!(!sql.contains(old.trim()), "version {version}");
            }
        }
    }
}
