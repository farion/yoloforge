#[test]
fn stateless_sync_receipt_reopens_inbox_without_restarting_observed_sessions() {
    let wakes=Wakeups::default();
    let runner=RunnerId::new();
    let command=factory_core::CommandId::new();
    wakes.wake_commands(runner,vec![command]);
    wakes.wake_commands(runner,vec![]);
    assert_eq!(wakes.revision(runner),2);
    assert_eq!(wakes.changed_commands(runner,1,2),Some(vec![]));
    assert_eq!(wakes.changed_commands(runner,0,2),Some(vec![command]));
    let sync=include_str!("../../../../src/store/project_sync.rs");
    assert!(sync.contains("db.wake_inbox_on_commit(runner)"));
    assert!(!sync.contains("db.wake_runner_on_commit(runner)"));
}

#[test]
fn stateless_command_scopes_cover_all_commits_or_require_full_reconciliation() {
    let wakes=Wakeups::default();
    let runner=RunnerId::new();
    let a=factory_core::CommandId::new();
    let b=factory_core::CommandId::new();
    wakes.wake_commands(runner,vec![a]);
    wakes.wake_commands(runner,vec![b]);
    assert_eq!(wakes.changed_commands(runner,0,2),Some(vec![b,a]));
    assert_eq!(wakes.changed_commands(runner,1,2),Some(vec![b]));
    assert_eq!(wakes.changed_commands(runner,0,1),None);
    wakes.wake(runner);
    wakes.wake_commands(runner,vec![b]);
    assert_eq!(wakes.changed_commands(runner,2,4),None);
    assert_eq!(wakes.changed_commands(runner,3,4),Some(vec![b]));
    for _ in 0..65 {wakes.wake_commands(runner,vec![a]);}
    assert_eq!(wakes.changed_commands(runner,4,69),None);
    wakes.wake_all();
    assert_eq!(wakes.changed_commands(runner,69,70),None);
}

#[test]
fn stateless_runner_revision_survives_listener_turnover_and_only_changes_for_its_inputs() {
    let wakes=Wakeups::default();
    let runner=RunnerId::new();
    let other=RunnerId::new();
    let channel=wakes.channel(runner);
    assert_eq!(wakes.revision(runner),0);
    drop(channel);
    wakes.wake(runner);
    assert_eq!(wakes.revision(runner),1);
    assert_eq!(wakes.revision(other),0);
    let _next=wakes.channel(runner);
    assert_eq!(wakes.revision(runner),1);
    wakes.wake_all();
    assert_eq!(wakes.revision(runner),2);
}
