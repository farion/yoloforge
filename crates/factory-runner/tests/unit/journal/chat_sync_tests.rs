use super::*;
use serde_json::json;

struct Fixture {
    _dir: tempfile::TempDir,
    journal: Journal,
    path: String,
    runner: RunnerId,
}

impl Fixture {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("checkout");
        std::fs::create_dir(&path).unwrap();
        let git_path = path.to_str().unwrap();
        git::git(&path, &["init", "-b", "main"]).unwrap();
        git::git(
            &path,
            &[
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.invalid",
                "commit",
                "--allow-empty",
                "-m",
                "Initial",
            ],
        )
        .unwrap();
        let runner = RunnerId::new();
        let journal = Journal::open(&dir.path().join("journal"), "http://test", runner).unwrap();
        Self {
            path: git_path.into(),
            _dir: dir,
            journal,
            runner,
        }
    }

    fn turn(&self) -> Record {
        let mut record=self.journal.receive(serde_json::from_value(json!({
            "id":CommandId::new(),"stream_id":StreamId::new(),"runner_id":self.runner,
            "ownership_epoch":1,"kind":"run_agent","state":"accepted","created_unix_ms":1,
            "agent_spec":{"role":"direct","prompt":"Work","profile":ExecutionProfile::default()}
        })).unwrap()).unwrap();
        record.agent = Some(
            serde_json::from_value(json!({
                "workspace":{"path":factory_platform::git_path(Path::new(&self.path)).unwrap(),
                    "branch":"chat-existing-checkout","base_commit":""},
                "endpoint":"http://test","session_attempted":true,"prompt_attempted":true
            }))
            .unwrap(),
        );
        self.journal.save(&record).unwrap();
        assert!(self.journal.begin_chat_checkout(&record).unwrap());
        record
    }

    fn finish(&self, mut record: Record, phase: AgentPhase) -> CommandId {
        record.result = Some(CommandOutput::Agent {
            agent: AgentProgress {
                session_id: record.command.session_id(),
                message_id: agent_message_id(record.command.id),
                phase,
                summary: "Done".into(),
            },
        });
        self.journal.save(&record).unwrap();
        self.observe(); // The independent background observer captures completion.
        record.command.id
    }

    fn observe(&self) -> CheckoutTurns {
        let lock = git::lock(&self.path).unwrap();
        checkout_turns(self.journal.path(), &self.path, &lock, false).unwrap()
    }
}

#[test]
fn idle_checkout_observation_does_not_create_a_missing_journal() {
    let f = Fixture::new();
    let missing = f._dir.path().join("not-created.sqlite3");
    let lock = git::lock(&f.path).unwrap();
    assert_eq!(
        checkout_turns(&missing, &f.path, &lock, false).unwrap(),
        CheckoutTurns::default()
    );
    assert!(!missing.exists());
}

#[test]
fn completed_edits_and_new_files_trigger_immediately_but_conversation_does_not() {
    let f = Fixture::new();
    let conversation = f.turn();
    f.finish(conversation, AgentPhase::Succeeded);
    assert_eq!(f.observe(), CheckoutTurns::default());
    // A later unrelated write must not turn a conversation into a sync trigger.
    std::fs::write(Path::new(&f.path).join("user.txt"), "Existing user work").unwrap();
    assert!(f.observe().completed.is_empty());
    let work = f.turn();
    std::fs::write(Path::new(&f.path).join("new.txt"), "Finished").unwrap();
    let id = f.finish(work, AgentPhase::Succeeded);
    assert_eq!(
        f.observe(),
        CheckoutTurns {
            active: false,
            completed: vec![id]
        }
    );
    settle_checkout_turns(f.journal.path(), &[id]).unwrap();
    assert_eq!(f.observe(), CheckoutTurns::default());
    assert_eq!(
        std::fs::read_to_string(Path::new(&f.path).join("user.txt")).unwrap(),
        "Existing user work"
    );
}

#[test]
fn factory_advance_during_conversation_does_not_force_preexisting_edits() {
    let f = Fixture::new();
    let root = Path::new(&f.path);
    std::fs::write(root.join("draft"), "unrelated").unwrap();
    let turn = f.turn();
    git::git(
        root,
        &[
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.invalid",
            "commit",
            "--allow-empty",
            "-m",
            "Incoming head",
        ],
    )
    .unwrap();
    f.finish(turn, AgentPhase::Succeeded);
    assert_eq!(f.observe(), CheckoutTurns::default());
}

#[test]
fn parallel_and_waiting_chats_fence_both_immediate_and_quiet_period_sync() {
    let f = Fixture::new();
    let first = f.turn();
    let second = f.turn();
    std::fs::write(
        Path::new(&f.path).join("work.txt"),
        "Partial shared checkout",
    )
    .unwrap();
    let id = f.finish(first, AgentPhase::Succeeded);
    assert_eq!(
        f.observe(),
        CheckoutTurns {
            active: true,
            completed: vec![id]
        }
    );
    f.finish(second, AgentPhase::Succeeded);
    assert!(!f.observe().active);
    assert_eq!(f.observe().completed.len(), 2);
}

#[test]
fn failed_work_does_not_force_and_registration_respects_checkout_lock() {
    let f = Fixture::new();
    let turn = f.turn();
    std::fs::write(Path::new(&f.path).join("partial.txt"), "Partial").unwrap();
    f.finish(turn, AgentPhase::Failed);
    assert!(f.observe().active);
    std::fs::write(
        Path::new(&f.path).join("partial.txt"),
        "Finished independently",
    )
    .unwrap();
    assert_eq!(f.observe(), CheckoutTurns::default());
    let lock = git::lock(&f.path).unwrap();
    // Even a replay may not deliver a prompt during a checkout transaction.
    drop(lock);
    let turn = f.turn();
    let lock = git::lock(&f.path).unwrap();
    assert!(!f.journal.begin_chat_checkout(&turn).unwrap());
    drop(lock);
}

