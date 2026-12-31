use super::*;

fn command(kind: CommandKind) -> RunnerCommand {
    RunnerCommand {
        id: CommandId::new(),
        stream_id: StreamId::new(),
        runner_id: RunnerId::new(),
        ownership_epoch: 1,
        intent_key: None,
        kind,
        state: CommandState::Pending,
        result: None,
        workspace_spec: None,
        agent_spec: None,
        agent_progress: None,
        created_unix_ms: 1,
    }
}

fn agent(role: &str) -> RunnerCommand {
    let mut command = command(CommandKind::RunAgent);
    command.agent_spec = Some(serde_json::from_value(serde_json::json!({
        "role": role, "manual_turn": true, "prompt": "continue", "profile": ExecutionProfile::default()
    })).unwrap());
    command
}

const NO_INTENTS: RunnerPolicy = RunnerPolicy {
    removed: false,
    no_intents: true,
};

#[test]
fn stateless_no_intents_fences_new_work_and_preserves_owned_assignments() {
    let normal = RunnerPolicy::default();
    assert!(normal.accepts_intents());
    normal.require_intents().unwrap();
    assert!(!NO_INTENTS.removed);
    assert!(!NO_INTENTS.accepts_intents());
    assert!(matches!(
        NO_INTENTS.require_intents(),
        Err(StoreError::Invalid(_))
    ));
    for work in [
        command(CommandKind::PrepareWorkspace),
        command(CommandKind::RunAgent),
        agent("implementer"),
        agent("reviewer"),
        command(CommandKind::Checkpoint),
        command(CommandKind::ReviewCheckpoint),
        command(CommandKind::IntegrateReview),
        command(CommandKind::TargetGit),
    ] {
        normal
            .require_command(&work, |_, _| panic!("unrestricted runner"))
            .unwrap();
        let assigned = |stream, runner| Ok(stream == work.stream_id && runner == work.runner_id);
        NO_INTENTS.require_command(&work, assigned).unwrap();
        let mut reassigned = work.clone();
        reassigned.runner_id = RunnerId::new();
        let mut fresh = work.clone();
        fresh.stream_id = StreamId::new();
        for other in [reassigned, fresh] {
            assert!(
                matches!(
                    NO_INTENTS.require_command(&other, assigned),
                    Err(StoreError::Invalid(_))
                ),
                "{:?}",
                other.kind
            );
        }
        assert!(matches!(
            NO_INTENTS.require_command(&work, |_, _| Err(StoreError::Internal)),
            Err(StoreError::Internal)
        ));
    }
}

#[test]
fn stateless_no_intents_keeps_chat_and_diagnostics_available_without_a_drain() {
    for work in [agent("direct"), command(CommandKind::CheckOpenCode)] {
        NO_INTENTS
            .require_command(&work, |_, _| panic!("not an intent"))
            .unwrap();
    }
}

#[test]
fn stateless_removed_identity_overrides_chat_diagnostics_and_active_assignments() {
    for no_intents in [false, true] {
        let policy = RunnerPolicy {
            removed: true,
            no_intents,
        };
        assert!(!policy.accepts_intents());
        assert!(matches!(
            policy.require_intents(),
            Err(StoreError::Invalid(_))
        ));
        for work in [
            agent("direct"),
            command(CommandKind::CheckOpenCode),
            agent("implementer"),
        ] {
            assert!(matches!(
                policy.require_command(&work, |_, _| Ok(true)),
                Err(StoreError::NotFound)
            ));
        }
    }
}

#[test]
fn stateless_removal_is_idempotent_and_only_known_devices_get_legacy_tombstones() {
    let no_lookup = || panic!("existing identities do not depend on device history");
    for policy in [RunnerPolicy::default(), NO_INTENTS] {
        assert_eq!(
            removal(Some(policy), no_lookup).unwrap(),
            Removal::MarkIdentity
        );
        let removed = RunnerPolicy {
            removed: true,
            ..policy
        };
        assert_eq!(
            removal(Some(removed), no_lookup).unwrap(),
            Removal::AlreadyRemoved
        );
    }
    assert_eq!(
        removal(None, || Ok(Some("Offline Builder".into()))).unwrap(),
        Removal::TombstoneLegacyDevice("Offline Builder".into())
    );
    assert!(matches!(
        removal(None, || Ok(None)),
        Err(StoreError::NotFound)
    ));
    assert!(matches!(
        removal(None, || Err(StoreError::Internal)),
        Err(StoreError::Internal)
    ));
}

fn compact(sql: &str) -> String {
    sql.split_whitespace().collect()
}

#[test]
fn stateless_drains_capture_only_started_open_intents_and_recheck_owner_and_lifecycle() {
    assert_eq!(compact(CAPTURE_DRAINS), compact("INSERT INTO runner_intent_drains(stream_id)
        SELECT s.id FROM streams s WHERE s.runner_id=$1
        AND NOT EXISTS (SELECT 1 FROM directs d WHERE d.stream_id=s.id)
        AND EXISTS (SELECT 1 FROM stream_tickets st JOIN tickets t ON t.id=st.ticket_id
            WHERE st.stream_id=s.id AND (t.execution_command IS NOT NULL OR EXISTS (
                SELECT 1 FROM commands c WHERE c.stream_id=s.id AND c.state IN ('pending','accepted')))
            AND factory_intent_lifecycle(t.status) NOT IN ('done','cancelled'))
        ON CONFLICT DO NOTHING"));
    assert_eq!(compact(ACTIVE_DRAIN), compact("SELECT EXISTS (
        SELECT 1 FROM runner_intent_drains d JOIN streams s ON s.id=d.stream_id
        WHERE d.stream_id=$1 AND s.runner_id=$2 AND EXISTS (
            SELECT 1 FROM stream_tickets st JOIN tickets t ON t.id=st.ticket_id
            WHERE st.stream_id=s.id AND factory_intent_lifecycle(t.status) NOT IN ('done','cancelled')))"));
}

#[test]
fn stateless_sync_views_exclude_only_removed_owners_including_composite_source_keys() {
    // These are the deployed view definitions. A lease, no_intents or a missing
    // identity must never disqualify an offline checkout, source or runner state.
    let runtime = include_str!("../../../../postgres/runtime.sql");
    let statements: Vec<_> = runtime
        .lines()
        .map(|line| line.split("--").next().unwrap())
        .collect::<Vec<_>>()
        .join("\n")
        .split(';')
        .map(compact)
        .collect();
    for (view, source, owner) in [
        (
            "active_runner_checkouts",
            "t.* FROM project_runner_checkouts t",
            "t.runner_id",
        ),
        (
            "active_sync_sources",
            "s.* FROM project_sync_sources s",
            "split_part(s.source_key,'/',1)",
        ),
        (
            "active_sync_runner_state",
            "s.* FROM project_sync_runner_state s",
            "s.runner_key",
        ),
    ] {
        let contract = compact(&format!(
            "CREATE VIEW {view} AS SELECT {source}
            WHERE NOT EXISTS (SELECT 1 FROM runner_identities i WHERE i.id={owner} AND i.removed)"
        ));
        assert!(
            statements.contains(&contract),
            "{view} must filter only tombstones"
        );
    }
}

#[test]
fn stateless_runner_alternate_names_are_numbered_and_unicode_safe() {
    assert_eq!(alternate_name("Local Runner 1", 2), "Local Runner 2");
    assert_eq!(alternate_name("Builder", 3), "Builder (3)");
    let long = alternate_name(&"ä".repeat(80), 2);
    assert_eq!(long.len(), 80);
    assert!(long.ends_with(" (2)"));
}
