#[test]
fn pending_revision_rejects_zero_sign_rewrite() {
    let mut db = database();
    let id = CommandId::new();
    insert_command(&db, id);
    let mut original = record(id);
    original.archive.pending = Some(ArchiveBatch {
        session_id: "ses".into(),
        revision: 1,
        captured_unix_ms: 1,
        final_scan_complete: false,
        messages: vec![json!({"id":"msg_zero","time":{"created":-0.0}})],
    });
    let tx = db.transaction().unwrap();
    save(&tx, &original).unwrap();
    tx.commit().unwrap();
    let mut changed = original.clone();
    changed.archive.pending.as_mut().unwrap().messages[0]["time"]["created"] = json!(0.0);
    let tx = db.transaction().unwrap();
    let error = save(&tx, &changed).unwrap_err().to_string();
    assert!(error.contains("pending archive revision"), "{error}");
    drop(tx);
    let loaded = load(&db, id).unwrap();
    assert_eq!(
        serde_json::to_vec(&loaded.pending).unwrap(),
        serde_json::to_vec(&original.archive.pending).unwrap()
    );
}

#[test]
fn negative_zero_survives_disk_reopen_in_every_numeric_variant() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("archive.sqlite");
    let id = CommandId::new();
    let mut original = record(id);
    let values = [-0.0_f64, 0.0, -1.5, 1.5];
    original.archive.pending = Some(ArchiveBatch {
        session_id: "ses".into(),
        revision: 1,
        captured_unix_ms: 1,
        final_scan_complete: false,
        messages: values
            .iter()
            .enumerate()
            .map(|(index, number)| {
                json!({
                    "id": format!("msg_{index}"),
                    "type": "assistant",
                    "time": {"created": number},
                    "cost": number,
                    "tokens": number,
                    "content": [{"type":"text","text":"retained","time":{"created":number}}]
                })
            })
            .collect(),
    });
    {
        let mut db = Connection::open(&path).unwrap();
        db.execute_batch(
            "PRAGMA foreign_keys=ON; CREATE TABLE commands(id TEXT PRIMARY KEY NOT NULL);",
        )
        .unwrap();
        db.execute_batch(DDL).unwrap();
        insert_command(&db, id);
        let tx = db.transaction().unwrap();
        save(&tx, &original).unwrap();
        tx.commit().unwrap();
    }
    let db = Connection::open(&path).unwrap();
    let loaded = load(&db, id).unwrap();
    let batch = loaded.pending.as_ref().unwrap();
    for (message, expected) in batch.messages.iter().zip(values) {
        for pointer in [
            "/time/created",
            "/cost",
            "/tokens",
            "/content/0/time/created",
        ] {
            let actual = message.pointer(pointer).unwrap().as_f64().unwrap();
            assert_eq!(actual.to_bits(), expected.to_bits(), "{pointer}");
            assert_eq!(
                actual.is_sign_negative(),
                expected.is_sign_negative(),
                "{pointer}"
            );
        }
    }
    assert_eq!(
        serde_json::to_string(&loaded.pending).unwrap(),
        serde_json::to_string(&original.archive.pending).unwrap(),
    );
}

#[test]
fn observed_provider_native_fields_survive_disk_reopen() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("observed-native.sqlite");
    let id = CommandId::new();
    let mut original = record(id);
    // Names/types are census-backed; all values are synthetic, never
    // production encrypted reasoning or other provider-private contents.
    original.archive.pending = Some(ArchiveBatch {
        session_id: "ses_fixture".into(),
        revision: 1,
        captured_unix_ms: 1,
        final_scan_complete: false,
        messages: vec![
            json!({"id":"msg_fixture_native","type":"assistant",
                "native":{"responseId":"resp_fixture","serviceTier":"default"},
                "content":[{"type":"text","text":"fixture",
                    "native":{"itemId":"item_fixture","phase":"final_answer"}},
                    {"type":"reasoning","text":"","native":{"itemId":"reasoning_fixture",
                        "reasoningEncryptedContent":"synthetic-only\u{0}界\n"}}]}),
            json!({"id":"msg_fixture_shapes","native":{"itemId":"","responseId":null,
                "serviceTier":"","phase":null,"reasoningEncryptedContent":""},
                "content":[{"type":"text","text":"","native":{}},
                    {"type":"text","text":"","native":null},{"type":"text","text":""}]}),
            publication_message(id),
            {
                let mut fixture: serde_json::Value = serde_json::from_str(include_str!(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/../factory-core/tests/fixtures/native_archive_census.json"
                )))
                .unwrap();
                // Runner publication notices have their own strict envelope;
                // this combined codec fixture exercises native metadata here.
                fixture.as_object_mut().unwrap().remove("publication");
                fixture
            },
        ],
    });
    {
        let mut db = Connection::open(&path).unwrap();
        db.execute_batch(
            "PRAGMA foreign_keys=ON; CREATE TABLE commands(id TEXT PRIMARY KEY NOT NULL);",
        )
        .unwrap();
        db.execute_batch(DDL).unwrap();
        insert_command(&db, id);
        let tx = db.transaction().unwrap();
        save(&tx, &original).unwrap();
        tx.commit().unwrap();
    }
    let db = Connection::open(&path).unwrap();
    let loaded = load(&db, id).unwrap();
    assert_eq!(
        serde_json::to_string(&loaded.pending).unwrap(),
        serde_json::to_string(&original.archive.pending).unwrap()
    );
    let messages = &loaded.pending.as_ref().unwrap().messages;
    assert!(messages[1]["native"]["responseId"].is_null());
    assert_eq!(messages[1]["native"]["itemId"], "");
    assert!(messages[1]["content"][2].get("native").is_none());
}

#[test]
fn ordered_u64_columns_reject_non_fixed_width_values() {
    let db = database();
    let id = CommandId::new();
    insert_command(&db, id);
    let error = db.execute(
        "INSERT INTO archive_cursors(command_id,native_archived,supplement_scan_complete,
            supplement_after,retry_after_ms,backfill_failures,backfill_error,revision,
            \"next\",final_scan,native_final_page_queued,finished)
         VALUES(?1,0,0,'0','1',0,'','0',NULL,0,0,0)",
        [id.to_string()],
    );
    assert!(error.is_err(), "retry time must stay fixed width");
}
