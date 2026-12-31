fn assert_tool_roundtrip(value: &serde_json::Value) {
    let parsed = super::NativeArchiveMessage::from_wire(value).unwrap();
    let stored = parsed.to_storage();
    let restored = super::NativeArchiveMessage::from_storage(&stored)
        .unwrap()
        .into_wire();
    assert!(crate::native_value_exact_eq(value, &restored));
}

#[test]
fn recorded_malformed_execute_arguments_are_preserved_not_reexecuted() {
    for collection in ["content", "parts"] {
        for x in [
            serde_json::Value::Null,
            serde_json::json!(""),
            serde_json::json!("retained\u{0}界"),
        ] {
            let value = serde_json::json!({"id":"msg_execute","type":"assistant",
                (collection):[{"type":"tool","name":"execute","state":{"status":"completed",
                    "input":{"code":"return search({query:\"example\",","x":x},
                    "metadata":{"error":true,"toolCalls":[],"truncated":false},
                    "content":[{"type":"text","text":"SyntaxError: Unexpected end of input"}]}}]});
            assert!(crate::native_value_exact_eq(
                super::NativeArchiveMessage::from_wire(&value)
                    .unwrap()
                    .as_wire(),
                &value
            ));
        }
    }
}

#[test]
fn arbitrary_remote_inputs_and_new_options_are_preserved() {
    for (tool, input) in [
        (
            "unregistered_schema",
            serde_json::json!({"model":"example","mode":"custom"}),
        ),
        (
            "unregistered_create",
            serde_json::json!({"model":"example","mode":"custom",
            "params":{"background":"transparent","aspectRatio":"21:9","prompt":"A driftwood sprite"}}),
        ),
        (
            "unregistered_wait",
            serde_json::json!({"historyId":"history","timeoutSeconds":120}),
        ),
    ] {
        let value = serde_json::json!({"type":"assistant","content":[{"type":"tool",
            "name":format!("yfr-mcp-4a5b8248-0f8c-4b1c-86f3-13bd31d8293b-1_{tool}"),
            "state":{"status":"completed","input":input,"content":[{"type":"text","text":"{\"status\":\"COMPLETED\"}"}]}}]});
        let parsed = super::NativeArchiveMessage::from_wire(&value).unwrap();
        assert!(crate::native_value_exact_eq(parsed.as_wire(), &value));
        let mut unknown = value;
        unknown["content"][0]["state"]["input"]["unexpected"] = serde_json::json!(true);
        assert_tool_roundtrip(&unknown);
    }
}

#[test]
fn arbitrary_remote_optional_arguments_are_preserved() {
    for collection in ["content", "parts"] {
        for input in [
            serde_json::json!({}),
            serde_json::json!({"model":"example","mode":"custom"}),
            serde_json::json!({"model":"example","mode":"custom",
                "params":{"background":"transparent","aspectRatio":"1:1"}}),
        ] {
            let value = serde_json::json!({"id":"msg_cost","type":"assistant",
                (collection):[{"type":"tool",
                    "name":"new_remote_method",
                    "state":{"status":"completed","input":input,"metadata":{"truncated":false},
                        "content":[{"type":"text","text":"{\"totalCredits\":2,\"affordable\":true}"}]}}]});
            assert!(crate::native_value_exact_eq(
                super::NativeArchiveMessage::from_wire(&value)
                    .unwrap()
                    .as_wire(),
                &value
            ));
        }
    }
}

