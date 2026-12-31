use super::*;
use crate::journal::outcomes;
use serde_json::json;

fn database() -> Connection {
    let mut db = Connection::open_in_memory().unwrap();
    db.execute_batch("PRAGMA foreign_keys=ON;").unwrap();
    super::super::predicates::register(&db).unwrap();
    let tx = db.transaction().unwrap();
    super::super::schema::install(&tx, 0, "http://test", RunnerId::new()).unwrap();
    tx.commit().unwrap();
    db
}

fn insert_command(db: &Connection, command: &RunnerCommand) {
    let kind = match command.kind {
        CommandKind::CheckOpenCode => "check_open_code",
        CommandKind::PrepareWorkspace => "prepare_workspace",
        CommandKind::RunAgent => "run_agent",
        CommandKind::Checkpoint => "checkpoint",
        CommandKind::ReviewCheckpoint => "review_checkpoint",
        CommandKind::IntegrateReview => "integrate_review",
        CommandKind::TargetGit => "target_git",
    };
    let state = match command.state {
        CommandState::Pending => "pending",
        CommandState::Accepted => "accepted",
        CommandState::Succeeded => "succeeded",
        CommandState::Failed => "failed",
    };
    db.execute(
        "INSERT INTO commands(id,stream_id,runner_id,ownership_epoch,kind,state,reported,
            inputs_purged,recovery_required,target_git_started,target_git_started_known)
         VALUES(?1,?2,?3,?4,?5,?6,0,0,0,0,1)",
        params![
            command.id.to_string(),
            command.stream_id.to_string(),
            command.runner_id.to_string(),
            command.ownership_epoch as i64,
            kind,
            state
        ],
    )
    .unwrap();
}

fn full_command() -> RunnerCommand {
    let direct = CommandId::new();
    let parent = CommandId::new();
    serde_json::from_value(json!({
        "id": CommandId::new(),
        "intent_key": "INTENT-1",
        "stream_id": StreamId::new(),
        "runner_id": RunnerId::new(),
        "ownership_epoch": u64::MAX,
        "kind": "run_agent",
        "state": "accepted",
        "result": {"status":"ready","version":"1.2.3"},
        "created_unix_ms": u64::MAX,
        "workspace_spec": {
            "project_id": ProjectId::new(),
            "branch": "feature",
            "base_branch": "main",
            "checkpoint": {
                "command_id": CommandId::new(),
                "commit": "a".repeat(40),
                "bundle_sha256": "b".repeat(64),
                "bundle_bytes": u64::MAX
            },
            "setup": {
                "repository_source": "factory:managed",
                "runner_id": RunnerId::new(),
                "repository_path": "/repo",
                "service_registration": "registration",
                "harness": {
                    "instructions": ["AGENTS.md", "nested.md"],
                    "mcp": {"servers": {}}
                }
            },
            "target_git": {
                "resume": true,
                "commit": true,
                "commit_message": "message",
                "tag": {"kind": "named", "name": "v1"},
                "push": true,
                "remote": "origin"
            }
        },
        "agent_spec": {
            "factory_handoff": true,
            "user_prompt": "user\u{0000}prompt",
            "discussion": true,
            "manual_turn": true,
            "defer_publication": true,
            "repo_skills": ["repo-skill", "second-skill"],
            "factory_skills": [{"id":"factory-skill","version":7}],
            "local_mcps": [{
                "id": "local", "name": "Local", "command": ["run", "--flag"],
                "runners": [RunnerId::new()],
                "all_runners": true,
                "excluded_runners": [RunnerId::new()]
            }],
            "remote_mcps": [{"id":"remote","name":"Remote","revision":42}],
            "files": [{"name":"notes.txt","mime":"text/plain","data":"aGVsbG8="}],
            "images": [{"name":"shot.png","mime":"image/png","data":"iVBORw0KGgo="}],
            "role": "merger",
            "review_of": TicketId::new(),
            "review_source": CommandId::new(),
            "read_only": true,
            "continuation": {
                "root_command_id": CommandId::new(),
                "previous_command_id": CommandId::new()
            },
            "prompt": format!(
                "factory_direct_merge={direct}\nfactory_merge_parent={parent}\nfactory_merge_recovery=workspace-preflight\n"
            ),
            "profile": {
                "context_planning": {"tokenizer":"o200k_base","knowledge_tokens":123},
                "toolchain": "cargo",
                "start_command": "start",
                "test_command": "test",
                "provider_id": "provider",
                "model_id": "model",
                "reasoning_variant": "low"
            }
        },
        "agent_progress": {
            "session_id": "session",
            "message_id": "message",
            "phase": "running",
            "summary": "working"
        }
    }))
    .unwrap()
}

