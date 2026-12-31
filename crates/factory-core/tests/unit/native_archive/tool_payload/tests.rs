use super::*;
use crate::native_archive::NativeArchiveMessage;
use serde_json::json;

#[test]
fn message_metadata_is_an_open_lossless_contract_not_a_field_catalog() {
    for metadata in [
        json!({}),
        json!({"agent":"merger"}),
        json!({
        "agent":{"name":"merger","options":[null,{},[],true,false,u64::MAX,i64::MIN,-0.0]},
        "instruction":{"paths":["a\0λ"],"future":{"flag":true}},
        "factory_command":"command","metadata_payload":{"native":"not a storage marker"},
        "plugin.工具":{"nested":{"text":"\0λ"}}}),
    ] {
        let value =
            json!({"id":"msg_metadata","type":"synthetic","text":"prompt","metadata":metadata});
        let parsed = NativeArchiveMessage::from_wire(&value).unwrap();
        let stored = parsed.to_storage();
        assert!(
            stored.get("metadata").is_none(),
            "metadata must not be stored twice"
        );
        assert!(stored[METADATA_FIELD].is_array());
        let restored = NativeArchiveMessage::from_storage(&stored)
            .unwrap()
            .into_wire();
        assert!(crate::native_value_exact_eq(&value, &restored));
    }
    for value in [
        json!({"id":"absent","type":"idle"}),
        json!({"id":"null","type":"idle","metadata":null}),
    ] {
        let stored = NativeArchiveMessage::from_wire(&value)
            .unwrap()
            .to_storage();
        assert!(stored.get(METADATA_FIELD).is_none());
        assert!(crate::native_value_exact_eq(
            &value,
            &NativeArchiveMessage::from_storage(&stored)
                .unwrap()
                .into_wire()
        ));
    }
}

#[test]
fn historical_metadata_columns_remain_readable_and_payload_conflicts_are_rejected() {
    let legacy = json!({"id":"legacy","type":"user","metadata":{"factory_command":"old",
        "instruction":{"paths":["old\0λ"]}}});
    assert!(crate::native_value_exact_eq(
        &legacy,
        &NativeArchiveMessage::from_storage(&legacy)
            .unwrap()
            .into_wire()
    ));
    let mut stored = NativeArchiveMessage::from_wire(&legacy)
        .unwrap()
        .to_storage();
    stored["metadata"] = json!({"factory_command":"duplicate"});
    assert!(NativeArchiveMessage::from_storage(&stored).is_err());
    assert!(
        NativeArchiveMessage::from_wire(&json!({"type":"idle","metadata_payload":[]})).is_err()
    );
    assert!(
        NativeArchiveMessage::from_wire(&json!({"type":"idle","metadata":"not an object"}))
            .is_err()
    );
}

#[test]
fn arbitrary_tools_and_nested_payloads_round_trip_without_a_catalog() {
    for collection in ["content", "parts"] {
        for name in [
            "brand_new_tool",
            "yfr-any-server-99_tool_not_known_before",
            "local_mcp.resource/read",
            "provider.工具",
            "execute",
        ] {
            let value = json!({"id":"msg_generic","type":"assistant",(collection):[{
                "type":"tool","id":"call_generic","name":name,
                "input":{"unknown":[null,{},[],true,false,{"\u{0}界":"", ("long-key".repeat(2000)):"value"}]},
                "state":{"status":"future-status","input":{"new_option":false,
                    "numbers":[i64::MIN,u64::MAX,-0.0,0.0,1.25,1e100]},
                    "metadata":{"arbitrary":{"nested":[[],{},null]}},
                    "content":[{"type":"resource_link","new_field":{"uri":"mcp://example/item"}}],
                    "structuredContent":{"anything":{"more":[1,2,3]}}},
                "output":{"not":"restricted to strings"},
                "future_extension":{"new":"value"},
                "tool_payload":{"even_the_storage_field_name":"is valid native data"}
            }]});
            let parsed = NativeArchiveMessage::from_wire(&value).unwrap();
            let stored = parsed.to_storage();
            let part = &stored[collection][0];
            assert!(part.get("state").is_none());
            assert!(part.get("input").is_none());
            assert!(part.get("output").is_none());
            assert!(part[FIELD].as_array().unwrap().len() > 20);
            let restored = NativeArchiveMessage::from_storage(&stored)
                .unwrap()
                .into_wire();
            assert!(crate::native_value_exact_eq(&value, &restored));
        }
    }
}

