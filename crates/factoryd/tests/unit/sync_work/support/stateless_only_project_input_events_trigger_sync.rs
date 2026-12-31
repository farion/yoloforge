#[test]
fn stateless_only_project_input_events_trigger_sync() {
    for kind in [
        "project.created",
        "project.updated",
        "project.mirror",
        "project.deleted",
        "project.paused",
        "project.setup",
        "project.automatic_setup",
    ] {
        assert!(project_event(kind));
    }
    for kind in [
        "project.sync",
        "runner.heartbeat",
        "command.output",
        "project.session_limit",
        "archive.updated",
    ] {
        assert!(!project_event(kind));
    }
}
