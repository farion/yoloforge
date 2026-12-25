//! Fixed relational native message storage, shared layout with the runner.
use super::*;
use factory_core::native_archive::{ArchiveColumn, ArchiveKind as K, ArchiveTable, NativeArchiveMessage, TABLES, LEGACY_TABLES};

#[cfg(test)]
#[path = "../../tests/unit/store/native_archive_tests.rs"]
mod tests;

fn invalid(message: impl std::fmt::Display) -> StoreError {
    eprintln!("Native archive adapter: {message}");
    StoreError::Invalid("Unsupported native archive adapter; diagnostic names command/message and missing adapter")
}
fn at<'a>(mut value:&'a serde_json::Value,path:&[&str])->Option<&'a serde_json::Value> {
    for key in path {value=value.get(*key)?;} Some(value)
}
fn at_mut<'a>(mut value:&'a mut serde_json::Value,path:&[&str])->Option<&'a mut serde_json::Value> {
    for key in path {value=value.get_mut(*key)?;} Some(value)
}
fn put(value:&mut serde_json::Value,path:&[&str],item:serde_json::Value) {
    if path.is_empty() {*value=item;return;}
    if !value.is_object() {*value=serde_json::json!({});}
    put(value.as_object_mut().unwrap().entry(path[0]).or_insert(serde_json::Value::Null),&path[1..],item);
}
fn cells(column:&ArchiveColumn)->Vec<(String,&'static str)> {
    let n=column.name;
    let mut out=vec![(format!("{n}_state"),"smallint")];
    if matches!(column.kind,K::Text|K::ObjectText|K::NumberText) {out.push((format!("{n}_utf8"),"bytea"));}
    if matches!(column.kind,K::Bool) {out.push((format!("{n}_value"),"boolean"));}
    if matches!(column.kind,K::Number|K::NumberText|K::ObjectNumber) {
        out.extend([(format!("{n}_signed"),"bigint"),(format!("{n}_unsigned"),"numeric"),
            (format!("{n}_real"),"double precision"),(format!("{n}_negative_zero"),"boolean")]);
    }
    out
}
fn encode(column:&ArchiveColumn,value:Option<&serde_json::Value>)->Vec<Option<String>> {
    let mut out=vec![None;cells(column).len()];
    let Some(value)=value else {out[0]=Some("0".into());return out;};
    if value.is_null() {out[0]=Some("1".into());return out;}
    out[0]=Some("2".into());
    match column.kind {
        K::Text=>out[1]=Some(value.as_str().unwrap().to_owned()),
        K::ObjectText if value.is_string()=>{
            out[0]=Some("3".into());out[1]=Some(value.as_str().unwrap().to_owned());
        }
        K::Bool=>out[1]=Some(value.as_bool().unwrap().to_string()),
        K::ObjectNumber if value.is_object()=>{},
        K::Number|K::NumberText|K::ObjectNumber=>{
            if matches!(column.kind,K::ObjectNumber) {out[0]=Some("3".into());}
            let base=if matches!(column.kind,K::NumberText) {2} else {1};
            if let Some(text)=value.as_str() {out[1]=Some(text.to_owned());}
            else if let Some(n)=value.as_i64() {out[base]=Some(n.to_string());}
            else if let Some(n)=value.as_u64() {out[base+1]=Some(n.to_string());}
            else {
                let real=value.as_f64().unwrap();
                out[base+2]=Some(real.to_string());
                if real==0.0 && real.is_sign_negative() {out[base+3]=Some("true".into());}
            }
        }
        _=>{},
    }
    out
}
#[derive(Clone)]
struct Record {sequence:u64,positions:Vec<i64>,value:serde_json::Value}

pub(super) fn save(tx:&Transaction<'_>,sequence:u64,value:&serde_json::Value)->Result<()> {
    save_batch(tx,&[(sequence,value)])
}

