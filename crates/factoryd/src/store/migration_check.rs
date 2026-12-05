//! Explicit one-off, read-only preflight. Never opens a Store or runs DDL.
use super::*;
use std::collections::{BTreeMap,BTreeSet};
use std::fmt;
use structured_storage::{FlatNode,NODE_SELECT,read_node,unflatten_nodes,flatten_value};

const PAGE: usize=16;
const DIAGNOSTICS: usize=20;

#[derive(Debug,Default)]
pub struct Report {
    pub schema:u32,
    pub checked_records:u64,
    pub failed_records:u64,
    pub pages:u64,
    pub max_page:usize,
    pub diagnostics:Vec<String>,
}
impl fmt::Display for Report {
    fn fmt(&self,f:&mut fmt::Formatter<'_>)->fmt::Result {
        writeln!(f,"Read-only storage preflight: schema {}, checked {}, failed {}, pages {}, max page {}",
            self.schema,self.checked_records,self.failed_records,self.pages,self.max_page)?;
        for diagnostic in &self.diagnostics {writeln!(f,"{diagnostic}")?;}
        write!(f,"At most {DIAGNOSTICS} distinct diagnostics shown; all records were visited. Add named closed adapters and rerun before rollout.")
    }
}
pub fn check_url(url:String)->anyhow::Result<Report> {
    let mut db=Connection::connect(url)
        .map_err(|_|anyhow::anyhow!("Cannot connect for read-only preflight; verify DATABASE_URL and database availability"))?;
    check_connection(&mut db)
}

fn safe(text:&str)->String {
    text.chars().take(512).flat_map(char::escape_default).collect()
}
// Core errors may contain the unknown enum's actual string. Never print it.
fn native_error(error:impl fmt::Display)->String {
    let error=error.to_string();
    if let Some((_,path))=error.rsplit_once(" at ") {
        format!("native adapter missing/incompatible at {}",safe(path))
    } else if let Some(field)=error.split("unknown field `").nth(1).and_then(|s|s.split('`').next()) {
        format!("native question adapter missing field {}",safe(field))
    } else {
        "native question contract incompatible; add a closed field/type/enum adapter".into()
    }
}

struct Header {id:String,kind:String,identity:String}

fn page(db:&Connection,table:&str,after:Option<&str>)->pg::Result<Vec<Header>> {
    let (select,key,ty)=match table {
        "archive_messages"=>("SELECT sequence::text,command_id,message_id FROM archive_messages","archive_messages.sequence","bigint"),
        "events"=>("SELECT sequence::text,kind,aggregate_id FROM events","events.sequence","bigint"),
        "requests"=>("SELECT id,''::text,''::text FROM requests","requests.id","text"),
        "questions"=>("SELECT id,external_id,session_id FROM questions","questions.id","text"),
        _=>unreachable!(),
    };
    let decode=|r:&pg::Row|Ok(Header{id:r.get(0)?,kind:r.get(1)?,identity:r.get(2)?});
    if let Some(after)=after {
        db.prepare(&format!("{select} WHERE {key}>$1::{ty} ORDER BY {key} LIMIT 16"))?
            .query_map([after],decode)?.collect()
    } else {
        db.prepare(&format!("{select} ORDER BY {key} LIMIT 16"))?
            .query_map([],decode)?.collect()
    }
}

