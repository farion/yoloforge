use super::*;
use crate::journal::Journal;

const SERVER: &str = "http://question-receipts.invalid";

fn prepared() -> (Journal, RunnerId, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let (_, runner, journal) = Journal::test_db(&dir, SERVER);
    let exists: bool = journal
        .db
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE name='question_payloads')",
            [],
            |row| row.get(0),
        )
        .unwrap();
    if !exists {
        journal.db.execute_batch(DDL).unwrap();
    }
    (journal, runner, dir)
}

fn reopen(journal: Journal) -> Connection {
    let path = journal.path.clone();
    drop(journal);
    Connection::open(path).unwrap()
}

fn record(journal: &Journal, runner: RunnerId) -> Record {
    journal
        .receive(crate::dispatch_tests::agent_command(
            runner,
            CommandState::Pending,
        ))
        .unwrap()
}

fn store(journal: &Journal, record: &Record) -> Result<()> {
    let tx = journal.db.unchecked_transaction()?;
    save(&tx, record)?;
    tx.commit()?;
    Ok(())
}

fn restore(
    journal: &Journal,
    record: &Record,
) -> Result<(
    Option<Vec<ExternalQuestion>>,
    BTreeMap<RequestId, crate::questions::Receipt>,
)> {
    load(&journal.db, record.command.id)
}

fn native_payload(external: &str, session: &str) -> serde_json::Value {
    serde_json::json!({
        "id":external,"sessionID":session,"title":"原始\u{0}","description":"",
        "fields":[
            {"key":"t\u{0}","type":"string","title":"","description":"desc","required":false,
             "hidden":false,"when":[{"key":"b","op":"eq","value":false},
                {"key":"b","op":"neq","value":"x\u{0}"}],
             "format":"email","minLength":0,"maxLength":u64::MAX,"pattern":"a.*",
             "placeholder":"enter","default":"x\u{0}",
             "options":[{"value":"a\u{0}","label":"","description":""},{"value":"a\u{0}"}],
             "custom":true},
            {"key":"n","type":"integer","minimum":i64::MIN,"maximum":u64::MAX,
             "default":u64::MAX},
            {"key":"f","type":"number","minimum":"-Infinity","maximum":"Infinity",
             "default":-0.125},
            {"key":"b","type":"boolean","default":false},
            {"key":"m","type":"multiselect","default":["b","a","b","\u{0}"],
             "options":[],"when":[],"minItems":0,"maxItems":u64::MAX},
            {"key":"e","type":"external","url":"https://example.invalid"},
            {"key":"nan","type":"number","minimum":"NaN","maximum":0.1}
        ],
        "questions":[{"header":"旧\u{0}","question":"","multiple":false,"custom":true,
            "options":[{"label":"A","description":""},{"label":"A"}]},{"options":[]}],
        "state":{"status":"answered","answer":{"text":"\u{0}","max":u64::MAX,
            "negative":i64::MIN,"boolean":false,"choices":["b","a","b"],"empty":[],
            "key\u{0}":"value"}},
        "metadata":{"factory_handoff":{},
            "direct_intent":{"title":"a","prompt":"b","enqueue":false}},
        "action":"execute","resources":["b","\u{0}","b"],"save":[],
        "source":{"type":"tool","id":"call","messageID":"msg"},"message":"\u{0}",
        "ticket_id":"ticket","source_command_id":"command","stage":"review"
    })
}

fn permission_payload(external: &str, session: &str) -> serde_json::Value {
    serde_json::json!({"id":external,"sessionID":session,"action":"read",
        "resources":["b","\u{0}","b"],"save":["src/*"],"message":"\u{0}",
        "metadata":{},"state":{"status":"pending"}})
}