// Reuse the existing UNNEST writer across one bounded migration page. This is
// never a whole-history accumulator; runtime updates still pass one message.
fn save_batch(tx:&Transaction<'_>,messages:&[(u64,&serde_json::Value)])->Result<()> {
    if messages.len()>16 {return Err(StoreError::Invalid("Native archive batch exceeds 16 messages"));}
    if messages.is_empty() {return Ok(());}
    let messages=messages.iter().map(|(sequence,value)|NativeArchiveMessage::storage_from_wire(value)
        .map(|stored|(*sequence,stored)).map_err(invalid)).collect::<Result<Vec<_>>>()?;
    // Keep one owned storage tree. Child rows borrow their subtree instead of
    // cloning every nested tool payload once for each ancestor relation.
    struct WriteRecord<'a> {sequence:u64,positions:Vec<i64>,value:&'a serde_json::Value}
    let mut groups=Vec::<Vec<WriteRecord<'_>>>::new();
    for table in TABLES {
        let rows=if let Some(parent)=table.parent {
            let mut rows=vec![];
            for record in &groups[parent] {
                if let Some(items)=at(&record.value,table.path).and_then(serde_json::Value::as_array) {
                    for (pos,value) in items.iter().enumerate() {
                        let mut positions=record.positions.clone();
                        positions.push(i64::try_from(pos).map_err(invalid)?);
                        rows.push(WriteRecord {sequence:record.sequence,positions,value});
                    }
                }
            }
            rows
        } else {messages.iter().map(|(sequence,value)|WriteRecord {
            sequence:*sequence,positions:vec![],value}).collect()};
        groups.push(rows);
    }
    tx.execute("DELETE FROM archive_native WHERE sequence=ANY($1::bigint[])",
        [messages.iter().map(|(sequence,_)|sequence.to_string()).collect::<Vec<_>>()])?;
    for (table,rows) in TABLES.iter().zip(groups) {
        if rows.is_empty() {continue;}
        let mut names=vec!["sequence".to_owned()];
        let mut types=vec!["bigint"];
        if table.parent.is_none() {names.push("native_id_present".into());types.push("boolean");}
        for position in table.positions {names.push((*position).into());types.push("bigint");}
        for column in table.columns {
            for (name,ty) in cells(column) {names.push(name);types.push(ty);}
        }
        let mut arrays=vec![Vec::<Option<String>>::new();names.len()];
        for row in rows {
            let mut values=vec![Some(row.sequence.to_string())];
            if table.parent.is_none() {values.push(Some(row.value.get("id").is_some().to_string()));}
            values.extend(row.positions.into_iter().map(|p|Some(p.to_string())));
            for column in table.columns {values.extend(encode(column,at(row.value,column.path)));}
            for (array,value) in arrays.iter_mut().zip(values) {array.push(value);}
        }
        let selects=types.iter().enumerate().map(|(i,ty)|format!("c{i}::{ty}")).collect::<Vec<_>>().join(",");
        let args=types.iter().enumerate().map(|(i,ty)|format!("${}::{}[]",i+1,if *ty=="bytea" {"bytea"}else{"text"}))
            .collect::<Vec<_>>().join(",");
        let aliases=(0..names.len()).map(|i|format!("c{i}")).collect::<Vec<_>>().join(",");
        tx.execute(&format!("INSERT INTO {}({}) SELECT {selects} FROM unnest({args}) AS a({aliases})",
            table.name,names.join(",")),arrays.iter().zip(&types).map(|(array,ty)|if *ty=="bytea" {
                pg::bytea_array(array.iter().map(|v|v.as_deref().map(str::as_bytes)))
            } else {pg::ToValue::to_value(array)}).collect::<Vec<_>>())?;
    }
    Ok(())
}
fn string(row:&pg::Row,name:&str)->pg::Result<Option<String>> {
    row.get::<_,Option<Vec<u8>>>(name)?.map(|b|String::from_utf8(b).map_err(|_|pg::Error::Conversion)).transpose()
}
fn decode(row:&pg::Row,column:&ArchiveColumn)->pg::Result<Option<serde_json::Value>> {
    use serde_json::Value as V;
    let n=column.name;
    let state:i64=row.get(format!("{n}_state").as_str())?;
    if state==0 {return Ok(None);}
    if state==1 {return Ok(Some(V::Null));}
    let value=match column.kind {
        K::Text=>V::String(string(row,&format!("{n}_utf8"))?.ok_or(pg::Error::Conversion)?),
        K::ObjectText if state==3=>V::String(string(row,&format!("{n}_utf8"))?.ok_or(pg::Error::Conversion)?),
        K::Bool=>V::Bool(row.get(format!("{n}_value").as_str())?),
        K::ObjectNumber if state==2=>serde_json::json!({}),
        K::Object|K::ObjectText=>serde_json::json!({}),
        K::Array=>serde_json::json!([]),
        K::Number|K::NumberText|K::ObjectNumber=>{
            let text=if matches!(column.kind,K::NumberText) {string(row,&format!("{n}_utf8"))?} else {None};
            if let Some(s)=text {V::String(s)}
            else if let Some(v)=row.get::<_,Option<i64>>(format!("{n}_signed").as_str())? {V::Number(v.into())}
            else if let Some(v)=row.get::<_,Option<String>>(format!("{n}_unsigned").as_str())? {
                V::Number(v.parse::<u64>().map_err(|_|pg::Error::Conversion)?.into())
            } else {
                let real=if row.get::<_,Option<bool>>(format!("{n}_negative_zero").as_str())?==Some(true) {
                    -0.0
                } else {row.get(format!("{n}_real").as_str())?};
                V::Number(serde_json::Number::from_f64(real).ok_or(pg::Error::Conversion)?)
            }
        }
    };
    Ok(Some(value))
}
pub(super) fn load(db:&Connection,sequences:&[u64])->Result<BTreeMap<u64,serde_json::Value>> {
    load_layout(db,sequences,TABLES)
}
fn load_layout(db:&Connection,sequences:&[u64],tables:&[ArchiveTable])->Result<BTreeMap<u64,serde_json::Value>> {
    if sequences.is_empty() {return Ok(BTreeMap::new());}
    let ids=sequences.iter().map(ToString::to_string).collect::<Vec<_>>();
    let mut groups=Vec::<Vec<Record>>::new();
    for table in tables {
        if table.parent.is_some_and(|parent|!groups[parent].iter().any(|r|
            at(&r.value,table.path).is_some_and(serde_json::Value::is_array))) {
            groups.push(vec![]);
            continue;
        }
        let mut names=vec!["sequence".to_owned()];
        names.extend(table.positions.iter().map(|p|(*p).into()));
        let order=names.join(",");
        for column in table.columns {
            names.extend(cells(column).into_iter().map(|(n,ty)|if ty=="numeric" {
                format!("{n}::text AS {n}")
            } else if ty=="smallint" {format!("{n}::bigint AS {n}")} else {n}));
        }
        if table.parent.is_none() {
            names.push("native_id_present".into());
            names.push("h.message_id AS native_message_id".into());
        }
        let source=if table.parent.is_none() {
            "archive_native JOIN archive_messages h USING(sequence)"
        } else {table.name};
        let mut statement=db.prepare(&format!("SELECT {} FROM {} WHERE sequence=ANY($1::bigint[]) ORDER BY {order}",
            names.join(","),source))?;
        groups.push(statement.query_map([ids.clone()],|row| {
            let mut value=serde_json::json!({});
            for column in table.columns {
                if let Some(item)=decode(row,column)? {put(&mut value,column.path,item);}
            }
            if table.parent.is_none() && row.get::<_,bool>("native_id_present")? {
                value["id"]=serde_json::Value::String(row.get("native_message_id")?);
            }
            Ok(Record {sequence:row.get("sequence")?,
                positions:table.positions.iter().map(|p|row.get(*p)).collect::<pg::Result<_>>()?,value})
        })?.collect::<pg::Result<_>>()?);
    }
    for index in (1..tables.len()).rev() {
        let table=&tables[index];
        let parent=table.parent.ok_or(StoreError::Internal)?;
        let children=std::mem::take(&mut groups[index]);
        let parents=groups[parent].iter().enumerate().map(|(i,r)|((r.sequence,r.positions.clone()),i)).collect::<BTreeMap<_,_>>();
        for row in children {
            let mut positions=row.positions.clone();
            let position=positions.pop().ok_or(StoreError::Internal)?;
            let i=*parents.get(&(row.sequence,positions)).ok_or(StoreError::Internal)?;
            let target=&mut groups[parent][i].value;
            let items_vec=at_mut(target,table.path).and_then(serde_json::Value::as_array_mut)
                .ok_or(StoreError::Internal)?;
            if position!=items_vec.len() as i64 {return Err(StoreError::Internal);}
            items_vec.push(row.value);
        }
    }
    let mut result=BTreeMap::new();
    for row in std::mem::take(&mut groups[0]) {
        result.insert(row.sequence,NativeArchiveMessage::from_storage(&row.value).map_err(invalid)?.into_wire());
    }
    if result.len()!=sequences.len() {return Err(StoreError::Internal);}
    Ok(result)
}

