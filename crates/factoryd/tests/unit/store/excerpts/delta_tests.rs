use super::*;

#[test]
fn stateless_excerpt_batch_preserves_original_binary_text_and_order() {
    let messages=vec![
        ExcerptMessage {id:"second".into(),kind:"assistant".into(),text:"Grüße\0🙂".into(),truncated:false},
        ExcerptMessage {id:"first".into(),kind:"user".into(),text:String::new(),truncated:true},
    ];
    let values=message_values(CommandId::new(),&messages);
    assert_eq!(values.len(),5);
    match &values[1] {
        pg::Value::Text(Some(ids))=>assert_eq!(ids,"{\"second\",\"first\"}"),
        other=>panic!("Ordered text array expected: {other:?}"),
    }
    match &values[3] {
        pg::Value::BinaryArray(bytes)=>assert_eq!(bytes.as_ref(),
            &vec![Some(messages[0].text.as_bytes().to_vec()),Some(Vec::new())]),
        other=>panic!("Native bytea array expected: {other:?}"),
    }
    match &values[4] {
        pg::Value::Text(Some(flags))=>assert_eq!(flags,"{\"false\",\"true\"}"),
        other=>panic!("Ordered flags expected: {other:?}"),
    }
}

#[test]
fn stateless_excerpt_reconciliation_only_writes_changed_rows_and_prunes_moved_identities_first() {
    assert!(PRUNE_MESSAGES.contains("NOT EXISTS"));
    assert!(PRUNE_MESSAGES.contains("input.ordinal-1=old.position AND input.message_id=old.message_id"));
    assert!(UPSERT_MESSAGES.contains("IS DISTINCT FROM"));
    assert!(UPSERT_MESSAGES.contains("WITH ORDINALITY"));
    assert!(UPSERT_MESSAGES.contains("ON CONFLICT(command_id,position)"));
    let source=include_str!("../../../../src/store/excerpts.rs");
    let save=source.split("fn save(").nth(1).unwrap().split("/// Selected recovery").next().unwrap();
    assert!(save.find("tx.execute(PRUNE_MESSAGES").unwrap()<save.find("tx.execute(UPSERT_MESSAGES").unwrap());
    assert!(!save.contains("for (position"),"One set-wise write, not one statement per preview message");
    let empty=message_values(CommandId::new(),&[]);
    assert!(matches!(&empty[3],pg::Value::BinaryArray(bytes) if bytes.is_empty()));
}
