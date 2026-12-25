use super::*;

fn excerpt() -> SessionExcerpt {
    SessionExcerpt {
        session_title: Some("Original — unverändert".into()),
        activity: Some("Prüfe Ausgabe".into()),
        session_id: "ses_original".into(),
        revision: Revision(9),
        captured_unix_ms: 1796341350013,
        older_omitted: true,
        messages: vec![
            ExcerptMessage {
                id: "first".into(),
                kind: "tool".into(),
                text: "U\u{0000}T\u{0000}F\u{0000}\nλ🙂".into(),
                truncated: false,
            },
            ExcerptMessage {
                id: "second".into(),
                kind: "assistant".into(),
                text: r#"Literal \u0000 and {"example":"user text, not a stored entity"}"#
                    .into(),
                truncated: true,
            },
        ],
    }
}

#[test]
fn message_text_bytes_preserve_native_nuls_unicode_and_literal_json_escapes() {
    for message in excerpt().messages {
        assert_eq!(
            decode_text(message.text.as_bytes().to_vec()).unwrap(),
            message.text
        );
    }
    assert!(
        decode_text(vec![0xff]).is_err(),
        "Invalid UTF-8 must not be silently replaced"
    );
    assert!(
        decode_text(vec![0xc3]).is_err(),
        "Incomplete UTF-8 must not be silently truncated"
    );
}

#[test]
fn legacy_excerpt_decoder_preserves_all_known_values_and_message_order() {
    let value = excerpt();
    let raw = serde_json::to_string(&value).unwrap();
    assert!(raw.contains("\\u0000"));
    assert_eq!(legacy_excerpt(&raw).unwrap(), value);
    let mut old = serde_json::to_value(&value).unwrap();
    old.as_object_mut().unwrap().remove("session_title");
    old.as_object_mut().unwrap().remove("activity");
    let decoded = legacy_excerpt(&old.to_string()).unwrap();
    assert!(decoded.session_title.is_none());
    assert!(decoded.activity.is_none());
    assert_eq!(decoded.messages, value.messages);
}

#[test]
fn legacy_excerpt_decoder_rejects_unknown_fields_instead_of_discarding_them() {
    let mut value = serde_json::to_value(excerpt()).unwrap();
    value["unmodeled"] = serde_json::json!({"native":"preserve"});
    assert!(legacy_excerpt(&value.to_string()).is_err());
    value.as_object_mut().unwrap().remove("unmodeled");
    value["messages"][0]["unmodeled"] = serde_json::json!({"native":"preserve"});
    assert!(legacy_excerpt(&value.to_string()).is_err());
}
