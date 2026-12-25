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
#[path = "../../tests/unit/store/question_answers/tests.rs"]
mod tests;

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
