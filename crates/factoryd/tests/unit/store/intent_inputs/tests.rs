use crate::store::structured_storage::event_replay::check_original;
#[test]
fn stateless_chat_admin_target_never_falls_back_to_initial_input_or_a_new_run() {
    let command=factory_core::CommandId::new();
    assert!(super::require_target(Some(command),Some(command)).is_ok());
    assert!(super::require_target(Some(command),None).is_err());
    assert!(super::require_target(Some(command),Some(factory_core::CommandId::new())).is_err());
    assert!(super::require_target(None,None).is_ok());
}
#[test]
fn stateless_initial_and_deferred_inputs_bind_after_command_insert_before_publication() {
    let work=include_str!("../../../../src/store/work/enqueue.rs");
    let start=work.split("pub(super) fn queue_command(").nth(1).unwrap().split("pub fn pending(").next().unwrap();
    let insert=start.find("command_storage::insert").unwrap();
    let bind=start.find("intent_inputs::bind_initial").unwrap();
    let save=start.find("command_storage::save").unwrap();
    let publish=start.find("\"command.created\"").unwrap();
    assert!(insert<bind && bind<save && save<publish);
    assert_eq!(work.matches("intent_inputs::bind_initial").count(),1);
    assert!(!include_str!("../../../../src/store/manual_sessions.rs").contains("intent_inputs::bind_initial"));
    assert!(start.contains("!s.read_only || s.discussion"));
    let deferred=include_str!("../../../../src/store/manual_sessions.rs").split("pub(super) fn advance_deferred(")
        .nth(1).unwrap().split("impl Store").next().unwrap();
    assert!(deferred.contains("Store::queue_command(tx, &mut owner, &mut command)"));
    let schema=include_str!("../../../../postgres/current/workflows.sql");
    let queue=schema.split_once("CREATE TABLE session_prompt_queue(").unwrap().1.split_once(");").unwrap().0;
    assert!(queue.contains("REFERENCES commands(id) ON DELETE CASCADE DEFERRABLE INITIALLY IMMEDIATE"));
}
#[test]
fn stateless_intent_inputs_share_the_writer_and_never_rewrite_a_dispatched_prompt() {
    let source=include_str!("../../../../src/store/intent_inputs.rs");
    let admission=source.split("pub fn submit_intent_input(").nth(1).unwrap().split("pub fn intent_inputs(").next().unwrap();
    assert!(admission.contains("self.mutate::<bool>"));
    assert!(admission.contains("intent_history::admission("));
    assert!(!admission.contains("save_command("));
    assert!(!admission.contains("ManualHeld"));
    let schema=include_str!("../../../../postgres/167_intent_inputs.sql");
    assert!(schema.contains("PRIMARY KEY(sequence,command_id)"));
    assert!(schema.contains("processed_ms IS NULL OR delivered_ms IS NOT NULL"));
    assert!(!schema.contains("prompt_utf8"),"Input bytes have only one canonical owner");
}


#[test]
fn stateless_input_receipts_do_not_mark_delivery_or_admission_as_processed() {
    let source=include_str!("../../../../src/store/intent_inputs.rs");
    let observe=source.split("pub(super) fn observe(").nth(1).unwrap().split("pub(super) fn review_ready(").next().unwrap();
    let success=observe.find("if processed {").unwrap();
    assert!(observe.find("SET processed_ms").unwrap()>success);
    assert!(observe.contains("i.delivered_ms IS NOT NULL"));
    let work=include_str!("../../../../src/store/work.rs");
    let complete=work.split("super::command_storage::save_result(tx,&value)?;").nth(1).unwrap();
    assert!(complete.find("intent_inputs::observe").unwrap()<complete.find("validation::completed").unwrap());
    let review=source.split("pub(super) fn review_ready(").nth(1).unwrap().split("pub(super) fn requirements(").next().unwrap();
    assert!(review.contains("intent_input_commands"));
    assert!(review.contains("i.processed_ms IS NULL"));
    for consumer in [include_str!("../../../../src/store/agent_handoff.rs"),include_str!("../../../../src/store/validation.rs"),include_str!("../../../../src/store/manual_sessions.rs")] {
        assert!(consumer.contains("intent_inputs::review_ready"));
    }
}

#[test]
fn stateless_recovery_keeps_input_identity_and_request_replay_uses_supported_relational_contracts() {
    let source=include_str!("../../../../src/store/intent_inputs.rs");
    let bind=source.split("pub(super) fn bind_initial(").nth(1).unwrap().split("pub(super) fn observe(").next().unwrap();
    assert!(bind.contains("c.state IN ('succeeded','failed')"));
    assert!(bind.contains("q.command_id IS NULL"));
    assert!(bind.contains("INSERT INTO intent_input_runs"));
    assert!(bind.contains("WHERE sequence=$2 AND command_id IS NULL"),"Recovery must retain original source provenance");
    check_original(Some(("intent.input_accepted","ticket")),"ticket",&serde_json::json!("12")).unwrap();
    check_original(Some(("session.followup_pending","ticket")),"ticket",&serde_json::json!(true)).unwrap();
    check_original(None,"request",&serde_json::json!(true)).unwrap();
}

#[test]
fn stateless_receipt_policy_requires_a_successful_turn_result_not_admission_or_snapshot() {
    use super::*;
    let mut command=RunnerCommand {
        id:CommandId::new(),stream_id:StreamId::new(),runner_id:RunnerId::new(),
        ownership_epoch:1,kind:CommandKind::RunAgent,state:CommandState::Pending,result:None,
        intent_key:None,workspace_spec:None,agent_spec:None,agent_progress:None,created_unix_ms:1,
    };
    assert_eq!(receipt_progress(&command),(false,false));
    command.state=CommandState::Accepted;
    assert_eq!(receipt_progress(&command),(false,false));
    let mut agent=AgentProgress {session_id:"native".into(),message_id:"input".into(),
        phase:AgentPhase::Running,summary:String::new()};
    command.agent_progress=Some(agent.clone());
    assert_eq!(receipt_progress(&command),(true,false));
    agent.phase=AgentPhase::WaitingInput;
    command.agent_progress=Some(agent.clone());
    assert_eq!(receipt_progress(&command),(true,false));
    for state in [CommandState::Accepted,CommandState::Failed,CommandState::Succeeded] {
        command.state=state;
        agent.phase=AgentPhase::Succeeded;
        agent.summary=format!("{PUBLICATION_PREPARED_PREFIX}\n{SESSION_STOPPED_PREFIX}");
        command.result=Some(CommandOutput::Agent {agent:agent.clone()});
        assert!(!receipt_progress(&command).1,"Interrupted snapshots must retain requirements for recovery");
    }
    command.state=CommandState::Succeeded;
    agent.summary=format!("{PUBLICATION_PREPARED_PREFIX}\nFinished");
    command.result=Some(CommandOutput::Agent {agent:agent.clone()});
    assert_eq!(receipt_progress(&command),(true,true));
    command.state=CommandState::Failed;
    assert!(!receipt_progress(&command).1);
}
