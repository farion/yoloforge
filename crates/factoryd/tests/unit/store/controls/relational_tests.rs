use super::*;

#[test]
fn stateless_closed_owner_releases_a_confirmed_missing_native_session_not_a_normal_pause() {
    for owner_closed in [false,true] {
        for presence in [None,Some(false),Some(true)] {
            assert_eq!(cancelled_native_stop_complete(PauseState::HeldBeforeExecution,presence,owner_closed),owner_closed);
            assert_eq!(cancelled_native_stop_complete(PauseState::SessionInterrupted,presence,owner_closed),
                owner_closed && presence==Some(false));
            for state in [PauseState::Requested,PauseState::InterruptUnverified,PauseState::Frozen,PauseState::Released] {
                assert!(!cancelled_native_stop_complete(state,presence,owner_closed));
            }
        }
    }
    let legacy:ReportControl=serde_json::from_value(serde_json::json!({
        "control_request":RequestId::new(),"ownership_epoch":1,
        "state":"session_interrupted","summary":"Paused"
    })).unwrap();
    assert!(legacy.native_session_present.is_none());
}

fn example() -> StreamControl {
    StreamControl {
        retry:Some(ControlRetry {previous_request:RequestId::new(),reason:"Retry — same runtime\\n".into()}),
        action:ControlAction::Resume,
        proof:Some(ContainmentProof {container_id:"a".repeat(64),started_at:"2026-12-04T10:00:00Z".into(),
            frozen:false,observed_unix_ms:u64::MAX}),
        stream_id:StreamId::new(),request_id:RequestId::new(),command_id:Some(CommandId::new()),
        state:PauseState::ResumeRequested,summary:"Awaiting thaw verification — keep reservation".into(),
        previous_status:StreamState::WaitingInput,
    }
}

#[test]
fn stateless_chat_admin_retry_restarts_the_same_real_transition_and_fences_stale_proofs() {
    for action in [ControlAction::Pause,ControlAction::Resume] {
        let mut initial=example();
        initial.action=action;
        initial.state=PauseState::InterruptUnverified;
        let body=RetryControl {request_id:RequestId::new(),expected_revision:Revision(9),
            previous_request:initial.request_id,expected_proof:initial.proof.clone().unwrap(),
            reason:"Original Runner reconnected".into()};
        let next=retry_control_transition(initial.clone(),&body).unwrap();
        assert_eq!(next.state,if action==ControlAction::Pause {PauseState::Requested} else {PauseState::ResumeRequested});
        assert_eq!(next.command_id,initial.command_id);
        assert_eq!(next.stream_id,initial.stream_id);
        assert_eq!(next.proof,initial.proof);
        assert_eq!(next.request_id,body.request_id);
        assert_eq!(next.retry.as_ref().unwrap().previous_request,initial.request_id);
        assert!(retry_control_transition(next.clone(),&body).is_err(),
            "Only the durable request receipt may replay; do not dispatch a second transition");
        let mut concurrent=body.clone();
        concurrent.request_id=RequestId::new();
        assert!(retry_control_transition(next,&concurrent).is_err());
        concurrent.previous_request=RequestId::new();
        assert!(retry_control_transition(initial.clone(),&concurrent).is_err());
        concurrent=body.clone();
        concurrent.expected_proof.container_id="b".repeat(64);
        assert!(retry_control_transition(initial.clone(),&concurrent).is_err());
        concurrent=body.clone();
        concurrent.expected_proof.started_at="another runtime".into();
        assert!(retry_control_transition(initial,&concurrent).is_err());
    }
}

