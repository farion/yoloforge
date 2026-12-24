use super::*;
use super::executions::unsigned;
use factory_core::{statistics_native::NativeStatisticEvent,statistics_measurements::*};
use factory_protocol::statistics::MeasuredEvent;
#[path="statistics_reduction.rs"]
mod reduction;

pub(super) const MEASUREMENTS_DDL:&str="CREATE TABLE statistics_local_states(
    hash TEXT PRIMARY KEY,binary INTEGER NOT NULL,lines BLOB NOT NULL);
    CREATE TABLE statistics_local_files(
    scope TEXT NOT NULL,path TEXT NOT NULL,initial_order TEXT,initial_exists INTEGER,
    initial_hash TEXT REFERENCES statistics_local_states(hash),
    latest_order TEXT NOT NULL,latest_exists INTEGER NOT NULL,
    latest_hash TEXT NOT NULL REFERENCES statistics_local_states(hash),revision TEXT NOT NULL,
    PRIMARY KEY(scope,path));
    CREATE INDEX statistics_local_initial ON statistics_local_files(initial_hash);
    CREATE INDEX statistics_local_latest ON statistics_local_files(latest_hash);
    ALTER TABLE statistics_sessions ADD COLUMN import_error TEXT NOT NULL DEFAULT '';
    ALTER TABLE statistics_sessions ADD COLUMN import_registration TEXT NOT NULL DEFAULT '';
    CREATE TABLE statistics_discovery(singleton INTEGER PRIMARY KEY CHECK(singleton=1),after_rowid INTEGER NOT NULL);
    INSERT INTO statistics_discovery VALUES(1,0);
    UPDATE statistics_sessions SET after_sequence='00000000000000000000',
        next_read_ms='00000000000000000000',caught_up_ms='00000000000000000000',
        final_after_path='',final_page='00000000000000000000',final_done=0;";

fn packed(state:&FileState)->Result<Vec<u8>> {
    let mut hashes=Vec::new();
    let mut order=Vec::new();
    for hash in &state.dictionary {
        anyhow::ensure!(hash.len()==64&&hash.bytes().all(|c|c.is_ascii_hexdigit()),"Invalid local line fingerprint");
        for offset in (0..64).step_by(2) {hashes.push(u8::from_str_radix(&hash[offset..offset+2],16)?);}
    }
    for index in &state.order {
        anyhow::ensure!((*index as usize)<state.dictionary.len(),"Invalid local line index");
        order.extend_from_slice(&index.to_le_bytes());
    }
    let mut out=(state.dictionary.len() as u32).to_le_bytes().to_vec();
    out.extend(hashes);out.extend(order);
    Ok(out)
}
fn unpacked(hash:String,binary:bool,bytes:Vec<u8>)->rusqlite::Result<FileState> {
    let Some(header)=bytes.get(..4) else {return Err(rusqlite::Error::InvalidQuery);};
    let count=u32::from_le_bytes(header.try_into().map_err(|_|rusqlite::Error::InvalidQuery)?) as usize;
    let end=4+count.checked_mul(32).ok_or(rusqlite::Error::InvalidQuery)?;
    if end>bytes.len()||(bytes.len()-end)%4!=0 {return Err(rusqlite::Error::InvalidQuery);}
    let dictionary=bytes[4..end].chunks_exact(32)
        .map(|line|line.iter().map(|b|format!("{b:02x}")).collect::<String>()).collect::<Vec<_>>();
    let order=bytes[end..].chunks_exact(4).map(|index| {
        let index=u32::from_le_bytes(index.try_into().map_err(|_|rusqlite::Error::InvalidQuery)?);
        if index as usize>=dictionary.len() {return Err(rusqlite::Error::InvalidQuery);}
        Ok(index)
    }).collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(FileState {hash,binary,dictionary,order})
}
pub(crate) const DDL:&str="CREATE TABLE statistics_sessions(
    session_id TEXT PRIMARY KEY,
    command_id TEXT NOT NULL REFERENCES commands(id) ON DELETE CASCADE,
    parent_session_id TEXT,
    source_order INTEGER NOT NULL,
    after_sequence INTEGER NOT NULL DEFAULT 0,
    next_read_ms INTEGER NOT NULL DEFAULT 0,
    children_cursor TEXT,
    caught_up_ms INTEGER NOT NULL DEFAULT 0,
    final_after_path TEXT NOT NULL DEFAULT '',
    final_page INTEGER NOT NULL DEFAULT 0,
    final_done INTEGER NOT NULL DEFAULT 0
);";

