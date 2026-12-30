#[test]
fn stateless_runner_can_return_its_complete_active_inbox_as_known_commands() {
    for count in [0,16,17,64,256] {
        let ids=(0..count).map(|_|CommandId::new().to_string()).collect::<Vec<_>>();
        assert_eq!(known_commands(&ids.join(",")).unwrap().len(),count);
    }
    let id=CommandId::new();
    assert_eq!(known_commands(&format!("{id},{id}")).unwrap().len(),1);
    assert!(known_commands("invalid-command-id").is_none());
    let source=include_str!("../../../../src/work_routes/receive.rs");
    let handler=source.split("\nasync fn receive_commands(").nth(1).unwrap()
        .split("let deadline").next().unwrap();
    assert!(!handler.contains("known.len()"));
    assert!(handler.contains("query.wait_seconds > 20"));
}

#[test]
fn stateless_empty_inbox_wakes_for_changed_work_inputs_but_not_unrelated_events() {
    let known=std::collections::BTreeSet::new();
    assert!(!inbox_ready(&[],&known,7,7,false));
    assert!(inbox_ready(&[],&known,8,7,false),"Control/presence inputs can change without new commands");
    let retained=std::collections::BTreeSet::from([CommandId::new()]);
    assert!(inbox_ready(&[],&retained,7,7,false),"Changed eligibility removes old inbox entries immediately");
    assert!(inbox_ready(&[],&retained,7,7,true),"Legacy receivers still reconcile removals");
}

#[test]
fn stateless_revision_is_captured_before_the_snapshot_not_after_it() {
    let source=include_str!("../../../../src/work_routes/receive.rs");
    let read=source.split("crate::work_wakeup::receive_scheduled_with_events(").nth(1).unwrap();
    assert!(read.find("let revision=app.store.command_work_revision(id)").unwrap()
        <read.find("tokio::task::spawn_blocking(").unwrap());
    assert!(read.contains("Ok(((commands,revision),None))"));
    let storage=include_str!("../../../../src/store/command_storage.rs");
    assert!(storage.contains("if update_observation_row(tx,value)? {tx.wake_command_on_commit(value.runner_id,value.id);}"));
    assert!(storage.contains("RETURNING p.state IS DISTINCT FROM c.state"));
    let closures=include_str!("../../../../src/store/sessions.rs");
    assert!(closures.contains("wake_presence(tx,closure.root_command_id)?"));
    assert!(closures.contains("wake_presence(tx,root)?"));
    assert!(closures.contains("WHERE a.continuation_root=$1"));
    let hardware=include_str!("../../../../src/store/scheduler.rs")
        .split("fn observe_runner_hardware(").nth(1).unwrap().split("pub fn recover_local_projects(").next().unwrap();
    assert!(hardware.contains("if previously_ready != ready.then_some("));
    assert!(hardware.contains("runner_inputs_changed(&db,id)?"));
    assert!(hardware.contains("tx.wake_runner_on_commit(runner)"));
    assert!(!hardware.contains("wake_all_on_commit()"));
    assert!(include_str!("../../../../src/store/models.rs").contains("mod claude_catalog;"));
    let catalog=include_str!("../../../../src/store/models/claude_catalog.rs")
        .split("fn observe_claude_catalog(").nth(1).unwrap().split("pub(crate) fn").next().unwrap()
        .split_whitespace().collect::<String>();
    let wake=catalog.find("ifchanged||ready_changed{crate::store::scheduler::runner_inputs_changed(&tx,runner)?;").unwrap();
    let commit=catalog.find("tx.commit()?").unwrap();
    assert!(wake<commit,"catalogue/readiness changes must queue the inbox wakeup in the transaction");
    assert!(commit<catalog.find("ifchanged||ready_changed{self.wake_scheduler();}").unwrap(),
        "scheduler notification must follow the committed catalogue snapshot");
}
