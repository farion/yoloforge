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
