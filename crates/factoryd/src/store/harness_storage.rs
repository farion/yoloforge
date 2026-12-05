//! Closed harness adapter: ordered instruction paths and the empty MCP registry.
//! Other native configuration requires a concrete adapter before it can persist.
use super::*;
use std::collections::BTreeMap;

pub(super) type Harness = NativeHarness;

pub(super) fn parse(value: Option<&serde_json::Value>) -> Result<Option<Harness>> {
    NativeHarness::parse(value).map_err(StoreError::Invalid)
}

#[derive(Clone,Copy)]
pub(super) enum Owner { Project, Command }
impl Owner {
    fn tables(self)->(&'static str,&'static str,&'static str,&'static str) {
        match self {
            Self::Project=>("project_setups","project_harness_instructions","project_id","harness_enabled"),
            Self::Command=>("command_workspaces","command_harness_instructions","command_id","setup_harness_enabled"),
        }
    }
}

pub(super) fn save(tx:&Transaction<'_>,owner:Owner,id:&str,value:Option<&Harness>)->Result<()> {
    let (parent,children,key,_)=owner.tables();
    tx.execute(&format!("UPDATE {parent} SET harness_instructions_present=$2,harness_mcp_present=$3,
        harness_servers_present=$4 WHERE {key}=$1"),
        params![id,value.is_some_and(|v|v.instructions.is_some()),value.is_some_and(|v|v.mcp),
            value.is_some_and(|v|v.servers)])?;
    tx.execute(&format!("DELETE FROM {children} WHERE {key}=$1"),[id])?;
    if let Some(instructions)=value.and_then(|v|v.instructions.as_ref()) {
        for (position,path) in instructions.iter().enumerate() {
            tx.execute(&format!("INSERT INTO {children}({key},position,path_utf8) VALUES($1,$2,$3)"),
                params![id,position as i64,path.as_bytes()])?;
        }
    }
    Ok(())
}

pub(super) fn load(db:&Connection,owner:Owner,ids:Vec<String>)->Result<BTreeMap<String,serde_json::Value>> {
    if ids.is_empty() {return Ok(BTreeMap::new());}
    let (parent,children,key,enabled)=owner.tables();
    let mut statement=db.prepare(&format!("SELECT p.{key},p.harness_instructions_present,
        p.harness_mcp_present,p.harness_servers_present,i.position,i.path_utf8
        FROM {parent} p LEFT JOIN {children} i ON i.{key}=p.{key}
        WHERE p.{key}=ANY($1::text[]) AND p.{enabled}
        ORDER BY p.{key},i.position"))?;
    let mut result=BTreeMap::<String,serde_json::Value>::new();
    for row in statement.query_map(params![ids],|r|Ok((r.get::<_,String>(0)?,r.get::<_,bool>(1)?,
        r.get::<_,bool>(2)?,r.get::<_,bool>(3)?,r.get::<_,Option<i64>>(4)?,r.get::<_,Option<Vec<u8>>>(5)?)))? {
        let (id,instructions,mcp,servers,position,path)=row?;
        if servers && !mcp {return Err(StoreError::Internal);}
        let value=result.entry(id).or_insert_with(||{
            let mut value=serde_json::json!({});
            if instructions {value["instructions"]=serde_json::json!([]);}
            if mcp {value["mcp"]=serde_json::json!({});}
            if servers {value["mcp"]["servers"]=serde_json::json!({});}
            value
        });
        if let Some(position)=position {
            let paths=value["instructions"].as_array_mut().ok_or(StoreError::Internal)?;
            if position!=paths.len() as i64 {return Err(StoreError::Internal);}
            let path=String::from_utf8(path.ok_or(StoreError::Internal)?).map_err(|_|StoreError::Internal)?;
            paths.push(serde_json::Value::String(path));
        }
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn closed_contract_preserves_optional_empty_shapes_and_rejects_unmodeled_values() {
        assert!(parse(None).unwrap().is_none());
        let empty=parse(Some(&json!({}))).unwrap().unwrap();
        assert!(empty.instructions.is_none() && !empty.mcp && !empty.servers);
        let explicit=parse(Some(&json!({"instructions":[],"mcp":{}}))).unwrap().unwrap();
        assert_eq!(explicit.instructions,Some(vec![]));
        assert!(explicit.mcp && !explicit.servers);
        let nested=parse(Some(&json!({"mcp":{"servers":{}}}))).unwrap().unwrap();
        assert!(nested.mcp && nested.servers);
        for invalid in [json!(null),json!([]),json!({"instructions":null}),
            json!({"instructions":[1]}),json!({"instructions":["a"],"future":true}),
            json!({"mcp":null}),json!({"mcp":{"servers":null}}),
            json!({"mcp":{"servers":{},"future":true}}),json!({"mcp":{"servers":{"x":{}}}})] {
            assert!(parse(Some(&invalid)).is_err(),"{invalid}");
        }
    }
}
