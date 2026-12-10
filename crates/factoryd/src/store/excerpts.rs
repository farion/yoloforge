use super::*;

pub(super) fn load(db: &Connection, id: CommandId) -> Result<Option<SessionExcerpt>> {
    let value = db
        .query_row(
            "SELECT session_title,activity,session_id,revision,captured_ms,older_omitted
        FROM excerpts WHERE command_id=$1",
            [id.to_string()],
            |r| {
                Ok(SessionExcerpt {
                    session_title: r.get(0)?,
                    activity: r.get(1)?,
                    session_id: r.get(2)?,
                    revision: Revision(r.get(3)?),
                    captured_unix_ms: r.get(4)?,
                    older_omitted: r.get(5)?,
                    messages: Vec::new(),
                })
            },
        )
        .optional()?;
    let Some(mut value) = value else {
        return Ok(None);
    };
    let mut statement = db.prepare(
        "SELECT message_id,kind,content_utf8,truncated
        FROM excerpt_messages WHERE command_id=$1 ORDER BY position LIMIT 32",
    )?;
    value.messages = statement
        .query_map([id.to_string()], |r| {
            Ok(ExcerptMessage {
                id: r.get(0)?,
                kind: r.get(1)?,
                text: decode_text(r.get(2)?).map_err(|_| pg::Error::Conversion)?,
                truncated: r.get(3)?,
            })
        })?
        .collect::<pg::Result<Vec<_>>>()?;
    Ok(Some(value))
}

fn decode_text(bytes: Vec<u8>) -> Result<String> {
    String::from_utf8(bytes).map_err(|_| StoreError::Internal)
}

fn save(tx: &Transaction<'_>, id: CommandId, value: &SessionExcerpt) -> Result<()> {
    tx.execute("INSERT INTO excerpts(command_id,session_title,activity,session_id,revision,captured_ms,older_omitted)
        VALUES($1,$2,$3,$4,$5,$6,$7) ON CONFLICT(command_id) DO UPDATE SET
            session_title=EXCLUDED.session_title,activity=EXCLUDED.activity,session_id=EXCLUDED.session_id,
            revision=EXCLUDED.revision,captured_ms=EXCLUDED.captured_ms,older_omitted=EXCLUDED.older_omitted",
        params![id.to_string(),value.session_title,value.activity,value.session_id,value.revision.0,
            value.captured_unix_ms,value.older_omitted])?;
    tx.execute(
        "DELETE FROM excerpt_messages WHERE command_id=$1",
        [id.to_string()],
    )?;
    for (position, message) in value.messages.iter().enumerate() {
        tx.execute("INSERT INTO excerpt_messages(command_id,position,message_id,kind,content_utf8,truncated)
            VALUES($1,$2,$3,$4,$5,$6)",params![id.to_string(),position,message.id,message.kind,
                message.text.as_bytes(),message.truncated])?;
    }
    Ok(())
}

/// Selected recovery evidence only: fetch the four newest message texts, not a
/// complete excerpt document or every message from a native archive.
pub(super) fn recovery_texts(db: &Connection, id: CommandId) -> Result<Vec<String>> {
    let mut statement = db.prepare(
        "SELECT content_utf8 FROM excerpt_messages
        WHERE command_id=$1 ORDER BY position DESC LIMIT 4",
    )?;
    statement
        .query_map([id.to_string()], |r| r.get::<_, Vec<u8>>(0))?
        .map(|bytes| decode_text(bytes?))
        .collect()
}

fn legacy_excerpt(raw: &str) -> anyhow::Result<SessionExcerpt> {
    let value: serde_json::Value = serde_json::from_str(raw)?;
    let object = value
        .as_object()
        .ok_or_else(|| anyhow::anyhow!("Expected a legacy excerpt object"))?;
    let allowed = [
        "session_title",
        "activity",
        "session_id",
        "revision",
        "captured_unix_ms",
        "older_omitted",
        "messages",
    ];
    anyhow::ensure!(
        object.keys().all(|key| allowed.contains(&key.as_str())),
        "Legacy excerpt contains unmodeled fields; add typed columns before migrating"
    );
    let messages = value
        .get("messages")
        .and_then(serde_json::Value::as_array)
        .ok_or_else(|| anyhow::anyhow!("Expected ordered legacy excerpt messages"))?;
    for message in messages {
        let object = message
            .as_object()
            .ok_or_else(|| anyhow::anyhow!("Invalid legacy excerpt message"))?;
        anyhow::ensure!(
            object
                .keys()
                .all(|key| ["id", "kind", "text", "truncated"].contains(&key.as_str())),
            "Legacy excerpt message contains unmodeled fields; model them before migrating"
        );
    }
    Ok(serde_json::from_value(value)?)
}

