use super::*;

#[test]
pub(super) fn compaction_is_durable_revision_fenced_and_blocks_terminal_command_until_resolved() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("db");
    let store = Store::open_test(&path).unwrap();
    let c = command(&store);
    store
        .observe_agent(
            c.runner_id,
            c.id,
            ObserveAgent {
                ownership_epoch: 1,
                progress: AgentProgress {
                    session_id: agent_session_id(c.id),
                    message_id: agent_message_id(c.id),
                    phase: AgentPhase::Running,
                    summary: "running".into(),
                },
            },
        )
        .unwrap();
    let request = RequestCompaction {
        request_id: RequestId::new(),
        expected_stream_revision: store.snapshot().unwrap().streams[0].revision,
        reason: "Context contains obsolete tool output".into(),
    };
    let compact = store.request_compaction(c.id, request.clone()).unwrap();
    assert_eq!(
        store.request_compaction(c.id, request.clone()).unwrap(),
        compact
    );
    let mut changed = request.clone();
    changed.reason = "different".into();
    assert!(matches!(
        store.request_compaction(c.id, changed),
        Err(StoreError::RequestConflict)
    ));
    let second = RequestCompaction {
        request_id: RequestId::new(),
        expected_stream_revision: store.snapshot().unwrap().streams[0].revision,
        ..request.clone()
    };
    assert!(matches!(
        store.request_compaction(c.id, second),
        Err(StoreError::WorkConflict)
    ));
    let result = CommandResult {
        request_id: RequestId::new(),
        ownership_epoch: 1,
        result: CommandOutput::Agent {
            agent: AgentProgress {
                session_id: agent_session_id(c.id),
                message_id: agent_message_id(c.id),
                phase: AgentPhase::Succeeded,
                summary: "done".into(),
            },
        },
    };
    assert!(matches!(
        store.complete(c.runner_id, c.id, result.clone()),
        Err(StoreError::WorkConflict)
    ));
    let report = ReportCompaction {
        request_id: compact.request_id,
        ownership_epoch: 1,
        state: CompactionState::Admitted,
        summary: "admitted".into(),
    };
    assert!(store
        .report_compaction(RunnerId::new(), c.id, report.clone())
        .is_err());
    store
        .report_compaction(c.runner_id, c.id, report.clone())
        .unwrap();
    drop(store);
    let store = Store::open_test(&path).unwrap();
    let admitted = store
        .runner_compaction(c.runner_id, c.id, 1)
        .unwrap()
        .unwrap();
    assert_eq!(admitted.state, CompactionState::Admitted);
    assert_eq!(
        admitted.message_id,
        compaction_message_id(compact.request_id)
    );
    assert!(store
        .report_compaction(
            c.runner_id,
            c.id,
            ReportCompaction {
                state: CompactionState::Rejected,
                ..report.clone()
            }
        )
        .is_err());
    let complete = ReportCompaction {
        state: CompactionState::Succeeded,
        summary: "completed message observed".into(),
        ..report
    };
    let done = store
        .report_compaction(c.runner_id, c.id, complete.clone())
        .unwrap();
    assert_eq!(
        store
            .report_compaction(c.runner_id, c.id, complete)
            .unwrap(),
        done
    );
    assert_eq!(
        store.complete(c.runner_id, c.id, result).unwrap().state,
        CommandState::Succeeded
    );
    assert!(store
        .request_compaction(
            c.id,
            RequestCompaction {
                request_id: RequestId::new(),
                expected_stream_revision: store.snapshot().unwrap().streams[0].revision,
                ..request
            }
        )
        .is_err());
}

