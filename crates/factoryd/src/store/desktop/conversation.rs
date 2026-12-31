use super::*;

impl Store {
    /// One current version per message, ordered by the native conversation key. Revision
    /// churn from a single streaming tool must not evict the conversation.
    pub fn conversation_window(
        &self,
        id: CommandId,
        after: Option<u64>,
        before: Option<u64>,
    ) -> Result<ArchiveWindow> {
        Ok(self
            .scoped_conversation_window(id, after, before, None)?
            .history)
    }

    pub fn subagent_window(
        &self,
        id: CommandId,
        child: &str,
        before: Option<u64>,
    ) -> Result<factory_protocol::subagents::SubagentWindow> {
        if !super::super::archive::valid_child_session_id(child) {
            return Err(StoreError::Invalid("Invalid subagent identity"));
        }
        self.scoped_conversation_window(id, None, before, Some(child))
    }

    pub(super) fn scoped_conversation_window(
        &self,
        id: CommandId,
        after: Option<u64>,
        before: Option<u64>,
        child: Option<&str>,
    ) -> Result<factory_protocol::subagents::SubagentWindow> {
        self.conversation_read(id, after, before, child)
    }

    /// One current native identity across the selected Intent, using the same
    /// relational ordering query as session windows. Never transfer each
    /// continuation's duplicate copy of the same native message.
    pub(in crate::store) fn complete_intent_conversations(
        &self,
        tx: &Transaction<'_>,
        ids: &[CommandId],
        mut document: factory_protocol::desktop_reads::IntentDocument,
    ) -> Result<super::super::prepared_intents::Prepared> {
        let mut owners = BTreeMap::new();
        let windows = &mut document.archives;
        let documents = self
            .4
            .lock()
            .map_err(|_| StoreError::Internal)?
            .documents
            .clone();
        if ids.is_empty() {
            return documents.resolve(document, [0; 32], |_| Ok(()));
        }
        // Preserve the request's last-owner precedence for shared Engineer
        // histories without opening two statements per command.
        let sources_sql = ENGINEER_ARCHIVE_SOURCES.replace("$1", "requested_id");
        let sql=format!("SELECT requested_id,source.id,s.session_id,s.revision::text,s.captured_ms::text,s.final_scan_complete
            FROM unnest($1::text[]) WITH ORDINALITY AS inputs(requested_id,ord)
            LEFT JOIN archive_status s ON s.command_id=requested_id
            CROSS JOIN LATERAL ({sources_sql}) source ORDER BY ord");
        for row in tx.prepare(&sql)?.query_map(
            [ids.iter().map(ToString::to_string).collect::<Vec<_>>()],
            |r| {
                let status = match r.get::<_, Option<String>>(2)? {
                    None => None,
                    Some(session_id) => Some(ArchiveStatus {
                        session_id,
                        revision: r
                            .get::<_, String>(3)?
                            .parse()
                            .map_err(|_| pg::Error::Conversion)?,
                        captured_unix_ms: r
                            .get::<_, String>(4)?
                            .parse()
                            .map_err(|_| pg::Error::Conversion)?,
                        final_scan_complete: r.get(5)?,
                    }),
                };
                Ok((
                    r.get::<_, String>(0)?
                        .parse::<CommandId>()
                        .map_err(|_| pg::Error::Conversion)?,
                    r.get::<_, String>(1)?,
                    status,
                ))
            },
        )? {
            let (id, source, status) = row?;
            owners.insert(source, id);
            windows.entry(id).or_insert_with(|| ArchiveWindow {
                status,
                entries: vec![],
                positions: BTreeMap::new(),
                next_after: 0,
                next_before: None,
                latest_sequence: 0,
                more_newer: false,
            });
        }
        let sources = owners.keys().cloned().collect::<Vec<_>>();
        let latest = latest_archive_sequence(&tx, &sources, None)?;
        let super::super::conversation_order::Headers {
            rows,
            latest,
            physical,
        } = super::super::conversation_order::headers(
            &tx, &sources, None, None, None, latest, true,
        )?;
        let authors = super::answer_provenance::authors(
            tx,
            &sources,
            physical.values().map(|v| v.2.clone()).collect(),
        )?;
        let mut hash = Sha256::new();
        serde_json::to_writer(
            &mut hash,
            &(
                &owners,
                &rows,
                latest,
                &physical,
                authors.iter().collect::<Vec<_>>(),
            ),
        )?;
        documents.resolve(document, hash.finalize().into(), |document| {
            let windows = &mut document.archives;
            let cache = self
                .4
                .lock()
                .map_err(|_| StoreError::Internal)?
                .archive_bodies
                .clone();
            let mut bodies = cache.load(
                &tx,
                physical
                    .iter()
                    .map(|(&seq, (_, hash, _))| (seq, hash.clone())),
            )?;
            super::answer_provenance::project(&mut bodies, &authors);
            for (sequence, sample_revision, captured_unix_ms, _, position, _) in
                rows.into_iter().rev()
            {
                let source = physical
                    .get(&sequence)
                    .and_then(|(id, _, _)| owners.get(id))
                    .ok_or(StoreError::Internal)?;
                let window = windows.get_mut(source).ok_or(StoreError::Internal)?;
                window.positions.insert(sequence, position);
                window.entries.push(ArchivedMessage {
                    sequence,
                    sample_revision,
                    captured_unix_ms,
                    message: bodies.remove(&sequence).ok_or(StoreError::Internal)?,
                });
            }
            for window in windows.values_mut() {
                window.latest_sequence = latest;
                window.next_after = latest;
            }
            Ok(())
        })
    }

    fn conversation_read(
        &self,
        id: CommandId,
        after: Option<u64>,
        before: Option<u64>,
        child: Option<&str>,
    ) -> Result<factory_protocol::subagents::SubagentWindow> {
        use factory_protocol::subagents::SubagentWindow;
        if after.is_some() && before.is_some()
            || after.into_iter().chain(before).any(|v| v > i64::MAX as u64)
        {
            return Err(StoreError::Invalid("Invalid conversation cursor"));
        }
        let mut db = self.0.read().map_err(|_| StoreError::Internal)?;
        let tx = db.read_transaction()?;
        let exists: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM commands WHERE id=$1)",
            [id.to_string()],
            |r| r.get(0),
        )?;
        if !exists {
            return Err(StoreError::NotFound);
        }
        let family = if child.is_some() {
            Some(super::super::session_navigation::family_sources(&tx, id)?)
        } else {
            None
        };
        if let Some(child) = child {
            let exists: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM archive_subagents WHERE command_id=ANY($1::text[]) AND session_id=$2)",
                params![family.as_ref().unwrap().1,child], |r|r.get(0))?;
            if !exists {
                return Err(StoreError::NotFound);
            }
        }
        let status = if child.is_none() {
            super::super::archive_state_storage::status(&tx, id)?
        } else {
            None
        };
        let sources = if let Some((_, sources)) = &family {
            sources.clone()
        } else {
            engineer_archive_sources(&tx, id)?
        };
        let latest_content = latest_archive_sequence(&tx, &sources, child)?;
        let super::super::conversation_order::Headers {
            rows,
            latest: latest_sequence,
            ..
        } = super::super::conversation_order::headers(
            &tx,
            &sources,
            child,
            after,
            before,
            latest_content,
            false,
        )?;
        let rows =
            rows.into_iter()
                .map(|(sequence, revision, captured, bytes, position, cursor)| {
                    factory_core::conversation_order::PageRow {
                        sequence,
                        revision,
                        captured,
                        bytes,
                        position,
                        cursor,
                    }
                });
        let plan = factory_core::conversation_order::plan_page(rows, after, latest_sequence);
        let chosen = plan
            .rows
            .iter()
            .map(|row| (row.sequence, row.revision, row.captured))
            .collect::<Vec<_>>();
        let mut positions = std::collections::BTreeMap::new();
        for row in &plan.rows {
            positions.insert(row.sequence, row.position);
        }
        let seqs: Vec<u64> = chosen.iter().map(|(s, _, _)| *s).collect();
        let mut bodies =
            super::super::structured_storage::archive_messages_by_sequences(&tx, &seqs)?;
        super::answer_provenance::attach(&tx, &sources, &mut bodies)?;
        let mut entries = Vec::with_capacity(chosen.len());
        for (sequence, sample_revision, captured_unix_ms) in chosen {
            entries.push(ArchivedMessage {
                sequence,
                sample_revision,
                captured_unix_ms,
                message: bodies.remove(&sequence).ok_or(StoreError::Internal)?,
            });
        }
        if after.is_none() {
            entries.reverse();
        }
        let files = if child.is_some() {
            let root: Option<String> = tx
                .query_row(
                    "SELECT continuation_root FROM command_agents WHERE command_id=$1",
                    [id.to_string()],
                    |r| r.get(0),
                )
                .optional()?
                .flatten();
            let root = root
                .map(|s| s.parse::<CommandId>().map_err(|_| StoreError::Internal))
                .transpose()?
                .unwrap_or(id);
            super::super::subagent_assets::page_files(&tx, root, &seqs)?
        } else {
            vec![]
        };
        Ok(SubagentWindow {
            files,
            history: ArchiveWindow {
                status,
                entries,
                positions,
                next_after: plan.next_after,
                next_before: plan.next_before,
                latest_sequence,
                more_newer: after.is_some() && plan.more || child.is_some() && before.is_some(),
            },
        })
    }
}