fn receipt(
    record: &Record,
    request: RequestId,
    external: &str,
    session: &str,
) -> crate::questions::Receipt {
    serde_json::from_value(serde_json::json!({
        "question": {
            "orchestration_note":"note\u{0}",
            "id": QuestionId::new(),
            "command_id": record.command.id,
            "session_id": session,
            "revision": u64::MAX,
            "external": {"external_id":external,"kind":"form",
                "payload": native_payload(external, session)},
            "state":"answer_queued",
            "answer":{"text":"\u{0}","max":u64::MAX,"min":i64::MIN,"real":-0.125,
                "flag":false,"choices":["b","a","b"],"empty":[],"key\u{0}":true},
            "answer_request": request
        },
        "delivery_request": RequestId::new(),
        "state":"unknown",
        "reported":true,
        "answered_at_ms": u64::MAX,
        "reply_started_at_ms": 0,
        "continuation_prompt":"prompt\u{0}"
    }))
    .unwrap()
}

#[test]
fn snapshot_roundtrip_preserves_order_nul_u64_and_empty_versus_missing() {
    let (journal, runner, _dir) = prepared();
    let mut record = record(&journal, runner);
    let (snapshot, replies) = restore(&journal, &record).unwrap();
    assert!(snapshot.is_none());
    assert!(replies.is_empty());
    let session = record.command.session_id();
    let form = ExternalQuestion {
        external_id: "form_ext".into(),
        kind: QuestionKind::Form,
        payload: native_payload("form_ext", &session),
    };
    let permission = ExternalQuestion {
        external_id: "perm_ext".into(),
        kind: QuestionKind::Permission,
        payload: permission_payload("perm_ext", &session),
    };
    // Every optional attribute is absent; an empty present collection is
    // stored by its own marker, never inferred from zero rows.
    let minimal = ExternalQuestion {
        external_id: "minimal".into(),
        kind: QuestionKind::Form,
        payload: serde_json::json!({"title":""}),
    };
    record.question_snapshot = Some(vec![form.clone(), permission.clone(), minimal.clone()]);
    store(&journal, &record).unwrap();
    assert_eq!(
        restore(&journal, &record).unwrap().0,
        Some(vec![form, permission, minimal])
    );
    let columns = journal
        .db
        .prepare("SELECT name FROM pragma_table_info('question_payloads')")
        .unwrap()
        .query_map([], |row| row.get::<_, String>(0))
        .unwrap()
        .collect::<rusqlite::Result<Vec<_>>>()
        .unwrap();
    assert!(columns.iter().any(|name| name == "native_id_present"));
    assert!(columns.iter().any(|name| name == "native_session_present"));
    assert!(!columns
        .iter()
        .any(|name| name == "native_id" || name == "native_session"));
    let empty = ExternalQuestion {
        external_id: "empty".into(),
        kind: QuestionKind::Form,
        payload: serde_json::json!({"fields":[],"questions":[],"resources":[],
            "save":[],"metadata":{}}),
    };
    record.question_snapshot = Some(vec![empty.clone()]);
    store(&journal, &record).unwrap();
    assert_eq!(restore(&journal, &record).unwrap().0, Some(vec![empty]));
    record.question_snapshot = Some(Vec::new());
    store(&journal, &record).unwrap();
    assert_eq!(restore(&journal, &record).unwrap().0, Some(Vec::new()));
    record.question_snapshot = None;
    assert!(
        store(&journal, &record).is_err(),
        "A committed snapshot cannot disappear"
    );
}

#[test]
fn reply_roundtrip_preserves_answer_boundaries_and_detects_damaged_rows() {
    let (journal, runner, _dir) = prepared();
    let mut record = record(&journal, runner);
    let session = record.command.session_id();
    let request = RequestId::new();
    let first = receipt(&record, request, "form_ext", &session);
    let second: crate::questions::Receipt = serde_json::from_value(serde_json::json!({
        "question": {
            "id": QuestionId::new(),
            "command_id": record.command.id,
            "session_id": session,
            "external": {"external_id":"perm_ext","kind":"permission",
                "payload": permission_payload("perm_ext", &session)},
            "state":"pending","answer":{},"answer_request":null
        },
        "delivery_request": RequestId::new(),
        "state": null,
        "reported": false
    }))
    .unwrap();
    let other = RequestId::new();
    record.replies.insert(request, first.clone());
    record.replies.insert(other, second.clone());
    store(&journal, &record).unwrap();
    let (snapshot, replies) = restore(&journal, &record).unwrap();
    assert!(snapshot.is_none());
    assert_eq!(replies.len(), 2);
    assert_eq!(
        serde_json::to_value(&replies[&request]).unwrap(),
        serde_json::to_value(&first).unwrap()
    );
    assert_eq!(
        serde_json::to_value(&replies[&other]).unwrap(),
        serde_json::to_value(&second).unwrap()
    );
    assert_malformed_answer_relations_rejected(&journal, &record);
}