pub(super) fn validate_identity(command:&str,message_id:&str,value:&serde_json::Value)->anyhow::Result<()> {
    NativeArchiveMessage::from_wire(value).map_err(|e|anyhow::anyhow!(
        "Command {command}, message {message_id}: {e}; original retained by rollback"))?;
    anyhow::ensure!(value.get("id").is_none() || value.get("id").and_then(serde_json::Value::as_str)==Some(message_id),
        "Command {command}, message {message_id}: native ID mismatch; original retained by rollback");
    Ok(())
}

/// Open native attributes (schema 124) must exist before any archive rewrite.
pub(super) fn ensure_native_payload(tx:&Transaction<'_>)->Result<()> {
    let present:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM information_schema.columns
        WHERE table_schema=current_schema() AND table_name='archive_native'
            AND column_name='native_payload_state')",[],|row|row.get(0))?;
    if !present {tx.execute_batch(include_str!("../../postgres/124_archive_native_payload.sql"))?;}
    ensure_metadata_payload(tx)?;
    Ok(())
}

pub(super) fn ensure_metadata_payload(tx:&Transaction<'_>)->Result<()> {
    let present:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM information_schema.columns
        WHERE table_schema=current_schema() AND table_name='archive_native'
            AND column_name='metadata_payload_state')",[],|row|row.get(0))?;
    if !present {tx.execute_batch(include_str!("../../postgres/159_archive_metadata_payload.sql"))?;}
    Ok(())
}