#[test]
fn stateless_former_manual_pauses_release_without_replacing_the_execution() {
    let mut control=example();
    let active:RunnerCommand=serde_json::from_value(serde_json::json!({
        "id":control.command_id.unwrap(),"stream_id":control.stream_id,"runner_id":RunnerId::new(),
        "ownership_epoch":1,"kind":"run_agent","state":"accepted","created_unix_ms":1
    })).unwrap();
    control.action=ControlAction::Pause;
    control.state=PauseState::HeldBeforeExecution;
    assert_eq!(automatic_release_state(&control,None,false),Some(PauseState::Released));
    assert_eq!(automatic_release_state(&control,None,true),None);
    control.state=PauseState::SessionInterrupted;
    assert_eq!(automatic_release_state(&control,Some(&active),false),Some(PauseState::Released));
    assert_eq!(automatic_release_state(&control,None,false),Some(PauseState::Released));
    assert_eq!(automatic_release_state(&control,Some(&active),true),None);
    control.state=PauseState::Frozen;
    assert_eq!(automatic_release_state(&control,Some(&active),false),None);
    control.proof.as_mut().unwrap().frozen=true;
    assert_eq!(automatic_release_state(&control,Some(&active),false),Some(PauseState::ResumeRequested));
    assert_eq!(automatic_release_state(&control,Some(&active),true),None);
    assert_eq!(automatic_release_state(&control,None,false),None);
    let mut unrelated=active.clone();
    unrelated.id=CommandId::new();
    assert_eq!(automatic_release_state(&control,Some(&unrelated),false),None);
    control.state=PauseState::SessionInterrupted;
    assert_eq!(automatic_release_state(&control,Some(&unrelated),false),None);
    for state in [PauseState::Requested,PauseState::InterruptUnverified,
        PauseState::ResumeRequested,PauseState::Released] {
        control.state=state;
        assert_eq!(automatic_release_state(&control,Some(&active),false),None,
            "Do not replace an in-flight stop, thaw or concrete control error");
    }
}

#[test]
fn stateless_native_resume_preserves_the_original_accepted_command_reservation() {
    let id=CommandId::new();
    let mut active:RunnerCommand=serde_json::from_value(serde_json::json!({
        "id":id,"stream_id":StreamId::new(),"runner_id":RunnerId::new(),
        "ownership_epoch":1,"kind":"run_agent","state":"accepted","created_unix_ms":1
    })).unwrap();
    assert!(interrupted_resume_matches(Some(id),Some(&active)),
        "A native session pause keeps the original command accepted until explicit resume");
    assert!(interrupted_resume_matches(Some(id),None));
    assert!(!interrupted_resume_matches(Some(CommandId::new()),Some(&active)));
    assert!(!interrupted_resume_matches(None,Some(&active)));
    active.kind=CommandKind::PrepareWorkspace;
    assert!(!interrupted_resume_matches(Some(id),Some(&active)));
    active.kind=CommandKind::RunAgent;
    active.state=CommandState::Pending;
    assert!(!interrupted_resume_matches(Some(id),Some(&active)));
}

#[test]
fn stateless_controls_preserve_pause_states_and_legacy_defaults() {
    for state in [PauseState::Requested,PauseState::HeldBeforeExecution,PauseState::InterruptUnverified,
        PauseState::SessionInterrupted,PauseState::Frozen,PauseState::ResumeRequested,PauseState::Released] {
        assert_eq!(read_pause_state(pause_state(state)).unwrap(),state);
    }
    assert!(read_pause_state("unknown").is_err());
    let control=example();
    let mut raw=serde_json::to_value(&control).unwrap();
    assert_eq!(legacy(&raw.to_string()).unwrap(),control);
    for key in ["proof","retry","action"] {raw.as_object_mut().unwrap().remove(key);}
    let decoded=legacy(&raw.to_string()).unwrap();
    assert_eq!(decoded.action,ControlAction::Pause);
    assert_eq!(decoded.proof,None);
    assert_eq!(decoded.retry,None);
}

#[test]
fn stateless_controls_reject_unmodeled_primary_proof_and_retry_attributes() {
    let control=example();
    for path in ["root","proof","retry"] {
        let mut raw=serde_json::to_value(&control).unwrap();
        let object=if path=="root" {&mut raw} else {&mut raw[path]};
        object["unmodeled"]=serde_json::json!({"retain":"original"});
        let original=raw.to_string();
        assert!(legacy(&original).is_err(),"path={path}");
        assert_eq!(raw.to_string(),original);
    }
}