#[test]
fn open_native_attributes_round_trip_and_closed_ones_keep_their_columns() {
    let rate_limit = json!({"rateLimit":{"status":"allowed","resetsAt":1,"isUsingOverage":false,
        "unifiedWindows":{"five_hour":{"utilization":0.31,"status":"allowed"}}}});
    let value = json!({"id":"msg_claude","type":"assistant","native":rate_limit,
        "content":[{"type":"text","text":"ok","native":{"messageID":"msg_1"}},
            {"type":"reasoning","text":"","native":{"itemId":"closed"}},
            {"type":"tool","name":"read","native":{"itemId":"closed","extra":[1]}}]});
    let stored = NativeArchiveMessage::from_wire(&value)
        .unwrap()
        .to_storage();
    assert!(stored.get("native").is_none());
    assert!(stored[NATIVE_FIELD].as_array().unwrap().len() > 5);
    assert!(stored["content"][0].get("native").is_none());
    assert_eq!(stored["content"][1]["native"], json!({"itemId":"closed"}));
    assert!(stored["content"][2].get("native").is_none());
    let restored = NativeArchiveMessage::from_storage(&stored)
        .unwrap()
        .into_wire();
    assert!(crate::native_value_exact_eq(&value, &restored));
    let closed = json!({"id":"msg","native":{"itemId":"a","phase":null}});
    assert!(NativeArchiveMessage::from_wire(&closed)
        .unwrap()
        .to_storage()
        .get(NATIVE_FIELD)
        .is_none());
    assert!(NativeArchiveMessage::from_wire(&json!({"native_payload":[]})).is_err());
    let mut duplicate = stored.clone();
    duplicate["native"] = json!({});
    assert!(NativeArchiveMessage::from_storage(&duplicate).is_err());
}

#[test]
fn payload_presence_and_scalar_variants_are_exact() {
    for input in [
        None,
        Some(Value::Null),
        Some(json!("")),
        Some(json!("partial {")),
        Some(json!({})),
        Some(json!([])),
        Some(json!(false)),
        Some(json!(-0.0)),
    ] {
        let mut value = json!({"content":[{"type":"tool","tool":"unknown-tool"}]});
        if let Some(input) = input {
            value["content"][0]["input"] = input;
        }
        let parsed = NativeArchiveMessage::from_wire(&value).unwrap();
        let restored = NativeArchiveMessage::from_storage(&parsed.to_storage())
            .unwrap()
            .into_wire();
        assert!(crate::native_value_exact_eq(&value, &restored));
    }
}

#[test]
fn old_typed_storage_is_read_without_rewriting_history() {
    let legacy = json!({"id":"legacy","parts":[{"type":"tool","name":"read",
        "state":{"status":"completed","input":{"path":"original"},
            "content":[{"type":"text","text":"old result"}],"metadata":{"truncated":false}}}]});
    assert!(crate::native_value_exact_eq(
        NativeArchiveMessage::from_storage(&legacy)
            .unwrap()
            .as_wire(),
        &legacy
    ));
}

#[test]
fn corrupt_trees_are_rejected_without_changing_original_data() {
    let value = json!({"content":[{"type":"tool","name":"any",
        "input":{"children":[1,2]}}]});
    let stored = NativeArchiveMessage::from_wire(&value)
        .unwrap()
        .to_storage();
    for modification in 0..5 {
        let mut broken = stored.clone();
        let nodes = broken["content"][0][FIELD].as_array_mut().unwrap();
        match modification {
            0 => nodes[1]["parent"] = json!(nodes.len() + 1),
            1 => nodes[0]["key"] = json!("name"),
            2 => nodes[0]["kind"] = json!("string"),
            3 => nodes[0]["boolean"] = json!(true),
            _ => nodes[1]["parent"] = json!(1),
        }
        assert!(NativeArchiveMessage::from_storage(&broken).is_err());
    }
    assert!(crate::native_value_exact_eq(
        &value,
        NativeArchiveMessage::from_storage(&stored)
            .unwrap()
            .as_wire()
    ));
}
