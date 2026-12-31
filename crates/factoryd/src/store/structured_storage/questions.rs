use super::*;

pub(in super::super) fn question_state_str(state: QuestionState) -> &'static str {
    match state {
        QuestionState::Pending => "pending",
        QuestionState::AnswerQueued => "answer_queued",
        QuestionState::Answered => "answered",
        QuestionState::Rejected => "rejected",
        QuestionState::Unknown => "unknown",
    }
}

pub(in super::super) fn read_question_state(raw: &str) -> pg::Result<QuestionState> {
    match raw {
        "pending" => Ok(QuestionState::Pending),
        "answer_queued" => Ok(QuestionState::AnswerQueued),
        "answered" => Ok(QuestionState::Answered),
        "rejected" => Ok(QuestionState::Rejected),
        "unknown" => Ok(QuestionState::Unknown),
        _ => Err(pg::Error::Conversion),
    }
}

pub(super) fn question_kind_str(kind: QuestionKind) -> &'static str {
    match kind {
        QuestionKind::Form => "form",
        QuestionKind::Permission => "permission",
    }
}

pub(super) fn read_question_kind(raw: &str) -> pg::Result<QuestionKind> {
    match raw {
        "form" => Ok(QuestionKind::Form),
        "permission" => Ok(QuestionKind::Permission),
        _ => Err(pg::Error::Conversion),
    }
}

pub(in super::super) fn save_question(tx: &Transaction<'_>, q: &Question) -> Result<()> {
    // The created Intent link is projected from the FK relation, never copied
    // into the native payload storage.
    let mut native = q.clone();
    native.external = factory_protocol::directs::DirectIntent::native_request(&native.external);
    let q = &native;
    let answer = super::super::question_answers::parse(q.answer.as_ref())?;
    NativeQuestionPayload::from_wire(&q.external.payload).map_err(|error| {
        eprintln!("Question {}: {error}", q.id);
        StoreError::Invalid("Unsupported native question; add the typed adapter before retrying")
    })?;
    super::super::question_payloads::validate_identity(
        &q.external.payload,
        &q.external.external_id,
        &q.session_id,
    )
    .map_err(|error| {
        eprintln!("Question {}: {error}", q.id);
        StoreError::Invalid(
            "Native question identity differs; reconcile the original identities before retrying",
        )
    })?;
    let key = q.id.to_string();

    let written=tx.execute(
        "INSERT INTO questions(id,command_id,kind,external_id,session_id,revision,state,answer_request,
            orchestration_note,answer_present)
         VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10) ON CONFLICT(id) DO NOTHING",
        params![
            key,
            q.command_id.to_string(),
            question_kind_str(q.external.kind),
            q.external.external_id,
            q.session_id,
            q.update_seq.0,
            question_state_str(q.state),
            q.answer_request.map(|r| r.to_string()),
            q.orchestration_note,
            answer.is_some(),
        ],
    )?;
    if written != 1 {
        return Err(StoreError::Invalid("Question identity cannot change"));
    }
    super::super::question_payloads::save(
        tx,
        q.id,
        &q.external.payload,
        &q.external.external_id,
        &q.session_id,
    )?;

    if let Some(answer) = answer.as_ref() {
        super::super::question_answers::insert(tx, q.id, answer)?;
    }
    super::super::intent_state::observe(tx, q.command_id)?;
    Ok(())
}

// Native requests are immutable. A changed request under an existing external
// ID closes the original as Unknown; answers and delivery never replace it.
pub(in super::super) fn update_question(tx: &Transaction<'_>, q: &Question) -> Result<()> {
    let answer = super::super::question_answers::parse(q.answer.as_ref())?;
    let written=tx.execute("UPDATE questions SET revision=$6,state=$7,answer_request=$8,orchestration_note=$9,answer_present=$10
        WHERE id=$1 AND command_id=$2 AND kind=$3 AND external_id=$4 AND session_id=$5",
        params![q.id.to_string(),q.command_id.to_string(),question_kind_str(q.external.kind),
            q.external.external_id,q.session_id,q.update_seq.0,question_state_str(q.state),
            q.answer_request.map(|r|r.to_string()),q.orchestration_note,answer.is_some()])?;
    if written != 1 {
        return Err(StoreError::Invalid("Question identity cannot change"));
    }
    super::super::question_answers::save(tx, q.id, answer.as_ref())?;
    super::super::intent_state::observe(tx, q.command_id)?;
    Ok(())
}

