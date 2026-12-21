//! Versioned OpenCode envelope with schema-independent relational tool payloads.
//!
//! JSON is a transport representation only. The public layout describes fixed
//! domain columns/relations shared by the Factory and Runner SQL adapters.
//! Root `id` is supplied by the owning message header, not duplicated in TABLES.
//! The owner stores its presence separately (`native_id_present` in Factory),
//! because legacy internal captures can omit the native identity.
//! Unknown envelope fields never disappear. Tool names, arguments, results,
//! tool metadata and native message metadata are open and preserved as typed
//! relational value rows, without per-tool or per-plugin adapters.
//!
//! Coverage boundary: the published V2 API leaves `Session.Message.Native`
//! open. A read-only rs9tm schema-72 census confirms five native text attributes:
//! itemId, responseId, serviceTier, phase, reasoningEncryptedContent. These have
//! fixed columns at message/content-part level, preserving absent/null/empty
//! shapes and exact string bytes. Any other `native` shape (e.g. Claude Agent's
//! rateLimit or messageID) is kept whole in open typed value rows instead.
//! Fixtures contain synthetic values, never captured provider reasoning.
use serde_json::Value;
use std::fmt;

pub const ADAPTER_VERSION: u16 = 1;

#[derive(Clone, Copy, Debug)]
pub enum ArchiveKind { Text, Number, NumberText, Bool, Object, ObjectText, ObjectNumber, Array }
#[derive(Debug)]
pub struct ArchiveColumn {
    pub path: &'static [&'static str],
    pub name: &'static str,
    pub kind: ArchiveKind,
}
#[derive(Debug)]
pub struct ArchiveTable {
    pub name: &'static str,
    pub parent: Option<usize>,
    pub path: &'static [&'static str],
    pub positions: &'static [&'static str],
    pub columns: &'static [ArchiveColumn],
}
mod schema;
mod legacy_schema;
mod tool_payload;
/// Number-bearing kinds use these ordered scalar slots. `negative_zero` is
/// nullable and may only be true alongside a real zero. It is not a second
/// numeric variant; it restores IEEE-754's sign on engines which normalize -0.
pub use schema::{NUMBER_SLOTS,TABLES};
/// Migration metadata only; never used to validate or store new tool calls.
pub use legacy_schema::TABLES as LEGACY_TABLES;

#[derive(Debug, Clone)]
pub struct AdapterError(pub String);
impl fmt::Display for AdapterError {
    fn fmt(&self,f:&mut fmt::Formatter<'_>)->fmt::Result {f.write_str(&self.0)}
}
impl std::error::Error for AdapterError {}

#[derive(Clone, Debug)]
pub struct NativeArchiveMessage(Value);
impl NativeArchiveMessage {
    pub fn from_wire(value:&Value)->Result<Self,AdapterError> {
        Self::storage_from_wire(value)?;
        Ok(Self(value.clone()))
    }
    /// Validate and encode once for relational writers that do not need an
    /// additional owned copy of the complete original message.
    pub fn storage_from_wire(value:&Value)->Result<Value,AdapterError> {
        for field in [tool_payload::NATIVE_FIELD,tool_payload::METADATA_FIELD] {
            if value.get(field).is_some() {
                return Err(missing(&format!("message.{field}"),"field"));
            }
        }
        let stored=tool_payload::encode(value);
        validate_record(0,&stored,"message")?;
        if let Some(kind)=value.get("type").and_then(Value::as_str) {
            if !["agent-switched","model-switched","location-switched","user","synthetic",
                "system","skill","shell","assistant","compaction","idle",crate::PUBLICATION_ARCHIVE_TYPE].contains(&kind) {
                return Err(missing("message.type",kind));
            }
        }
        for collection in ["content","parts"] {
            for (i,part) in value.get(collection).and_then(Value::as_array).into_iter().flatten().enumerate() {
                let path=format!("message.{collection}[{i}]");
                match part.get("type").and_then(Value::as_str) {
                    Some("text"|"reasoning"|"file")=>{},
                    None if part.get("text").is_some_and(Value::is_string)=>{},
                    // Legacy Factory captures identify a file by the typed
                    // URI/MIME pair, without synthesizing a native type tag.
                    None if part.get("uri").is_some_and(Value::is_string)
                        && part.get("mime").is_some_and(Value::is_string)=>{},
                    Some("tool")=>validate_tool(part,&path)?,
                    other=>return Err(missing(&path,&format!("content variant {other:?}"))),
                }
            }
        }
        Ok(stored)
    }
    pub fn as_wire(&self)->&Value {&self.0}
    pub fn into_wire(self)->Value {self.0}
    pub fn adapter_version(&self)->u16 {ADAPTER_VERSION}
    /// Internal relational representation. Never send this instead of native wire data.
    pub fn to_storage(&self)->Value {tool_payload::encode(&self.0)}
    pub fn from_storage(value:&Value)->Result<Self,AdapterError> {
        let wire=tool_payload::decode(value)?;
        Self::storage_from_wire(&wire)?;
        Ok(Self(wire))
    }
}

fn missing(path:&str,adapter:&str)->AdapterError {
    AdapterError(format!("native archive v{ADAPTER_VERSION}: missing adapter for {adapter} at {path}"))
}

fn at<'a>(mut value:&'a Value,path:&[&str])->Option<&'a Value> {
    for key in path {value=value.get(*key)?;}
    Some(value)
}