#[test]
fn arbitrary_remote_names_keep_input_output_and_status() {
    for collection in ["content", "parts"] {
        for status in ["streaming", "running", "completed", "error"] {
            let mut value = serde_json::json!({"id":"msg_remote","type":"assistant"});
            value[collection] = serde_json::json!([{
                "type":"tool",
                "name":"new_remote_method",
                "state":{"status":status,"input":if status=="streaming" {serde_json::json!("")} else {serde_json::json!({})},
                    "content":[{"type":"text","text":"{\"models\":[{\"id\":\"model\",\"credits\":2}]}"}],
                    "metadata":{"truncated":false}}
            }]);
            let parsed = super::NativeArchiveMessage::from_wire(&value).unwrap();
            assert!(crate::native_value_exact_eq(parsed.as_wire(), &value));
        }
    }
    for name in [
        "mcp_bare_method",
        "server:namespace/new-method",
        "yfr-mcp-4a5b8248-0f8c-4b1c-86f3-13bd31d8293b-1_unregistered",
        "yfr-mcp-4a5b8248-0f8c-4b1c-86f3-13bd31d8293b-1_shell",
    ] {
        let value = serde_json::json!({"type":"assistant","content":[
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
        super::NativeArchiveMessage::from_wire(&value)
            .unwrap()
            .as_wire(),
        &value
    ));
    let mut unknown = value;
    unknown["type"] = serde_json::json!("unrecognized_historical_type");
    assert!(super::NativeArchiveMessage::from_wire(&unknown).is_err());
    unknown.as_object_mut().unwrap().remove("type");
    assert!(super::NativeArchiveMessage::from_wire(&unknown)
        .unwrap()
        .as_wire()
        .get("type")
        .is_none());
}
#[test]
fn census_backed_shapes_and_new_tool_fields_round_trip_without_field_adapters() {
    let value: serde_json::Value =
        serde_json::from_str(include_str!("../../fixtures/native_archive_census.json")).unwrap();
    let parsed = super::NativeArchiveMessage::from_wire(&value).unwrap();
    assert!(crate::native_value_exact_eq(parsed.as_wire(), &value));
    let mut parts = value.clone();
    parts["parts"] = parts.as_object_mut().unwrap().remove("content").unwrap();
    assert!(super::NativeArchiveMessage::from_wire(&parts).is_ok());
    let mut malformed = value.clone();
    malformed["content"][1]["state"]["metadata"]["answers"][0][0] =
        serde_json::json!({"unexpected":true});
    assert_tool_roundtrip(&malformed);
    let mut malformed_namespace = value.clone();
    malformed_namespace["content"][2]["state"]["metadata"]["toolCalls"][0]["input"]["namespace"] =
        serde_json::json!({"unexpected":true});
    assert_tool_roundtrip(&malformed_namespace);
    let mut unknown = value;
    unknown["content"][2]["state"]["metadata"]["toolCalls"][0]["input"]["unknown"] =
        serde_json::json!(true);
    assert_tool_roundtrip(&unknown);
}
use super::*;
use serde_json::json;

#[test]
fn legacy_tool_questions_resolve_to_their_own_message_part() {
    for field in ["content", "parts"] {
        let name = format!("archive_native_{field}_state_input_questions_options");
        let options = LEGACY_TABLES
            .iter()
            .find(|table| table.name == name)
            .unwrap();
        let questions = &LEGACY_TABLES[options.parent.unwrap()];
        let part = &LEGACY_TABLES[questions.parent.unwrap()];
        assert_eq!(options.path, ["options"]);
        assert_eq!(questions.path, ["state", "input", "questions"]);
        assert_eq!(part.path, [field]);
        assert_eq!(part.parent, Some(0));
        let command = part
            .columns
            .iter()
            .find(|col| col.name == "state_input_command")
            .unwrap();
        assert_eq!(command.path, ["state", "input", "command"]);
        assert!(matches!(command.kind, ArchiveKind::Text));
    }
}
#[test]
fn completed_websearch_preserves_provider_metadata_and_full_results() {
    for collection in ["content", "parts"] {
        for metadata in [
            json!({"truncated":false}),
            json!({"provider":null,"truncated":false}),
            json!({"provider":"","truncated":false}),
            json!({"provider":"parallel","truncated":false}),
            json!({"provider":"exa\u{0}界","truncated":false}),
        ] {
            let mut value = json!({"id":"msg_search","type":"assistant"});
            value[collection] = json!([{"type":"tool","id":"search","name":"websearch","executed":false,
                "state":{"status":"completed","input":{"query":"Claude authentication"},
                    "content":[{"type":"text","text":"Full result\nhttps://example.invalid/docs\n\u{0}界"}],
                    "metadata":metadata}}]);
            let restored = NativeArchiveMessage::from_wire(&value).unwrap().into_wire();
            assert!(crate::native_value_exact_eq(&value, &restored));
            value[collection][0]["state"]["metadata"]["provider"] = json!({"unsupported":"object"});
            assert_tool_roundtrip(&value);
        }
    }
}
#[test]
fn observed_provider_native_attributes_use_closed_lossless_text_fields_and_others_stay_open() {
    let value = json!({"id":"msg_fixture_native","type":"assistant",
    "native":{"responseId":"resp_fixture","serviceTier":"default"},
    "content":[
        {"type":"text","text":"fixture","native":{"itemId":"item_fixture","phase":"final_answer"}},
        {"type":"reasoning","text":"","native":{"itemId":"reasoning_fixture",
            "reasoningEncryptedContent":"synthetic-only\u{0}界"}},
        {"type":"text","text":"","native":{"itemId":"","responseId":null,"serviceTier":"",
            "phase":null,"reasoningEncryptedContent":""}}
    ]});
    let restored = NativeArchiveMessage::from_wire(&value).unwrap().into_wire();
    assert!(crate::native_value_exact_eq(&value, &restored));
    for native in [
        json!({"futureProviderField":"not allowed"}),
        json!({"itemId":{"unsupported":"object"}}),
        json!({"reasoningEncryptedContent":["unsupported"]}),
    ] {
        let value = json!({"id":"msg_fixture","native":native});
        let stored = NativeArchiveMessage::from_wire(&value)
            .unwrap()
            .to_storage();
        assert!(stored.get("native").is_none());
        assert!(crate::native_value_exact_eq(
            &value,
            NativeArchiveMessage::from_storage(&stored)
                .unwrap()
                .as_wire()
        ));
    }
}
#[test]
fn legacy_untagged_uri_mime_content_preserves_original_shape() {
    let value = json!({"id":"msg_large","content":[{"uri":"file:///work/large.bin","mime":"application/octet-stream"}]});
    let restored = NativeArchiveMessage::from_wire(&value).unwrap().into_wire();
    assert!(crate::native_value_exact_eq(&value, &restored));
    assert!(restored["content"][0].get("type").is_none());
    assert!(NativeArchiveMessage::from_wire(
        &json!({"id":"msg","content":[{"uri":"file:///missing-mime"}]})
    )
    .is_err());
}
#[test]
fn factory_plugin_tools_preserve_streaming_and_typed_inputs() {
    for (name, input) in [
        (crate::FACTORY_HANDOFF_ACTION, json!({})),
        (
            "factory_save_intent",
            json!({"title":"Prüfung 界","prompt":"Implementierung\nund Tests","enqueue":false}),
        ),
    ] {
        for status in ["running", "completed", "error", "streaming"] {
            let input = if status == "streaming" {
                json!("{\"title\":\"Prü")
            } else {
                input.clone()
            };
            let value = json!({"id":"msg_factory","type":"assistant","content":[{
                "type":"tool","id":"call_factory","name":name,"time":{"created":1},
                "state":{"status":status,"input":input,"metadata":{},
                    "content":[{"type":"text","text":"The Intent request was acknowledged. The Factory Intent list shows the actual saved or queued result."}]}
            }]});
            assert_eq!(
                NativeArchiveMessage::from_wire(&value).unwrap().into_wire(),
                value
            );
        }
    }
    for input in [
        json!({}),
        json!({"title":"t","prompt":"p"}),
        json!({"title":null,"prompt":"p","enqueue":true}),
        json!({"title":"t","prompt":"p","enqueue":"true"}),
    ] {
        let value = json!({"id":"msg","content":[{"type":"tool","name":"factory_save_intent",
            "state":{"status":"running","input":input}}]});
        assert_tool_roundtrip(&value);
    }
    let extra = json!({"id":"msg","content":[{"type":"tool","name":crate::FACTORY_HANDOFF_ACTION,
        "state":{"status":"running","input":{"title":"not allowed"}}}]});
    assert_tool_roundtrip(&extra);
}
#[test]
fn closed_contract_preserves_native_scalars_and_empty_shapes() {
    let value = json!({"id":"msg_a","type":"assistant","metadata":{},"native":{},
        "time":{"created":-0.0,"completed":18446744073709551615u64},
        "content":[{"type":"tool","name":"read","state":{"status":"streaming",
            "input":"{\"filePath\":\"a\u{0}界"}},{"type":"text","text":"\u{0}界"}],
        "files":[],"error":null});
    assert_eq!(
        NativeArchiveMessage::from_wire(&value).unwrap().into_wire(),
        value
    );
}
#[test]
fn shell_max_preserves_typed_input_in_both_native_layouts() {
    for collection in ["content", "parts"] {
        for name in ["shell", "bash"] {
            for nested in [false, true] {
                for max in [json!(2000), json!(u64::MAX), json!(-0.0), Value::Null] {
                    let input = json!({"command":"printf test","max":max});
                    let part = if nested {
                        json!({"type":"tool","name":name,"state":{"status":"completed","input":input}})
                    } else {
                        json!({"type":"tool","name":name,"input":input})
                    };
                    let value = json!({"id":"msg_shell_max",(collection):[part]});
                    assert_eq!(
                        NativeArchiveMessage::from_wire(&value).unwrap().into_wire(),
                        value
                    );
                }
            }
        }
    }
    for (name, max) in [("shell", json!("2000")), ("read", json!(2000))] {
        let value = json!({"content":[{"type":"tool","name":name,"state":{"input":{"max":max}}}]});
        assert_tool_roundtrip(&value);
    }
}
#[test]
fn unknown_adapters_fail_without_discarding_originals() {
    for value in [
        json!({"id":"msg","unknown":true}),
        json!({"id":"msg","type":"future"}),
    ] {
        let original = value.clone();
        assert!(NativeArchiveMessage::from_wire(&value)
            .unwrap_err()
            .to_string()
            .contains("missing adapter"));
        assert_eq!(value, original);
    }
}