pub(in super::super) fn query_questions(
    db: &Connection,
    sql: &str,
    values: impl pg::Params,
) -> Result<Vec<Question>> {
    read_questions(db, sql, values, None)
}

pub(in super::super) fn runner_questions(
    tx: &Transaction<'_>,
    sources: Vec<String>,
    cache: &super::super::questions::Bodies,
) -> Result<Vec<Question>> {
    // Called before any writes. Keep the revision and its normalized children
    // together under READ COMMITTED, including concurrent answer submissions.
    read_questions(
        tx,
        &format!(
            "SELECT {QUESTION_HEADER_COLS} FROM questions q
        WHERE q.command_id=ANY($1::text[]) ORDER BY q.rowid NULLS FIRST FOR NO KEY UPDATE OF q"
        ),
        params![sources],
        Some(cache),
    )
}

fn read_questions(
    db: &Connection,
    sql: &str,
    values: impl pg::Params,
    cache: Option<&super::super::questions::Bodies>,
) -> Result<Vec<Question>> {
    let mut stmt = db.prepare(sql)?;
    let mut items = stmt
        .query_map(values, |r| {
            let rev: String = r.get("revision")?;
            Ok(Question {
                observed_unix_ms: None,
                id: r
                    .get::<_, String>("id")?
                    .parse()
                    .map_err(|_| pg::Error::Conversion)?,
                command_id: r
                    .get::<_, String>("command_id")?
                    .parse()
                    .map_err(|_| pg::Error::Conversion)?,
                session_id: r.get("session_id")?,
                update_seq: Revision(rev.parse().map_err(|_| pg::Error::Conversion)?),
                external: ExternalQuestion {
                    external_id: r.get("external_id")?,
                    kind: read_question_kind(&r.get::<_, String>("kind")?)?,
                    payload: serde_json::Value::Null,
                },
                state: read_question_state(&r.get::<_, String>("state")?)?,
                answer: None,
                answer_request: r
                    .get::<_, Option<String>>("answer_request")?
                    .map(|s| s.parse().map_err(|_| pg::Error::Conversion))
                    .transpose()?,
                orchestration_note: r.get("orchestration_note")?,
            })
        })?
        .collect::<pg::Result<Vec<_>>>()?;
    if items.is_empty() {
        return Ok(items);
    }
    let mut idx = BTreeMap::new();
    for (i, q) in items.iter_mut().enumerate() {
        if !cache.is_some_and(|c| c.restore(q)) {
            idx.insert(q.id.to_string(), i);
        }
    }
    let ids = idx.keys().cloned().collect::<Vec<_>>();

    let payloads = super::super::question_payloads::load(db, ids.clone())?;
    for (qid, payload) in payloads {
        let i = *idx.get(&qid).ok_or(StoreError::Internal)?;
        items[i].external.payload = payload;
    }

    for (qid, answer) in super::super::question_answers::load(db, ids)? {
        let i = *idx.get(&qid).ok_or(StoreError::Internal)?;
        items[i].answer = Some(serde_json::to_value(answer)?);
    }
    if let Some(cache) = cache {
        for &i in idx.values() {
            cache.remember(&items[i]);
        }
    }
    attach_created_intents(db, &mut items)?;
    Ok(items)
}

