use super::*;

impl Capture {
    pub(in crate::store) fn assert_single_object_merge(self, repo: &Path) {
        CAPTURES.with(|captures| {
            let captures = captures.borrow();
            let operations = captures.last().unwrap();
            let mut merges = 0;
            for operation in operations {
                assert_eq!(Path::new(&operation.directory), repo);
                let mut args = operation.args.iter().map(String::as_str);
                let command = loop {
                    match args.next().unwrap() {
                        "-c" => {
                            args.next().unwrap();
                        }
                        arg => break arg,
                    }
                };
                match command {
                    "merge-tree" => merges += 1,
                    "merge-base" => {}
                    other => panic!("unexpected operation in object merge: {other}"),
                }
            }
            assert_eq!(merges, 1);
        });
    }
}

#[test]
fn stateless_batched_merges_keep_each_intents_git_owner_and_restore_scope() {
    let capture = Capture::start();
    let directory = Path::new("/factory");
    let failed = Err(std::io::Error::other("test"));
    record(directory, &["rev-parse", "HEAD"], 1, &failed);
    for id in [7, 8] {
        for_integration(id, || record(directory, &["merge-tree"], 2, &failed));
    }
    for_integration(9, || {
        for_integration(10, || record(directory, &["merge-tree"], 3, &failed));
        record(directory, &["log"], 4, &failed);
    });
    record(directory, &["log"], 5, &failed);
    CAPTURES.with(|captures| {
        assert_eq!(
            captures
                .borrow()
                .last()
                .unwrap()
                .iter()
                .map(|operation| operation.integration)
                .collect::<Vec<_>>(),
            [None, Some(7), Some(8), Some(10), Some(9), None]
        )
    });
    drop(capture);
}

#[test]
fn stateless_capture_identity_is_a_project_scoped_foreign_key_not_a_copied_status() {
    let sql = include_str!("../../../../postgres/current/factory_merger.sql");
    assert!(sql.contains("FOREIGN KEY(project_id,batch_sequence)"));
    assert!(sql.contains("REFERENCES project_merger_git_operations(project_id,sequence)"));
    assert!(sql.contains("integration_sequence IS NULL AND batch_sequence<=sequence"));
    assert!(!sql.contains("ADD COLUMN status"));
}

#[test]
fn stateless_captures_only_actual_git_processes_inside_the_scope() {
    let directory = tempfile::tempdir().unwrap();
    let capture = Capture::start();
    let result = super::super::project_sync::git(directory.path(), &["--version"]).unwrap();
    assert!(result.0 && result.1.starts_with("git version "));
    assert!(
        !super::super::project_sync::git(directory.path(), &["rev-parse", "HEAD"])
            .unwrap()
            .0
    );
    CAPTURES.with(|captures| {
        let captures = captures.borrow();
        let [operation, failed] = captures.last().unwrap().as_slice() else {
            panic!("two Git invocations expected")
        };
        assert_eq!(operation.exit, Some(0));
        assert!(!operation.spawn_failed);
        assert_eq!(operation.args.last().unwrap(), "--version");
        assert_eq!(operation.directory, directory.path().to_str().unwrap());
        assert!(operation.finished >= operation.started);
        assert!(operation.stdout.starts_with(b"git version "));
        assert!(operation.stderr.is_empty());
        assert!(failed.stderr.starts_with(b"fatal:"));
    });
    drop(capture);
    CAPTURES.with(|captures| assert!(captures.borrow().is_empty()));
}

#[test]
fn stateless_git_output_is_bounded_with_a_short_preview() {
    let (stdout, stderr, truncated) = bounded_output(&vec![b'a'; STREAM_LIMIT + 1], b"Git error\n");
    assert_eq!(stdout.len(), STREAM_LIMIT);
    assert_eq!(stderr, b"Git error\n");
    assert!(truncated);
    assert_eq!(
        output_preview("one\ntwo\nthree\nfour\n", "error\n"),
        "one\ntwo\nthree\nerror\n…"
    );
}

#[test]
fn toolbox_byte_budget_preserves_complete_arguments_below_the_normal_response_limit() {
    use factory_protocol::project_sync::{MergerGitOperation, MergerView};
    let directory = format!("/{}", "\\\n\"".repeat(900));
    let args = vec!["fetch".into(), "\\\n\"".repeat(1800)];
    let cost = response_bytes(&directory, &args).unwrap();
    let mut budget = 0;
    let mut operations = Vec::new();
    for sequence in 1..=8 {
        if budget + cost > 160_000 {
            break;
        }
        budget += cost;
        operations.push(MergerGitOperation {
            sequence,
            batch: None,
            batch_failed: false,
            integration: Some(5),
            started_ms: u64::MAX,
            finished_ms: u64::MAX,
            directory: directory.clone(),
            arguments: args.clone(),
            exit_code: Some(129),
            spawn_failed: false,
        });
    }
    let view = MergerView {
        git_operations: operations,
        ..Default::default()
    };
    assert!(serde_json::to_vec(&view).unwrap().len() < 200_000);
    assert_eq!(view.git_operations[0].arguments, args);
    assert!(response_bytes("/", &["\n".repeat(160_000)]).is_err());
}

#[test]
fn merger_timeline_shares_the_git_byte_budget_with_milestones_and_current_status() {
    use factory_protocol::project_sync::{IntegrationStatus, MergerIntegrationProgress};
    let directory = "\\\n\"".repeat(1365);
    let blocker = "\\\n\"".repeat(682);
    let commit = "a".repeat(64);
    let event = MergerIntegrationEvent {
        sequence: u64::MAX,
        integration: u64::MAX,
        at_ms: u64::MAX,
        step: MergerIntegrationStep::TargetBlocked,
        commit: commit.clone(),
        branch: Some("main".into()),
        directory: Some(directory.clone()),
        blocker: Some(blocker.clone()),
    };
    let cost = serde_json::to_vec(&(&commit, "main", &directory, Some(&blocker)))
        .unwrap()
        .len()
        + 512;
    assert!(serde_json::to_vec(&event).unwrap().len() < cost);
    let arguments = vec!["merge-tree".into(), "\n".repeat((159_000 - cost) / 2)];
    assert!(response_bytes("/repo", &arguments).unwrap() + cost <= 160_000);
    let view = MergerView {
        integration_events: vec![event],
        git_operations: vec![MergerGitOperation {
            batch: None,
            batch_failed: false,
            sequence: 1,
            integration: Some(1),
            started_ms: 1,
            finished_ms: 2,
            directory: "/repo".into(),
            arguments,
            exit_code: Some(1),
            spawn_failed: false,
        }],
        integration_progress: Some(MergerIntegrationProgress {
            integration: 1,
            status: IntegrationStatus::Integrated,
            branch: Some("main".into()),
            target_confirmed: false,
            working: false,
            commit: Some(commit),
            validation_state: None,
            blocker: Some("target_main".into()),
            delivery_reason: Some(format!("{directory}: {blocker}")),
        }),
        ..Default::default()
    };
    assert!(serde_json::to_vec(&view).unwrap().len() < 200_000);
    assert_eq!(
        view.integration_progress.unwrap().status,
        IntegrationStatus::Integrated
    );
}