#[test]
pub(super) fn archive_preserves_untruncated_versions_reverts_and_fenced_final_scan_after_restart() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("db");
    let store = Store::open_test(&path).unwrap();
    let c = command(&store);
    let text = "🛠".repeat(5000);
    let mut body = ReportArchive {
        ownership_epoch: 1,
        batch: ArchiveBatch {
            session_id: agent_session_id(c.id),
            revision: 1,
            captured_unix_ms: 100,
            final_scan_complete: false,
            messages: vec![json!({"id":"msg_long","type":"user","text":text})],
        },
    };
    let first = store
        .report_archive(c.runner_id, c.id, body.clone())
        .unwrap();
    assert_eq!(
        store
            .report_archive(c.runner_id, c.id, body.clone())
            .unwrap(),
        first
    );
    assert!(matches!(
        store.report_archive(RunnerId::new(), c.id, body.clone()),
        Err(StoreError::WorkConflict)
    ));
    let mut wrong = body.clone();
    wrong.ownership_epoch = 2;
    assert!(store.report_archive(c.runner_id, c.id, wrong).is_err());
    let page = store.archive(c.id, 0, None).unwrap();
    assert_eq!(page.entries[0].message["text"], text);
    let seq = page.next_after;
    body.batch.revision = 2;
    body.batch.messages[0]["text"] = json!("updated");
    store
        .report_archive(c.runner_id, c.id, body.clone())
        .unwrap();
    assert!(store
        .archive(c.id, seq, Some(1))
        .unwrap()
        .entries
        .is_empty());
    body.batch.revision = 3;
    body.batch.messages[0]["text"] = json!(text);
    store
        .report_archive(c.runner_id, c.id, body.clone())
        .unwrap();
    body.batch.revision = 4;
    body.batch.final_scan_complete = true;
    let final_status = store
        .report_archive(c.runner_id, c.id, body.clone())
        .unwrap();
    drop(store);
    let store = Store::open_test(&path).unwrap();
    assert_eq!(
        store
            .report_archive(c.runner_id, c.id, body.clone())
            .unwrap(),
        final_status
    );
    let mut after = 0;
    let mut messages = Vec::new();
    loop {
        let page = store.archive(c.id, after, None).unwrap();
        assert!(page.status.unwrap().final_scan_complete);
        if page.entries.is_empty() {
            break;
        }
        after = page.next_after;
        messages.extend(page.entries);
    }
    assert_eq!(messages.len(), 3);
    assert_eq!(messages.last().unwrap().message["text"], text);
    body.batch.revision = 5;
    assert!(store.report_archive(c.runner_id, c.id, body).is_err());
}

