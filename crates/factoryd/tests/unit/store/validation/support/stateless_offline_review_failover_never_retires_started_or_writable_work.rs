#[test]
fn stateless_offline_review_failover_never_retires_started_or_writable_work() {
    let mut command:RunnerCommand=serde_json::from_value(serde_json::json!({
        "id":CommandId::new(),"stream_id":StreamId::new(),"runner_id":RunnerId::new(),
        "ownership_epoch":1,"kind":"run_agent","state":"pending","created_unix_ms":1,
        "agent_spec":{"role":"reviewer","read_only":true,"prompt":"full review evidence",
            "profile":ExecutionProfile::default(),"review_of":TicketId::new(),"review_source":CommandId::new()}
    })).unwrap();
    assert!(unstarted_review(&command));
    for state in [
        CommandState::Accepted,
        CommandState::Succeeded,
        CommandState::Failed,
    ] {
        command.state = state;
        assert!(!unstarted_review(&command));
    }
    command.state = CommandState::Pending;
    command.agent_spec.as_mut().unwrap().read_only = false;
    assert!(!unstarted_review(&command));
    command.agent_spec.as_mut().unwrap().read_only = true;
    command.agent_spec.as_mut().unwrap().role = String::new();
    assert!(!unstarted_review(&command));
    for guard in [
        "t.execution_command=v.source_id",
        "v.retired=0",
        "live.seen_ms>=$2",
        "runtime_bindings",
        "k.state<>'released'",
        "answer_queued",
    ] {
        assert!(OFFLINE_PENDING_REVIEWS.contains(guard), "{guard}");
    }
    // Loading the commands locks the tickets first; unstarted_review then checks the locked state.
    assert!(!OFFLINE_PENDING_REVIEWS.contains("FOR UPDATE"));
}
