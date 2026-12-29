use super::*;

#[test]
fn stateless_repeated_merger_git_failure_requires_same_inputs_and_check() {
    let base="a".repeat(40);
    let source="b".repeat(40);
    let command=|sequence:u64,source:&str,head:&str| {
        let mut c: RunnerCommand=serde_json::from_value(serde_json::json!({
            "id":CommandId::new(),"stream_id":StreamId::new(),"runner_id":RunnerId::new(),
            "ownership_epoch":1,"kind":"run_agent","state":"failed","created_unix_ms":1,
            "agent_spec":{"role":MERGER_ROLE,"profile":ExecutionProfile::default(),
                "prompt":format!("{PERSONAL_MERGER_PREFIX}{sequence} {base} {source}\nRepair")}
        })).unwrap();
        c.result=Some(CommandOutput::Agent{agent:AgentProgress {
            session_id:c.session_id(),message_id:agent_message_id(c.id),phase:AgentPhase::Failed,
            summary:format!("Git konnte {source} nicht als Vorfahren von HEAD {head} bestätigen"),
        }});
        c
    };
    let current=command(2224,&source,"old");
    assert!(same_failed_check(&current,&command(2224,&source,"old")));
    assert!(!same_failed_check(&current,&command(2224,&source,"new")));
    assert!(!same_failed_check(&current,&command(2225,&source,"old")));
    assert!(!same_failed_check(&current,&command(2224,&"c".repeat(40),"old")));
    let mut previous=command(2224,&source,"old");
    previous.state=CommandState::Succeeded;
    assert!(!same_failed_check(&current,&previous));
}

#[test]
fn stateless_merger_restart_updates_intent_after_clearing_blocker_before_commit() {
    let source=include_str!("../../../../src/store/factory_merger.rs").split_once("\nimpl Store {").unwrap().1;
    let started=source.split_once("pub fn factory_merger_started(").unwrap().1
        .split_once("pub fn factory_merger_receipt(").unwrap().0;
    let clear=started.find("SET workspace_path=$1,blocker=NULL").unwrap();
    let observe=started.find("integration_observed(&db,&owner.project_id.to_string(),id)?").unwrap();
    let commit=started.find("db.commit()?").unwrap();
    assert!(clear<observe && observe<commit);
    assert!(!started.contains("DELETE"));
    assert!(!started.contains("result_oid="));
}

#[test]
fn stateless_completed_integration_releases_its_old_merger_without_republication() {
    let command = "old-merger";
    for owner in [Some(command), Some("new-merger"), None] {
        assert!(!personal_result_needs_publication("integrated", owner, command).unwrap());
    }
    for status in ["conflict", "proposed"] {
        assert!(personal_result_needs_publication(status, Some(command), command).unwrap());
        assert!(matches!(personal_result_needs_publication(status, Some("new-merger"), command),
            Err(StoreError::WorkConflict)));
        assert!(matches!(personal_result_needs_publication(status, None, command),
            Err(StoreError::WorkConflict)));
    }
    assert!(matches!(personal_result_needs_publication("queued", Some(command), command),
        Err(StoreError::WorkConflict)));
}

#[test]
fn stateless_every_explained_blocker_fits_the_database_rule() {
    // Check the actual migration and explanation match arms, not a second
    // hand-maintained allowlist. No Store, connection or test database.
    let source = include_str!("../../../../src/store/factory_merger.rs");
    let reasons = source.split_once("pub(super) fn blocker_reason(").unwrap().1
        .split_once("\nfn integration_observed(").unwrap().0;
    let explained = reasons.lines().filter_map(|line| {
        let arm = line.trim().strip_prefix('"')?;
        Some(arm.split_once('"').unwrap().0)
    }).collect::<std::collections::BTreeSet<_>>();
    assert!(!explained.is_empty());
    for code in &explained {
        assert_ne!(blocker_reason(code), blocker_reason("unsupported"), "{code}");
    }
    let migration = include_str!("../../../../postgres/current/factory_merger.sql");
    let rule = migration.split_once("CHECK(blocker IN (").unwrap().1
        .split_once("))").unwrap().0;
    let allowed = rule.split('\'').skip(1).step_by(2)
        .collect::<std::collections::BTreeSet<_>>();
    assert_eq!(explained, allowed, "Merger explanations and SQL constraint must agree");
    assert!(migration.contains("CREATE TABLE factory_merger_executions"));
    assert!(!migration.contains("ALTER TABLE factory_merger_executions"));
    assert!(include_str!("../../../../src/store/bootstrap/current.rs").contains(
        "../../../postgres/current/factory_merger.sql"));
}

#[test]
fn takeover_requires_a_fresh_absolute_exact_commit_observation() {
    let mut receipt=factory_protocol::project_sync::AdoptEmptyMerger {
        request_id:RequestId::new(),command:CommandId::new(),
        directory:if cfg!(windows) {r"C:\retired\merger"} else {"/retired/merger"}.into(),
        head:"a".repeat(40),session:"ses_factory_example".into(),observed_ms:1_000_000,
    };
    assert!(valid_takeover_observation(&receipt,1_600_000));
    assert!(!valid_takeover_observation(&receipt,1_600_001));
    assert!(!valid_takeover_observation(&receipt,999_999));
    receipt.directory="relative/path".into();
    assert!(!valid_takeover_observation(&receipt,1_000_000));
    receipt.directory=if cfg!(windows) {r"C:\retired\merger"} else {"/retired/merger"}.into();
    receipt.head="main".into();
    assert!(!valid_takeover_observation(&receipt,1_000_000));
}

#[test]
fn takeover_cannot_retire_a_factory_command_or_an_unrelated_legacy_stream() {
    let command=RunnerCommand {
        id:CommandId::new(),intent_key:None,stream_id:StreamId::new(),runner_id:RunnerId::new(),
        ownership_epoch:1,kind:CommandKind::RunAgent,state:CommandState::Accepted,
        result:None,workspace_spec:None,agent_progress:None,created_unix_ms:1,
        agent_spec:Some(serde_json::from_value(serde_json::json!({
            "role":MERGER_ROLE,"prompt":"merge","profile":{
                "toolchain":"","start_command":"","test_command":"","provider_id":"opencode","model_id":"model"
            }
        })).unwrap()),
    };
    let mut prepare=command.clone();
    prepare.id=CommandId::new();
    prepare.kind=CommandKind::PrepareWorkspace;
    prepare.state=CommandState::Succeeded;
    prepare.agent_spec=None;
    assert!(legacy_identity_matches(&command,&prepare,&command.session_id()));
    for field in 0..4 {
        let mut other=prepare.clone();
        match field {
            0=>other.stream_id=StreamId::new(),
            1=>other.runner_id=RunnerId::new(),
            2=>other.ownership_epoch+=1,
            _=>other.state=CommandState::Failed,
        }
        assert!(!legacy_identity_matches(&command,&other,&command.session_id()));
    }
    assert!(!legacy_identity_matches(&command,&prepare,"different-session"));
    let mut factory=command.clone();
    factory.runner_id=actor();
    prepare.runner_id=actor();
    assert!(!legacy_identity_matches(&factory,&prepare,&factory.session_id()));
}