fn assert_malformed_answer_relations_rejected(journal: &Journal, record: &Record) {
    for (source, values) in [
        ("Native", "question_native_answers"),
        ("Reply", "question_reply_answer_values"),
    ] {
        let origin = source.to_ascii_lowercase();
        let selections = format!("question_{origin}_answer_selections");
        for (mutation, expected) in [
            (
                format!("UPDATE {selections} SET selection_position=9 WHERE selection_position=0"),
                format!("{source} answer selection positions have a gap"),
            ),
            (
                format!("UPDATE {selections} SET field_key='text'"),
                "Scalar question value carries selection rows".into(),
            ),
            (
                format!("UPDATE {selections} SET field_key='missing'"),
                format!("{source} answer selections reference a missing field"),
            ),
            (
                format!("INSERT INTO {values} SELECT * FROM {values} WHERE field_key='text'"),
                format!("Duplicate {origin} answer field"),
            ),
        ] {
            // Shadow the relations without constraints to exercise the reader's
            // diagnostics for damage the current schema prevents.
            let tx = journal.db.unchecked_transaction().unwrap();
            tx.execute_batch(&format!(
                "CREATE TEMP TABLE {values} AS SELECT * FROM main.{values};
                 CREATE TEMP TABLE {selections} AS SELECT * FROM main.{selections};
                 {mutation}"
            ))
            .unwrap();
            let error = restore(journal, record).unwrap_err();
            assert_eq!(
                error.to_string(),
                format!("{expected}; restore the original journal")
            );
            tx.rollback().unwrap();
        }
    }
}

#[test]
fn unsupported_payload_attribute_names_command_and_question_and_rolls_back() {
    let (journal, runner, _dir) = prepared();
    let mut record = record(&journal, runner);
    let session = record.command.session_id();
    let mut payload = native_payload("form_ext", &session);
    payload["future_native"] = serde_json::json!({"retain": true});
    record.question_snapshot = Some(vec![ExternalQuestion {
        external_id: "form_ext".into(),
        kind: QuestionKind::Form,
        payload,
    }]);
    let error = store(&journal, &record).unwrap_err().to_string();
    assert!(error.contains(&record.command.id.to_string()), "{error}");
    assert!(
        error.contains("form_ext") && error.contains("future_native"),
        "{error}"
    );
    assert_eq!(restore(&journal, &record).unwrap().0, None);
}

#[test]
fn native_id_and_session_conflicts_are_rejected_instead_of_copied() {
    let (journal, runner, _dir) = prepared();
    let mut record = record(&journal, runner);
    let session = record.command.session_id();
    for (field, value) in [("id", "foreign-id"), ("sessionID", "ses_foreign")] {
        let mut payload = native_payload("form_ext", &session);
        payload[field] = serde_json::json!(value);
        record.question_snapshot = Some(vec![ExternalQuestion {
            external_id: "form_ext".into(),
            kind: QuestionKind::Form,
            payload,
        }]);
        let error = store(&journal, &record).unwrap_err().to_string();
        assert!(error.contains("conflicts"), "{error}");
        assert!(error.contains(value), "{error}");
        assert_eq!(restore(&journal, &record).unwrap().0, None);
    }
}

