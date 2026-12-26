use super::*;
#[test]
fn stateless_chat_admin_permissions_fail_closed_and_never_imply_other_capabilities() {
    let project=ProjectId::new();
    assert!(require_project_scope(project,project).is_ok());
    assert!(matches!(require_project_scope(project,ProjectId::new()),Err(StoreError::Forbidden(_))));
    let p=Permission {capability:Capability::Intents,resource:TicketId::new().to_string()};
    assert!(!allows(&[],&p));
    assert!(allows(&[p.clone()],&p));
    assert!(!allows(&[Permission {resource:TicketId::new().to_string(),..p.clone()}],&p));
    assert!(!allows(&[Permission {capability:Capability::Sessions,..p.clone()}],&p));
    assert!(allows(&[Permission {resource:"*".into(),..p.clone()}],&p));
    assert!(!allows(&[p.clone()],&Permission {resource:"*".into(),..p}));
}
#[test]
fn stateless_chat_admin_delegation_cannot_escalate_or_modify_self() {
    let root=CommandId::new(); let other=CommandId::new();
    let p=Permission {capability:Capability::Intents,resource:"*".into()};
    assert!(delegation(root,other,&[p.clone()],&[p.clone()]).is_ok());
    assert!(delegation(root,root,&[p.clone()],&[]).is_err());
    assert!(delegation(root,other,&[],&[p]).is_err());
    let p=Permission {capability:Capability::Grants,resource:"*".into()};
    assert!(delegation(root,other,&[p.clone()],&[p]).is_err());
    assert!(delegation(root,other,&[],&[]).is_ok());
}
#[test]
fn stateless_chat_admin_orphan_release_protects_every_live_owner() {
    assert!(orphan_safe(false,false,false,false,false,false).is_ok());
    for mask in 1..64 {
        assert!(orphan_safe(mask&1!=0,mask&2!=0,mask&4!=0,mask&8!=0,mask&16!=0,mask&32!=0).is_err());
    }
}

#[test]
fn stateless_chat_admin_user_questions_are_not_a_repair_authorization() {
    assert!(require_no_user_question(false).is_ok());
    assert!(matches!(require_no_user_question(true),Err(StoreError::Forbidden(_))));
    for action in ["answer_question","accept_solution","start_release","deploy","sql","set_status"] {
        assert!(serde_json::from_value::<Operation>(json!({"action":action,"body":{}})).is_err());
    }
}

#[test]
fn stateless_chat_admin_adapters_share_business_mutations_and_atomic_writer_transaction() {
    let admin=include_str!("../../../../src/store/chat_admin.rs");
    let dispatcher=admin.split("fn apply(").nth(1).unwrap().split("#[cfg(test)]").next().unwrap();
    for business in ["run_intent_action_in", "retry_failed", "cancel_intent_in", "retry_control_in",
        "set_control_in", "interrupt_session_in", "request_termination_in", "prompt_manual_session_in",
        "pause_project_in", "set_session_limit_in", "set_scheduler_in", "set_factory_models_in"] {
        assert!(dispatcher.contains(business),"{business}");
    }
    assert!(!dispatcher.contains("UPDATE "));
    let store=include_str!("../../../../src/store.rs");
    let mutation=store.split("fn mutate_guarded<").nth(1).unwrap().split("pub fn create_project").next().unwrap();
    assert!(mutation.find("transaction_with_behavior").unwrap()<mutation.find("mutation::apply").unwrap());
    assert!(mutation.find("mutation::apply").unwrap()<mutation.find("tx.commit()").unwrap());
    let migration=include_str!("../../../../postgres/current/chat_admin.sql");
    assert!(!migration.contains("INSERT INTO"));
    assert!(!migration.contains("jsonb"));
    assert!(migration.contains("ON DELETE CASCADE"));
}
