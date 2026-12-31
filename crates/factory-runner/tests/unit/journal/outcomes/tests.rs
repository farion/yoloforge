use super::*;
#[test]
fn all_result_variants_preserve_sources_exact_text_and_unsigned_evidence() {
    let mut db = Connection::open_in_memory().unwrap();
    db.execute_batch("PRAGMA foreign_keys=ON;CREATE TABLE commands(id TEXT PRIMARY KEY);")
        .unwrap();
    db.execute_batch(DDL).unwrap();
    let id = CommandId::new();
    db.execute("INSERT INTO commands VALUES(?1)", [id.to_string()])
        .unwrap();
    let text = "λ\0\nliteral \"{not a document}\"";
    let values = vec![
        CommandOutput::TargetGit {
            git_summary: text.into(),
            git_succeeded: false,
        },
        CommandOutput::ReviewError {
            review_error: text.into(),
        },
        CommandOutput::CheckpointError {
            checkpoint_error: text.into(),
        },
        CommandOutput::WorkspaceError {
            workspace_error: text.into(),
        },
        OpenCodeStatus::NotConfigured.into(),
        OpenCodeStatus::Unavailable.into(),
        OpenCodeStatus::Ready {
            version: text.into(),
        }
        .into(),
        OpenCodeStatus::Unsupported {
            version: text.into(),
        }
        .into(),
        CommandOutput::Workspace {
            workspace: Workspace {
                path: text.into(),
                branch: text.into(),
                base_commit: text.into(),
            },
        },
        CommandOutput::Checkpoint {
            checkpoint: GitCheckpoint {
                commit: text.into(),
                parent: text.into(),
                tree: text.into(),
                bundle_path: text.into(),
                bundle_sha256: text.into(),
                bundle_bytes: u64::MAX,
                manifest_path: text.into(),
            },
        },
        CommandOutput::Review {
            review: ReviewResult {
                checkpoint: CommandId::new(),
                target_commit: text.into(),
                candidate_commit: text.into(),
                tree: text.into(),
                image: text.into(),
                test_exit_code: i32::MIN,
                log_path: text.into(),
                removal: RemovalProof {
                    runtime: RuntimeRef {
                        container_id: text.into(),
                        started_at: text.into(),
                    },
                    daemon_id: text.into(),
                    observed_unix_ms: u64::MAX,
                },
            },
        },
        CommandOutput::Integration {
            integration: IntegrationResult {
                review_command: CommandId::new(),
                target_branch: text.into(),
                previous_commit: text.into(),
                commit: text.into(),
            },
        },
        CommandOutput::Agent {
            agent: AgentProgress {
                session_id: text.into(),
                message_id: text.into(),
                phase: AgentPhase::Interrupted,
                summary: text.into(),
            },
        },
    ];
    let received = Some(
        OpenCodeStatus::Ready {
            version: "original server evidence".into(),
        }
        .into(),
    );
    for value in values {
        let local = Some(value);
        let tx = db.transaction().unwrap();
        save(&tx, id, "received", &received).unwrap();
        save(&tx, id, "local", &local).unwrap();
        tx.commit().unwrap();
        assert_eq!(load(&db, id, "local").unwrap(), local);
        assert_eq!(load(&db, id, "received").unwrap(), received);
    }
    let tx = db.transaction().unwrap();
    save(&tx, id, "local", &None).unwrap();
    tx.commit().unwrap();
    assert_eq!(load(&db, id, "local").unwrap(), None);
    assert_eq!(load(&db, id, "received").unwrap(), received);
    assert_eq!(
        db.query_row("SELECT COUNT(*) FROM command_agent_results", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        0
    );
}