pub(super) fn attach_created_intents(db: &Connection, items: &mut [Question]) -> Result<()> {
    if items.is_empty() {
        return Ok(());
    }
    let ids = items.iter().map(|q| q.id.to_string()).collect::<Vec<_>>();
    for row in db
        .prepare(
            "SELECT d.question_id,d.ticket_id,t.draft FROM direct_intents d
        JOIN tickets t ON t.id=d.ticket_id WHERE d.question_id=ANY($1)",
        )?
        .query_map([ids], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, bool>(2)?,
            ))
        })?
    {
        let (qid, ticket, draft) = row?;
        if let Some(q) = items.iter_mut().find(|q| q.id.to_string() == qid) {
            q.external.payload["ticket_id"] = ticket.into();
            q.external.payload["stage"] = if draft { "draft" } else { "queued" }.into();
        }
    }
    Ok(())
}

pub(in super::super) fn load_question(db: &Connection, id: QuestionId) -> Result<Question> {
    query_questions(
        db,
        &format!("SELECT {QUESTION_HEADER_COLS} FROM questions q WHERE q.id=$1"),
        [id.to_string()],
    )?
    .pop()
    .ok_or(StoreError::NotFound)
}

pub(in super::super) fn list_questions_metadata(
    db: &Connection,
    sql: &str,
    values: impl pg::Params,
) -> Result<Vec<Question>> {
    let mut stmt = db.prepare(sql)?;
    let mut items = stmt
        .query_map(values, |r| {
            let rev: String = r.get("revision")?;
            let note: String = r.get("orchestration_note")?;
            let header: String = r
                .get::<_, Option<String>>("first_header")?
                .unwrap_or_default();
            let question: String = r
                .get::<_, Option<String>>("first_question")?
                .unwrap_or_default();
            Ok(Question {
                observed_unix_ms: None,
                id: r
                    .get::<_, String>("id")?
                    .parse()
                    .map_err(|_| pg::Error::Conversion)?,
                command_id: r
                    .get::<_, String>("command_id")?
                    .parse()
                    .map_err(|_| pg::Error::Conversion)?,
                session_id: r.get("session_id")?,
                update_seq: Revision(rev.parse().map_err(|_| pg::Error::Conversion)?),
                state: read_question_state(&r.get::<_, String>("state")?)?,
                answer: None,
                answer_request: r
                    .get::<_, Option<String>>("answer_request")?
                    .map(|s| s.parse().map_err(|_| pg::Error::Conversion))
                    .transpose()?,
                orchestration_note: metadata_preview(&note, 160),
                external: ExternalQuestion {
                    external_id: r.get("external_id")?,
                    kind: read_question_kind(&r.get::<_, String>("kind")?)?,
                    payload: serde_json::json!({
                        "_factory_metadata_only": true,
                        "questions": [{
                            "header": metadata_preview(&header,160),
                            "question": metadata_preview(&question,320),
                        }]
                    }),
                },
            })
        })?
        .collect::<pg::Result<Vec<_>>>()?;
    attach_created_intents(db, &mut items)?;
    Ok(items)
}

pub(super) fn metadata_preview(text: &str, limit: usize) -> String {
    let mut chars = text.chars();
    let prefix = chars.by_ref().take(limit).collect::<String>();
    if chars.next().is_none() {
        return prefix;
    }
    prefix
        .chars()
        .take(limit.saturating_sub(1))
        .chain(std::iter::once('…'))
        .collect()
}

pub(in super::super) fn attach_question_receipt_times(
    db: &Connection,
    questions: &mut [Question],
) -> Result<()> {
    if questions.is_empty() {
        return Ok(());
    }
    let ids = questions
        .iter()
        .map(|question| question.id.to_string())
        .collect::<Vec<_>>();
    let mut statement = db.prepare("SELECT DISTINCT ON (aggregate_id) aggregate_id, created_unix_ms FROM events
        WHERE kind='question.created' AND aggregate_id=ANY($1::text[]) ORDER BY aggregate_id, sequence")?;
    let times = statement
        .query_map([ids], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, u64>(1)?))
        })?
        .collect::<pg::Result<BTreeMap<_, _>>>()?;
    for question in questions {
        question.observed_unix_ms = times.get(&question.id.to_string()).copied();
    }
    Ok(())
}