#[test]
fn stale_saves_cannot_remove_or_rewrite_committed_snapshot_and_replies() {
    let (journal, runner, _dir) = prepared();
    let mut record = record(&journal, runner);
    let session = record.command.session_id();
    let request = RequestId::new();
    record.question_snapshot = Some(vec![ExternalQuestion {
        external_id: "form_ext".into(),
        kind: QuestionKind::Form,
        payload: native_payload("form_ext", &session),
    }]);
    record
        .replies
        .insert(request, receipt(&record, request, "form_ext", &session));
    store(&journal, &record).unwrap();

    let mut removed_snapshot = record.clone();
    removed_snapshot.question_snapshot = None;
    assert!(store(&journal, &removed_snapshot).is_err());

    let mut removed_reply = record.clone();
    removed_reply.replies.clear();
    assert!(store(&journal, &removed_reply).is_err());

    let mut changed = record.clone();
    let mut value = serde_json::to_value(&changed.replies[&request]).unwrap();
    value["question"]["external"]["kind"] = serde_json::json!("permission");
    changed
        .replies
        .insert(request, serde_json::from_value(value).unwrap());
    assert!(store(&journal, &changed).is_err());

    assert_eq!(
        restore(&journal, &record).unwrap().0,
        record.question_snapshot
    );
}

#[test]
fn child_write_failure_rolls_back_the_whole_command() {
    let (journal, runner, _dir) = prepared();
    let mut record = record(&journal, runner);
    let session = record.command.session_id();
    record.question_snapshot = Some(vec![ExternalQuestion {
        external_id: "perm_ext".into(),
        kind: QuestionKind::Permission,
        payload: permission_payload("perm_ext", &session),
    }]);
    store(&journal, &record).unwrap();
    let original = restore(&journal, &record).unwrap().0;
    journal
        .db
        .execute_batch(
            "CREATE TEMP TRIGGER fail_option BEFORE INSERT ON question_form_options
             BEGIN SELECT RAISE(ABORT,'injected option failure'); END",
        )
        .unwrap();
    let mut changed = record.clone();
    changed.question_snapshot = Some(vec![ExternalQuestion {
        external_id: "form_ext".into(),
        kind: QuestionKind::Form,
        payload: native_payload("form_ext", &session),
    }]);
    assert!(store(&journal, &changed).is_err());
    journal
        .db
        .execute_batch("DROP TRIGGER fail_option")
        .unwrap();
    assert_eq!(restore(&journal, &record).unwrap().0, original);
}

#[test]
fn unsupported_answer_shape_names_command_and_question_and_rolls_back() {
    let (journal, runner, _dir) = prepared();
    let mut record = record(&journal, runner);
    let session = record.command.session_id();
    let request = RequestId::new();
    let mut value = serde_json::to_value(receipt(&record, request, "form_ext", &session)).unwrap();
    value["question"]["answer"] = serde_json::json!({"nested":{"not":"a field value"}});
    record
        .replies
        .insert(request, serde_json::from_value(value).unwrap());
    let error = format!("{:#}", store(&journal, &record).unwrap_err());
    assert!(error.contains(&record.command.id.to_string()), "{error}");
    assert!(error.contains(&request.to_string()), "{error}");
    assert!(error.contains("Unsupported answer shape"), "{error}");
    assert!(restore(&journal, &record).unwrap().1.is_empty());
}