fn record(command: RunnerCommand, result: Option<CommandOutput>) -> Record {
    Record {
        inputs_purged: false,
        recovery_required: false,
        target_git_started: false,
        repository: None,
        review: None,
        checkpoint: None,
        runtime_published: false,
        removals: Default::default(),
        container_actions: Default::default(),
        command,
        ack_request: RequestId::new(),
        result_request: RequestId::new(),
        result,
        publication_notice: None,
        reported: false,
        draft_reset_verified: None,
        agent: None,
        excerpt: None,
        archive: Default::default(),
        compactions: Default::default(),
        question_snapshot: None,
        replies: Default::default(),
    }
}

#[test]
fn schema_has_typed_columns_and_no_json_or_generic_tree() {
    let lower = DDL
        .lines()
        .filter(|line| !line.trim_start().starts_with("--"))
        .collect::<Vec<_>>()
        .join("\n")
        .to_ascii_lowercase();
    assert!(!lower.contains("json"));
    assert!(!lower.contains("payload"));
    for column in [
        "agent_role",
        "agent_read_only",
        "agent_discussion",
        "agent_defer_publication",
        "agent_prompt",
        "agent_review_of",
        "agent_review_source",
        "workspace_spec_id",
        "command_agent_attachments",
        "workspace_specs",
    ] {
        assert!(
            DDL.contains(column),
            "missing authoritative column {column}"
        );
    }
}

