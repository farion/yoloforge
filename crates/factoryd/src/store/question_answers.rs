//! Native form field values and permission decisions, not arbitrary JSON trees.
use super::*;
use std::collections::BTreeMap;

pub(super) fn parse(value:Option<&serde_json::Value>)->Result<Option<NativeFormAnswer>> {
    value.map(|v|serde_json::from_value(v.clone()).map_err(|_|StoreError::Invalid(
        "Question answer needs a typed adapter: expected named string, number, boolean or string-selection fields")))
        .transpose()
}

pub(super) fn save(tx:&Transaction<'_>,id:QuestionId,value:Option<&NativeFormAnswer>)->Result<()> {
    let id=id.to_string();
    tx.execute("DELETE FROM question_answer_values WHERE question_id=$1",[&id])?;
    tx.execute("UPDATE questions SET answer_present=$2 WHERE id=$1",params![id,value.is_some()])?;
    let Some(value)=value else {return Ok(())};
    let mut keys=Vec::new();
    let mut kinds=Vec::new();
    let mut texts=Vec::new();
    let mut booleans=Vec::new();
    let mut signed_values=Vec::new();
    let mut unsigned_values=Vec::new();
    let mut real_values=Vec::new();
    let mut choice_keys=Vec::new();
    let mut positions=Vec::new();
    let mut choices=Vec::new();
    for (key,value) in value {
        let (kind,text,boolean,signed,unsigned,real)=match value {
            NativeFormValue::Text(v)=>("text",Some(v.as_bytes()),None,None,None,None),
            NativeFormValue::Boolean(v)=>("boolean",None,Some(*v),None,None,None),
            NativeFormValue::Selections(_)=>("selections",None,None,None,None,None),
            NativeFormValue::Number(v)=>{
                if let Some(v)=v.as_i64() {("signed",None,None,Some(v),None,None)}
                else if let Some(v)=v.as_u64() {("unsigned",None,None,None,Some(v),None)}
                else {("real",None,None,None,None,Some(v.as_f64().ok_or(StoreError::Internal)?))}
            },
        };
        keys.push(hex(key.as_bytes()));
        kinds.push(kind.to_owned());
        texts.push(text.map(hex));
        booleans.push(boolean.map(|v|v.to_string()));
        signed_values.push(signed.map(|v|v.to_string()));
        unsigned_values.push(unsigned.map(|v|v.to_string()));
        real_values.push(real.map(|v|v.to_string()));
        if let NativeFormValue::Selections(values)=value {
            for (position,selection) in values.iter().enumerate() {
                choice_keys.push(hex(key.as_bytes()));
                positions.push(position.to_string());
                choices.push(hex(selection.as_bytes()));
            }
        }
    }
    if !keys.is_empty() {
        tx.execute("INSERT INTO question_answer_values(question_id,field_key_utf8,kind,text_utf8,
            boolean_value,signed_value,unsigned_value,real_value)
            SELECT $1,decode(k,'hex'),kind,decode(t,'hex'),b::boolean,s::bigint,u::numeric,r::double precision
            FROM unnest($2::text[],$3::text[],$4::text[],$5::text[],$6::text[],$7::text[],$8::text[])
                AS v(k,kind,t,b,s,u,r)",
            params![id,keys,kinds,texts,booleans,signed_values,unsigned_values,real_values])?;
    }
    if !choice_keys.is_empty() {
        tx.execute("INSERT INTO question_answer_selections(question_id,field_key_utf8,position,selection_utf8)
            SELECT $1,decode(k,'hex'),p::integer,decode(v,'hex') FROM unnest($2::text[],$3::text[],$4::text[]) AS s(k,p,v)",
            params![id,choice_keys,positions,choices])?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn stateless_yolo720_typed_answer_storage_keeps_original_utf8() {
        let fixture:serde_json::Value=serde_json::from_str(include_str!(
            "../../../../shared/question-answer-utf8.json")).unwrap();
        let question:Question=serde_json::from_value(fixture["question"].clone()).unwrap();
        let option=question.external.payload["fields"][0]["options"][0]["value"].clone();
        for original in [json!({"q0":option}),question.answer.clone().unwrap()] {
            let typed=parse(Some(&original)).unwrap().unwrap();
            assert_eq!(serde_json::to_value(&typed).unwrap(),original);
            let NativeFormValue::Text(value)=&typed["q0"] else {panic!("Expected text answer");};
            // save writes value.as_bytes() via PostgreSQL decode(...,'hex');
            // load calls text on the returned bytes. No locale conversion.
            let bytes=value.as_bytes().to_vec();
            assert_eq!(hex(&bytes),hex(original["q0"].as_str().unwrap().as_bytes()));
            assert_eq!(text(bytes).unwrap(),original["q0"].as_str().unwrap());
        }
        assert_eq!(question.answer.unwrap()["q0"],"Standardlizenz bestÃ¤tigen");
    }

    #[test]
    fn migration_preserves_values_and_rolls_back_unsupported_originals() {
        let dir=tempfile::tempdir().unwrap();
        let mut db=Connection::open_test(&dir.path().join("answers")).unwrap();
        db.execute_batch("CREATE TABLE questions(id text COLLATE \"C\" PRIMARY KEY,
            clarification_answer text,answer_decision text)").unwrap();
        let legacy=include_str!("../../postgres/071_relational_structured_values.sql");
        let ddl=legacy.split("CREATE TABLE question_answer_nodes").nth(1).unwrap()
            .split_once(';').unwrap().0;
        db.execute_batch(&format!("CREATE TABLE question_answer_nodes{ddl}")).unwrap();
        let id=QuestionId::new();
        db.execute("INSERT INTO questions(id) VALUES($1)",[id.to_string()]).unwrap();
        db.execute("INSERT INTO question_answer_nodes(question_id,node_id,value_kind)
            VALUES($1,0,'null')",[id.to_string()]).unwrap();
        {
            let tx=db.transaction().unwrap();
            assert!(migrate(&tx).unwrap_err().to_string().contains("typed adapter"));
        }
        let kind:String=db.query_row("SELECT value_kind FROM question_answer_nodes",[],
            |r|r.get(0)).unwrap();
        assert_eq!(kind,"null");
        db.execute_batch("UPDATE question_answer_nodes SET value_kind='object'").unwrap();
        db.execute("INSERT INTO question_answer_nodes(question_id,node_id,parent_id,key_utf8,value_kind,text_utf8)
            VALUES($1,1,0,$2,'text',$3)",
            params![id.to_string(),b"text".as_slice(),"原始\u{0}".as_bytes()]).unwrap();
        db.execute("INSERT INTO question_answer_nodes(question_id,node_id,parent_id,key_utf8,value_kind,uint_value)
            VALUES($1,2,0,$2,'uint',18446744073709551615)",
            params![id.to_string(),b"max".as_slice()]).unwrap();
        let tx=db.transaction().unwrap();
        migrate(&tx).unwrap();
        tx.commit().unwrap();
        assert_eq!(serde_json::to_value(&load(&db,vec![id.to_string()]).unwrap()[&id.to_string()]).unwrap(),
            json!({"text":"原始\u{0}","max":u64::MAX}));
        let raw=json!({"nul\u{0}":"原始\u{0}","max":u64::MAX,"min":i64::MIN,
            "real":-0.125,"negative_zero":-0.0,"boolean":false,"empty":[],
            "choices":["b","a","b","\u{0}"]});
        let answer=parse(Some(&raw)).unwrap();
        {
            let tx=db.transaction().unwrap();
            save(&tx,id,answer.as_ref()).unwrap();
            tx.commit().unwrap();
        }
        assert_eq!(serde_json::to_value(&load(&db,vec![id.to_string()]).unwrap()[&id.to_string()]).unwrap(),raw);
        {
            let reopened=Connection::open_test(&dir.path().join("answers")).unwrap();
            let restored=serde_json::to_value(&load(&reopened,vec![id.to_string()]).unwrap()[&id.to_string()]).unwrap();
            assert_eq!(restored["negative_zero"].as_f64().unwrap().to_bits(),(-0.0f64).to_bits());
            assert_eq!(restored.to_string(),raw.to_string());
        }
        db.execute_batch("ALTER TABLE question_answer_selections ADD CONSTRAINT injected_failure
            CHECK(position<0) NOT VALID").unwrap();
        {
            let tx=db.transaction().unwrap();
            assert!(save(&tx,id,answer.as_ref()).is_err());
        }
        assert_eq!(serde_json::to_value(&load(&db,vec![id.to_string()]).unwrap()[&id.to_string()]).unwrap(),raw);
        {
            let tx=db.transaction().unwrap();
            save(&tx,id,None).unwrap();
            tx.commit().unwrap();
        }
        assert!(!load(&db,vec![id.to_string()]).unwrap().contains_key(&id.to_string()));
        {
            let tx=db.transaction().unwrap();
            save(&tx,id,Some(&BTreeMap::new())).unwrap();
            tx.commit().unwrap();
        }
        assert!(load(&db,vec![id.to_string()]).unwrap()[&id.to_string()].is_empty());
    }
}

fn hex(bytes:&[u8])->String {
    use std::fmt::Write;
    let mut value=String::with_capacity(bytes.len()*2);
    for byte in bytes {write!(&mut value,"{byte:02x}").expect("String write");}
    value
}

fn text(bytes:Vec<u8>)->pg::Result<String> {
    String::from_utf8(bytes).map_err(|_|pg::Error::Conversion)
}

pub(super) fn load(db:&Connection,ids:Vec<String>)->Result<BTreeMap<String,NativeFormAnswer>> {
    if ids.is_empty() {return Ok(BTreeMap::new());}
    let mut result=BTreeMap::<String,NativeFormAnswer>::new();
    let mut statement=db.prepare("SELECT id FROM questions WHERE id=ANY($1::text[]) AND answer_present")?;
    for id in statement.query_map(params![ids.clone()],|r|r.get::<_,String>(0))? {
        result.insert(id?,BTreeMap::new());
    }
    let mut statement=db.prepare("SELECT question_id,field_key_utf8,kind,text_utf8,boolean_value,
        signed_value,unsigned_value::text,real_value FROM question_answer_values
        WHERE question_id=ANY($1::text[]) ORDER BY question_id,field_key_utf8")?;
    for row in statement.query_map(params![ids.clone()],|r|{
        let value=match r.get::<_,String>(2)?.as_str() {
            "text"=>NativeFormValue::Text(text(r.get(3)?)?),
            "boolean"=>NativeFormValue::Boolean(r.get(4)?),
            "signed"=>NativeFormValue::Number(r.get::<_,i64>(5)?.into()),
            "unsigned"=>NativeFormValue::Number(r.get::<_,String>(6)?.parse::<u64>()
                .map_err(|_|pg::Error::Conversion)?.into()),
            "real"=>NativeFormValue::Number(serde_json::Number::from_f64(r.get(7)?).ok_or(pg::Error::Conversion)?),
            "selections"=>NativeFormValue::Selections(vec![]),
            _=>return Err(pg::Error::Conversion),
        };
        Ok((r.get::<_,String>(0)?,text(r.get(1)?)?,value))
    })? {
        let (id,key,value)=row?;
        result.get_mut(&id).ok_or(StoreError::Internal)?.insert(key,value);
    }
    let mut statement=db.prepare("SELECT question_id,field_key_utf8,position,selection_utf8
        FROM question_answer_selections WHERE question_id=ANY($1::text[])
        ORDER BY question_id,field_key_utf8,position")?;
    for row in statement.query_map(params![ids],|r|Ok((r.get::<_,String>(0)?,text(r.get(1)?)?,
        r.get::<_,u64>(2)?,text(r.get(3)?)?)))? {
        let (id,key,position,selection)=row?;
        let Some(NativeFormValue::Selections(values))=result.get_mut(&id).and_then(|a|a.get_mut(&key))
            else {return Err(StoreError::Internal)};
        if position!=values.len() as u64 {return Err(StoreError::Internal);}
        values.push(selection);
    }
    Ok(result)
}

pub(super) fn migrate(tx:&Transaction<'_>)->anyhow::Result<()> {
    tx.execute_batch(include_str!("../../postgres/075_question_answers.sql"))?;
    let mut after=String::new();
    loop {
        let mut statement=tx.prepare("SELECT q.id FROM questions q WHERE q.id>$1
            AND EXISTS(SELECT 1 FROM question_answer_nodes a WHERE a.question_id=q.id)
            ORDER BY q.id LIMIT 32")?;
        let ids=statement.query_map([&after],|r|r.get::<_,String>(0))?.collect::<pg::Result<Vec<_>>>()?;
        if ids.is_empty() {break;}
        let originals=super::structured_storage::legacy_question_answers(tx,ids.clone())
            .map_err(|e|anyhow::anyhow!("Read original question answers: {e:?}"))?;
        for id in &ids {
            let raw=originals.get(id).ok_or_else(||anyhow::anyhow!("Question {id}: original answer missing"))?;
            let answer=parse(Some(raw)).map_err(|e|anyhow::anyhow!("Question {id}: {e:?}; original answer retained"))?;
            save(tx,id.parse()?,answer.as_ref())
                .map_err(|e|anyhow::anyhow!("Question {id}: save typed answer: {e:?}"))?;
        }
        let restored=load(tx,ids.clone())
            .map_err(|e|anyhow::anyhow!("Verify typed question answers: {e:?}"))?;
        for id in &ids {
            anyhow::ensure!(native_value_exact_eq(&serde_json::to_value(restored.get(id))?,originals.get(id).unwrap()),
                "Question {id}: typed answer round-trip differs; original answer retained");
        }
        after=ids.last().unwrap().clone();
    }
    tx.execute_batch("DROP TABLE question_answer_nodes;
        ALTER TABLE questions DROP COLUMN clarification_answer,DROP COLUMN answer_decision")?;
    Ok(())
}
