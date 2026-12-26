use super::*;

#[test]
fn stateless_command_authorization_keeps_assignment_and_epoch_fences() {
    let runner=RunnerId::new();
    let other=RunnerId::new();
    for current in [false,true] {
        assert!(ownership_matches(runner,7,Some(runner),Some(7),runner,7,current));
        assert!(!ownership_matches(other,7,Some(runner),Some(7),runner,7,current));
        assert!(!ownership_matches(runner,6,Some(runner),Some(7),runner,7,current));
        assert_eq!(ownership_matches(runner,7,Some(other),Some(8),runner,7,current),!current);
        assert_eq!(ownership_matches(runner,7,None,None,runner,7,current),!current);
    }
}

#[test]
fn stateless_control_authorization_reads_only_identity_and_keeps_the_purge_fence() {
    let source=include_str!("../../../../src/store/work/access.rs");
    for forbidden in ["command_storage::load","command_storage::for_ids","input_blobs","prompt_utf8",
        "command_attachments","load_stream"] {
        assert!(!source.contains(forbidden),"{forbidden}");
    }
    assert!(source.contains("COALESCE(a.continuation_root,c.id)"));
    assert!(source.contains("input_purges::requested(db,access.root)?"));
    assert!(source.contains("ok_or(StoreError::NotFound)"));
    for source in [
        include_str!("../../../../src/store/controls.rs"),
        include_str!("../../../../src/store/compaction.rs"),
        include_str!("../../../../src/store/termination.rs"),
    ] {assert!(source.contains("command_access(&tx, id, runner, epoch,true)?"));}
}

#[test]
fn stateless_supported_capabilities_do_not_reload_execution_inputs_before_the_real_ack() {
    for (source,name) in [
        (include_str!("../../../../src/store/setup.rs"),"require_file_support"),
        (include_str!("../../../../src/store/setup.rs"),"require_image_support"),
        (include_str!("../../../../src/store/setup.rs"),"require_setup_support"),
        (include_str!("../../../../src/store/work.rs"),"require_context_planning_support"),
        (include_str!("../../../../src/store/reviews.rs"),"require_review_support"),
    ] {
        let body=source.split(&format!("fn {name}(")).nth(1).unwrap().split("Ok(())").next().unwrap();
        assert!(body.contains("if supported {return "),"{name} must not acquire a connection for an already supported capability");
        assert!(!body.contains("self.0.read()"),"{name}");
    }
    let ack=include_str!("../../../../src/store/work.rs").split("pub fn acknowledge(").nth(1).unwrap()
        .split("pub fn require_target_git_support").next().unwrap();
    assert!(ack.contains("command(tx, id, runner, body.ownership_epoch)"),
        "The actual ACK still authorizes current command and stream ownership");
}
