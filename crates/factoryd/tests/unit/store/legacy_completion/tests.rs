use super::*;
#[test]
fn stateless_legacy_proof_rejects_bad_oids_and_ambiguous_replacements() {
    let mut proof=LegacyCompletionProof {
        request_id:RequestId::new(),ticket:TicketId::new(),expected_revision:Revision(1),
        command:CommandId::new(),source:CommandId::new(),project:ProjectId::new(),
        target_runner:RunnerId::new(),target_path:"/repo".into(),target_revision:1,
        branch:"main".into(),snapshot:"a".repeat(40),integrated:"b".repeat(40),
        observed_main:"c".repeat(40),replacement_reason:None,
    };
    assert!(validate(&proof).is_ok());
    proof.snapshot="not an oid".into();
    assert!(validate(&proof).is_err());
    proof.snapshot="a".repeat(40);
    proof.target_revision=0;
    assert!(validate(&proof).is_err());
    proof.target_revision=1;
    proof.replacement_reason=Some(" ".into());
    assert!(validate(&proof).is_err());
    proof.replacement_reason=Some("Reviewed correction integrated on main".into());
    assert!(validate(&proof).is_ok());
}

#[test]
fn stateless_legacy_adoption_never_fabricates_completion_or_runner_receipts() {
    let code=include_str!("../../../../src/store/legacy_completion.rs").split("#[cfg(test)]").next().unwrap();
    assert!(code.contains("ticket.status=TicketState::TargetMainConfirmed"));
    assert!(code.contains("project_sync::ancestor(&repo,required,&head)"));
    assert!(!code.contains("INSERT INTO integration_main_deliveries"));
    assert!(!code.contains("agent.summary ="));
    for guard in ["expected_revision","s.runner_id=c.runner_id","s.ownership_epoch=c.ownership_epoch",
        "mt.revision=$6","live.state IN ('pending','accepted')","r.publication_confirmed",
        "SELECT version FROM factory_schema"] {assert!(code.contains(guard),"{guard}");}
    let migration=include_str!("../../../../postgres/086_canonical_intent_state.sql").replace("\r\n","\n");
    assert!(migration.contains("WHEN t.status='done' AND c.state='succeeded' AND result.publication_confirmed\n     THEN 'legacy_factory_confirmed'"));
}