fn validate_record(index:usize,value:&Value,path:&str)->Result<(),AdapterError> {
    let table=&TABLES[index];
    if table.columns.first().is_some_and(|c|c.path.is_empty()) {
        validate_cell(&table.columns[0],value,path)?;
        for (child_index, child) in TABLES.iter().enumerate().filter(|(_, t)| t.parent == Some(index)) {
            if let Some(items) = at(value, child.path).and_then(Value::as_array) {
                for (position, item) in items.iter().enumerate() {
                    validate_record(child_index, item, &format!("{path}[{position}]"))?;
                }
            }
        }
        return Ok(());
    }
    if !value.is_object() {return Err(missing(path,"object"));}
    // Walk only objects inside this domain row. Collection elements are checked
    // using their own closed domain relation, never an arbitrary recursive tree.
    fn keys(table:&ArchiveTable,value:&Value,prefix:&mut Vec<String>,path:&str)->Result<(),AdapterError> {
        if let Some(map)=value.as_object() {
            for (key,value) in map {
                if prefix.is_empty() && table.parent.is_none() && key=="id" {
                    if !value.is_string() {return Err(missing(path,"message identity"));}
                    continue;
                }
                prefix.push(key.clone());
                let column=table.columns.iter().find(|c|c.path.iter().copied().eq(prefix.iter().map(String::as_str)))
                    .ok_or_else(||missing(&format!("{path}.{}",prefix.join(".")),"field"))?;
                validate_cell(column,value,&format!("{path}.{}",prefix.join(".")))?;
                if matches!(column.kind,ArchiveKind::Object|ArchiveKind::ObjectText|ArchiveKind::ObjectNumber) && value.is_object() {
                    keys(table,value,prefix,path)?;
                }
                prefix.pop();
            }
        }
        Ok(())
    }
    keys(table,value,&mut vec![],path)?;
    for (child_index,child) in TABLES.iter().enumerate().filter(|(_,t)|t.parent==Some(index)) {
        if let Some(items)=at(value,child.path).and_then(Value::as_array) {
            for (position,item) in items.iter().enumerate() {
                validate_record(child_index,item,&format!("{path}.{}[{position}]",child.path.join(".")))?;
            }
        }
    }
    Ok(())
}

fn validate_cell(column:&ArchiveColumn,value:&Value,path:&str)->Result<(),AdapterError> {
    use ArchiveKind::*;
    if value.is_null() {return Ok(());}
    let valid=match column.kind {
        Text=>value.is_string(),Number=>value.is_number(),
        NumberText=>value.is_number() || value.is_string(),
        Bool=>value.is_boolean(),Object=>value.is_object(),Array=>value.is_array(),
        ObjectText=>value.is_object() || value.is_string(),
        ObjectNumber=>value.is_object() || value.is_number(),
    };
    if valid {Ok(())} else {Err(missing(path,&format!("{:?}",column.kind)))}
}

