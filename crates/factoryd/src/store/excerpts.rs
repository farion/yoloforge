use super::*;

/// A controller's workspace may serve many intents, so use the exact command
/// assigned to the ticket, not the latest activity in the workspace/session.
pub(super) fn intent_activity(tx: &Transaction<'_>, ticket_ids: Option<&[TicketId]>) -> Result<std::collections::BTreeMap<TicketId, String>> {
    let mut stmt = tx.prepare(
        "SELECT t.id, COALESCE(((e.data)::jsonb #>> ARRAY['activity']),'') FROM tickets t
         LEFT JOIN task_routing r ON r.ticket_id=t.id
         JOIN excerpts e ON e.command_id=COALESCE(
             (SELECT v.reviewer_id FROM validations v WHERE v.ticket_id=t.id AND v.retired=0
                AND v.source_id=((t.data)::jsonb #>> ARRAY['execution_command'])
                AND ((t.data)::jsonb #>> ARRAY['status'])='validating' LIMIT 1),
             CASE WHEN (((r.data)::jsonb #>> ARRAY['resolved'])::boolean::integer)=0
                AND ((r.data)::jsonb #>> ARRAY['input']) NOT LIKE 'title-only:%'
                AND ((t.data)::jsonb #>> ARRAY['status']) IN ('backlog','ready')
                AND ((t.data)::jsonb #>> ARRAY['execution_command']) IS NULL
                THEN ((r.data)::jsonb #>> ARRAY['command']) END,
             ((t.data)::jsonb #>> ARRAY['execution_command']))
         WHERE COALESCE((((t.data)::jsonb #>> ARRAY['draft'])::boolean::integer),0)=0
            AND ((t.data)::jsonb #>> ARRAY['status'])<>'cancelled'
            AND ($1::jsonb IS NULL OR t.id IN (SELECT jsonb_array_elements_text($1::jsonb)))
            AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id)"
    )?;
    let rows = stmt.query_map([ticket_ids.map(serde_json::to_string).transpose()?], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)))?;
    rows.map(|row| {
        let (id, activity) = row?;
        Ok((id.parse().map_err(|_| StoreError::Internal)?, activity))
    }).collect()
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
        let data: Option<String> = db
            .query_row(
                "SELECT data FROM excerpts WHERE command_id=$1",
                [id.to_string()],
                |r| r.get(0),
            )
            .optional()?;
        data.map(|s| serde_json::from_str(&s).map_err(Into::into))
            .transpose()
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
        if command.kind != CommandKind::RunAgent || command.state == CommandState::Pending {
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
        let old: Option<String> = tx
            .query_row(
                "SELECT data FROM excerpts WHERE command_id=$1",
                [id.to_string()],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(old) = old {
            let old: SessionExcerpt = serde_json::from_str(&old)?;
            if value == old {
                return Ok(old);
            }
            if value.revision.0 <= old.revision.0 {
                return Err(StoreError::WorkConflict);
            }
        }
        tx.execute("INSERT INTO excerpts(command_id,data) VALUES($1,$2) ON CONFLICT(command_id) DO UPDATE SET data=excluded.data",params![id.to_string(),serde_json::to_string(&value)?])?;
        tx.commit()?;
        Ok(value)
    }
}
