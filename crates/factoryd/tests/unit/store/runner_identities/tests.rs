use super::*;

#[test]
fn stateless_removed_runner_cannot_return_as_an_offline_sync_source() {
    let runtime = include_str!("../../../../postgres/runtime.sql");
    let targets = include_str!("../../../../src/store/sync_targets.rs");
    let state = include_str!("../../../../src/store/project_sync_storage.rs");
    let repairs = include_str!("../../../../src/store/checkout_repairs.rs");
    for (view, owner, reader) in [
        ("active_runner_checkouts", "t.runner_id", targets),
        ("active_sync_sources", "split_part(s.source_key,'/',1)", state),
        ("active_sync_runner_state", "s.runner_key", state),
    ] {
        let definition = runtime.split_once(&format!("CREATE VIEW {view} AS")).unwrap().1
            .split_once(';').unwrap().0;
        // An expired lease or a legacy source without an identity is not removal.
        assert!(definition.contains("NOT EXISTS"));
        assert!(definition.split_whitespace().collect::<Vec<_>>().join(" ")
            .contains(&format!("runner_identities i WHERE i.id={owner} AND i.removed")));
        assert!(!definition.contains("automatic_runner_contacts"));
        assert!(reader.contains(&format!("FROM {view} ")));
    }
    assert!(repairs.contains("FROM active_runner_checkouts t"));
    let removal = include_str!("../../../../src/store/runner_identities.rs")
        .split_once("pub(crate) fn remove_runner(").unwrap().1.split_once("tx.commit()").unwrap().0;
    assert!(removal.contains("sync_targets::runner_removed(&tx,id)?"));
    let invalidation = targets.split_once("fn runner_removed(").unwrap().1.split_once("\n}").unwrap().0;
    assert!(invalidation.contains("DELETE FROM project_sync_ready"));
    assert!(invalidation.contains("\"project.checkout\""));
}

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
