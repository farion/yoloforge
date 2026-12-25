use super::*;

fn snapshot() -> Snapshot {
    let app = crate::tests::fixture();
    let mut s = (**app.snapshot.as_ref().unwrap()).clone();
    s.server_version = "0.1.5".into();
    s.server_capabilities = vec![
        TARGET_GIT_CAPABILITY.into(),
    ];
    s.runners[0].version = "0.1.5".into();
    s.runners[0].capabilities = vec![
        TARGET_GIT_CAPABILITY.into(),
        PROJECT_SETUP_CAPABILITY.into(),
        SESSION_LIFECYCLE_CAPABILITY.into(),
    ];
    s
}

fn queued_git(s: &mut Snapshot) {
    let command = &mut s.commands[0];
    command.kind = CommandKind::TargetGit;
    command.state = CommandState::Pending;
    command.agent_spec = None;
    command.agent_progress = None;
    command.workspace_spec = Some(
        serde_json::from_value(serde_json::json!({
            "project_id":s.projects[0].id,"branch":"factory/release","base_branch":"main",
            "target_git":{"resume":true,"commit":true,"tag":{"kind":"patch"},"push":true}
        }))
        .unwrap(),
    );
    s.tickets[0].key = "YOLO-8".into();
}

#[test]
fn matching_versions_do_not_hide_an_incompatible_runner_or_a_blocked_intent() {
    let mut s = snapshot();
    queued_git(&mut s);
    s.runners[0]
        .capabilities
        .retain(|c| c != TARGET_GIT_CAPABILITY);
    s.runners[0].capabilities.push("target-git-v1".into());
    let state = runner(&s, &s.runners[0], true);
    assert_eq!(state.state, State::Blocked);
    assert!(state.detail.contains("YOLO-8") && state.detail.contains(TARGET_GIT_CAPABILITY));
    s.commands.clear();
    assert_eq!(runner(&s, &s.runners[0], true).state, State::Limited);
}

#[test]
fn differing_versions_are_compatible_when_protocol_and_features_match() {
    let mut s = snapshot();
    s.server_version = "0.2.0".into();
    s.runners[0].version = "0.1.9".into();
    assert_eq!(server(Some(&s), true).state, State::Compatible);
    assert_eq!(runner(&s, &s.runners[0], true).state, State::Compatible);
    assert_eq!(
        client(Some(&s), Some(s.protocol_version), true).state,
        State::Compatible
    );
}

#[test]
fn legacy_metadata_missing_features_and_stale_contacts_are_not_claimed_compatible() {
    let mut s = snapshot();
    s.server_capabilities.clear();
    assert_eq!(server(Some(&s), true).state, State::Unknown);
    assert_eq!(runner(&s, &s.runners[0], true).state, State::Unknown);
    queued_git(&mut s);
    s.runners[0]
        .capabilities
        .retain(|c| c != TARGET_GIT_CAPABILITY);
    assert_eq!(
        runner(&s, &s.runners[0], true).state,
        State::Blocked,
        "An explicit resume request proves its v2 requirement even on older snapshots"
    );
    assert_eq!(runner(&s, &s.runners[0], false).state, State::Unknown);
    assert_eq!(server(Some(&s), false).state, State::Unknown);
    assert_eq!(client(Some(&s), None, true).state, State::Unknown);
    assert_eq!(
        client(Some(&s), Some(s.protocol_version), false).state,
        State::Unknown
    );
}

#[test]
fn protocol_mismatch_and_reported_unsupported_opencode_are_visible() {
    let mut s = snapshot();
    s.runners[0].opencode = OpenCodeStatus::Unsupported {
        version: "1.0.0".into(),
    };
    assert_eq!(runner(&s, &s.runners[0], true).state, State::Limited);
    s.protocol_version += 1;
    assert_eq!(server(Some(&s), true).state, State::Blocked);
    assert_eq!(
        client(Some(&s), Some(factory_protocol::PROTOCOL_VERSION), true).state,
        State::Blocked
    );
    assert_eq!(runner(&s, &s.runners[0], true).state, State::Unknown);
}
