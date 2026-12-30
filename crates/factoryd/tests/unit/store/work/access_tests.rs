use super::*;

#[test]
fn stateless_navigation_empty_inventory_checks_family_and_ownership_before_loading_details() {
    let access=include_str!("../../../../src/store/work/access.rs");
    let navigation=include_str!("../../../../src/store/session_navigation.rs");
    let questions=include_str!("../../../../src/store/questions.rs");
    assert!(access.contains("authorized(db,id,runner,epoch,true,&probe)"));
    assert!(access.contains("SELECT {root} UNION ALL SELECT child.command_id"));
    assert!(access.contains("n.status='running' OR n.output_cursor<n.output_size"));
    assert!(access.contains(r#"n.root_command_id={root} COLLATE \"default\""#));
    for (source,method,inventory,full) in [
        (navigation,"navigation_cache","Navigation","db.read_transaction()"),
        (navigation,"report_navigation","Deleting","self.0.get()"),
        (questions,"sync_runner_questions","Questions","self.0.get()"),
        (include_str!("../../../../src/store/session_prompt_queue.rs"),"poll_session_interrupt","Interrupt","self.0.get()"),
        (include_str!("../../../../src/store/session_options.rs"),"poll_session_selection","Selection","self.0.get()"),
        (include_str!("../../../../src/store/controls.rs"),"runner_control","Control","db.read_transaction()"),
        (include_str!("../../../../src/store/termination.rs"),"runner_termination","Termination","db.read_transaction()"),
    ] {
        let body=source.split_once(&format!("fn {method}(")).unwrap().1;
        let before=body.split_once(full).unwrap().0;
        assert!(before.contains("inventory_access(") && before.contains(&format!("Inventory::{inventory}")));
        if matches!(inventory,"Interrupt"|"Selection") {
            assert!(before.find(".settled.is_none()").unwrap()<before.find("inventory_access(").unwrap());
            let write=body.split_once(full).unwrap().1.split("\n    }").next().unwrap();
            assert!(write.find("command_access(").unwrap()<write.find("SET settled").unwrap());
            assert!(!write.contains("work::command("));
        }
    }
}

#[test]
fn stateless_command_admission_locks_member_tickets_before_the_stream() {
    let access=include_str!("../../../../src/store/work/access.rs");
    let (before,_)=access.split_once("FOR NO KEY UPDATE OF s,c").unwrap();
    assert!(before.contains("JOIN stream_memberships m ON m.stream_id=c.stream_id"));
    assert!(before.contains("ORDER BY t.id FOR NO KEY UPDATE OF t"));
}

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
    assert!(source.contains("input_purges::requested_sql(\"COALESCE(a.continuation_root,c.id)\")"));
    assert!(source.contains("if purging {return Err(StoreError::SessionPurging);}"));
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

#[test]
fn stateless_ack_checks_share_the_authorized_current_command_even_on_receipt_replay() {
    let source=include_str!("../../../../src/store/work.rs");
    let ack=source.split("pub(crate) fn acknowledge_checked(").nth(1).unwrap()
        .split("pub fn require_target_git_support").next().unwrap();
    assert_eq!(ack.matches("let mut value = command(tx, id, runner, body.ownership_epoch)?").count(),1);
    assert!(ack.find("check(tx,&value)?").unwrap()<ack.find("acknowledgement_needs_admission(applied").unwrap());
    let route=include_str!("../../../../src/work_routes.rs");
    let route=route.split("async fn ack_command(").nth(1).unwrap()
        .split("fn runner_can_use_model").next().unwrap();
    assert!(!route.contains("store.command_payload(id)"));
    assert!(!route.contains("store.require_checkpoint_support("));
    assert!(route.contains("Store::require_checkpoint_support_for(tx,payload,checkpoints,automatic_checkpoint)?"));
    let helper=include_str!("../../../../src/store/checkpoints.rs").split("pub(crate) fn require_checkpoint_support_for")
        .nth(1).unwrap().split("pub fn upload_checkpoint_bundle").next().unwrap();
    assert!(!helper.contains("command_storage::load"));
    assert!(helper.contains("native_reboot_stopped(tx, command)?"));
    assert!(helper.contains("automatic_baseline(tx, &owner)?"));
}