#[test]
pub(super) fn large_archive_blob_is_hidden_until_verified_and_replays_chunks_after_restart() {
    use sha2::{Digest, Sha256};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("db");
    let store = Store::open_test(&path).unwrap();
    let c = command(&store);
    let bytes = vec![0x5a; 5 * 1024 * 1024 + 17];
    let file = ArchiveBlob {
        sha256: format!("{:x}", Sha256::digest(&bytes)),
        bytes: bytes.len() as u64,
        uri: "file:///work/large.bin".into(),
        name: "../../large.bin".into(),
        mime: "application/octet-stream".into(),
        message_id: "msg_large".into(),
        source_revision: 1,
        captured_unix_ms: 100,
    };
    let first = ReportArchiveBlob {
        ownership_epoch: 1,
        chunk: ArchiveBlobChunk::new(file.clone(), 0, &bytes[..ARCHIVE_CHUNK_LIMIT]),
    };
    assert!(
        store
            .report_archive_blob(c.runner_id, c.id, first.clone())
            .is_err(),
        "unreferenced bytes must not be admitted"
    );
    store
        .report_archive(
            c.runner_id,
            c.id,
            ReportArchive {
                ownership_epoch: 1,
                batch: ArchiveBatch {
                    session_id: c.session_id(),
                    revision: 1,
                    captured_unix_ms: 1,
                    final_scan_complete: true,
                    messages: vec![
                        json!({"id":"msg_large","content":[{"uri":file.uri,"mime":file.mime}]}),
                    ],
                },
            },
        )
        .unwrap();
    assert!(
        !store
            .report_archive_blob(c.runner_id, c.id, first.clone())
            .unwrap()
            .complete
    );
    assert!(store.archive_blobs(c.id, None).unwrap().files.is_empty());
    assert!(store.archive_blob_chunk(c.id, &file.sha256, 0).is_err());
    let mut altered = first.clone();
    altered.chunk.data = "AAAA".into();
    assert!(store
        .report_archive_blob(c.runner_id, c.id, altered)
        .is_err());
    let mut foreign = first.clone();
    foreign.ownership_epoch = 2;
    assert!(store
        .report_archive_blob(c.runner_id, c.id, foreign)
        .is_err());
    assert!(store
        .report_archive_blob(RunnerId::new(), c.id, first.clone())
        .is_err());
    drop(store);
    let store = Store::open_test(&path).unwrap();
    assert_eq!(
        store
            .report_archive_blob(c.runner_id, c.id, first.clone())
            .unwrap()
            .next_offset,
        ARCHIVE_CHUNK_LIMIT as u64
    );
    for offset in (ARCHIVE_CHUNK_LIMIT..bytes.len()).step_by(ARCHIVE_CHUNK_LIMIT) {
        let end = (offset + ARCHIVE_CHUNK_LIMIT).min(bytes.len());
        let mut report = ReportArchiveBlob {
            ownership_epoch: 1,
            chunk: ArchiveBlobChunk::new(file.clone(), offset as u64, &bytes[offset..end]),
        };
        if end == bytes.len() {
            let valid = report.clone();
            report.chunk =
                ArchiveBlobChunk::new(file.clone(), offset as u64, &vec![0; end - offset]);
            assert!(store
                .report_archive_blob(c.runner_id, c.id, report)
                .is_err());
            assert!(store.archive_blobs(c.id, None).unwrap().files.is_empty());
            report = valid;
        }
        assert_eq!(
            store
                .report_archive_blob(c.runner_id, c.id, report)
                .unwrap()
                .complete,
            end == bytes.len()
        );
    }
    assert_eq!(
        store.archive_blobs(c.id, Some(1)).unwrap().files,
        vec![file.clone()]
    );
    assert!(store.archive_blobs(c.id, Some(0)).unwrap().files.is_empty());
    let mut downloaded = Vec::new();
    while downloaded.len() < bytes.len() {
        let chunk = store
            .archive_blob_chunk(c.id, &file.sha256, downloaded.len() as u64)
            .unwrap();
        assert_eq!(chunk.file, file);
        downloaded.extend(chunk.bytes().unwrap());
    }
    assert_eq!(downloaded, bytes);
    assert!(
        store
            .report_archive_blob(c.runner_id, c.id, first)
            .unwrap()
            .complete
    );
    assert_eq!(
        store
            .events(0, 200)
            .unwrap()
            .events
            .iter()
            .filter(|e| e.kind == "archive.file")
            .count(),
        1
    );
}

#[test]
pub(super) fn archive_rejects_partial_invalid_batches_and_revision_gaps_atomically() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open_test(&dir.path().join("db")).unwrap();
    let c = command(&store);
    let mut body = ReportArchive {
        ownership_epoch: 1,
        batch: ArchiveBatch {
            session_id: agent_session_id(c.id),
            revision: 1,
            captured_unix_ms: 1,
            final_scan_complete: false,
            messages: vec![
                json!({"id":"valid","text":"keep"}),
                json!({"id":"foreign","sessionID":"wrong"}),
            ],
        },
    };
    assert!(store
        .report_archive(c.runner_id, c.id, body.clone())
        .is_err());
    assert!(store.archive(c.id, 0, None).unwrap().entries.is_empty());
    body.batch.messages.pop();
    body.batch.revision = 2;
    assert!(store
        .report_archive(c.runner_id, c.id, body.clone())
        .is_err());
    body.batch.revision = 1;
    store
        .report_archive(c.runner_id, c.id, body.clone())
        .unwrap();
    body.batch.messages[0]["text"] = json!("changed same revision");
    assert!(store.report_archive(c.runner_id, c.id, body).is_err());
    assert_eq!(
        store.archive(c.id, 0, None).unwrap().entries[0].message["text"],
        "keep"
    );
}