#[test]
fn round_trips_every_received_field_and_keeps_result_sources_distinct() {
    let db = database();
    let command = full_command();
    let id = command.id;
    insert_command(&db, &command);
    let local = Some(OpenCodeStatus::Unavailable.into());
    let record = record(command.clone(), local.clone());
    let tx = db.unchecked_transaction().unwrap();
    save(&tx, &record).unwrap();
    outcomes::save(&tx, id, "local", &record.result).unwrap();
    tx.commit().unwrap();

    assert_eq!(load(&db, id).unwrap(), command);
    assert_eq!(outcomes::load(&db, id, "local").unwrap(), local);

    let epoch: i64 = db
        .query_row(
            "SELECT ownership_epoch FROM commands WHERE id=?1",
            [id.to_string()],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(
        epoch, -1,
        "the commands column keeps the historical signed cast"
    );
    let created: String = db
        .query_row(
            "SELECT created_unix_ms FROM command_inputs WHERE command_id=?1",
            [id.to_string()],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(created, u64::MAX.to_string());

    let spec_id: String = db
        .query_row(
            "SELECT workspace_spec_id FROM command_inputs WHERE command_id=?1",
            [id.to_string()],
            |row| row.get(0),
        )
        .unwrap();
    assert!(spec_id.starts_with("workspace-spec/"));
    assert_eq!(
        load_workspace_spec(&db, &spec_id).unwrap(),
        command.workspace_spec.clone()
    );
    let paths: Vec<String> = {
        let mut statement = db
            .prepare("SELECT path FROM workspace_spec_harness_instructions WHERE spec_id=?1 ORDER BY position")
            .unwrap();
        statement
            .query_map([&spec_id], |row| row.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap()
    };
    assert_eq!(paths, ["AGENTS.md", "nested.md"]);

    let attachments: Vec<(String, i64)> = {
        let mut statement = db
            .prepare("SELECT kind,position FROM command_agent_attachments WHERE command_id=?1 ORDER BY kind,position")
            .unwrap();
        statement
            .query_map([id.to_string()], |row| Ok((row.get(0)?, row.get(1)?)))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap()
    };
    assert_eq!(
        attachments,
        [("file".to_string(), 0), ("image".to_string(), 0)]
    );
}

#[test]
fn distinguishes_absent_and_explicitly_empty_skill_selection() {
    let db = database();
    let mut absent = full_command();
    absent.id = CommandId::new();
    absent.agent_spec.as_mut().unwrap().repo_skills = None;
    insert_command(&db, &absent);
    let tx = db.unchecked_transaction().unwrap();
    save(&tx, &record(absent.clone(), None)).unwrap();
    tx.commit().unwrap();
    assert!(load(&db, absent.id)
        .unwrap()
        .agent_spec
        .unwrap()
        .repo_skills
        .is_none());

    let mut empty = full_command();
    empty.id = CommandId::new();
    empty.agent_spec.as_mut().unwrap().repo_skills = Some(Vec::new());
    insert_command(&db, &empty);
    let tx = db.unchecked_transaction().unwrap();
    save(&tx, &record(empty.clone(), None)).unwrap();
    tx.commit().unwrap();
    assert_eq!(
        load(&db, empty.id).unwrap().agent_spec.unwrap().repo_skills,
        Some(Vec::new())
    );
}

#[test]
fn stale_save_cannot_change_immutable_inputs() {
    let db = database();
    let command = full_command();
    let id = command.id;
    insert_command(&db, &command);
    let tx = db.unchecked_transaction().unwrap();
    save(&tx, &record(command.clone(), None)).unwrap();
    tx.commit().unwrap();

    for change in 0..3 {
        let mut changed = record(command.clone(), None);
        match change {
            0 => changed.command.intent_key = Some("other".into()),
            1 => changed
                .command
                .agent_spec
                .as_mut()
                .unwrap()
                .prompt
                .push('x'),
            _ => changed.command.workspace_spec.as_mut().unwrap().branch = "other".into(),
        }
        let tx = db.unchecked_transaction().unwrap();
        let error = save(&tx, &changed).unwrap_err().to_string();
        assert!(error.contains("immutable"), "{error}");
        tx.rollback().unwrap();
        assert_eq!(load(&db, id).unwrap(), command);
    }
}

#[test]
fn purge_clears_attachments_and_command_binding_but_keeps_spec_version() {
    let db = database();
    let command = full_command();
    let id = command.id;
    let spec_id = workspace_spec_version_id(command.workspace_spec.as_ref().unwrap()).unwrap();
    insert_command(&db, &command);
    let tx = db.unchecked_transaction().unwrap();
    save(&tx, &record(command.clone(), None)).unwrap();
    tx.commit().unwrap();

    let mut purged = record(command, None);
    purged.inputs_purged = true;
    purged.command.workspace_spec = None;
    let spec = purged.command.agent_spec.as_mut().unwrap();
    spec.files.clear();
    spec.images.clear();
    let tx = db.unchecked_transaction().unwrap();
    save(&tx, &purged).unwrap();
    tx.commit().unwrap();

    let loaded = load(&db, id).unwrap();
    assert!(loaded.workspace_spec.is_none());
    let agent = loaded.agent_spec.as_ref().unwrap();
    assert!(agent.files.is_empty() && agent.images.is_empty());
    let attachments: i64 = db
        .query_row(
            "SELECT COUNT(*) FROM command_agent_attachments WHERE command_id=?1",
            [id.to_string()],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(attachments, 0);
    let binding: Option<String> = db
        .query_row(
            "SELECT workspace_spec_id FROM command_inputs WHERE command_id=?1",
            [id.to_string()],
            |row| row.get(0),
        )
        .unwrap();
    assert!(binding.is_none());
    assert!(load_workspace_spec(&db, &spec_id).unwrap().is_some());

    let mut changed = record(loaded.clone(), None);
    changed
        .command
        .agent_spec
        .as_mut()
        .unwrap()
        .prompt
        .push('x');
    let tx = db.unchecked_transaction().unwrap();
    assert!(save(&tx, &changed).is_err());
    tx.rollback().unwrap();
}

#[test]
fn workspace_spec_versions_are_content_addressed_shared_and_immutable() {
    let db = database();
    let spec = full_command().workspace_spec.unwrap();
    let tx = db.unchecked_transaction().unwrap();
    let id = save_workspace_spec(&tx, Some("legacy:target-git:1"), &spec).unwrap();
    // The diagnostic key never takes part in identity.
    assert_eq!(
        save_workspace_spec(&tx, Some("legacy:workspace:1"), &spec).unwrap(),
        id
    );
    tx.commit().unwrap();
    assert_eq!(load_workspace_spec(&db, &id).unwrap(), Some(spec.clone()));

    let original = spec.clone();
    let mut changed = spec;
    changed.branch.push_str("-changed");
    let tx = db.unchecked_transaction().unwrap();
    let other = save_workspace_spec(&tx, Some("legacy:target-git:1"), &changed).unwrap();
    tx.commit().unwrap();
    assert_ne!(other, id, "changed content is a new immutable version");
    assert_eq!(load_workspace_spec(&db, &id).unwrap(), Some(original));
    assert_eq!(load_workspace_spec(&db, &other).unwrap(), Some(changed));
}

#[test]
fn identical_command_plans_share_one_workspace_spec_version() {
    let db = database();
    let first = full_command();
    let mut second = full_command();
    second.id = CommandId::new();
    second.workspace_spec = first.workspace_spec.clone();
    insert_command(&db, &first);
    insert_command(&db, &second);
    let tx = db.unchecked_transaction().unwrap();
    save(&tx, &record(first.clone(), None)).unwrap();
    save(&tx, &record(second.clone(), None)).unwrap();
    tx.commit().unwrap();
    let bound = |command: CommandId| -> String {
        db.query_row(
            "SELECT workspace_spec_id FROM command_inputs WHERE command_id=?1",
            [command.to_string()],
            |row| row.get(0),
        )
        .unwrap()
    };
    assert_eq!(bound(first.id), bound(second.id));
    let versions: i64 = db
        .query_row("SELECT COUNT(*) FROM workspace_specs", [], |row| row.get(0))
        .unwrap();
    assert_eq!(versions, 1);
}

#[test]
fn unsupported_harness_rolls_back_without_a_spec_or_input_row() {
    let db = database();
    let mut command = full_command();
    command.id = CommandId::new();
    command
        .workspace_spec
        .as_mut()
        .unwrap()
        .setup
        .as_mut()
        .unwrap()
        .harness = Some(json!({"unknown": true}));
    insert_command(&db, &command);
    let id = command.id;
    let tx = db.unchecked_transaction().unwrap();
    assert!(save(&tx, &record(command, None)).is_err());
    tx.rollback().unwrap();
    let specs: i64 = db
        .query_row("SELECT COUNT(*) FROM workspace_specs", [], |row| row.get(0))
        .unwrap();
    let inputs: i64 = db
        .query_row(
            "SELECT COUNT(*) FROM command_inputs WHERE command_id=?1",
            [id.to_string()],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!((specs, inputs), (0, 0));
}

#[test]
fn agent_progress_advances_without_rewriting_the_received_specification() {
    let db = database();
    let command = full_command();
    let id = command.id;
    insert_command(&db, &command);
    let tx = db.unchecked_transaction().unwrap();
    save(&tx, &record(command.clone(), None)).unwrap();
    tx.commit().unwrap();

    let progress = AgentProgress {
        session_id: "session".into(),
        message_id: "later".into(),
        phase: AgentPhase::Succeeded,
        summary: "done".into(),
    };
    let mut changed = record(command, None);
    changed.command.agent_progress = Some(progress.clone());
    let tx = db.unchecked_transaction().unwrap();
    save(&tx, &changed).unwrap();
    tx.commit().unwrap();
    assert_eq!(load(&db, id).unwrap().agent_progress, Some(progress));
}
