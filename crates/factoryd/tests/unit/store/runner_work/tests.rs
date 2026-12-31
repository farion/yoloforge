use super::*;

#[test]
fn stateless_runner_removal_ends_queued_and_executing_agents_with_their_session_identity() {
    for state in [CommandState::Pending, CommandState::Accepted] {
        let mut command: RunnerCommand = serde_json::from_value(serde_json::json!({
            "id":CommandId::new(),"stream_id":StreamId::new(),"runner_id":RunnerId::new(),
            "ownership_epoch":1,"kind":"run_agent","state":state,"created_unix_ms":1,
            "agent_spec":{"role":factory_protocol::directs::ROLE,"prompt":"keep this input",
                "profile":ExecutionProfile::default()}
        }))
        .unwrap();
        let session = command.session_id();
        let spec = command.agent_spec.clone();
        cancel_command(&mut command);
        assert_eq!(command.state, CommandState::Failed);
        assert_eq!(command.agent_spec, spec);
        let Some(CommandOutput::Agent { agent }) = command.result else {
            panic!("missing agent result")
        };
        assert_eq!(agent.session_id, session);
        assert_eq!(agent.phase, AgentPhase::Failed);
        assert_eq!(command.agent_progress.as_ref(), Some(&agent));
        assert!(agent.summary.contains("Runner entfernt"));
    }
}

#[test]
fn stateless_runner_work_status_selects_only_scoped_existence_checks() {
    for forbidden in ["json", "data", "SELECT *", "JOIN", "ORDER BY"] {
        assert!(!WORK_STATUS_SQL.contains(forbidden));
    }
    assert_eq!(WORK_STATUS_SQL.matches("runner_id=$1").count(), 3);
    assert!(WORK_STATUS_SQL.contains("lease_until_ms>$2"));
    assert!(WORK_STATUS_SQL.contains("state IN ('pending','accepted')"));
    assert!(WORK_STATUS_SQL.contains("status NOT IN ('idle','completed')"));
    let response = RunnerWorkStatus {
        runner_id: RunnerId::new(),
        busy: true,
        ready: false,
    };
    assert!(serde_json::to_vec(&response).unwrap().len() < 128);
}

// Compile-only without explicit database test permission.
#[test]
fn runner_work_status_preserves_pending_accepted_and_unresolved_stream_safety() {
    let db = Connection::open_test(std::path::Path::new(":memory:")).unwrap();
    let sql=format!("WITH commands(runner_id,state) AS (VALUES
        ('pending','pending'),('accepted','accepted'),('finished','succeeded'),('failed','failed')),
        streams(runner_id,status) AS (VALUES
        ('idle','idle'),('complete','completed'),('unknown','blocked'),('waiting','waiting_input'),
        ('paused','paused'),('pausing','pausing'),('running','running')),
        integration_main_deliveries(runner_id,lease_until_ms) AS (VALUES ('main-active',2000),('main-expired',1))
        {WORK_STATUS_SQL}");
    for (runner, expected) in [
        ("pending", true),
        ("accepted", true),
        ("finished", false),
        ("failed", false),
        ("idle", false),
        ("complete", false),
        ("unknown", true),
        ("waiting", true),
        ("paused", true),
        ("pausing", true),
        ("running", true),
        ("missing", false),
        ("main-active", true),
        ("main-expired", false),
    ] {
        let actual: bool = db
            .query_row(&sql, params![runner, 1000], |r| r.get(0))
            .unwrap();
        assert_eq!(actual, expected, "runner={runner}");
    }
}
