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
        Ok(self.scoped_conversation_window(id, after, before, None)?.history)
    }

    pub fn subagent_window(&self, id: CommandId, child: &str, before: Option<u64>) -> Result<factory_protocol::subagents::SubagentWindow> {
        if !super::super::archive::valid_child_session_id(child) { return Err(StoreError::Invalid("Invalid subagent identity")); }
        self.scoped_conversation_window(id, None, before, Some(child))
    }

    pub(super) fn scoped_conversation_window(&self, id: CommandId, after: Option<u64>, before: Option<u64>, child: Option<&str>) -> Result<factory_protocol::subagents::SubagentWindow> {
        self.conversation_read(id,after,before,child,false)
    }

    pub fn complete_conversation(&self,id:CommandId)->Result<ArchiveWindow> {
        Ok(self.conversation_read(id,None,None,None,true)?.history)
    }

    fn conversation_read(&self, id: CommandId, after: Option<u64>, before: Option<u64>, child: Option<&str>, complete:bool) -> Result<factory_protocol::subagents::SubagentWindow> {
        use factory_protocol::subagents::SubagentWindow;
        if after.is_some() && before.is_some() || after.into_iter().chain(before).any(|v| v > i64::MAX as u64) {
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
        let family=if child.is_some() {Some(super::super::session_navigation::family_sources(&tx,id)?)}else{None};
        if let Some(child) = child {
            let exists: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM archive_subagents WHERE command_id=ANY($1::text[]) AND session_id=$2)",
                params![family.as_ref().unwrap().1,child], |r|r.get(0))?;
            if !exists { return Err(StoreError::NotFound); }
        }
        let status = if child.is_none() { super::super::archive_state_storage::status(&tx, id)? } else { None };
        let sources=if let Some((_,sources))=&family {sources.clone()} else {engineer_archive_sources(&tx,id)?};
        let latest_content=latest_archive_sequence(&tx,&sources,child)?;
        let (rows,latest_sequence)=super::super::conversation_order::headers(&tx,&sources,child,after,before,latest_content,complete)?;
        let rows=rows.into_iter().map(
            |(sequence,revision,captured,bytes,position,cursor)|factory_core::conversation_order::PageRow {
                sequence,revision,captured,bytes,position,cursor,
            });
        let plan=factory_core::conversation_order::plan_read(rows,after,latest_sequence,complete);
        let chosen=plan.rows.iter().map(|row|(row.sequence,row.revision,row.captured)).collect::<Vec<_>>();
        let mut positions = std::collections::BTreeMap::new();
        for row in &plan.rows {
            positions.insert(row.sequence,row.position);
        }
        let seqs: Vec<u64> = chosen.iter().map(|(s, _, _)| *s).collect();
        let mut bodies = super::super::structured_storage::archive_messages_by_sequences(&tx, &seqs)?;
        let mut entries = Vec::with_capacity(chosen.len());
        for (sequence, sample_revision, captured_unix_ms) in chosen {
            entries.push(ArchivedMessage {
                sequence,
                sample_revision,
                captured_unix_ms,
                message: bodies.remove(&sequence).ok_or(StoreError::Internal)?,
            });
        }
        if after.is_none() {entries.reverse();}
        let files=if child.is_some() {
            let root:Option<String>=tx.query_row("SELECT continuation_root FROM command_agents WHERE command_id=$1",
                [id.to_string()],|r|r.get(0)).optional()?.flatten();
            let root=root.map(|s|s.parse::<CommandId>().map_err(|_|StoreError::Internal)).transpose()?.unwrap_or(id);
            super::super::subagent_assets::page_files(&tx,root,&seqs)?
        } else { vec![] };
        Ok(SubagentWindow { files, history:ArchiveWindow {
            status,
            entries,
            positions,
            next_after:plan.next_after,
            next_before:plan.next_before,
            latest_sequence,
            more_newer: after.is_some() && plan.more || child.is_some() && before.is_some(),
        }})
    }
}
