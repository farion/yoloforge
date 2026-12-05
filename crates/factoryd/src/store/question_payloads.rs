//! Closed native question storage. Each attribute has a fixed, typed column;
//! each ordered domain collection has its own relation. JSON exists only at
//! the transport boundary and during the one-time legacy migration.
use super::*;
use std::collections::BTreeMap;

mod schema;
use schema::TABLES;

#[derive(Clone, Copy)]
enum Kind { Text, Bool, Unsigned, Number, Value, Marker, ExternalId, SessionId }
struct Column {
    path: &'static [&'static str],
    name: &'static str,
    kind: Kind,
}
struct Table {
    name: &'static str,
    parent: Option<usize>,
    path: &'static [&'static str],
    positions: &'static [&'static str],
    columns: &'static [Column],
    // Field-answer maps have named keys; all other collections are ordered.
    named: bool,
}

fn invalid(message: impl std::fmt::Display) -> StoreError {
    eprintln!("Native question relational adapter: {message}");
    StoreError::Invalid("Unsupported native question; add the named typed adapter before retrying")
}

fn at<'a>(value: &'a serde_json::Value, path: &[&str]) -> Option<&'a serde_json::Value> {
    let mut value=value;
    for key in path { value=value.get(*key)?; }
    Some(value)
}

fn put(value: &mut serde_json::Value, path: &[&str], item: serde_json::Value) {
    if path.is_empty() { *value=item; return; }
    if !value.is_object() { *value=serde_json::json!({}); }
    let child=value.as_object_mut().unwrap().entry(path[0]).or_insert(serde_json::Value::Null);
    put(child,&path[1..],item);
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    let mut result=String::with_capacity(bytes.len()*2);
    for b in bytes { write!(result,"{b:02x}").expect("String write"); }
    result
}

fn scalar(value: &serde_json::Value, kind: Kind) -> Result<Vec<Option<String>>> {
    use serde_json::Value as V;
    Ok(match kind {
        Kind::Text => vec![Some(hex(value.as_str().ok_or_else(||invalid("text"))?.as_bytes()))],
        Kind::Bool => vec![Some(value.as_bool().ok_or_else(||invalid("boolean"))?.to_string())],
        Kind::Unsigned => vec![Some(value.as_u64().ok_or_else(||invalid("unsigned integer"))?.to_string())],
        Kind::Marker | Kind::ExternalId | Kind::SessionId => vec![Some("true".into())],
        Kind::Number | Kind::Value => {
            let mut cells=vec![None;6];
            match value {
                V::String(v) => { cells[0]=Some("text".into()); cells[1]=Some(hex(v.as_bytes())); }
                V::Bool(v) if matches!(kind,Kind::Value) => {
                    cells[0]=Some("boolean".into()); cells[2]=Some(v.to_string());
                }
                V::Number(v) => {
                    if let Some(n)=v.as_i64() {
                        cells[0]=Some("signed".into()); cells[3]=Some(n.to_string());
                    } else if let Some(n)=v.as_u64() {
                        cells[0]=Some("unsigned".into()); cells[4]=Some(n.to_string());
                    } else {
                        cells[0]=Some("real".into()); cells[5]=Some(v.to_string());
                    }
                }
                V::Array(v) if matches!(kind,Kind::Value) && v.iter().all(V::is_string) =>
                    cells[0]=Some("selections".into()),
                _=>return Err(invalid("scalar value")),
            }
            cells
        }
    })
}

fn cells(column: &Column) -> Vec<(String,&'static str)> {
    match column.kind {
        Kind::Text => vec![(column.name.into(),"bytea")],
        Kind::Bool | Kind::Marker | Kind::ExternalId | Kind::SessionId => vec![(column.name.into(),"boolean")],
        Kind::Unsigned => vec![(column.name.into(),"numeric")],
        Kind::Number | Kind::Value => [
            ("kind","text"),("text_utf8","bytea"),("boolean","boolean"),
            ("signed","bigint"),("unsigned","numeric"),("real","double precision"),
        ].into_iter().map(|(suffix,ty)|(format!("{}_{suffix}",column.name),ty)).collect(),
    }
}

#[derive(Clone)]
struct Record {
    owner: String,
    positions: Vec<i64>,
    key: Option<String>,
    value: serde_json::Value,
}

