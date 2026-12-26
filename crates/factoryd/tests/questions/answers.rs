use super::*;

#[test]
pub(super) fn first_answer_wins_without_revision_check_and_replay_survives_restart() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("db");
    let a = Store::open_test(&path).unwrap();
    let b = Store::open_test(&path).unwrap();
    let (runner, cmd) = setup(&a);
    let question = sync(&a, runner, cmd.id, vec![external(cmd.id)])[0].clone();
    let input = AnswerQuestion {
        request_id: RequestId::new(),
        legacy_revision: Some(Revision(0)),
        answer: json!({"choice":"A"}),
    };
    let retry = input.clone();
    let gate = Arc::new(Barrier::new(2));
    let other_gate = gate.clone();
    let cloned = a.clone();
    let task = std::thread::spawn(move || {
        other_gate.wait();
        cloned.answer_question(question.id, input)
    });
    gate.wait();
    let second = b.answer_question(
        question.id,
        AnswerQuestion {
            request_id: RequestId::new(),
            legacy_revision: Some(Revision(0)),
            answer: json!({"choice":"B"}),
        },
    );
    let first = task.join().unwrap();
    assert!(matches!(
        (&first, &second),
        (Ok(_), Err(StoreError::WorkConflict))
            | (Err(StoreError::WorkConflict), Ok(_))
    ));
    if let Ok(first) = first {
        assert_eq!(a.answer_question(question.id, retry).unwrap(), first);
    }
    let queued = a.snapshot().unwrap().questions[0].clone();
    let cursor = a.snapshot().unwrap().cursor;
    sync(&a, runner, cmd.id, vec![external(cmd.id)]);
    assert_eq!(a.snapshot().unwrap().cursor, cursor);
    drop(a);
    drop(b);
    let store = Store::open_test(&path).unwrap();
    assert_eq!(store.snapshot().unwrap().questions, vec![queued.clone()]);
    let delivery = AnswerDelivery {
        request_id: RequestId::new(),
        ownership_epoch: 1,
        answer_request: queued.answer_request.unwrap(),
        state: QuestionState::Answered,
    };
    assert!(matches!(
        store.answer_delivery(RunnerId::new(), queued.id, delivery.clone()),
        Err(StoreError::WorkConflict)
    ));
    let answered = store
        .answer_delivery(runner, queued.id, delivery.clone())
        .unwrap();
    let cursor = store.snapshot().unwrap().cursor;
    assert_eq!(
        store.answer_delivery(runner, queued.id, delivery).unwrap(),
        answered
    );
    assert_eq!(store.snapshot().unwrap().cursor, cursor);
}

#[test]
pub(super) fn missing_or_changed_questions_remain_unknown_and_are_not_recreated() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open_test(&dir.path().join("db")).unwrap();
    let (runner, cmd) = setup(&store);
    let original = external(cmd.id);
    let question = sync(&store, runner, cmd.id, vec![original.clone()])[0].clone();
    let missing = sync(&store, runner, cmd.id, vec![])[0].clone();
    assert_eq!(missing.state, QuestionState::Unknown);
    let reappeared = sync(&store, runner, cmd.id, vec![original])[0].clone();
    assert_eq!(reappeared, missing);
    assert!(matches!(
        store.answer_question(
            question.id,
            AnswerQuestion {
                request_id: RequestId::new(),
                legacy_revision: None,
                answer: json!({"choice":"unsafe"})
            }
        ),
        Err(StoreError::WorkConflict)
    ));
    let mut new = external(cmd.id);
    new.external_id = "form_new".into();
    new.payload["id"] = json!("form_new");
    let created = sync(&store, runner, cmd.id, vec![new.clone()]);
    let fresh = created.last().unwrap().clone();
    new.payload["fields"] = json!([]);
    let changed = sync(&store, runner, cmd.id, vec![new]);
    assert_eq!(changed.last().unwrap().id, fresh.id);
    assert_eq!(changed.last().unwrap().state, QuestionState::Unknown);
    assert_eq!(changed.last().unwrap().external, fresh.external);
}

#[test]
pub(super) fn queued_answer_missing_after_reply_can_be_confirmed_and_rejected_answer_can_be_corrected() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open_test(&dir.path().join("db")).unwrap();
    let (runner, cmd) = setup(&store);
    let question = sync(&store, runner, cmd.id, vec![external(cmd.id)])[0].clone();
    let queued = store
        .answer_question(
            question.id,
            AnswerQuestion {
                request_id: RequestId::new(),
                legacy_revision: None,
                answer: json!({"choice":"A"}),
            },
        )
        .unwrap();
    let rejected = store
        .answer_delivery(
            runner,
            question.id,
            AnswerDelivery {
                request_id: RequestId::new(),
                ownership_epoch: 1,
                answer_request: queued.answer_request.unwrap(),
                state: QuestionState::Rejected,
            },
        )
        .unwrap();
    assert_eq!(rejected.state, QuestionState::Rejected);
    let corrected = store
        .answer_question(
            question.id,
            AnswerQuestion {
                request_id: RequestId::new(),
                legacy_revision: None,
                answer: json!({"choice":"B"}),
            },
        )
        .unwrap();
    sync(&store, runner, cmd.id, vec![]);
    let answered = store
        .answer_delivery(
            runner,
            question.id,
            AnswerDelivery {
                request_id: RequestId::new(),
                ownership_epoch: 1,
                answer_request: corrected.answer_request.unwrap(),
                state: QuestionState::Answered,
            },
        )
        .unwrap();
    assert_eq!(answered.state, QuestionState::Answered);
    assert_eq!(answered.answer, Some(json!({"choice":"B"})));
}