pub(super) fn migrate(tx: &Transaction<'_>) -> anyhow::Result<()> {
    tx.execute_batch(include_str!("../../postgres/071_relational_excerpts.sql"))?;
    let mut after = 0_u64;
    loop {
        let mut statement = tx.prepare(
            "SELECT rowid,command_id,data FROM excerpts
            WHERE rowid>$1 ORDER BY rowid LIMIT 64",
        )?;
        let rows = statement
            .query_map([after], |r| {
                Ok((
                    r.get::<_, u64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                ))
            })?
            .collect::<pg::Result<Vec<_>>>()?;
        if rows.is_empty() {
            break;
        }
        for (rowid, command, raw) in rows {
            let id = command
                .parse()
                .map_err(|_| anyhow::anyhow!("Invalid excerpt command at row {rowid}"))?;
            let value = legacy_excerpt(&raw).map_err(|error| {
                anyhow::anyhow!("Excerpt migration blocked at row {rowid}: {error}")
            })?;
            save(tx, id, &value).map_err(|error| {
                anyhow::anyhow!("Excerpt migration blocked at row {rowid}: {error:?}")
            })?;
            let restored = load(tx, id).map_err(|error| {
                anyhow::anyhow!("Excerpt migration readback failed at row {rowid}: {error:?}")
            })?;
            anyhow::ensure!(
                restored == Some(value),
                "Excerpt migration blocked: relational round-trip differs at row {rowid}"
            );
            after = rowid;
        }
    }
    tx.execute_batch("ALTER TABLE excerpts
        ALTER COLUMN session_id SET NOT NULL,ALTER COLUMN revision SET NOT NULL,
        ALTER COLUMN captured_ms SET NOT NULL,ALTER COLUMN older_omitted SET NOT NULL,DROP COLUMN data")?;
    Ok(())
}

/// A controller's workspace may serve many intents, so use the exact command
/// assigned to the ticket, not the latest activity in the workspace/session.
pub(super) fn intent_activity(
    tx: &Transaction<'_>,
    ticket_ids: Option<&[TicketId]>,
) -> Result<std::collections::BTreeMap<TicketId, String>> {
    if ticket_ids.is_some_and(|ids| ids.is_empty()) {
        return Ok(Default::default());
    }
    let mut sql = String::from(
        "SELECT t.id, CASE WHEN char_length(COALESCE(e.activity,''))>320
              THEN left(e.activity,319)||'…'
              ELSE COALESCE(e.activity,'') END FROM tickets t
         LEFT JOIN task_routing r ON r.ticket_id=t.id
         JOIN excerpts e ON e.command_id=COALESCE(
             (SELECT v.reviewer_id FROM validations v WHERE v.ticket_id=t.id AND v.retired=0
                 AND v.source_id=t.execution_command
                 AND factory_intent_lifecycle(t.status)='validating' LIMIT 1),
             CASE WHEN NOT r.resolved
                AND r.input NOT LIKE 'title-only:%'
                  AND factory_intent_lifecycle(t.status) IN ('backlog','ready')
                  AND t.execution_command IS NULL
                THEN r.command_id END,
              t.execution_command)
          WHERE NOT t.draft AND t.status<>'cancelled'
             AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id)",
    );
    let mut values = Vec::new();
    if let Some(ids) = ticket_ids {
        let placeholders = (1..=ids.len())
            .map(|i| format!("${i}"))
            .collect::<Vec<_>>()
            .join(",");
        sql.push_str(&format!(" AND t.id IN ({placeholders})"));
        values = ids
            .iter()
            .map(|id| pg::ToValue::to_value(&id.to_string()))
            .collect();
    }
    let mut stmt = tx.prepare(&sql)?;
    let rows = stmt.query_map(values, |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
    })?;
    rows.map(|row| {
        let (id, activity) = row?;
        Ok((id.parse().map_err(|_| StoreError::Internal)?, activity))
    })
    .collect()
}

