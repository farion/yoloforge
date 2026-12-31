#[test]
fn stateless_intent_context_restores_implementer_from_delivery_ancestry() {
    let stream = StreamId::new();
    let command = |role: &str, prompt: String| -> RunnerCommand {
        serde_json::from_value(serde_json::json!({
            "id": CommandId::new(), "stream_id": stream, "runner_id": RunnerId::new(),
            "ownership_epoch": 1, "kind": "run_agent", "state": "succeeded",
            "result": null, "created_unix_ms": 1,
            "agent_spec": {"role": role, "prompt": prompt, "profile": ExecutionProfile::default()}
        }))
        .unwrap()
    };
    let source = command("implementer", "Implement".into());
    let approved = command(APPROVED_PUBLICATION_ROLE, source.id.to_string());
    let direct = command(MERGER_ROLE, format!("{DIRECT_MERGE_PREFIX}{}", source.id));
    for approval in [approved, direct] {
        let retry = command(
            MERGER_ROLE,
            format!("{MERGE_PARENT_PREFIX}{}\nRetry", approval.id),
        );
        let mut runs = vec![retry];
        let all = [source.clone(), approval];
        append_publication_sources(&mut runs, |id| Ok(all.iter().find(|c| c.id == id).cloned()))
            .unwrap();
        assert_eq!(runs.len(), 3);
        assert!(runs.iter().any(|c| c.id == source.id));
        // Loading another page must not duplicate the restored source.
        append_publication_sources(&mut runs, |_| panic!("All ancestors are already present"))
            .unwrap();
        assert_eq!(runs.len(), 3);
    }

    let delivery = command(MERGER_ROLE, format!("{DIRECT_MERGE_PREFIX}{}", source.id));
    let mut history = (0..51)
        .map(|_| command("implementer", "Earlier".into()))
        .collect::<Vec<_>>();
    let mut ids = history.iter().map(|run| run.id).collect::<Vec<_>>();
    extend_command_selection(
        &mut ids,
        [history[0].id, delivery.id, delivery.id].into_iter(),
    );
    assert_eq!(ids.len(), 52);
    assert_eq!(ids.last(), Some(&delivery.id));
    history.push(delivery.clone());
    append_publication_sources(&mut history, |id| {
        Ok((id == source.id).then(|| source.clone()))
    })
    .unwrap();
    assert_eq!(history.last().unwrap().id, source.id);
    let mut runs = vec![delivery.clone()];
    append_publication_sources(&mut runs, |_| Ok(None)).unwrap();
    assert_eq!(
        runs.len(),
        1,
        "A removed source must not break the Intent view"
    );
    let mut foreign = source.clone();
    foreign.stream_id = StreamId::new();
    append_publication_sources(&mut runs, |_| Ok(Some(foreign.clone()))).unwrap();
    assert_eq!(runs.len(), 1, "Never borrow another stream's Implementer");

    let mut cyclic = delivery.clone();
    cyclic.agent_spec.as_mut().unwrap().prompt = format!("{DIRECT_MERGE_PREFIX}{}", cyclic.id);
    let mut runs = vec![cyclic];
    append_publication_sources(&mut runs, |_| panic!("Self-reference must not be fetched"))
        .unwrap();
}
