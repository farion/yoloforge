use super::*;
fn text(value: Value) -> Option<String> {
    match value { Value::Text(text) => text, _ => panic!("Expected text parameter") }
}
#[test]
fn stateless_text_arrays_preserve_literal_null_quotes_backslashes_and_delimiters() {
    assert_eq!(text(Vec::<String>::new().to_value()).as_deref(),Some("{}"));
    let values:Vec<String>=vec!["NULL".into(),"a,b".into(),"{x}".into(),"a\"b".into(),"a\\b".into(),"".into(),"λ".into()];
    assert_eq!(text(values.to_value()).as_deref(),Some(r#"{"NULL","a,b","{x}","a\"b","a\\b","","λ"}"#));
    let nullable:Vec<Option<String>>=vec![None,Some("NULL".into()),Some(String::new()),Some("a\"b\\c".into())];
    assert_eq!(text(nullable.to_value()).as_deref(),Some(r#"{NULL,"NULL","","a\"b\\c"}"#));
}

#[test]
fn stateless_bytea_parameters_are_binary_lossless_and_share_cloned_buffers() {
    use postgres::types::{ToSql, Type, Format, IsNull};
    for bytes in [vec![], vec![0, b'\\', 255, b'\''], vec![0xa5; 1024 * 1024]] {
        let value = bytes.to_value();
        let cloned = value.clone();
        let (Value::Binary(left), Value::Binary(right)) = (&value, &cloned) else { panic!("Binary expected") };
        assert_eq!(left.as_ptr(), right.as_ptr());
        assert!(matches!(value.encode_format(&Type::BYTEA), Format::Binary));
        let mut encoded = bytes::BytesMut::new();
        assert!(matches!(value.to_sql(&Type::BYTEA, &mut encoded).unwrap(), IsNull::No));
        assert_eq!(&encoded[..], bytes);
    }
    assert!(matches!(Option::<Vec<u8>>::None.to_value(), Value::Text(None)));
}

#[test]
fn stateless_bytea_array_parameters_use_native_binary_encoding() {
    use postgres::types::{ToSql, Type, FromSql};
    let originals=vec![None,Some(vec![]),Some(vec![0,255,b'\\',b'"'])];
    let value=bytea_array(originals.iter().map(|v|v.as_deref()));
    let mut encoded=bytes::BytesMut::new();
    value.to_sql(&Type::BYTEA_ARRAY,&mut encoded).unwrap();
    let decoded=Vec::<Option<Vec<u8>>>::from_sql(&Type::BYTEA_ARRAY,&encoded).unwrap();
    assert_eq!(decoded,originals);
    let Value::BinaryArray(values)=value.clone() else {panic!("Array expected")};
    let Value::BinaryArray(original)=value else {panic!("Array expected")};
    assert!(std::sync::Arc::ptr_eq(&values,&original));
}