fn records(owner: &str, value: &serde_json::Value) -> Result<Vec<Vec<Record>>> {
    let mut result:Vec<Vec<Record>>=Vec::new();
    for table in TABLES {
        let mut rows=Vec::new();
        if let Some(parent)=table.parent {
            for record in &result[parent] {
                let Some(items)=at(&record.value,table.path) else { continue };
                if table.named {
                    for (key,value) in items.as_object().ok_or_else(||invalid(table.name))? {
                        rows.push(Record {owner:owner.into(),positions:record.positions.clone(),
                            key:Some(key.clone()),value:value.clone()});
                    }
                } else {
                    // Scalar values may share a path with their selection relation.
                    if !items.is_array() && table.path.last()==Some(&"default") { continue; }
                    if !items.is_array() && table.path.is_empty() { continue; }
                    for (position,value) in items.as_array().ok_or_else(||invalid(table.name))?.iter().enumerate() {
                        let mut positions=record.positions.clone();
                        positions.push(i64::try_from(position).map_err(|_|invalid("collection too large"))?);
                        rows.push(Record {owner:owner.into(),positions,key:record.key.clone(),value:value.clone()});
                    }
                }
            }
        } else {
            rows.push(Record {owner:owner.into(),positions:vec![],key:None,value:value.clone()});
        }
        result.push(rows);
    }
    Ok(result)
}

pub(super) fn save(tx: &Transaction<'_>, id: QuestionId, value: &serde_json::Value,
    external_id:&str,session_id:&str) -> Result<()> {
    NativeQuestionPayload::from_wire(value).map_err(invalid)?;
    validate_identity(value,external_id,session_id).map_err(invalid)?;
    let id=id.to_string();
    let groups=records(&id,value)?;
    tx.execute("DELETE FROM question_native WHERE question_id=$1",[&id])?;
    for (table,rows) in TABLES.iter().zip(groups) {
        if rows.is_empty() { continue; }
        let mut names=vec!["question_id".to_owned()];
        let mut types=vec!["text"];
        for position in table.positions { names.push((*position).into()); types.push("bigint"); }
        let keyed=table.named || rows[0].key.is_some();
        if keyed { names.push("field_key_utf8".into()); types.push("bytea"); }
        for column in table.columns {
            for (name,ty) in cells(column) { names.push(name); types.push(ty); }
        }
        let mut arrays=vec![Vec::<Option<String>>::new();names.len()];
        for row in rows {
            let mut values=vec![Some(row.owner)];
            values.extend(row.positions.into_iter().map(|p|Some(p.to_string())));
            if keyed { values.push(row.key.map(|s|hex(s.as_bytes()))); }
            for column in table.columns {
                values.extend(match at(&row.value,column.path) {
                    Some(value)=>scalar(value,column.kind)?,
                    None=>vec![None;cells(column).len()],
                });
            }
            for (array,value) in arrays.iter_mut().zip(values) {array.push(value);}
        }
        let selects=types.iter().enumerate().map(|(i,ty)|if *ty=="bytea" {
            format!("decode(c{i},'hex')")
        } else {format!("c{i}::{ty}")}).collect::<Vec<_>>().join(",");
        let args=(1..=names.len()).map(|i|format!("${i}::text[]")).collect::<Vec<_>>().join(",");
        let aliases=(0..names.len()).map(|i|format!("c{i}")).collect::<Vec<_>>().join(",");
        let values=arrays.iter().map(pg::ToValue::to_value).collect::<Vec<_>>();
        tx.execute(&format!("INSERT INTO {}({}) SELECT {selects} FROM unnest({args}) AS a({aliases})",
            table.name,names.join(",")),values)?;
    }
    Ok(())
}

fn string(row: &pg::Row, name: &str) -> pg::Result<Option<String>> {
    row.get::<_,Option<Vec<u8>>>(name)?.map(|b|String::from_utf8(b).map_err(|_|pg::Error::Conversion)).transpose()
}