fn validate_tool(part:&Value,path:&str)->Result<(),AdapterError> {
    part.get("name").or_else(||part.get("tool")).and_then(Value::as_str).filter(|name|!name.is_empty())
        .ok_or_else(||missing(path,"tool name"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    fn assert_tool_roundtrip(value:&serde_json::Value) {
        let parsed=super::NativeArchiveMessage::from_wire(value).unwrap();
        let stored=parsed.to_storage();
        let restored=super::NativeArchiveMessage::from_storage(&stored).unwrap().into_wire();
        assert!(crate::native_value_exact_eq(value,&restored));
    }

    #[test]
    fn recorded_malformed_execute_arguments_are_preserved_not_reexecuted() {
        for collection in ["content","parts"] {
            for x in [serde_json::Value::Null,serde_json::json!(""),serde_json::json!("retained\u{0}界")] {
                let value=serde_json::json!({"id":"msg_execute","type":"assistant",
                    (collection):[{"type":"tool","name":"execute","state":{"status":"completed",
                        "input":{"code":"return search({query:\"example\",","x":x},
                        "metadata":{"error":true,"toolCalls":[],"truncated":false},
                        "content":[{"type":"text","text":"SyntaxError: Unexpected end of input"}]}}]});
                assert!(crate::native_value_exact_eq(
                    super::NativeArchiveMessage::from_wire(&value).unwrap().as_wire(),&value));
            }
        }
    }

    #[test]
    fn arbitrary_remote_inputs_and_new_options_are_preserved() {
        for (tool,input) in [
            ("unregistered_schema",serde_json::json!({"model":"example","mode":"custom"})),
            ("unregistered_create",serde_json::json!({"model":"example","mode":"custom",
                "params":{"background":"transparent","aspectRatio":"21:9","prompt":"A driftwood sprite"}})),
            ("unregistered_wait",serde_json::json!({"historyId":"history","timeoutSeconds":120})),
        ] {
            let value=serde_json::json!({"type":"assistant","content":[{"type":"tool",
                "name":format!("yfr-mcp-4a5b8248-0f8c-4b1c-86f3-13bd31d8293b-1_{tool}"),
                "state":{"status":"completed","input":input,"content":[{"type":"text","text":"{\"status\":\"COMPLETED\"}"}]}}]});
            let parsed=super::NativeArchiveMessage::from_wire(&value).unwrap();
            assert!(crate::native_value_exact_eq(parsed.as_wire(),&value));
            let mut unknown=value;
            unknown["content"][0]["state"]["input"]["unexpected"]=serde_json::json!(true);
            assert_tool_roundtrip(&unknown);
        }
    }

    #[test]
    fn arbitrary_remote_optional_arguments_are_preserved() {
        for collection in ["content","parts"] {
            for input in [
                serde_json::json!({}),
                serde_json::json!({"model":"example","mode":"custom"}),
                serde_json::json!({"model":"example","mode":"custom",
                    "params":{"background":"transparent","aspectRatio":"1:1"}}),
            ] {
                let value=serde_json::json!({"id":"msg_cost","type":"assistant",
                    (collection):[{"type":"tool",
                        "name":"new_remote_method",
                        "state":{"status":"completed","input":input,"metadata":{"truncated":false},
                            "content":[{"type":"text","text":"{\"totalCredits\":2,\"affordable\":true}"}]}}]});
                assert!(crate::native_value_exact_eq(
                    super::NativeArchiveMessage::from_wire(&value).unwrap().as_wire(),&value));
            }
        }
    }

    #[test]
    fn arbitrary_remote_names_keep_input_output_and_status() {
        for collection in ["content","parts"] {
            for status in ["streaming","running","completed","error"] {
                let mut value=serde_json::json!({"id":"msg_remote","type":"assistant"});
                value[collection]=serde_json::json!([{
                    "type":"tool",
                    "name":"new_remote_method",
                    "state":{"status":status,"input":if status=="streaming" {serde_json::json!("")} else {serde_json::json!({})},
                        "content":[{"type":"text","text":"{\"models\":[{\"id\":\"model\",\"credits\":2}]}"}],
                        "metadata":{"truncated":false}}
                }]);
                let parsed=super::NativeArchiveMessage::from_wire(&value).unwrap();
                assert!(crate::native_value_exact_eq(parsed.as_wire(),&value));
            }
        }
        for name in [
            "mcp_bare_method",
            "server:namespace/new-method",
            "yfr-mcp-4a5b8248-0f8c-4b1c-86f3-13bd31d8293b-1_unregistered",
            "yfr-mcp-4a5b8248-0f8c-4b1c-86f3-13bd31d8293b-1_shell",
        ] {
            let value=serde_json::json!({"type":"assistant","content":[
                {"type":"tool","name":name,"state":{"status":"completed","input":{}}}]});
            assert_tool_roundtrip(&value);
        }
    }
    #[test]
    fn historical_factory_publication_preserves_original_type() {
        let value = serde_json::json!({"id":"factory_publication_fixture",
            "type":crate::PUBLICATION_ARCHIVE_TYPE,"time":{"created":123},
            "publication":{"unix_ms":123,"outcome":"not_published"}});
        assert!(crate::native_value_exact_eq(
            super::NativeArchiveMessage::from_wire(&value).unwrap().as_wire(), &value));
        let mut unknown = value;
        unknown["type"] = serde_json::json!("unrecognized_historical_type");
        assert!(super::NativeArchiveMessage::from_wire(&unknown).is_err());
        unknown.as_object_mut().unwrap().remove("type");
        assert!(super::NativeArchiveMessage::from_wire(&unknown).unwrap().as_wire().get("type").is_none());
    }
    #[test]
    fn census_backed_shapes_and_new_tool_fields_round_trip_without_field_adapters() {
        let value: serde_json::Value = serde_json::from_str(include_str!(
            "../tests/fixtures/native_archive_census.json")).unwrap();
        let parsed = super::NativeArchiveMessage::from_wire(&value).unwrap();
        assert!(crate::native_value_exact_eq(parsed.as_wire(), &value));
        let mut parts = value.clone();
        parts["parts"] = parts.as_object_mut().unwrap().remove("content").unwrap();
        assert!(super::NativeArchiveMessage::from_wire(&parts).is_ok());
        let mut malformed = value.clone();
        malformed["content"][1]["state"]["metadata"]["answers"][0][0] = serde_json::json!({"unexpected":true});
        assert_tool_roundtrip(&malformed);
        let mut malformed_namespace = value.clone();
        malformed_namespace["content"][2]["state"]["metadata"]["toolCalls"][0]["input"]["namespace"] =
            serde_json::json!({"unexpected":true});
        assert_tool_roundtrip(&malformed_namespace);
        let mut unknown = value;
        unknown["content"][2]["state"]["metadata"]["toolCalls"][0]["input"]["unknown"] = serde_json::json!(true);
        assert_tool_roundtrip(&unknown);
    }
    use super::*;
    use serde_json::json;
    #[test]
    fn completed_websearch_preserves_provider_metadata_and_full_results() {
        for collection in ["content","parts"] {
            for metadata in [json!({"truncated":false}),json!({"provider":null,"truncated":false}),
                json!({"provider":"","truncated":false}),json!({"provider":"parallel","truncated":false}),
                json!({"provider":"exa\u{0}界","truncated":false})] {
                let mut value=json!({"id":"msg_search","type":"assistant"});
                value[collection]=json!([{"type":"tool","id":"search","name":"websearch","executed":false,
                    "state":{"status":"completed","input":{"query":"Claude authentication"},
                        "content":[{"type":"text","text":"Full result\nhttps://example.invalid/docs\n\u{0}界"}],
                        "metadata":metadata}}]);
                let restored=NativeArchiveMessage::from_wire(&value).unwrap().into_wire();
                assert!(crate::native_value_exact_eq(&value,&restored));
                value[collection][0]["state"]["metadata"]["provider"]=json!({"unsupported":"object"});
                assert_tool_roundtrip(&value);
            }
        }
    }
    #[test]
    fn observed_provider_native_attributes_use_closed_lossless_text_fields_and_others_stay_open() {
        let value=json!({"id":"msg_fixture_native","type":"assistant",
            "native":{"responseId":"resp_fixture","serviceTier":"default"},
            "content":[
                {"type":"text","text":"fixture","native":{"itemId":"item_fixture","phase":"final_answer"}},
                {"type":"reasoning","text":"","native":{"itemId":"reasoning_fixture",
                    "reasoningEncryptedContent":"synthetic-only\u{0}界"}},
                {"type":"text","text":"","native":{"itemId":"","responseId":null,"serviceTier":"",
                    "phase":null,"reasoningEncryptedContent":""}}
            ]});
        let restored=NativeArchiveMessage::from_wire(&value).unwrap().into_wire();
        assert!(crate::native_value_exact_eq(&value,&restored));
        for native in [
            json!({"futureProviderField":"not allowed"}),
            json!({"itemId":{"unsupported":"object"}}),
            json!({"reasoningEncryptedContent":["unsupported"]}),
        ] {
            let value=json!({"id":"msg_fixture","native":native});
            let stored=NativeArchiveMessage::from_wire(&value).unwrap().to_storage();
            assert!(stored.get("native").is_none());
            assert!(crate::native_value_exact_eq(&value,NativeArchiveMessage::from_storage(&stored).unwrap().as_wire()));
        }
    }
    #[test]
    fn legacy_untagged_uri_mime_content_preserves_original_shape() {
        let value=json!({"id":"msg_large","content":[{"uri":"file:///work/large.bin","mime":"application/octet-stream"}]});
        let restored=NativeArchiveMessage::from_wire(&value).unwrap().into_wire();
        assert!(crate::native_value_exact_eq(&value,&restored));
        assert!(restored["content"][0].get("type").is_none());
        assert!(NativeArchiveMessage::from_wire(&json!({"id":"msg","content":[{"uri":"file:///missing-mime"}]})).is_err());
    }
    #[test]
    fn factory_plugin_tools_preserve_streaming_and_typed_inputs() {
        for (name,input) in [
            (crate::FACTORY_HANDOFF_ACTION,json!({})),
            ("factory_save_intent",json!({"title":"Prüfung 界","prompt":"Implementierung\nund Tests","enqueue":false})),
        ] {
            for status in ["running","completed","error","streaming"] {
                let input=if status=="streaming" {json!("{\"title\":\"Prü")} else {input.clone()};
                let value=json!({"id":"msg_factory","type":"assistant","content":[{
                    "type":"tool","id":"call_factory","name":name,"time":{"created":1},
                    "state":{"status":status,"input":input,"metadata":{},
                        "content":[{"type":"text","text":"The Intent request was acknowledged. The Factory Intent list shows the actual saved or queued result."}]}
                }]});
                assert_eq!(NativeArchiveMessage::from_wire(&value).unwrap().into_wire(),value);
            }
        }
        for input in [json!({}),json!({"title":"t","prompt":"p"}),
            json!({"title":null,"prompt":"p","enqueue":true}),
            json!({"title":"t","prompt":"p","enqueue":"true"})] {
            let value=json!({"id":"msg","content":[{"type":"tool","name":"factory_save_intent",
                "state":{"status":"running","input":input}}]});
            assert_tool_roundtrip(&value);
        }
        let extra=json!({"id":"msg","content":[{"type":"tool","name":crate::FACTORY_HANDOFF_ACTION,
            "state":{"status":"running","input":{"title":"not allowed"}}}]});
        assert_tool_roundtrip(&extra);
    }
    #[test]
    fn closed_contract_preserves_native_scalars_and_empty_shapes() {
        let value=json!({"id":"msg_a","type":"assistant","metadata":{},"native":{},
            "time":{"created":-0.0,"completed":18446744073709551615u64},
            "content":[{"type":"tool","name":"read","state":{"status":"streaming",
                "input":"{\"filePath\":\"a\u{0}界"}},{"type":"text","text":"\u{0}界"}],
            "files":[],"error":null});
        assert_eq!(NativeArchiveMessage::from_wire(&value).unwrap().into_wire(),value);
    }
    #[test]
    fn shell_max_preserves_typed_input_in_both_native_layouts() {
        for collection in ["content","parts"] {
            for name in ["shell","bash"] {
                for nested in [false,true] {
                    for max in [json!(2000),json!(u64::MAX),json!(-0.0),Value::Null] {
                        let input=json!({"command":"printf test","max":max});
                        let part=if nested {
                            json!({"type":"tool","name":name,"state":{"status":"completed","input":input}})
                        } else {json!({"type":"tool","name":name,"input":input})};
                        let value=json!({"id":"msg_shell_max",(collection):[part]});
                        assert_eq!(NativeArchiveMessage::from_wire(&value).unwrap().into_wire(),value);
                    }
                }
            }
        }
        for (name,max) in [("shell",json!("2000")),("read",json!(2000))] {
            let value=json!({"content":[{"type":"tool","name":name,"state":{"input":{"max":max}}}]});
            assert_tool_roundtrip(&value);
        }
    }
    #[test]
    fn unknown_adapters_fail_without_discarding_originals() {
        for value in [
            json!({"id":"msg","unknown":true}),
            json!({"id":"msg","type":"future"}),
        ] {
            let original=value.clone();
            assert!(NativeArchiveMessage::from_wire(&value).unwrap_err().to_string().contains("missing adapter"));
            assert_eq!(value,original);
        }
    }
}