thread_local! {
    static TRACED_STATEMENTS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[test]
fn metadata_disk_reopen_preserves_presence_nul_and_immutable_receipts() {
    let (journal, runner, _dir) = prepared();
    let mut record = record(&journal, runner);
    let session = record.command.session_id();
    record.question_snapshot = Some(Vec::new());
    for payload in [
        serde_json::json!({}),
        serde_json::json!({"metadata":{}}),
        serde_json::json!({"metadata":{"kind":""}}),
        serde_json::json!({"metadata":{"tool":{"id":"","messageID":""}}}),
        serde_json::json!({"metadata":{"kind":"native\0kind","tool":{"id":"call\0id","messageID":"msg\0id"}}}),
    ] {
        let request = RequestId::new();
        let external = request.to_string();
        record
            .question_snapshot
            .as_mut()
            .unwrap()
            .push(ExternalQuestion {
                external_id: external.clone(),
                kind: QuestionKind::Form,
                payload: payload.clone(),
            });
        let mut reply =
            serde_json::to_value(receipt(&record, request, &external, &session)).unwrap();
        reply["question"]["external"]["payload"] = payload;
        record
            .replies
            .insert(request, serde_json::from_value(reply).unwrap());
    }
    store(&journal, &record).unwrap();
    for (request, original) in &record.replies {
        for metadata in [
            serde_json::json!({"kind":"changed"}),
            serde_json::json!({"tool":{"id":"changed","messageID":"changed"}}),
        ] {
            let mut changed = record.clone();
            let mut reply = serde_json::to_value(original).unwrap();
            reply["question"]["external"]["payload"]["metadata"] = metadata;
            changed
                .replies
                .insert(*request, serde_json::from_value(reply).unwrap());
            assert!(store(&journal, &changed)
                .unwrap_err()
                .to_string()
                .contains("restore the original receipt"));
        }
    }
    let db = reopen(journal);
    let (snapshot, replies) = load(&db, record.command.id).unwrap();
    assert_eq!(
        exact(&snapshot).unwrap(),
        exact(&record.question_snapshot).unwrap()
    );
    assert_eq!(exact(&replies).unwrap(), exact(&record.replies).unwrap());
    for assignment in [
        "metadata_tool_present=0",
        "metadata_tool_present=1,metadata_tool_id=NULL",
        "metadata_tool_present=1,metadata_tool_message_id=NULL",
        "metadata_tool_present=NULL,metadata_tool_id='orphan'",
        "metadata_present=NULL,metadata_kind='orphan'",
        "metadata_present=NULL,metadata_tool_present=1,metadata_tool_id='',metadata_tool_message_id=''",
    ] {
        assert!(db.execute(&format!("UPDATE question_payloads SET {assignment}"), []).is_err(), "{assignment}");
    }
}

#[test]
fn signed_zero_survives_disk_reopen_in_every_numeric_slot() {
    let (journal, runner, _dir) = prepared();
    let mut record = record(&journal, runner);
    let session = record.command.session_id();
    let request = RequestId::new();
    let payload = serde_json::json!({
        "fields": [
            {"key":"negative","type":"number","default":-0.0,"minimum":-0.0,"maximum":-0.0,
             "when":[{"key":"x","op":"eq","value":-0.0}]},
            {"key":"positive","type":"number","default":0.0,"minimum":0.0,"maximum":0.0,
             "when":[{"key":"x","op":"eq","value":0.0}]}
        ],
        "state":{"status":"answered","answer":{"negative":-0.0,"positive":0.0}}
    });
    record.question_snapshot = Some(vec![ExternalQuestion {
        external_id: "zeros".into(),
        kind: QuestionKind::Form,
        payload: payload.clone(),
    }]);
    let mut reply = serde_json::to_value(receipt(&record, request, "zeros", &session)).unwrap();
    reply["question"]["external"]["payload"] = payload;
    reply["question"]["answer"] = serde_json::json!({"negative":-0.0,"positive":0.0});
    record
        .replies
        .insert(request, serde_json::from_value(reply).unwrap());
    store(&journal, &record).unwrap();
    for path in [
        "/question/external/payload/fields/0/default",
        "/question/external/payload/fields/0/minimum",
        "/question/external/payload/fields/0/maximum",
        "/question/external/payload/fields/0/when/0/value",
        "/question/external/payload/state/answer/negative",
        "/question/answer/negative",
    ] {
        let mut changed = record.clone();
        let mut reply = serde_json::to_value(&changed.replies[&request]).unwrap();
        *reply.pointer_mut(path).unwrap() = serde_json::json!(0.0);
        changed
            .replies
            .insert(request, serde_json::from_value(reply).unwrap());
        let error = store(&journal, &changed).unwrap_err();
        assert!(
            error.to_string().contains("restore the original receipt"),
            "{path}: {error:#}"
        );
    }
    let db = reopen(journal);
    let (snapshot, replies) = load(&db, record.command.id).unwrap();
    let actual = serde_json::json!({"snapshot":snapshot,"replies":replies});
    let expected =
        serde_json::json!({"snapshot":record.question_snapshot,"replies":record.replies});
    assert_eq!(actual.to_string(), expected.to_string());
    fn check(actual: &serde_json::Value, expected: &serde_json::Value, counts: &mut [usize; 2]) {
        match expected {
            serde_json::Value::Number(n) => {
                let expected = n.as_f64().unwrap();
                if expected == 0.0 {
                    let actual = actual.as_f64().unwrap();
                    assert_eq!(actual.to_bits(), expected.to_bits());
                    assert_eq!(actual.is_sign_negative(), expected.is_sign_negative());
                    counts[usize::from(expected.is_sign_negative())] += 1;
                }
            }
            serde_json::Value::Object(fields) => {
                for (key, value) in fields {
                    check(&actual[key], value, counts);
                }
            }
            serde_json::Value::Array(items) => {
                for (index, value) in items.iter().enumerate() {
                    check(&actual[index], value, counts);
                }
            }
            _ => {}
        }
    }
    let mut counts = [0; 2];
    check(&actual, &expected, &mut counts);
    assert!(counts[0] >= 11 && counts[1] >= 11, "{counts:?}");
    for (table, prefix) in [
        ("question_form_fields", "default_value"),
        ("question_form_fields", "minimum"),
        ("question_form_fields", "maximum"),
        ("question_form_conditions", "expected_value"),
        ("question_native_answers", "answer_value"),
        ("question_reply_answer_values", "answer_value"),
    ] {
        for assignment in [
            format!("{prefix}_negative_zero=2"),
            format!("{prefix}_negative_zero=1,{prefix}_real=1.0"),
            format!("{prefix}_negative_zero=1,{prefix}_real=NULL"),
            format!("{prefix}_negative_zero=1,{prefix}_kind='signed',{prefix}_real=NULL,{prefix}_signed=0"),
        ] {
            assert!(db.execute(&format!("UPDATE {table} SET {assignment}"), []).is_err(),
                "{table}: {assignment}");
        }
    }
}

fn traced(_event: rusqlite::trace::TraceEvent<'_>) {
    TRACED_STATEMENTS.with(|count| count.set(count.get() + 1));
}

fn measured(journal: &mut Journal, record: &Record) -> usize {
    TRACED_STATEMENTS.with(|count| count.set(0));
    journal.db.trace_v2(
        rusqlite::trace::TraceEventCodes::SQLITE_TRACE_STMT,
        Some(traced),
    );
    let (snapshot, replies) = load(&journal.db, record.command.id).unwrap();
    journal
        .db
        .trace_v2(rusqlite::trace::TraceEventCodes::empty(), None);
    assert_eq!(snapshot, record.question_snapshot);
    assert_eq!(
        serde_json::to_value(replies).unwrap(),
        serde_json::to_value(&record.replies).unwrap()
    );
    TRACED_STATEMENTS.with(|count| count.get())
}

#[test]
fn sqlite_trace_proves_query_count_is_fixed_per_command_not_per_question_or_receipt() {
    let (mut journal, runner, _dir) = prepared();
    let mut record = record(&journal, runner);
    let session = record.command.session_id();
    let request = RequestId::new();
    record.question_snapshot = Some(vec![ExternalQuestion {
        external_id: "form_ext".into(),
        kind: QuestionKind::Form,
        payload: native_payload("form_ext", &session),
    }]);
    record
        .replies
        .insert(request, receipt(&record, request, "form_ext", &session));
    store(&journal, &record).unwrap();
    let one = measured(&mut journal, &record);
    for position in 0..9 {
        let external = format!("form_{position}");
        record
            .question_snapshot
            .as_mut()
            .unwrap()
            .push(ExternalQuestion {
                external_id: external.clone(),
                kind: QuestionKind::Form,
                payload: native_payload(&external, &session),
            });
        let request = RequestId::new();
        record
            .replies
            .insert(request, receipt(&record, request, &external, &session));
    }
    store(&journal, &record).unwrap();
    let many = measured(&mut journal, &record);
    assert_eq!(
        one, many,
        "query count must not grow with questions or receipts"
    );
    assert_eq!(many, 16, "one SQLite statement per typed relation");
}
