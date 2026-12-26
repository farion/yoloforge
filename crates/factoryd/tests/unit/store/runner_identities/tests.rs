use super::*;

#[test]
fn stateless_no_intents_admission_preserves_chats_diagnostics_and_existing_assignments() {
    for (accepts,chat,diagnostic,draining,expected) in [
        (true,false,false,false,true),
        (false,true,false,false,true),
        (false,false,true,false,true),
        (false,false,false,true,true),
        (false,false,false,false,false),
    ] {
        assert_eq!(command_admitted(accepts,chat,diagnostic,draining),expected);
    }
}

#[test]
fn stateless_no_intents_fences_every_work_admission_without_disabling_presence_or_sync() {
    let insertion=include_str!("../../../../src/store/command_storage.rs").split("pub(super) fn insert(").nth(1).unwrap();
    assert!(insertion.find("require_command(tx,value)").unwrap()
        < insertion.find("INSERT INTO commands").unwrap());
    assert!(include_str!("../../../../src/store/work/enqueue.rs").contains("require_intents(tx,body.runner_id)"));
    assert!(include_str!("../../../../src/store/tasks/submission.rs").contains("require_intents(tx,runner)"));
    assert!(include_str!("../../../../src/store/checkpoints.rs").contains("require_intents(tx,body.target_runner)"));
    assert!(include_str!("../../../../src/store/project_checks.rs").contains("accepts_intents(&db,runner)? { return Ok(None); }"));
    assert!(include_str!("../../../../src/store/releases.rs").contains("accepts_intents(tx,candidate.1.id)?"));
    let scheduling=concat!(include_str!("../../../../src/store/scheduler.rs"),
        include_str!("../../../../src/store/scheduler/tick.rs"));
    assert!(scheduling.contains("i.id=l.runner_id AND i.no_intents"));
    assert!(scheduling.contains("accepts_intents(&tx,runner)?"));
    assert!(scheduling.contains("observe_runner_hardware"));
    // Sync continues to use all live runners, not only execution runners.
    assert!(!include_str!("../../../../src/store/project_sync.rs").contains("no_intents"));
}

#[test]
fn runner_alternate_names_are_numbered_and_unicode_safe() {
    assert_eq!(alternate_name("Local Runner 1", 2), "Local Runner 2");
    assert_eq!(alternate_name("Builder", 3), "Builder (3)");
    let long = alternate_name(&"ä".repeat(80), 2);
    assert_eq!(long.len(), 80);
    assert!(long.ends_with(" (2)"));
}
