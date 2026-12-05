//! Latest durably observed session excerpt; messages retain their exact order.
use super::Record;
use anyhow::{ensure,Context,Result};
use factory_core::*;
use rusqlite::{params,Connection,OptionalExtension,Transaction};

pub(super) const DDL:&str=include_str!("observations.sql");

pub(super) fn load(db:&Connection,id:CommandId)->Result<Option<SessionExcerpt>> {
    let value=db.query_row("SELECT session_id,session_title,activity,revision,captured_ms,older_omitted
        FROM session_observations WHERE command_id=?1",[id.to_string()],|r| {
        Ok(SessionExcerpt {
            session_id:r.get(0)?,session_title:r.get(1)?,activity:r.get(2)?,
            revision:Revision(r.get::<_,String>(3)?.parse().map_err(|_|rusqlite::Error::InvalidQuery)?),
            captured_unix_ms:r.get::<_,String>(4)?.parse().map_err(|_|rusqlite::Error::InvalidQuery)?,
            older_omitted:r.get(5)?,messages:vec![],
        })
    }).optional()?;
    let Some(mut value)=value else {return Ok(None)};
    let mut statement=db.prepare("SELECT position,message_id,kind,text,truncated FROM session_observation_messages
        WHERE command_id=?1 ORDER BY position")?;
    for row in statement.query_map([id.to_string()],|r|Ok((r.get::<_,u64>(0)?,ExcerptMessage {
        id:r.get(1)?,kind:r.get(2)?,text:r.get(3)?,truncated:r.get(4)?,
    })))? {
        let (position,message)=row?;
        ensure!(position==value.messages.len() as u64,
            "Session observation {id} has a message-order gap; restore the original journal");
        value.messages.push(message);
    }
    Ok(Some(value))
}

pub(super) fn save(tx:&Transaction<'_>,record:&Record)->Result<()> {
    let old=load(tx,record.command.id)?;
    let Some(value)=&record.excerpt else {
        ensure!(old.is_none(),"A stale command save cannot remove its session observation; reload the committed command");
        return Ok(());
    };
    if let Some(old)=old {
        ensure!(old.session_id==value.session_id && old.revision.0<=value.revision.0,
            "Session identity or observation revision changed; reload the committed command before retrying");
        if old.revision==value.revision {
            ensure!(&old==value,"Observation revision reused with different messages; restore its original evidence");
            return Ok(());
        }
    }
    let id=record.command.id.to_string();
    tx.execute("INSERT INTO session_observations(command_id,session_id,session_title,activity,revision,captured_ms,older_omitted)
        VALUES(?1,?2,?3,?4,?5,?6,?7) ON CONFLICT(command_id) DO UPDATE SET
        session_id=excluded.session_id,session_title=excluded.session_title,activity=excluded.activity,
        revision=excluded.revision,captured_ms=excluded.captured_ms,older_omitted=excluded.older_omitted",
        params![id,value.session_id,value.session_title,value.activity,value.revision.0.to_string(),
            value.captured_unix_ms.to_string(),value.older_omitted])?;
    tx.execute("DELETE FROM session_observation_messages WHERE command_id=?1",[&id])?;
    for (position,message) in value.messages.iter().enumerate() {
        tx.execute("INSERT INTO session_observation_messages(command_id,position,message_id,kind,text,truncated)
            VALUES(?1,?2,?3,?4,?5,?6)",params![id,position as i64,message.id,message.kind,message.text,message.truncated])?;
    }
    Ok(())
}

pub(super) fn migrate(tx:&Transaction<'_>)->Result<()> {
    tx.execute_batch(DDL)?;
    let mut after=String::new();
    loop {
        let mut statement=tx.prepare("SELECT id FROM commands WHERE id>?1 ORDER BY id LIMIT 16")?;
        let ids=statement.query_map([&after],|r|r.get::<_,String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
        if ids.is_empty() {break;}
        for id in ids {
            let mut raw=super::storage::load_record_value(tx,&id)?.context("Legacy command record missing")?;
            let record:Record=serde_json::from_value(raw.clone()).with_context(||format!(
                "Unsupported session observation in command {id}; add a typed adapter before migration"))?;
            ensure!(record.command.id.to_string()==id,"Session observation command identity differs: {id}");
            save(tx,&record)?;
            ensure!(load(tx,record.command.id)?==record.excerpt,"Session observation round-trip differs for {id}");
            raw.as_object_mut().context("Invalid record")?.remove("excerpt");
            super::storage::replace_record_nodes(tx,&id,&raw)?;
            after=id;
        }
    }
    tx.execute_batch("PRAGMA user_version=17")?;
    Ok(())
}