fn decode(row: &pg::Row, column: &Column) -> pg::Result<Option<serde_json::Value>> {
    use serde_json::Value as V;
    Ok(match column.kind {
        Kind::Text | Kind::ExternalId | Kind::SessionId => string(row,column.name)?.map(V::String),
        Kind::Bool => row.get::<_,Option<bool>>(column.name)?.map(V::Bool),
        Kind::Marker => row.get::<_,Option<bool>>(column.name)?.filter(|v|*v).map(|_| {
            // Collection markers are assigned their exact empty shape below.
            serde_json::json!({})
        }),
        Kind::Unsigned => row.get::<_,Option<String>>(column.name)?
            .map(|s|s.parse::<u64>().map(|n|V::Number(n.into())).map_err(|_|pg::Error::Conversion)).transpose()?,
        Kind::Number | Kind::Value => {
            match row.get::<_,Option<String>>(format!("{}_kind",column.name).as_str())?.as_deref() {
                None=>None,
                Some("text")=>string(row,&format!("{}_text_utf8",column.name))?.map(V::String),
                Some("boolean")=>Some(V::Bool(row.get(format!("{}_boolean",column.name).as_str())?)),
                Some("signed")=>Some(V::Number(row.get::<_,i64>(format!("{}_signed",column.name).as_str())?.into())),
                Some("unsigned")=>{
                    let text:String=row.get(format!("{}_unsigned",column.name).as_str())?;
                    Some(V::Number(text.parse::<u64>().map_err(|_|pg::Error::Conversion)?.into()))
                }
                Some("real")=>Some(V::Number(serde_json::Number::from_f64(
                    row.get(format!("{}_real",column.name).as_str())?).ok_or(pg::Error::Conversion)?)),
                Some("selections")=>Some(V::Array(vec![])),
                _=>return Err(pg::Error::Conversion),
            }
        }
    })
}

pub(super) fn load(db: &Connection, ids: Vec<String>) -> Result<BTreeMap<String,serde_json::Value>> {
    load_with_diagnostics(db,ids,true)
}

/// Read-only audit callers collect bounded, redacted errors themselves.
pub(super) fn load_for_migration_check(db: &Connection, ids: Vec<String>) -> Result<BTreeMap<String,serde_json::Value>> {
    load_with_diagnostics(db,ids,false)
}