pub(crate) struct Session {
    pub id:String,
    pub command:CommandId,
    pub parent:Option<String>,
    pub after:u64,
    pub caught_up:u64,
    pub children_cursor:Option<String>,
    pub final_after:String,
    pub final_page:u64,
    pub final_done:bool,
    pub import_error:String,
    pub import_registration:String,
}

// Match the journal's existing exact, sortable representation of u64 values.
// Rebuild transactionally so already queued statistics keep their cursors.
pub(super) fn migrate_unsigned(tx:&rusqlite::Transaction<'_>)->Result<()> {
    tx.execute_batch("ALTER TABLE statistics_sessions RENAME TO statistics_sessions_v34;
        CREATE TABLE statistics_sessions(
            session_id TEXT PRIMARY KEY,
            command_id TEXT NOT NULL REFERENCES commands(id) ON DELETE CASCADE,
            parent_session_id TEXT,
            source_order TEXT NOT NULL,
            after_sequence TEXT NOT NULL DEFAULT '00000000000000000000',
            next_read_ms TEXT NOT NULL DEFAULT '00000000000000000000',
            children_cursor TEXT,
            caught_up_ms TEXT NOT NULL DEFAULT '00000000000000000000',
            final_after_path TEXT NOT NULL DEFAULT '',
            final_page TEXT NOT NULL DEFAULT '00000000000000000000',
            final_done INTEGER NOT NULL DEFAULT 0
        );
        INSERT INTO statistics_sessions
        SELECT session_id,command_id,parent_session_id,printf('%020d',source_order),
            printf('%020d',after_sequence),printf('%020d',next_read_ms),children_cursor,
            printf('%020d',caught_up_ms),final_after_path,printf('%020d',final_page),final_done
        FROM statistics_sessions_v34;
        DROP TABLE statistics_sessions_v34;")?;
    Ok(())
}

pub(super) fn enqueue(tx:&rusqlite::Transaction<'_>,record:&Record)->Result<()> {
    if record.inputs_purged || !record.agent.as_ref().is_some_and(|a|a.prompt_attempted) {return Ok(());}
    tx.execute("INSERT INTO statistics_sessions(session_id,command_id,parent_session_id,source_order)
        VALUES(?1,?2,NULL,?3) ON CONFLICT(session_id) DO UPDATE SET command_id=excluded.command_id,
        source_order=excluded.source_order,next_read_ms='00000000000000000000',
        import_error='',
        import_registration='',
        caught_up_ms='00000000000000000000',final_after_path='',final_page='00000000000000000000',final_done=0
        WHERE excluded.source_order>statistics_sessions.source_order",
        params![record.command.session_id(),record.command.id.to_string(),unsigned(record.command.created_unix_ms)])?;
    Ok(())
}

impl Journal {
    pub(crate) fn statistics_discover(&self)->Result<()> {
        self.write(|tx| {
            let after:i64=tx.query_row("SELECT after_rowid FROM statistics_discovery WHERE singleton=1",[],|row|row.get(0))?;
            let rows=tx.prepare("SELECT c.rowid,c.id,c.inputs_purged,COALESCE(a.prompt_attempted,0),
                    COALESCE(i.agent_continuation_root,c.id),i.created_unix_ms
                FROM commands c JOIN command_inputs i ON i.command_id=c.id
                LEFT JOIN agent_executions a ON a.command_id=c.id WHERE c.rowid>?1 ORDER BY c.rowid LIMIT 16")?
                .query_map([after],|row|Ok((row.get::<_,i64>(0)?,row.get::<_,String>(1)?,row.get::<_,bool>(2)?,
                    row.get::<_,bool>(3)?,row.get::<_,String>(4)?,row.get::<_,String>(5)?)))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            for (rowid,id,purged,prompted,root,created) in rows {
                if !purged&&prompted {
                    let session=agent_session_id(root.parse()?);
                    tx.execute("INSERT INTO statistics_sessions(session_id,command_id,parent_session_id,source_order)
                        VALUES(?1,?2,NULL,?3) ON CONFLICT(session_id) DO UPDATE SET command_id=excluded.command_id,
                        source_order=excluded.source_order,next_read_ms='00000000000000000000',caught_up_ms='00000000000000000000',
                        final_after_path='',final_page='00000000000000000000',final_done=0,import_error='',import_registration=''
                        WHERE excluded.source_order>statistics_sessions.source_order",
                        params![session,id,unsigned(created.parse()?)])?;
                }
                tx.execute("UPDATE statistics_discovery SET after_rowid=?1 WHERE singleton=1",[rowid])?;
            }
            Ok(())
        })
    }
    pub(crate) fn statistics_import_blocked(&self,session:&str,registration:RegistrationId,error:&str)->Result<()> {
        self.write(|tx| {
            tx.execute("UPDATE statistics_sessions SET next_read_ms=?2,import_error=?3,import_registration=?4 WHERE session_id=?1",
                params![session,unsigned(u64::MAX),error,registration.to_string()])?;
            Ok(())
        })
    }
    pub(crate) fn statistics_import_resumed(&self,session:&str)->Result<()> {
        self.write(|tx| {
            tx.execute("UPDATE statistics_sessions SET next_read_ms='00000000000000000000',import_error='',import_registration='' WHERE session_id=?1",[session])?;
            Ok(())
        })
    }
    pub(crate) fn statistics_enqueue_source(&self,command:&RunnerCommand,session:&str,parent:Option<&str>)->Result<()> {
        self.write(|tx| {
            tx.execute("INSERT INTO statistics_sessions(session_id,command_id,parent_session_id,source_order)
                VALUES(?1,?2,?3,?4) ON CONFLICT(session_id) DO NOTHING",
                params![session,command.id.to_string(),parent,unsigned(command.created_unix_ms)])?;
            Ok(())
        })
    }
    pub(crate) fn measure_statistics(&self,command:&RunnerCommand,events:&[NativeStatisticEvent])
        ->Result<(Vec<MeasuredEvent>,Vec<FileSummary>)> {
        reduction::measure(self,command,events)
    }
    #[cfg(test)]
    pub(crate) fn statistics_cursor(&self,session:&str)->Result<u64> {
        let value:Option<String>=self.db.query_row("SELECT after_sequence FROM statistics_sessions WHERE session_id=?1",
            [session],|r|r.get(0)).optional()?;
        value.map(|value|value.parse().map_err(Into::into)).unwrap_or(Ok(0))
    }
    #[cfg(test)]
    pub(crate) fn statistics_flushed(&self,command:&RunnerCommand,session:&str,parent:Option<&str>,after:u64)->Result<()> {
        let now=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_millis() as u64;
        self.write(|tx|{
            tx.execute("INSERT INTO statistics_sessions(session_id,command_id,parent_session_id,source_order,after_sequence,caught_up_ms)
                VALUES(?1,?2,?3,?4,?5,?6) ON CONFLICT(session_id) DO UPDATE SET
                after_sequence=MAX(statistics_sessions.after_sequence,excluded.after_sequence),
                caught_up_ms=MAX(statistics_sessions.caught_up_ms,excluded.caught_up_ms)",
                params![session,command.id.to_string(),parent,unsigned(command.created_unix_ms),unsigned(after),unsigned(now)])?;
            Ok(())
        })
    }
    pub(crate) fn statistics_retired(&self,session:&str)->Result<()> {
        self.write(|tx|{
            tx.execute("UPDATE statistics_sessions SET next_read_ms=?2 WHERE session_id=?1",params![session,unsigned(u64::MAX)])?;
            Ok(())
        })
    }
    pub(crate) fn statistics_retire_command(&self,command:CommandId)->Result<()> {
        self.write(|tx| {
            tx.execute("UPDATE statistics_sessions SET next_read_ms=?2,import_error='',import_registration=''
                WHERE command_id=?1",params![command.to_string(),unsigned(u64::MAX)])?;
            Ok(())
        })
    }
    pub(crate) fn statistics_session(&self,now:u64)->Result<Option<Session>> {
        Ok(self.db.query_row("SELECT session_id,command_id,parent_session_id,after_sequence,children_cursor,final_after_path,final_page,final_done,import_error,import_registration,caught_up_ms
            FROM statistics_sessions WHERE next_read_ms<=?1 OR import_error<>'' ORDER BY next_read_ms,session_id LIMIT 1",[unsigned(now)],|r|{
                let id:String=r.get(1)?;
                Ok(Session {id:r.get(0)?,command:id.parse().map_err(|_|rusqlite::Error::InvalidQuery)?,
                    parent:r.get(2)?,after:read_unsigned(r,3)?,children_cursor:r.get(4)?,final_after:r.get(5)?,
                     final_page:read_unsigned(r,6)?,final_done:r.get(7)?,import_error:r.get(8)?,import_registration:r.get(9)?,caught_up:read_unsigned(r,10)?})
            }).optional()?)
    }
    pub(crate) fn statistics_progress(&self,session:&Session,record:&Record,after:u64,next:u64,
        children:&[serde_json::Value],cursor:Option<&str>,caught_up:u64)->Result<()> {
        self.write(|tx|{
            for child in children {
                let id=child["id"].as_str().context("Statistics child ID missing")?;
                ensure!(child["parentID"].as_str()==Some(session.id.as_str()),"Statistics child parent differs");
                tx.execute("INSERT INTO statistics_sessions(session_id,command_id,parent_session_id,source_order)
                    VALUES(?1,?2,?3,?4) ON CONFLICT(session_id) DO UPDATE SET command_id=excluded.command_id,
                    source_order=excluded.source_order WHERE excluded.source_order>statistics_sessions.source_order",
                    params![id,record.command.id.to_string(),session.id,unsigned(record.command.created_unix_ms)])?;
            }
            tx.execute("UPDATE statistics_sessions SET after_sequence=MAX(after_sequence,?2),next_read_ms=?3,
                children_cursor=?4,caught_up_ms=MAX(caught_up_ms,?5) WHERE session_id=?1",
                params![session.id,unsigned(after),unsigned(next),cursor,unsigned(caught_up)])?;
            Ok(())
        })
    }
    pub(crate) fn statistics_can_finalize(&self,command:CommandId,at:u64)->Result<bool> {
        Ok(!self.db.query_row("SELECT EXISTS(SELECT 1 FROM statistics_sessions WHERE command_id=?1
            AND (caught_up_ms<?2 OR children_cursor IS NOT NULL))",params![command.to_string(),unsigned(at)],|r|r.get::<_,bool>(0))?)
    }
    pub(crate) fn statistics_final_progress(&self,session:&Session,path:&str,done:bool)->Result<()> {
        self.write(|tx|{
            let page:u64=tx.query_row("SELECT final_page FROM statistics_sessions WHERE session_id=?1 AND command_id=?2",
                params![session.id,session.command.to_string()],|r|read_unsigned(r,0))?;
            let next=page.checked_add(1).context("Statistics final page counter exhausted")?;
            tx.execute("UPDATE statistics_sessions SET final_after_path=?2,final_page=?5,final_done=?3
                WHERE session_id=?1 AND command_id=?4",params![session.id,path,done,session.command.to_string(),unsigned(next)])?;
            Ok(())
        })
    }
}

fn read_ledger(tx:&rusqlite::Connection,scope:&str,path:&str)->Result<Option<LocalFileLedger>> {
    Ok(tx.query_row("SELECT f.initial_order,f.initial_exists,i.hash,i.binary,i.lines,
        f.latest_order,f.latest_exists,l.hash,l.binary,l.lines,f.revision
        FROM statistics_local_files f LEFT JOIN statistics_local_states i ON i.hash=f.initial_hash
        JOIN statistics_local_states l ON l.hash=f.latest_hash WHERE f.scope=?1 AND f.path=?2",params![scope,path],|row| {
        let initial=if let Some(order)=row.get::<_,Option<String>>(0)? {
            Some((order,row.get(1)?,unpacked(row.get(2)?,row.get(3)?,row.get(4)?)?))
        } else {None};
        Ok(LocalFileLedger {initial,latest:(row.get(5)?,row.get(6)?,unpacked(row.get(7)?,row.get(8)?,row.get(9)?)?),
            revision:read_unsigned(row,10)?})
    }).optional()?)
}

fn read_unsigned(row:&rusqlite::Row<'_>,column:usize)->rusqlite::Result<u64> {
    row.get::<_,String>(column)?.parse().map_err(|error|
        rusqlite::Error::FromSqlConversionFailure(column,rusqlite::types::Type::Text,Box::new(error)))
}

#[cfg(test)]
mod measurement_tests {
    use super::*;
    #[test]
    fn statistics_local_state_survives_restart_reordering_and_repeated_delivery_without_history_copies() {
        let directory=tempfile::tempdir().unwrap();
        let runner=RunnerId::new();
        let path=directory.path().join("journal");
        let command:RunnerCommand=serde_json::from_value(serde_json::json!({
            "id":CommandId::new(),"stream_id":StreamId::new(),"runner_id":runner,
            "ownership_epoch":1,"kind":"run_agent","state":"pending","created_unix_ms":1
        })).unwrap();
        let event=|sequence,before:&[u8],after:&[u8]| NativeStatisticEvent {
            sequence,at_ms:sequence,kind:"session.file.boundary".into(),origin:String::new(),
            tool_id:Some(format!("tool-{sequence}")),wait_id:None,file_order:sequence*1000,message_id:None,missing_files:false,
            files:vec![factory_core::statistics_native::NativeStatisticFile {path:"a.rs".into(),
                before:before.into(),after:after.into(),states:None,before_exists:true,after_exists:true,complete:true}],
        };
        let edit=event(1,b"user\n",b"user\nagent\n");
        let mut compact_edit=edit.clone();
        compact_edit.files[0].states=Some((FileState::from_bytes(b"user\n"),FileState::from_bytes(b"user\nagent\n")));
        compact_edit.files[0].before.clear();compact_edit.files[0].after.clear();
        let revert=event(2,b"user\nagent\n",b"user\n");
        let journal=Journal::open(&path,"http://test",runner).unwrap();
        let (measured,_)=journal.measure_statistics(&command,&[revert.clone()]).unwrap();
        assert_eq!((measured[0].files[0].added,measured[0].files[0].removed),(0,1));
        drop(journal);
        let journal=Journal::open(&path,"http://test",runner).unwrap();
        let (_,summaries)=journal.measure_statistics(&command,&[edit.clone()]).unwrap();
        assert_eq!((summaries[0].added,summaries[0].removed),(0,0));
        let (_,replayed)=journal.measure_statistics(&command,&[edit,revert]).unwrap();
        assert_eq!(summaries,replayed);
        let (_,compact_replay)=journal.measure_statistics(&command,&[compact_edit]).unwrap();
        assert_eq!(summaries,compact_replay);
        let states:u64=journal.db.query_row("SELECT COUNT(*) FROM statistics_local_states",[],|row|row.get(0)).unwrap();
        assert_eq!(states,1,"Only live baseline/endpoints remain; reverted intermediate states are not backups");
        let text=serde_json::to_string(&measured).unwrap();
        for forbidden in ["\"before\"","\"after\"","\"states\"","\"lines\"","user\\n","agent\\n"] {assert!(!text.contains(forbidden));}
        let repeated=FileState::from_bytes("same\n".repeat(1000).as_bytes());
        let bytes=packed(&repeated).unwrap();
        assert!(bytes.len()<5000);
        assert_eq!(unpacked(repeated.hash.clone(),repeated.binary,bytes).unwrap(),repeated);
    }
}