fn legacy_database() -> Connection {
    let db=Connection::open_test(std::path::Path::new(":memory:")).unwrap();
    db.execute_batch("CREATE TABLE commands(id text PRIMARY KEY);
        CREATE TABLE controls(rowid bigint GENERATED BY DEFAULT AS IDENTITY UNIQUE,
            stream_id text PRIMARY KEY,data text NOT NULL CONSTRAINT controls_data_check CHECK(data IS JSON))").unwrap();
    db
}

// Compile-only without explicit database test permission.
#[test]
fn relational_controls_migration_retains_proof_retry_identity_and_optional_groups() {
    let mut db=legacy_database();
    let control=example();
    let mut empty=control.clone();
    empty.stream_id=StreamId::new();
    empty.command_id=None;
    empty.proof=None;
    empty.retry=None;
    empty.action=ControlAction::Pause;
    empty.state=PauseState::HeldBeforeExecution;
    db.execute("INSERT INTO commands(id) VALUES($1)",[control.command_id.unwrap().to_string()]).unwrap();
    for (index,value) in [&control,&empty].into_iter().enumerate() {
        db.execute("INSERT INTO controls(rowid,stream_id,data) VALUES($1,$2,$3)",
            params![index+21,value.stream_id.to_string(),serde_json::to_string(value).unwrap()]).unwrap();
    }
    let tx=db.transaction().unwrap();
    migrate(&tx).unwrap();
    tx.commit().unwrap();
    assert_eq!(query(&db,"ORDER BY rowid",[]).unwrap(),vec![control.clone(),empty.clone()]);
    let rowid:u64=db.query_row("SELECT rowid FROM controls WHERE stream_id=$1",
        [control.stream_id.to_string()],|r|r.get(0)).unwrap();
    assert_eq!(rowid,21);
    let legacy_columns:u64=db.query_row("SELECT count(*) FROM information_schema.columns
        WHERE table_schema=current_schema() AND table_name='controls' AND column_name='data'",[],|r|r.get(0)).unwrap();
    assert_eq!(legacy_columns,0);
    let mut changed=control;
    changed.proof=None;
    changed.retry=None;
    changed.state=PauseState::Released;
    let tx=db.transaction().unwrap();
    write(&tx,&changed).unwrap();
    assert_eq!(load(&tx,changed.stream_id).unwrap(),Some(changed.clone()));
    assert_eq!(load(&tx,empty.stream_id).unwrap(),Some(empty));
    assert!(tx.execute("UPDATE controls SET proof_frozen=true WHERE stream_id=$1",
        [changed.stream_id.to_string()]).is_err(),"A partial containment proof must never be readable");
    // The rejected partial proof intentionally aborts this test transaction.
}

#[test]
fn relational_controls_migration_rolls_back_unknown_nested_attributes_and_wrong_identity() {
    for wrong_identity in [false,true] {
        let mut db=legacy_database();
        let control=example();
        db.execute("INSERT INTO commands(id) VALUES($1)",[control.command_id.unwrap().to_string()]).unwrap();
        let mut raw=serde_json::to_value(&control).unwrap();
        if wrong_identity {raw["stream_id"]=serde_json::json!(StreamId::new());}
        else {raw["proof"]["extra"]=serde_json::json!({"must":"survive"});}
        let original=raw.to_string();
        db.execute("INSERT INTO controls(stream_id,data) VALUES($1,$2)",
            params![control.stream_id.to_string(),original]).unwrap();
        {
            let tx=db.transaction().unwrap();
            assert!(migrate(&tx).is_err());
        }
        let restored:String=db.query_row("SELECT data FROM controls WHERE stream_id=$1",
            [control.stream_id.to_string()],|r|r.get(0)).unwrap();
        assert_eq!(restored,original);
    }
}
