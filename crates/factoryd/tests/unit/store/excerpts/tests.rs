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
