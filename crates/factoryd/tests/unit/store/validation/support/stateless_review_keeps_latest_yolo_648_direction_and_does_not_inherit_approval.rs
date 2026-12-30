#[test]
fn stateless_review_keeps_latest_yolo_648_direction_and_does_not_inherit_approval() {
    let old = direction(Some("Factory-Menü mit Verlauf"), vec![], vec![]);
    let latest = direction(None, vec!["Projekt pausieren/fortsetzen und Verbrauch, nicht Verlauf".into()], vec![
        serde_json::json!({"question":"Menüpunkte?", "answer":"Verbrauch statt Verlauf"})
    ]);
    let evidence = serde_json::json!({"user_directions":[old,latest]});
    let prompt = reviewer_prompt(&evidence);
    let preserved: serde_json::Value = serde_json::from_str(prompt.split_once("\n\nEvidence:\n").unwrap().1).unwrap();
    assert_eq!(preserved["user_directions"][1]["followup_prompts"][0],
        "Projekt pausieren/fortsetzen und Verbrauch, nicht Verlauf");
    assert_eq!(preserved, evidence);
    assert!(prompt.contains("spätere ausdrückliche Korrekturen ersetzen"));
    assert!(prompt.contains("Bereits erledigte externe Aktionen nicht wiederholen"));
    let mut reviewer: RunnerCommand = serde_json::from_value(serde_json::json!({
        "id":CommandId::new(),"stream_id":StreamId::new(),"runner_id":RunnerId::new(),
        "ownership_epoch":1,"kind":"run_agent","state":"succeeded","created_unix_ms":1,
        "agent_spec":{"role":"reviewer","prompt":DEFECT_POLICY,"profile":ExecutionProfile::default()}
    })).unwrap();
    assert!(!current_review(&reviewer));
    reviewer.agent_spec.as_mut().unwrap().prompt = format!("{DEFECT_POLICY}\nReview context: user-directions-v2");
    assert!(!current_review(&reviewer));
    reviewer.agent_spec.as_mut().unwrap().prompt = prompt;
    assert!(current_review(&reviewer));
}