fn load_with_diagnostics(db: &Connection, ids: Vec<String>, diagnostics: bool) -> Result<BTreeMap<String,serde_json::Value>> {
    if ids.is_empty() {return Ok(BTreeMap::new());}
    let mut groups=Vec::<Vec<Record>>::new();
    for table in TABLES {
        let mut names=vec!["question_id".to_owned()];
        names.extend(table.positions.iter().map(|s|(*s).into()));
        // Only native state answers and their selections use named keys.
        let keyed=table.named || table.parent.is_some_and(|p|TABLES[p].named);
        if keyed {names.push("field_key_utf8".into());}
        let order=names.join(",");
        for column in table.columns {
            if matches!(column.kind,Kind::ExternalId|Kind::SessionId) {
                let source=if matches!(column.kind,Kind::ExternalId) {"external_id"} else {"session_id"};
                names.push(format!("CASE WHEN {} THEN convert_to(q.{source},'UTF8')
                    ELSE NULL END AS {}",column.name,column.name));
                continue;
            }
            names.extend(cells(column).into_iter().map(|(name,ty)| {
                if ty=="numeric" {format!("{}.{name}::text AS {name}",table.name)}
                else {format!("{}.{name} AS {name}",table.name)}
            }));
        }
        let join=if table.parent.is_none() {" JOIN questions q ON q.id=question_id"} else {""};
        let owner_filter=if table.parent.is_none() {" AND q.id=ANY($1::text[])"} else {""};
        let mut statement=db.prepare(&format!("SELECT {} FROM {}{join} WHERE question_id=ANY($1::text[]){owner_filter} ORDER BY {order}",
            names.join(","),table.name))?;
        let rows=statement.query_map(params![ids.clone()],|r| {
            let mut value=serde_json::json!({});
            for column in table.columns {
                if let Some(mut item)=decode(r,column)? {
                    if matches!(column.kind,Kind::Marker) {
                        if let Some(child)=TABLES.iter().find(|t|t.parent.is_some_and(|p|TABLES[p].name==table.name)
                            && t.path==column.path) {
                            if !child.named {item=serde_json::json!([]);}
                        }
                    }
                    put(&mut value,column.path,item);
                }
            }
            Ok(Record {owner:r.get("question_id")?,
                positions:table.positions.iter().map(|p|r.get(*p)).collect::<pg::Result<Vec<i64>>>()?,
                key:if keyed {string(r,"field_key_utf8")?} else {None},value})
        })?.collect::<pg::Result<Vec<_>>>()?;
        groups.push(rows);
    }
    for index in (1..TABLES.len()).rev() {
        let table=&TABLES[index];
        let parent=table.parent.ok_or(StoreError::Internal)?;
        let children=std::mem::take(&mut groups[index]);
        let parents=groups[parent].iter().enumerate().map(|(i,r)|
            ((r.owner.clone(),r.positions.clone(),r.key.clone()),i)).collect::<BTreeMap<_,_>>();
        for row in children {
            let mut positions=row.positions.clone();
            let position=if table.named {None} else {Some(positions.pop().ok_or(StoreError::Internal)?)};
            let parent_key=if TABLES[parent].named {row.key.clone()} else {None};
            let i=*parents.get(&(row.owner,positions,parent_key)).ok_or(StoreError::Internal)?;
            let target=&mut groups[parent][i].value;
            let mut collection=at(target,table.path).cloned().ok_or(StoreError::Internal)?;
            if table.named {
                collection.as_object_mut().ok_or(StoreError::Internal)?
                    .insert(row.key.ok_or(StoreError::Internal)?,row.value);
            } else {
                let array=collection.as_array_mut().ok_or(StoreError::Internal)?;
                if position!=Some(array.len() as i64) {return Err(StoreError::Internal);}
                array.push(row.value);
            }
            put(target,table.path,collection);
        }
    }
    let mut result=BTreeMap::new();
    for row in std::mem::take(&mut groups[0]) {
        NativeQuestionPayload::from_wire(&row.value).map_err(|error| {
            if diagnostics {invalid(error)}else{StoreError::Invalid("Native question adapter validation failed")}
        })?;
        result.insert(row.owner,row.value);
    }
    if result.len()!=ids.len() {return Err(StoreError::Internal);}
    Ok(result)
}

pub(super) fn migrate(tx: &Transaction<'_>) -> anyhow::Result<()> {
    tx.execute_batch(include_str!("../../postgres/076_question_payloads.sql"))?;
    let mut after=String::new();
    loop {
        let identities=tx.prepare("SELECT q.id,q.external_id,q.session_id FROM questions q WHERE q.id>$1
            AND EXISTS(SELECT 1 FROM question_payload_nodes n WHERE n.question_id=q.id)
            ORDER BY q.id LIMIT 32")?.query_map([&after],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?)))?
            .collect::<pg::Result<Vec<_>>>()?;
        let ids=identities.iter().map(|(id,_,_)|id.clone()).collect::<Vec<_>>();
        if ids.is_empty() {break;}
        let originals=super::structured_storage::legacy_question_payloads(tx,ids.clone())
            .map_err(|e|anyhow::anyhow!("Read original native questions: {e:?}"))?;
        for (id,external_id,session_id) in &identities {
            let raw=originals.get(id).ok_or_else(||anyhow::anyhow!("Question {id}: original payload missing"))?;
            NativeQuestionPayload::from_wire(raw)
                .map_err(|e|anyhow::anyhow!("Question {id}: {e}; original retained by rollback"))?;
            validate_identity(raw,external_id,session_id)
                .map_err(|e|anyhow::anyhow!("Question {id}: {e}; original retained by rollback"))?;
            save(tx,id.parse()?,raw,external_id,session_id)
                .map_err(|e|anyhow::anyhow!("Question {id}: {e:?}; original retained by rollback"))?;
        }
        let restored=load(tx,ids.clone()).map_err(|e|anyhow::anyhow!("Verify native questions: {e:?}"))?;
        anyhow::ensure!(restored.len()==originals.len() && originals.iter().all(|(id,raw)|
            restored.get(id).is_some_and(|value|native_value_exact_eq(raw,value))),
            "Native question roundtrip differs; originals retained by rollback");
        after=ids.last().unwrap().clone();
    }
    let missing:u64=tx.query_row("SELECT count(*) FROM questions q
        WHERE NOT EXISTS(SELECT 1 FROM question_native n WHERE n.question_id=q.id)",[],|r|r.get(0))?;
    anyhow::ensure!(missing==0,"{missing} questions lack original payloads; restore originals before retrying migration");
    tx.execute_batch("DROP TABLE question_payload_nodes;
        ALTER TABLE questions DROP COLUMN title,DROP COLUMN description,DROP COLUMN first_field_title,
        DROP COLUMN first_header,DROP COLUMN first_question,DROP COLUMN clarification_ticket_id,
        DROP COLUMN clarification_source_command,DROP COLUMN clarification_stage,DROP COLUMN permission_action,
        DROP COLUMN direct_intent_title,DROP COLUMN direct_intent_prompt,DROP COLUMN direct_intent_enqueue,
        DROP COLUMN has_attachment")?;
    Ok(())
}

pub(super) fn validate_identity(value:&serde_json::Value,external_id:&str,session_id:&str)->std::result::Result<(),String> {
    for (field,expected) in [("id",external_id),("sessionID",session_id)] {
        if let Some(actual)=value.get(field) {
            if actual.as_str()!=Some(expected) {
                return Err(format!("Native question {field} conflicts with its recorded identity; reconcile the original identities before retrying"));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn selected_questions_use_fixed_query_count_and_indexed_bounded_rows() {
        let dir=tempfile::tempdir().unwrap();
        let db=Connection::open_test(&dir.path().join("question-page")).unwrap();
        db.execute_batch("CREATE TABLE questions(id text COLLATE \"C\" PRIMARY KEY,
            external_id text NOT NULL DEFAULT 'form',session_id text NOT NULL DEFAULT 'session')").unwrap();
        db.execute_batch(include_str!("../../postgres/076_question_payloads.sql")).unwrap();
        db.execute_batch("INSERT INTO questions(id) SELECT 'q_'||lpad(i::text,6,'0') FROM generate_series(1,10000) i;
            INSERT INTO question_native(question_id,title,fields_present)
                SELECT id,convert_to(repeat('Frage ',10),'UTF8'),true FROM questions;
            INSERT INTO question_form_fields(question_id,field_position,field_key,field_type,title)
                SELECT id,0,convert_to('response','UTF8'),convert_to('string','UTF8'),
                    convert_to(repeat('Text ',10),'UTF8') FROM questions;
            ANALYZE questions; ANALYZE question_native; ANALYZE question_form_fields;").unwrap();
        for size in [1,32] {
            let ids=(1..=size).map(|i|format!("q_{i:06}")).collect::<Vec<_>>();
            for attempt in 0..3 {
                let before=db.test_statement_counts();
                let start=std::time::Instant::now();
                let values=load(&db,ids.clone()).unwrap();
                let elapsed=start.elapsed();
                let after=db.test_statement_counts();
                assert_eq!((after.0-before.0,after.1-before.1),(11,11));
                assert_eq!(values.len(),size);
                assert!(values.keys().all(|id|ids.contains(id)));
                let bytes=serde_json::to_vec(&values).unwrap().len();
                assert!(bytes<=200_000,"selected question page: {bytes} bytes");
                eprintln!("native_question_page size={size} attempt={attempt} bytes={bytes} query_calls=11 explicit_prepares=11 elapsed_us={}",elapsed.as_micros());
            }
        }
        let ids=(1..=32).map(|i|format!("q_{i:06}")).collect::<Vec<_>>();
        let plan=db.prepare("EXPLAIN (ANALYZE,BUFFERS,FORMAT TEXT)
            SELECT n.question_id,n.title FROM question_native n JOIN questions q ON q.id=n.question_id
            WHERE n.question_id=ANY($1::text[]) AND q.id=ANY($1::text[]) ORDER BY n.question_id").unwrap()
            .query_map(params![ids],|r|r.get::<_,String>(0)).unwrap()
            .collect::<pg::Result<Vec<_>>>().unwrap().join("\n");
        assert!(plan.contains("Index") && plan.contains("question_native_pkey"),"{plan}");
        assert!(!plan.contains("Seq Scan"),"{plan}");
        eprintln!("{plan}");
    }

    #[test]
    fn migration_retains_unsupported_originals_and_drops_only_verified_payloads() {
        let dir=tempfile::tempdir().unwrap();
        let mut db=Connection::open_test(&dir.path().join("question-migration")).unwrap();
        db.execute_batch("CREATE TABLE questions(id text COLLATE \"C\" PRIMARY KEY,
            external_id text NOT NULL DEFAULT 'form',session_id text NOT NULL DEFAULT 'session',
            title text,description text,first_field_title text,first_header text,first_question text,
            clarification_ticket_id text,clarification_source_command text,clarification_stage text,
            permission_action text,direct_intent_title text,direct_intent_prompt text,
            direct_intent_enqueue boolean,has_attachment boolean)").unwrap();
        let ddl=include_str!("../../postgres/071_relational_structured_values.sql");
        let table=ddl.split("CREATE TABLE question_payload_nodes").nth(1).unwrap()
            .split_once(';').unwrap().0;
        db.execute_batch(&format!("CREATE TABLE question_payload_nodes{table}")).unwrap();
        let id=QuestionId::new().to_string();
        db.execute("INSERT INTO questions(id) VALUES($1)",[&id]).unwrap();
        db.execute("INSERT INTO question_payload_nodes(question_id,node_id,value_kind) VALUES($1,0,'object')",[&id]).unwrap();
        db.execute("INSERT INTO question_payload_nodes(question_id,node_id,parent_id,key_utf8,value_kind,text_utf8)
            VALUES($1,1,0,$2,'text',$3)",params![id,b"title".as_slice(),"original\0\\000原始".as_bytes()]).unwrap();
        db.execute("INSERT INTO question_payload_nodes(question_id,node_id,parent_id,key_utf8,value_kind)
            VALUES($1,2,0,$2,'object')",params![id,b"unsupported_future".as_slice()]).unwrap();
        {
            let tx=db.transaction().unwrap();
            let error=migrate(&tx).unwrap_err().to_string();
            assert!(error.contains(&id) && error.contains("unsupported_future"),"{error}");
        }
        let count:u64=db.query_row("SELECT count(*) FROM question_payload_nodes",[],|r|r.get(0)).unwrap();
        assert_eq!(count,3);
        db.execute_batch("DELETE FROM question_payload_nodes WHERE node_id=2").unwrap();
        db.execute("INSERT INTO question_payload_nodes(question_id,node_id,parent_id,key_utf8,value_kind,text_utf8)
            VALUES($1,2,0,$2,'text',$3)",params![id,b"id".as_slice(),b"foreign-question".as_slice()]).unwrap();
        {
            let tx=db.transaction().unwrap();
            let error=migrate(&tx).unwrap_err().to_string();
            assert!(error.contains(&id) && error.contains("conflicts"),"{error}");
        }
        db.execute_batch("DELETE FROM question_payload_nodes WHERE node_id=2").unwrap();
        db.execute("INSERT INTO question_payload_nodes(question_id,node_id,parent_id,key_utf8,value_kind,text_utf8)
            VALUES($1,2,0,convert_to('metadata','UTF8'),'object',NULL),
                  ($1,3,2,convert_to('kind','UTF8'),'text',$2),
                  ($1,4,2,convert_to('tool','UTF8'),'object',NULL),
                  ($1,5,4,convert_to('id','UTF8'),'text',$3),
                  ($1,6,4,convert_to('messageID','UTF8'),'text',$4)",
            params![id,b"native\0kind".as_slice(),b"call\0id".as_slice(),b"".as_slice()]).unwrap();
        {
            let tx=db.transaction().unwrap();
            migrate(&tx).unwrap();
            tx.commit().unwrap();
        }
        assert_eq!(load(&db,vec![id.clone()]).unwrap()[&id],json!({"title":"original\0\\000原始",
            "metadata":{"kind":"native\0kind","tool":{"id":"call\0id","messageID":""}}}));
        let displayed:String=db.query_row("SELECT factory_native_text(title) FROM question_native WHERE question_id=$1",
            [&id],|r|r.get(0)).unwrap();
        assert_eq!(displayed,"original\\000原始");
        let old_table:Option<String>=db.query_row("SELECT to_regclass('question_payload_nodes')::text",[],|r|r.get(0)).unwrap();
        assert!(old_table.is_none());
    }

    #[test]
    fn typed_questions_preserve_all_collections_scalars_and_rollback() {
        let dir=tempfile::tempdir().unwrap();
        let mut db=Connection::open_test(&dir.path().join("native-questions")).unwrap();
        db.execute_batch("CREATE TABLE questions(id text COLLATE \"C\" PRIMARY KEY,
            external_id text NOT NULL DEFAULT 'form',session_id text NOT NULL DEFAULT 'session')").unwrap();
        db.execute_batch(include_str!("../../postgres/076_question_payloads.sql")).unwrap();
        let id=QuestionId::new();
        db.execute("INSERT INTO questions(id) VALUES($1)",[id.to_string()]).unwrap();
        let original=json!({
            "id":"form","sessionID":"session","title":"原始\0","description":"",
            "fields":[
                {"key":"t\0","type":"string","title":"","description":"desc","required":false,
                 "hidden":false,"when":[{"key":"b","op":"eq","value":false},{"key":"b","op":"neq","value":"x\0"}],
                 "format":"email","minLength":0,"maxLength":u64::MAX,"pattern":"a.*","placeholder":"enter",
                 "default":"x\0","options":[{"value":"a\0","label":"","description":""},{"value":"a\0"}],"custom":true},
                {"key":"n","type":"integer","minimum":i64::MIN,"maximum":u64::MAX,"default":u64::MAX},
                {"key":"f","type":"number","minimum":"-Infinity","maximum":"Infinity","default":-0.125},
                {"key":"zero","type":"number","minimum":-0.0,"maximum":0.0,"default":-0.0,
                 "when":[{"key":"zero","op":"eq","value":-0.0}]},
                {"key":"b","type":"boolean","default":false},
                {"key":"m","type":"multiselect","default":["b","a","b","\0"],"options":[],
                 "when":[],"minItems":0,"maxItems":u64::MAX},
                {"key":"e","type":"external","url":"https://example.invalid"}
            ],
            "questions":[{"header":"旧\0","question":"","multiple":false,"custom":true,
                "options":[{"label":"A","description":""},{"label":"A"}]},{"options":[]}],
            "state":{"status":"answered","answer":{"text":"\0","max":u64::MAX,"negative":i64::MIN,
                "boolean":false,"choices":["b","a","b"],"empty":[],"negative_zero":-0.0}},
            "metadata":{"kind":"question\0native","tool":{"id":"call\0","messageID":""},
                "factory_handoff":{},"direct_intent":{"title":"a","prompt":"b","enqueue":false}},
            "action":"execute","resources":["b","\0","b"],"save":[],
            "source":{"type":"tool","id":"call","messageID":"msg"},"message":"\0",
            "ticket_id":"ticket","source_command_id":"command","stage":"review"
        });
        {
            let tx=db.transaction().unwrap();
            save(&tx,id,&original,"form","session").unwrap();
            tx.commit().unwrap();
        }
        assert_eq!(load(&db,vec![id.to_string()]).unwrap()[&id.to_string()],original);
        {
            let reopened=Connection::open_test(&dir.path().join("native-questions")).unwrap();
            let restored=load(&reopened,vec![id.to_string()]).unwrap().remove(&id.to_string()).unwrap();
            assert_eq!(restored.to_string(),original.to_string());
            for pointer in ["/fields/3/default","/fields/3/minimum","/fields/3/when/0/value","/state/answer/negative_zero"] {
                assert_eq!(restored.pointer(pointer).unwrap().as_f64().unwrap().to_bits(),(-0.0f64).to_bits(),"{pointer}");
            }
        }
        {
            let tx=db.transaction().unwrap();
            let mut foreign=original.clone();
            foreign["id"]=json!("foreign");
            assert!(save(&tx,id,&foreign,"form","session").is_err());
            tx.commit().unwrap();
        }
        assert_eq!(load(&db,vec![id.to_string()]).unwrap()[&id.to_string()],original);
        db.execute_batch("ALTER TABLE question_form_options ADD CONSTRAINT injected_failure CHECK(option_position<0) NOT VALID").unwrap();
        {
            let tx=db.transaction().unwrap();
            assert!(save(&tx,id,&original,"form","session").is_err());
        }
        assert_eq!(load(&db,vec![id.to_string()]).unwrap()[&id.to_string()],original);
        for empty in [json!({}),json!({"fields":[],"questions":[],"resources":[],"save":[],"metadata":{}}),
            json!({"state":{"status":"pending"}}),json!({"state":{"status":"answered","answer":{}}}),
            json!({"state":{"status":"cancelled","message":""}})] {
            let tx=db.transaction().unwrap();
            save(&tx,id,&empty,"form","session").unwrap();
            tx.commit().unwrap();
            assert_eq!(load(&db,vec![id.to_string()]).unwrap()[&id.to_string()],empty);
        }
    }
}
