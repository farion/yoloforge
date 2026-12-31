#[tokio::test(flavor = "multi_thread")]
async fn review_snapshot_recovers_tracked_runner_inputs_without_agent_or_worktree_changes() {
    let mut f = fixture_with(|command| {
        command.agent_spec = Some(
            serde_json::from_value(serde_json::json!({
                "role":"implementer", "prompt":"Implement change",
                "profile":ExecutionProfile::default(), "defer_publication":true
            }))
            .unwrap(),
        );
    })
    .await;
    let inputs = f.work.join(".factory-inputs");
    fs::create_dir(&inputs).unwrap();
    fs::write(inputs.join("attachment"), "original").unwrap();
    git(&f.work, &["add", "--force", "--", ".factory-inputs"]).unwrap();
    let head = git(&f.work, &["rev-parse", "HEAD"]).unwrap();
    let index = git(&f.work, &["ls-files", "--stage"]).unwrap();
    let target = git(&f.target, &["rev-parse", "HEAD"]).unwrap();
    let id = f.record.command.id;
    f.record.reported = true;
    f.record.recovery_required = false;
    f.record.result = Some(CommandOutput::Agent { agent: AgentProgress {
        session_id:f.record.command.session_id(), message_id:agent_message_id(id),
        phase:AgentPhase::Succeeded,
        summary:format!("{PUBLICATION_BLOCKED_PREFIX}\nRunner-Anhänge wurden in Git aufgenommen\n\nAgentenergebnis:\nImplemented"),
    }});
    f.journal.save(&f.record).unwrap();
    let result = f.record.result.clone();
    let proof = recover_review_snapshot(&f.journal, id, RequestId::new(), &f.args).unwrap();
    let replay = recover_review_snapshot(&f.journal, id, RequestId::new(), &f.args).unwrap();
    assert_eq!(proof.snapshot_commit, replay.snapshot_commit);
    assert!(git(
        &f.work,
        &[
            "ls-tree",
            "-r",
            &proof.snapshot_commit,
            "--",
            ".factory-inputs"
        ]
    )
    .unwrap()
    .is_empty());
    assert_eq!(
        git(
            &f.work,
            &["show", &format!("{}:result.txt", proof.snapshot_commit)]
        )
        .unwrap(),
        "result"
    );
    assert_eq!(git(&f.work, &["rev-parse", "HEAD"]).unwrap(), head);
    assert_eq!(git(&f.work, &["ls-files", "--stage"]).unwrap(), index);
    assert_eq!(git(&f.target, &["rev-parse", "HEAD"]).unwrap(), target);
    assert_eq!(fs::read(inputs.join("attachment")).unwrap(), b"original");
    assert_eq!(f.journal.record(id).unwrap().unwrap().result, result);
}