#[test]
fn interrupted_snapshot_survives_restart_and_a_parallel_success_until_explicit_submission() {
    let f = Fixture::new();
    let first = f.turn();
    let second = f.turn();
    std::fs::write(Path::new(&f.path).join("work"), "unfinished").unwrap();
    let id = f.finish(first, AgentPhase::Succeeded);
    f.finish(second, AgentPhase::Interrupted);
    let file = f.journal.path().to_owned();
    drop(f.journal);
    let journal = Journal::open(&file, "http://test", f.runner).unwrap();
    let lock = git::lock(&f.path).unwrap();
    assert!(
        checkout_turns(journal.path(), &f.path, &lock, false)
            .unwrap()
            .active
    );
    assert_eq!(
        checkout_turns(journal.path(), &f.path, &lock, true).unwrap(),
        CheckoutTurns {
            active: false,
            completed: vec![id]
        }
    );
}

#[test]
fn legacy_chat_without_baseline_fences_only_its_own_checkout() {
    let f = Fixture::new();
    let turn = f.turn();
    let id = turn.command.id.to_string();
    f.journal
        .db
        .execute("DELETE FROM chat_checkout_turns WHERE command_id=?1", [&id])
        .unwrap();
    let lock = git::lock(&f.path).unwrap();
    // Only the journal lookup needs these paths; no network share is required.
    for (stored, native) in [
        (
            "/srv/Runner/.project-main/Projekt",
            "/srv/Runner/.project-main/Projekt",
        ),
        #[cfg(windows)]
        (
            "C:/Runner/.project-main/Projekt",
            r"\\?\C:\Runner\.project-main\Projekt",
        ),
        #[cfg(windows)]
        ("//server/share/Projekt", r"\\?\UNC\server\share\Projekt"),
        #[cfg(unix)]
        (r"/srv/Runner/Projekt\A", r"/srv/Runner/Projekt\A"),
    ] {
        f.journal
            .db
            .execute(
                "UPDATE agent_executions SET workspace_path=?1 WHERE command_id=?2",
                params![stored, id],
            )
            .unwrap();
        assert!(
            checkout_turns(f.journal.path(), native, &lock, false)
                .unwrap()
                .active
        );
        assert!(
            !checkout_turns(f.journal.path(), "/srv/Runner/Projekt/A", &lock, false)
                .unwrap()
                .active
        );
    }
}

#[test]
fn restart_preserves_pending_completion() {
    let f = Fixture::new();
    let turn = f.turn();
    std::fs::write(Path::new(&f.path).join("new.txt"), "Done").unwrap();
    let id = f.finish(turn, AgentPhase::Succeeded);
    let path = f.journal.path().to_owned();
    drop(f.journal);
    let reopened = Journal::open(&path, "http://test", f.runner).unwrap();
    let lock = git::lock(&f.path).unwrap();
    assert_eq!(
        checkout_turns(reopened.path(), &f.path, &lock, false)
            .unwrap()
            .completed,
        vec![id]
    );
}

#[test]
fn restart_does_not_release_a_still_running_native_chat() {
    let f = Fixture::new();
    let mut record = f.turn();
    std::fs::write(Path::new(&f.path).join("partial.txt"), "Still running").unwrap();
    let path = f.journal.path().to_owned();
    drop(f.journal);
    let journal = Journal::open(&path, "http://test", f.runner).unwrap();
    let lock = git::lock(&f.path).unwrap();
    assert!(factory_platform::checkout_claims::active(&lock).unwrap());
    assert!(
        checkout_turns(journal.path(), &f.path, &lock, false)
            .unwrap()
            .active
    );
    record.result = Some(CommandOutput::Agent {
        agent: AgentProgress {
            session_id: record.command.session_id(),
            message_id: agent_message_id(record.command.id),
            phase: AgentPhase::Succeeded,
            summary: "Completed after restart".into(),
        },
    });
    journal.save(&record).unwrap();
    let ended = checkout_turns(journal.path(), &f.path, &lock, false).unwrap();
    assert!(!ended.active);
    assert_eq!(ended.completed, vec![record.command.id]);
    assert!(!factory_platform::checkout_claims::active(&lock).unwrap());
}

#[test]
fn submission_identity_survives_lost_reports_and_later_completed_turns() {
    let f = Fixture::new();
    let first = f.turn();
    std::fs::write(Path::new(&f.path).join("first.txt"), "First").unwrap();
    let first = f.finish(first, AgentPhase::Succeeded);
    let oid1 = "1".repeat(40);
    assert_eq!(
        pin_submissions(f.journal.path(), &[first], &oid1).unwrap()[&oid1],
        vec![first]
    );
    // The remote report/reply was lost; another turn finishes before retry.
    let second = f.turn();
    std::fs::write(Path::new(&f.path).join("second.txt"), "Second").unwrap();
    let second = f.finish(second, AgentPhase::Succeeded);
    let oid2 = "2".repeat(40);
    let pinned = pin_submissions(f.journal.path(), &[first, second], &oid2).unwrap();
    assert_eq!(pinned[&oid1], vec![first]);
    assert_eq!(pinned[&oid2], vec![second]);
}
