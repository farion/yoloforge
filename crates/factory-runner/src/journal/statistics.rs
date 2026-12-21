use super::*;
use super::executions::unsigned;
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
    pub children_cursor:Option<String>,
    pub final_after:String,
    pub final_page:u64,
    pub final_done:bool,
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
        caught_up_ms='00000000000000000000',final_after_path='',final_page='00000000000000000000',final_done=0
        WHERE excluded.source_order>statistics_sessions.source_order",
        params![record.command.session_id(),record.command.id.to_string(),unsigned(record.command.created_unix_ms)])?;
    Ok(())
}

impl Journal {
    pub(crate) fn statistics_cursor(&self,session:&str)->Result<u64> {
        let value:Option<String>=self.db.query_row("SELECT after_sequence FROM statistics_sessions WHERE session_id=?1",
            [session],|r|r.get(0)).optional()?;
        value.map(|value|value.parse().map_err(Into::into)).unwrap_or(Ok(0))
    }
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
    pub(crate) fn statistics_session(&self,now:u64)->Result<Option<Session>> {
        Ok(self.db.query_row("SELECT session_id,command_id,parent_session_id,after_sequence,children_cursor,final_after_path,final_page,final_done
            FROM statistics_sessions WHERE next_read_ms<=?1 ORDER BY next_read_ms,session_id LIMIT 1",[unsigned(now)],|r|{
                let id:String=r.get(1)?;
                Ok(Session {id:r.get(0)?,command:id.parse().map_err(|_|rusqlite::Error::InvalidQuery)?,
                    parent:r.get(2)?,after:read_unsigned(r,3)?,children_cursor:r.get(4)?,final_after:r.get(5)?,
                    final_page:read_unsigned(r,6)?,final_done:r.get(7)?})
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

fn read_unsigned(row:&rusqlite::Row<'_>,column:usize)->rusqlite::Result<u64> {
    row.get::<_,String>(column)?.parse().map_err(|error|
        rusqlite::Error::FromSqlConversionFailure(column,rusqlite::types::Type::Text,Box::new(error)))
}