impl Store {
    pub fn excerpt(&self, id: CommandId) -> Result<Option<SessionExcerpt>> {
        let db = self.0.read().map_err(|_| StoreError::Internal)?;
        let exists: bool = db.query_row(
            "SELECT EXISTS(SELECT 1 FROM commands WHERE id=$1)",
            [id.to_string()],
            |r| r.get(0),
        )?;
        if !exists {
            return Err(StoreError::NotFound);
        }
        load(&db, id)
    }
    pub fn report_excerpt(
        &self,
        runner: RunnerId,
        id: CommandId,
        body: ReportExcerpt,
    ) -> Result<SessionExcerpt> {
        let mut db = self.0.get().map_err(|_| StoreError::Internal)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let command = super::work::command(&tx, id, runner, body.ownership_epoch)?;
        let value = body.excerpt;
        if let Some(title) = &value.session_title {
            line(title, 2048)?;
        }
        if value.activity.as_ref().is_some_and(|text| {
            text.chars().count() > SESSION_ACTIVITY_MAX_CHARS
                || text.chars().any(|c| c.is_control() && c != '\n')
        }) {
            return Err(StoreError::Invalid("Invalid session activity"));
        }
        if command.kind != CommandKind::RunAgent || command.state == CommandState::Pending
            || super::project_agents::deleting(&tx, command.session_root())? {
            return Err(StoreError::WorkConflict);
        }
        if value.session_id != command.session_id()
            || value.revision.0 == 0
            || value.messages.len() > 32
        {
            return Err(StoreError::Invalid("Invalid session excerpt"));
        }
        let mut ids = std::collections::HashSet::new();
        let mut size = 0;
        for m in &value.messages {
            line(&m.id, 200)?;
            line(&m.kind, 80)?;
            if !ids.insert(&m.id) || m.text.len() > 8192 {
                return Err(StoreError::Invalid("Invalid excerpt message"));
            }
            size += m.text.len();
        }
        if size > 131072 {
            return Err(StoreError::Invalid("Session excerpt too large"));
        }
        if let Some(old) = load(&tx, id)? {
            if value == old {
                return Ok(old);
            }
            if value.revision.0 <= old.revision.0 {
                return Err(StoreError::WorkConflict);
            }
        }
        save(&tx, id, &value)?;
        tx.commit()?;
        Ok(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn excerpt() -> SessionExcerpt {
        SessionExcerpt {
            session_title: Some("Original — unverändert".into()),
            activity: Some("Prüfe Ausgabe".into()),
            session_id: "ses_original".into(),
            revision: Revision(9),
            captured_unix_ms: 1796341350013,
            older_omitted: true,
            messages: vec![
                ExcerptMessage {
                    id: "first".into(),
                    kind: "tool".into(),
                    text: "U\u{0000}T\u{0000}F\u{0000}\nλ🙂".into(),
                    truncated: false,
                },
                ExcerptMessage {
                    id: "second".into(),
                    kind: "assistant".into(),
                    text: r#"Literal \u0000 and {"example":"user text, not a stored entity"}"#
                        .into(),
                    truncated: true,
                },
            ],
        }
    }

    #[test]
    fn message_text_bytes_preserve_native_nuls_unicode_and_literal_json_escapes() {
        for message in excerpt().messages {
            assert_eq!(
                decode_text(message.text.as_bytes().to_vec()).unwrap(),
                message.text
            );
        }
        assert!(
            decode_text(vec![0xff]).is_err(),
            "Invalid UTF-8 must not be silently replaced"
        );
        assert!(
            decode_text(vec![0xc3]).is_err(),
            "Incomplete UTF-8 must not be silently truncated"
        );
    }

    #[test]
    fn legacy_excerpt_decoder_preserves_all_known_values_and_message_order() {
        let value = excerpt();
        let raw = serde_json::to_string(&value).unwrap();
        assert!(raw.contains("\\u0000"));
        assert_eq!(legacy_excerpt(&raw).unwrap(), value);
        let mut old = serde_json::to_value(&value).unwrap();
        old.as_object_mut().unwrap().remove("session_title");
        old.as_object_mut().unwrap().remove("activity");
        let decoded = legacy_excerpt(&old.to_string()).unwrap();
        assert!(decoded.session_title.is_none());
        assert!(decoded.activity.is_none());
        assert_eq!(decoded.messages, value.messages);
    }

    #[test]
    fn legacy_excerpt_decoder_rejects_unknown_fields_instead_of_discarding_them() {
        let mut value = serde_json::to_value(excerpt()).unwrap();
        value["unmodeled"] = serde_json::json!({"native":"preserve"});
        assert!(legacy_excerpt(&value.to_string()).is_err());
        value.as_object_mut().unwrap().remove("unmodeled");
        value["messages"][0]["unmodeled"] = serde_json::json!({"native":"preserve"});
        assert!(legacy_excerpt(&value.to_string()).is_err());
    }
}

#[cfg(test)]
mod migration_tests {
    use super::*;

    fn legacy_db() -> Connection {
        let db = Connection::open_test(":memory:").unwrap();
        // A placeholder projection lets the fixture contain original escaped
        // NULs without asking PostgreSQL's JSONB decoder to destroy or reject them.
        db.execute_batch(
            "CREATE TABLE commands(id text PRIMARY KEY);
            CREATE TABLE excerpts(rowid bigint GENERATED BY DEFAULT AS IDENTITY UNIQUE,
                command_id text PRIMARY KEY REFERENCES commands(id),
                data text NOT NULL CHECK(data IS JSON),snapshot_metadata jsonb)",
        )
        .unwrap();
        db
    }

    fn sample() -> SessionExcerpt {
        SessionExcerpt {
            session_title: Some("Native Ausgabe".into()),
            activity: None,
            session_id: "ses_original".into(),
            revision: Revision(3),
            captured_unix_ms: 123,
            older_omitted: true,
            messages: vec![
                ExcerptMessage {
                    id: "first".into(),
                    kind: "tool".into(),
                    text: "A\u{0000}λ\u{0000}🙂".into(),
                    truncated: false,
                },
                ExcerptMessage {
                    id: "second".into(),
                    kind: "assistant".into(),
                    text: r"Literal \u0000".into(),
                    truncated: true,
                },
            ],
        }
    }

    #[test]
    fn excerpt_migration_preserves_native_text_order_flags_foreign_keys_and_rowid() {
        let mut db = legacy_db();
        let command = CommandId::new();
        let original = sample();
        db.execute("INSERT INTO commands VALUES($1)", [command.to_string()])
            .unwrap();
        db.execute(
            "INSERT INTO excerpts(rowid,command_id,data) VALUES(91,$1,$2)",
            params![
                command.to_string(),
                serde_json::to_string(&original).unwrap()
            ],
        )
        .unwrap();
        {
            let tx = db.transaction().unwrap();
            migrate(&tx).unwrap();
            tx.commit().unwrap();
        }
        assert_eq!(load(&db, command).unwrap(), Some(original.clone()));
        assert_eq!(
            recovery_texts(&db, command).unwrap(),
            original
                .messages
                .iter()
                .rev()
                .map(|m| m.text.clone())
                .collect::<Vec<_>>()
        );
        let rowid: u64 = db
            .query_row("SELECT rowid FROM excerpts", [], |r| r.get(0))
            .unwrap();
        assert_eq!(rowid, 91);
        let bytes: Vec<u8> = db
            .query_row(
                "SELECT content_utf8 FROM excerpt_messages WHERE position=0",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(bytes, original.messages[0].text.as_bytes());
        let legacy_columns:u64=db.query_row("SELECT count(*) FROM information_schema.columns WHERE
            table_schema=current_schema() AND table_name='excerpts' AND column_name IN ('data','snapshot_metadata')",
            [],|r|r.get(0)).unwrap();
        assert_eq!(legacy_columns, 0);
        let mut newer = original;
        newer.revision.0 += 1;
        newer.messages.remove(0);
        {
            let tx = db.transaction().unwrap();
            save(&tx, command, &newer).unwrap();
            tx.commit().unwrap();
        }
        assert_eq!(load(&db, command).unwrap(), Some(newer));
        let messages: u64 = db
            .query_row("SELECT count(*) FROM excerpt_messages", [], |r| r.get(0))
            .unwrap();
        assert_eq!(
            messages, 1,
            "Replacing an excerpt must remove superseded message rows atomically"
        );
    }

    #[test]
    fn excerpt_migration_rolls_back_converted_rows_when_later_native_fields_are_unknown() {
        let mut db = legacy_db();
        let good = CommandId::new();
        let bad = CommandId::new();
        let first = serde_json::to_string(&sample()).unwrap();
        let mut second = serde_json::to_value(sample()).unwrap();
        second["messages"][0]["unmodeled"] = serde_json::json!({"retain":"original"});
        let second = second.to_string();
        for (command, raw) in [(good, &first), (bad, &second)] {
            db.execute("INSERT INTO commands VALUES($1)", [command.to_string()])
                .unwrap();
            db.execute(
                "INSERT INTO excerpts(command_id,data) VALUES($1,$2)",
                params![command.to_string(), raw],
            )
            .unwrap();
        }
        {
            let tx = db.transaction().unwrap();
            assert!(migrate(&tx).is_err());
        }
        let mut statement = db
            .prepare("SELECT data FROM excerpts ORDER BY rowid")
            .unwrap();
        let originals = statement
            .query_map([], |r| r.get::<_, String>(0))
            .unwrap()
            .collect::<pg::Result<Vec<_>>>()
            .unwrap();
        assert_eq!(originals, vec![first, second]);
        let child_exists: bool = db
            .query_row(
                "SELECT to_regclass('excerpt_messages') IS NOT NULL",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(!child_exists);
    }
}