// Same legacy node reader/rehydrator as the migrations, but keep individual
// malformed owners isolated so a bad record cannot skip the rest of its page.
fn originals(db:&Connection,table:&str,key:&str,numeric:bool,ids:&[String])
    -> anyhow::Result<BTreeMap<String,std::result::Result<serde_json::Value,String>>> {
    let mut groups:BTreeMap<String,Vec<FlatNode>>=BTreeMap::new();
    let mut bad=BTreeSet::new();
    let sql=format!("SELECT {key}::text,{NODE_SELECT} FROM {table}
        WHERE {key}=ANY($1::{}[]) ORDER BY {key},node_id",if numeric {"bigint"}else{"text"});
    let mut statement=db.prepare(&sql).map_err(|_|anyhow::anyhow!("Cannot read legacy table {table}; restore the correct original schema"))?;
    let rows=statement.query_map([ids.to_vec()],|r|Ok((r.get::<_,String>(0)?,read_node(r,1))))
        .map_err(|_|anyhow::anyhow!("Cannot read legacy table {table}; preflight incomplete"))?;
    for row in rows {
        let (id,node)=row.map_err(|_|anyhow::anyhow!("Cannot read owner in {table}; preflight incomplete"))?;
        match node {Ok(node)=>groups.entry(id).or_default().push(node),Err(_)=>{bad.insert(id);}}
    }
    let mut result=BTreeMap::new();
    for (id,nodes) in groups {
        let value=unflatten_nodes(&nodes).map_err(|_|"invalid original node encoding".to_owned())
            .and_then(|value| {
                let normalized=flatten_value(&value);
                let exact=normalized==nodes && normalized.iter().zip(&nodes).all(|(a,b)|
                    a.float_value.map(f64::to_bits)==b.float_value.map(f64::to_bits));
                if exact {Ok(value)}else{Err("noncanonical or ambiguous original node order/identity".into())}
            });
        result.insert(id,value);
    }
    for id in bad {result.insert(id,Err("invalid original scalar encoding".into()));}
    Ok(result)
}

fn take(values:&mut BTreeMap<String,std::result::Result<serde_json::Value,String>>,id:&str)
    -> std::result::Result<serde_json::Value,String> {
    values.remove(id).unwrap_or_else(||Err("missing original nodes; restore original record".into()))
}

fn typed_questions(db:&Connection,ids:&[String],payload:bool)
    -> BTreeMap<String,std::result::Result<serde_json::Value,String>> {
    let load=|ids:Vec<String>|->Result<BTreeMap<String,serde_json::Value>> {
        if payload {question_payloads::load_for_migration_check(db,ids)} else {
            question_answers::load(db,ids)?.into_iter().map(|(id,value)|
                Ok((id,serde_json::to_value(value)?))).collect()
        }
    };
    match load(ids.to_vec()) {
        Ok(values)=>values.into_iter().map(|(id,value)|(id,Ok(value))).collect(),
        // Only a failed page is diagnosed per owner. The normal path remains
        // batched, and no broken record prevents checking the rest of the page.
        Err(_)=>ids.iter().filter_map(|id|match load(vec![id.clone()]) {
            Ok(mut values)=>values.remove(id).map(|value|(id.clone(),Ok(value))),
            Err(_)=>Some((id.clone(),Err("typed question/answer read failed; repair its closed adapter".into()))),
        }).collect(),
    }
}

pub fn check_connection(db:&mut Connection)->anyhow::Result<Report> {
    let tx=db.read_transaction().map_err(|_|anyhow::anyhow!("Cannot begin read-only storage preflight"))?;
    let readonly:String=tx.query_row("SHOW transaction_read_only",[],|r|r.get(0))?;
    anyhow::ensure!(readonly=="on","Preflight requires a read-only transaction");
    let schema:u32=tx.query_row("SELECT version FROM factory_schema",[],|r|r.get(0))
        .map_err(|_|anyhow::anyhow!("Cannot identify Factory schema; use an existing schema 72..76 database"))?;
    anyhow::ensure!((72..=76).contains(&schema),
        "Unsupported preflight schema {schema}; use this legacy checker only for schema 72..76, or add an explicit checker for this schema");
    let mut report=Report{schema,..Default::default()};
    let mut distinct=BTreeSet::new();
    for table in ["archive_messages","questions","events","requests"] {
        let mut after=None::<String>;
        loop {
            let headers=page(&tx,table,after.as_deref())
                .map_err(|_|anyhow::anyhow!("Cannot read {table} headers; preflight incomplete"))?;
            if headers.is_empty() {break;}
            report.pages+=1;report.max_page=report.max_page.max(headers.len());
            debug_assert!(headers.len()<=PAGE);
            let ids=headers.iter().map(|h|h.id.clone()).collect::<Vec<_>>();
            let mut values=match table {
                "archive_messages"=>originals(&tx,"archive_message_nodes","sequence",true,&ids)?,
                "events"=>originals(&tx,"event_nodes","sequence",true,&ids)?,
                "requests"=>originals(&tx,"request_nodes","request_id",false,&ids)?,
                "questions" if schema<76=>originals(&tx,"question_payload_nodes","question_id",false,&ids)?,
                "questions"=>typed_questions(&tx,&ids,true),
                _=>unreachable!(),
            };
            let mut answers=if table=="questions" && schema<75 {
                originals(&tx,"question_answer_nodes","question_id",false,&ids)?
            } else if table=="questions" {
                typed_questions(&tx,&ids,false)
            } else {BTreeMap::new()};
            for h in &headers {
                report.checked_records+=1;
                let result=take(&mut values,&h.id).and_then(|value|match table {
                    "archive_messages"=>{
                        factory_core::native_archive::NativeArchiveMessage::from_wire(&value).map_err(native_error)?;
                        if value.get("id").is_some() && value.get("id").and_then(serde_json::Value::as_str)!=Some(&h.identity) {
                            return Err("native archive id conflicts with message header".into());
                        }
                        Ok(())
                    },
                    "questions"=>{
                        NativeQuestionPayload::from_wire(&value).map_err(native_error)?;
                        question_payloads::validate_identity(&value,&h.kind,&h.identity)
                            .map_err(|_|"native question id/session conflicts with header".to_owned())?;
                        if let Some(answer)=answers.remove(&h.id) {
                            let answer=answer?;
                            let typed=question_answers::parse(Some(&answer))
                                .map_err(|_|"question answer requires a closed field/value adapter".to_owned())?;
                            let restored=serde_json::to_value(typed).map_err(|_|"question answer encoding".to_owned())?;
                            if !native_value_exact_eq(&answer,&restored) {
                                return Err("question answer exact roundtrip differs".into());
                            }
                        }
                        Ok(())
                    },
                    "events"=> {
                        if h.id.parse::<i64>().is_err() || h.id.starts_with('-') {
                            return Err("negative/invalid historical event identity".into());
                        }
                        structured_storage::event_replay::check_original(Some((&h.kind,&h.identity)),&h.id,&value)
                    },
                    "requests"=>structured_storage::event_replay::check_original(None,&h.id,&value),
                    _=>unreachable!(),
                });
                if let Err(error)=result {
                    report.failed_records+=1;
                    let mut signature=error.replace(&format!("blocked {}:",h.id),"blocked <owner>:");
                    if !h.identity.is_empty() {
                        signature=signature.replace(&format!("/{}:",h.identity),"/<identity>:");
                    }
                    let signature=format!("{table}: {signature}");
                    if distinct.len()<DIAGNOSTICS && distinct.insert(signature) {
                        report.diagnostics.push(format!("{table}/{}: {}",safe(&h.id),safe(&error)));
                    }
                }
            }
            after=Some(headers.last().unwrap().id.clone());
        }
    }
    // Drop rolls back the read-only transaction. No Store initialization,
    // migrations, schema alterations, temporary tables or backup writes.
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn migration_preflight_is_read_only_bounded_complete_and_redacts_values() {
        let mut db=Connection::open_test(":memory:").unwrap();
        let (_,command)=super::super::migration_fixture::legacy_project_command(&mut db,72,None);
        super::super::migration_fixture::archive_message(&mut db,command.id,&json!({
            "id":"original","type":"DO_NOT_LOG_SECRET_VALUE",
            "model":{"providerID":"provider","id":"model"}}));
        {
            let tx=db.transaction().unwrap();
            for sequence in 0..35u64 {
                let kind=if sequence<25 {format!("unknown.preflight_{sequence}")}else{"discussion.state".into()};
                tx.execute("INSERT INTO events(sequence,kind,aggregate_id,created_unix_ms,has_attachment)
                    VALUES($1,$2,'test-owner',1,false)",params![sequence,kind]).unwrap();
                let rows=flatten_value(&serde_json::Value::Null).into_iter()
                    .map(|n|(sequence.to_string(),n)).collect::<Vec<_>>();
                structured_storage::insert_nodes_batch(&tx,"event_nodes","sequence","bigint",&rows).unwrap();
            }
            let id=QuestionId::new().to_string();
            tx.execute("INSERT INTO questions(id,command_id,kind,external_id,session_id,revision,state,has_attachment,orchestration_note)
                VALUES($1,$2,'form','native-id','session',1,'pending',false,'')",params![id,command.id.to_string()]).unwrap();
            let payload=json!({"id":"wrong-native-id","sessionID":"session","fields":[]});
            let rows=flatten_value(&payload).into_iter().map(|n|(id.clone(),n)).collect::<Vec<_>>();
            structured_storage::insert_nodes_batch(&tx,"question_payload_nodes","question_id","text",&rows).unwrap();
            for i in 0..17 {
                let id=format!("request-{i:02}");
                tx.execute("INSERT INTO requests(id,fingerprint,has_attachment) VALUES($1,'original',false)",[&id]).unwrap();
                let rows=flatten_value(&json!(true)).into_iter().map(|n|(id.clone(),n)).collect::<Vec<_>>();
                structured_storage::insert_nodes_batch(&tx,"request_nodes","request_id","text",&rows).unwrap();
            }
            tx.commit().unwrap();
        }
        let before:u64=db.query_row("SELECT count(*) FROM pg_class WHERE relnamespace=current_schema()::regnamespace",
            [],|r|r.get(0)).unwrap();
        let report=check_connection(&mut db).unwrap();
        assert_eq!(report.checked_records,54);
        assert_eq!(report.failed_records,27);
        assert_eq!(report.max_page,16);
        assert_eq!(report.pages,7);
        assert_eq!(report.diagnostics.len(),20);
        assert!(!report.to_string().contains("DO_NOT_LOG_SECRET_VALUE"));
        assert!(report.to_string().contains("message.type"));
        assert!(report.to_string().contains("questions/"));
        assert_eq!(db.query_row("SELECT version FROM factory_schema",[],|r|r.get::<_,u32>(0)).unwrap(),72);
        assert_eq!(db.query_row("SELECT count(*) FROM pg_class WHERE relnamespace=current_schema()::regnamespace",
            [],|r|r.get::<_,u64>(0)).unwrap(),before);
        assert_eq!(db.query_row("SELECT count(*) FROM events",[],|r|r.get::<_,u64>(0)).unwrap(),35);
        // Same full result on retry; no cursor/state is persisted.
        let again=check_connection(&mut db).unwrap();
        assert_eq!(again.checked_records,report.checked_records);
        assert_eq!(again.failed_records,report.failed_records);
        db.execute_batch("UPDATE factory_schema SET version=78").unwrap();
        let error=check_connection(&mut db).unwrap_err().to_string();
        assert!(error.contains("schema 78") && error.contains("72..76"),"{error}");
    }
}
