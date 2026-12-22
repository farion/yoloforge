use super::*;
use factory_core::conversation_order::{position,ArchiveOrderRepair,ArchiveOrderReport};

pub(super) fn root(tx:&Transaction<'_>,id:CommandId)->Result<(String,u64)> {
    Ok(tx.query_row("SELECT root.id,root.rowid FROM command_agents ca
        JOIN commands root ON root.id=COALESCE(ca.continuation_root,ca.command_id) WHERE ca.command_id=$1",
        [id.to_string()],|r|Ok((r.get(0)?,r.get(1)?)))?)
}

pub(super) fn track(tx:&Transaction<'_>,id:CommandId,child:&str,mid:&str,sequence:u64)->Result<()> {
    tx.execute("INSERT INTO archive_conversation_messages(command_id,child_id,message_id,identity_sequence,content_sequence)
        VALUES($1,$2,$3,$4,$4) ON CONFLICT(command_id,child_id,message_id) DO UPDATE
        SET content_sequence=excluded.content_sequence",params![id.to_string(),child,mid,sequence])?;
    Ok(())
}

pub(super) fn save(tx:&Transaction<'_>,id:CommandId,child:&str,mid:&str,native:u64,after:bool,captured:bool)->Result<()> {
    let (root,ordinal)=root(tx,id)?;
    if position(ordinal,native,after).is_none() {return Err(StoreError::Invalid("Native conversation position exceeds range"));}
    let previous:Option<(u64,bool,bool)>=tx.query_row("SELECT native_position,after_native,captured_order
        FROM archive_conversation_order WHERE root_id=$1 AND child_id=$2 AND message_id=$3",
        params![root,child,mid],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).optional()?;
    if let Some(previous)=previous {
        if previous==(native,after,captured) || !previous.2 && captured {return Ok(());}
        if !previous.2 && !captured && !previous.1 {
            return Err(StoreError::Invalid("Native conversation sequence changed for an existing message"));
        }
    }
    // A native key supersedes an old complete local capture, never vice versa.
    // Unchanged observations allocate no revision/cursor and no duplicate data.
    tx.execute("INSERT INTO archive_conversation_order(root_id,child_id,message_id,native_position,after_native,captured_order,changed_sequence)
        VALUES($1,$2,$3,$4,$5,$6,nextval(pg_get_serial_sequence('archive_messages','sequence')))
        ON CONFLICT(root_id,child_id,message_id) DO UPDATE SET native_position=excluded.native_position,
            after_native=excluded.after_native,captured_order=excluded.captured_order,changed_sequence=excluded.changed_sequence
        WHERE (archive_conversation_order.captured_order OR NOT excluded.captured_order)
          AND (archive_conversation_order.native_position,archive_conversation_order.after_native,archive_conversation_order.captured_order)
              IS DISTINCT FROM (excluded.native_position,excluded.after_native,excluded.captured_order)",
        params![root,child,mid,native,after,captured])?;
    Ok(())
}

/// Factory notices belong after their own native turn, not after whichever
/// later turn happened to be present when the final scan was transferred.
pub(super) fn publications(tx:&Transaction<'_>,root_id:&str)->Result<()> {
    let notices=tx.prepare("SELECT DISTINCT h.command_id,h.message_id FROM archive_conversation_messages h
        JOIN command_agents ca ON ca.command_id=h.command_id JOIN archive_native n ON n.sequence=h.content_sequence
        WHERE COALESCE(ca.continuation_root,ca.command_id)=$1 AND h.child_id=''
            AND n.type_utf8=convert_to($2,'UTF8')")?.query_map(params![root_id,PUBLICATION_ARCHIVE_TYPE],
            |r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?)))?.collect::<pg::Result<Vec<_>>>()?;
    for (command,mid) in notices {
        let id:CommandId=command.parse().map_err(|_|StoreError::Internal)?;
        let start:Option<u64>=tx.query_row("SELECT native_position FROM archive_conversation_order
            WHERE root_id=$1 AND child_id='' AND message_id=$2",params![root_id,agent_message_id(id)],|r|r.get(0)).optional()?;
        let Some(start)=start else {continue;};
        let boundaries=tx.prepare("SELECT o.native_position FROM archive_conversation_order o
            WHERE o.root_id=$1 AND o.child_id='' AND o.native_position>$2 AND NOT o.after_native
                AND EXISTS(SELECT 1 FROM archive_conversation_messages h JOIN archive_native n ON n.sequence=h.content_sequence
                    WHERE h.message_id=o.message_id AND n.type_utf8=convert_to('idle','UTF8'))
            ORDER BY o.native_position LIMIT 1")?.query_map(params![root_id,start],|r|r.get::<_,u64>(0))?
            .collect::<pg::Result<Vec<_>>>()?;
        if let Some(end)=factory_core::conversation_order::publication_boundary(start,boundaries) {save(tx,id,"",&mid,end,true,false)?;}
    }
    Ok(())
}
/// Remove the private transport envelope before native-content fingerprinting.
pub(super) fn capture(tx:&Transaction<'_>,id:CommandId,child:&str,message:&mut serde_json::Value)->Result<()> {
    let mid=message["id"].as_str().ok_or(StoreError::Invalid("Missing native identity"))?.to_owned();
    if let Some(native)=factory_core::conversation_order::unwrap(message).map_err(StoreError::Invalid)? {
        save(tx,id,child,&mid,native,false,false)?;
    } else if message["type"]!=PUBLICATION_ARCHIVE_TYPE {
        let (root,_)=root(tx,id)?;
        tx.execute("INSERT INTO archive_order_repairs(root_id,child_id)
            SELECT $1,$2 WHERE NOT EXISTS(SELECT 1 FROM archive_conversation_order
                WHERE root_id=$1 AND child_id=$2 AND message_id=$3) ON CONFLICT DO NOTHING",params![root,child,mid])?;
    }
    Ok(())
}

/// Header-only native order. No bodies, clocks, network I/O or live projection.
/// `anchor` identifies a message; even a repaired position cannot invalidate it.
pub(super) fn headers(tx:&Transaction<'_>,sources:&[String],child:Option<&str>,after:Option<u64>,before:Option<u64>,latest_content:u64)
    ->Result<(Vec<(u64,u64,u64,usize,u64,u64)>,u64)> {
    let base="WITH versions AS (
        SELECT a.sequence,a.sample_revision,a.captured_unix_ms,a.estimated_bytes,a.message_id,
            COALESCE(ca.continuation_root,ca.command_id) root_id,
            MIN(h.identity_sequence) OVER(PARTITION BY a.message_id) identity,
            ROW_NUMBER() OVER(PARTITION BY a.message_id ORDER BY a.sequence DESC) version
        FROM archive_conversation_messages h JOIN archive_messages a ON a.sequence=h.content_sequence
        JOIN command_agents ca ON ca.command_id=h.command_id
        WHERE h.command_id=ANY($1::text[]) AND h.child_id=$2
    ), current AS (
        SELECT v.*,COALESCE(root.rowid*4294967296+(o.native_position+1)*2+o.after_native::int,v.identity) position,
            COALESCE(o.changed_sequence,0) changed_sequence
        FROM versions v JOIN commands root ON root.id=v.root_id
        LEFT JOIN archive_conversation_order o ON o.root_id=v.root_id AND o.child_id=$2 AND o.message_id=v.message_id
        WHERE v.version=1
    )";
    let latest_order:u64=tx.query_row("SELECT COALESCE(MAX(latest.changed_sequence),0)
        FROM unnest($1::text[]) source(command_id)
        JOIN command_agents ca ON ca.command_id=source.command_id
        CROSS JOIN LATERAL (SELECT changed_sequence FROM archive_conversation_order o
            WHERE o.root_id=COALESCE(ca.continuation_root,ca.command_id) AND o.child_id=$2
                AND EXISTS(SELECT 1 FROM archive_conversation_messages h
                    WHERE h.command_id=source.command_id AND h.child_id=$2 AND h.message_id=o.message_id)
            ORDER BY changed_sequence DESC LIMIT 1) latest",
        params![sources.to_vec(),child.unwrap_or("")],|r|r.get(0))?;
    let latest=latest_content.max(latest_order);
    let (sql,cursor)=if let Some(after)=after {
        (format!("{base}, changes AS (
            SELECT a.sequence event_sequence,a.message_id FROM archive_messages a
                WHERE a.command_id=ANY($1::text[]) AND COALESCE(a.child_session_id,'')=$2 AND a.sequence>$3
            UNION ALL SELECT changed_sequence,message_id FROM current WHERE changed_sequence>$3
        ) SELECT c.sequence,c.sample_revision,c.captured_unix_ms,c.estimated_bytes,c.position,e.event_sequence
            FROM changes e JOIN current c ON c.message_id=e.message_id
            ORDER BY e.event_sequence LIMIT 33"),after)
    } else {
        (format!("{base} SELECT sequence,sample_revision,captured_unix_ms,estimated_bytes,position,identity
            FROM current WHERE $3=9223372036854775807 OR (position,message_id)<
                (SELECT c.position,c.message_id FROM current c JOIN archive_messages anchor ON anchor.message_id=c.message_id
                    WHERE anchor.sequence=$3 AND anchor.command_id=ANY($1::text[]) LIMIT 1)
            ORDER BY position DESC,message_id DESC LIMIT 33"),before.unwrap_or(i64::MAX as u64))
    };
    let rows=tx.prepare(&sql)?.query_map(params![sources.to_vec(),child.unwrap_or(""),cursor],|r|Ok((
        r.get(0)?,r.get(1)?,r.get(2)?,r.get::<_,i32>(3)?.max(0) as usize,r.get(4)?,r.get(5)?
    )))?.collect::<pg::Result<Vec<_>>>()?;
    Ok((rows,latest))
}

impl Store {
    pub fn pending_archive_order(&self,runner:RunnerId)->Result<Option<ArchiveOrderRepair>> {
        let db=self.0.read().map_err(|_|StoreError::Internal)?;
        let job:Option<(String,String,String)>=db.query_row("SELECT q.root_id,q.child_id,c.id FROM archive_order_repairs q
            CROSS JOIN LATERAL (SELECT c.id FROM commands c JOIN command_agents ca ON ca.command_id=c.id
                WHERE COALESCE(ca.continuation_root,ca.command_id)=q.root_id AND c.runner_id=$1
                ORDER BY c.rowid DESC LIMIT 1) c
            WHERE q.retry_after_ms<=$2 ORDER BY q.retry_after_ms,q.root_id,q.child_id LIMIT 1",
            params![runner.to_string(),super::super::unix_ms()],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).optional()?;
        let Some((root,child,command))=job else {return Ok(None);};
        let ids=db.prepare("SELECT DISTINCT a.message_id FROM archive_messages a JOIN command_agents ca ON ca.command_id=a.command_id
            JOIN archive_native n ON n.sequence=a.sequence
            WHERE COALESCE(ca.continuation_root,ca.command_id)=$1 AND COALESCE(a.child_session_id,'')=$2
                AND n.type_utf8 IS DISTINCT FROM convert_to($3,'UTF8')
                AND NOT EXISTS(SELECT 1 FROM archive_conversation_order o
                    WHERE o.root_id=$1 AND o.child_id=$2 AND o.message_id=a.message_id)
            ORDER BY a.message_id LIMIT 32")?.query_map(params![root,child,PUBLICATION_ARCHIVE_TYPE],|r|r.get(0))?
            .collect::<pg::Result<Vec<String>>>()?;
        let id:CommandId=command.parse().map_err(|_|StoreError::Internal)?;
        Ok(Some(ArchiveOrderRepair {command_id:id,session_id:if child.is_empty() {
            format!("ses_factory_{}",root.replace('-',""))
        }else {child},message_ids:ids}))
    }

    pub fn report_archive_order(&self,runner:RunnerId,id:CommandId,body:ArchiveOrderReport)->Result<bool> {
        if body.positions.len()>32 || body.error.as_ref().is_some_and(|s|s.len()>4096) {return Err(StoreError::Invalid("Invalid native order report"));}
        let mut db=self.0.get().map_err(|_|StoreError::Internal)?;
        let tx=db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let owner:String=tx.query_row("SELECT runner_id FROM commands WHERE id=$1",[id.to_string()],|r|r.get(0))?;
        if owner!=runner.to_string() {return Err(StoreError::WorkConflict);}
        let (root,_)=root(&tx,id)?;
        let root_session=format!("ses_factory_{}",root.replace('-',""));
        let child=if body.session_id==root_session {""} else {
            if !super::archive::valid_child_session_id(&body.session_id) ||
                !tx.query_row("SELECT EXISTS(SELECT 1 FROM archive_subagents s JOIN command_agents ca ON ca.command_id=s.command_id
                    WHERE COALESCE(ca.continuation_root,ca.command_id)=$1 AND s.session_id=$2)",
                    params![root,body.session_id],|r|r.get::<_,bool>(0))? {return Err(StoreError::Invalid("Foreign native order session"));}
            &body.session_id
        };
        for (mid,native) in &body.positions {
            let exists:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM archive_messages a JOIN command_agents ca ON ca.command_id=a.command_id
                WHERE COALESCE(ca.continuation_root,ca.command_id)=$1 AND COALESCE(a.child_session_id,'')=$2 AND a.message_id=$3)",
                params![root,child,mid],|r|r.get(0))?;
            if !exists {return Err(StoreError::Invalid("Foreign native order message"));}
            save(&tx,id,child,mid,*native,false,body.captured_order)?;
        }
        publications(&tx,&root)?;
        if let Some(error)=body.error {
            tx.execute("UPDATE archive_order_repairs SET retry_after_ms=$3,last_error=$4 WHERE root_id=$1 AND child_id=$2",
                params![root,child,super::super::unix_ms()+3_600_000,error])?;
        } else if body.positions.is_empty() {
            tx.execute("DELETE FROM archive_order_repairs WHERE root_id=$1 AND child_id=$2",params![root,child])?;
        }
        tx.commit()?;
        Ok(true)
    }
}

#[test]
fn stateless_order_query_separates_identity_update_cursor_and_native_position() {
    let source=include_str!("conversation_order.rs");
    let headers=source.split("pub(super) fn headers").nth(1).unwrap().split("impl Store").next().unwrap();
    assert!(headers.contains("o.native_position"));
    assert!(headers.contains("anchor.sequence=$3"));
    assert!(headers.contains("event_sequence"));
    assert!(!headers.contains("time_created"));
}