/// Supply missing historical columns only inside the upgrade transaction.
/// New databases and normal archive writes never use this layout.
pub(super) fn ensure_legacy_columns(tx:&Transaction<'_>)->Result<bool> {
    let legacy:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM information_schema.columns
        WHERE table_schema=current_schema() AND table_name='archive_native_content'
            AND column_name='state_state')",[],|row|row.get(0))?;
    if !legacy {return Ok(false);}
    ensure_native_payload(tx)?;
    tx.execute_batch(include_str!("../../postgres/archive_native_legacy.sql"))?;
    let known=tx.prepare("SELECT table_name,column_name FROM information_schema.columns
        WHERE table_schema=current_schema() AND table_name LIKE 'archive_native%'")?
        .query_map([],|row|Ok((row.get::<_,String>(0)?,row.get::<_,String>(1)?)))?
        .collect::<pg::Result<std::collections::BTreeSet<_>>>()?;
    for table in LEGACY_TABLES {
        for column in table.columns {
            for (name,kind) in cells(column) {
                if known.contains(&(table.name.to_owned(),name.clone())) {continue;}
                let kind=if kind=="smallint" {"smallint NOT NULL DEFAULT 0"} else {kind};
                tx.execute_batch(&format!("ALTER TABLE {} ADD COLUMN {name} {kind}",table.name))?;
            }
        }
    }
    Ok(true)
}

/// Re-encode original tool values, verify their wire form, then remove every
/// obsolete per-field relation/column and its data in the same transaction.
pub(super) fn remove_legacy_tool_storage(tx:&Transaction<'_>)->Result<()> {
    if !ensure_legacy_columns(tx)? {return Ok(());}
    let mut after=0u64;
    let mut migrated=0usize;
    eprintln!("Replacing tool adapter storage with generic native tool values");
    loop {
        let ids=tx.prepare("SELECT sequence FROM (
            SELECT sequence FROM archive_native_content WHERE state_state<>0 OR input_state<>0
            UNION SELECT sequence FROM archive_native_parts WHERE state_state<>0 OR input_state<>0) pending
            WHERE sequence>$1 ORDER BY sequence LIMIT 16")?
            .query_map([after],|row|row.get::<_,u64>(0))?.collect::<pg::Result<Vec<_>>>()?;
        if ids.is_empty() {break;}
        let originals=load_layout(tx,&ids,LEGACY_TABLES)?;
        let batch=originals.iter().map(|(sequence,value)|(*sequence,value)).collect::<Vec<_>>();
        save_batch(tx,&batch)?;
        let restored=load(tx,&ids)?;
        for (sequence,original) in &originals {
            if !restored.get(sequence).is_some_and(|value|native_value_exact_eq(value,original)) {
                return Err(StoreError::Invalid("Archive migration changed a native message; transaction rolled back"));
            }
        }
        // Drain deferred self-parent checks per page, not after the entire
        // history. Otherwise PostgreSQL retains millions of trigger events
        // until the final DDL/commit and can exceed its container memory cap.
        tx.execute_batch("SET CONSTRAINTS ALL IMMEDIATE; SET CONSTRAINTS ALL DEFERRED")?;
        after=*ids.last().ok_or(StoreError::Internal)?;
        migrated+=ids.len();
        if migrated%256==0 {
            eprintln!("Generic tool archive migration: {migrated} messages converted through sequence {after}");
        }
    }
    for old in LEGACY_TABLES.iter().rev() {
        let Some(current)=TABLES.iter().find(|table|table.name==old.name) else {
            tx.execute_batch(&format!("DROP TABLE IF EXISTS {}",old.name))?;
            continue;
        };
        let current_columns=current.columns.iter().flat_map(cells).map(|(name,_)|name)
            .collect::<std::collections::BTreeSet<_>>();
        let removed=old.columns.iter().flat_map(cells).map(|(name,_)|name)
            .filter(|name|!current_columns.contains(name)).map(|name|format!("DROP COLUMN {name}"))
            .collect::<Vec<_>>();
        for columns in removed.chunks(16) {
            tx.execute_batch(&format!("ALTER TABLE {} {}",old.name,columns.join(",")))?;
        }
    }
    eprintln!("Generic tool archive migration complete: {migrated} messages converted; adapter relations removed");
    Ok(())
}

pub(super) fn migrate(tx:&Transaction<'_>)->anyhow::Result<()> {
    tx.execute_batch(include_str!("../../postgres/077_native_archive.sql"))?;
    ensure_native_payload(tx).map_err(|error|anyhow::anyhow!("Native payload preparation failed: {error:?}"))?;
    let legacy=ensure_legacy_columns(tx).map_err(|error|anyhow::anyhow!("Legacy archive preparation failed: {error:?}"))?;
    let mut after=0u64;
    loop {
        let headers=tx.prepare("SELECT sequence,command_id,message_id FROM archive_messages
            WHERE sequence>$1 ORDER BY sequence LIMIT 16")?.query_map([after],|r|
            Ok((r.get::<_,u64>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?)))?.collect::<pg::Result<Vec<_>>>()?;
        if headers.is_empty() {break;}
        let ids=headers.iter().map(|r|r.0).collect::<Vec<_>>();
        let mut originals=super::legacy_archive_messages_by_sequences(tx,&ids)
            .map_err(|e|anyhow::anyhow!("Read legacy native archive: {e:?}"))?;
        // A pre-71 JSON import already writes the closed adapter directly.
        // Existing schema-71..76 installations still have their original nodes.
        let direct=ids.iter().copied().filter(|id|!originals.contains_key(id)).collect::<Vec<_>>();
        if !direct.is_empty() {
            let identities=headers.iter().filter(|(seq,_,_)|direct.contains(seq))
                .map(|(_,command,message)|format!("command {command}, message {message}"))
                .collect::<Vec<_>>().join("; ");
            originals.extend(load_layout(tx,&direct,if legacy {LEGACY_TABLES} else {TABLES}).map_err(|e|anyhow::anyhow!(
                "Read directly imported archive ({identities}): {e:?}; original retained by rollback"))?);
        }
        for (seq,command,message) in &headers {
            let value=originals.get(seq).ok_or_else(||anyhow::anyhow!(
                "Command {command}, message {message}: original native message missing"))?;
            validate_identity(command,message,value)?;
        }
        let batch=originals.iter().map(|(sequence,value)|(*sequence,value)).collect::<Vec<_>>();
        save_batch(tx,&batch).map_err(|e|anyhow::anyhow!(
            "Write native archive page after sequence {after}: {e:?}; original retained by rollback"))?;
        let restored=load(tx,&ids).map_err(|e|anyhow::anyhow!("Verify archive batch: {e:?}"))?;
        for (sequence,original) in &originals {
            let restored=restored.get(sequence).ok_or_else(||anyhow::anyhow!("Native archive {sequence} missing after write"))?;
            anyhow::ensure!(native_value_exact_eq(restored,original),
                "Native archive {sequence} roundtrip differs (including numeric representation); originals retained by rollback");
        }
        after=*ids.last().unwrap();
    }
    tx.execute_batch("DROP TABLE archive_message_nodes; DROP TABLE archive_message_file_refs;
        ALTER TABLE archive_messages DROP COLUMN message_type,DROP COLUMN created_ms,DROP COLUMN completed,
        DROP COLUMN provider_id,DROP COLUMN model_id,DROP COLUMN cost_usd,DROP COLUMN tokens_present,
        DROP COLUMN tokens_input,DROP COLUMN tokens_output,DROP COLUMN tokens_reasoning,
        DROP COLUMN tokens_cache_read,DROP COLUMN tokens_cache_write,DROP COLUMN location_switched,
        DROP COLUMN has_inline_attachment")?;
    Ok(())
}
