use super::*;
use tokio_postgres::types::{Format, FromSql};

fn encoded(value: &Value, ty: &Type) -> Vec<u8> {
    let mut out = bytes::BytesMut::new();
    assert!(matches!(
        value.to_sql_checked(ty, &mut out).unwrap(),
        IsNull::No
    ));
    out.to_vec()
}

#[test]
fn stateless_native_arrays_preserve_null_literals_escaping_and_empty_elements() {
    let originals: Vec<Option<String>> = vec![
        None,
        Some("NULL".into()),
        Some("a,b".into()),
        Some("{x}".into()),
        Some("a\"b".into()),
        Some("a\\b".into()),
        Some("".into()),
        Some("λ".into()),
    ];
    let value = originals.to_value();
    assert!(matches!(
        value.encode_format(&Type::TEXT_ARRAY),
        Format::Binary
    ));
    let raw = encoded(&value, &Type::TEXT_ARRAY);
    assert_eq!(
        Vec::<Option<String>>::from_sql(&Type::TEXT_ARRAY, &raw).unwrap(),
        originals
    );
    let raw = encoded(&Vec::<String>::new().to_value(), &Type::TEXT_ARRAY);
    assert!(Vec::<String>::from_sql(&Type::TEXT_ARRAY, &raw)
        .unwrap()
        .is_empty());
}

#[test]
fn stateless_native_array_binding_checks_the_inferred_element_type_without_text_array_escaping() {
    let values = vec![Some("0".to_owned()), None, Some(i64::MAX.to_string())];
    let raw = encoded(&values.to_value(), &Type::INT8_ARRAY);
    assert_eq!(
        Vec::<Option<i64>>::from_sql(&Type::INT8_ARRAY, &raw).unwrap(),
        vec![Some(0), None, Some(i64::MAX)]
    );
    let invalid = vec![u64::MAX.to_string()].to_value();
    assert!(invalid
        .to_sql_checked(&Type::INT8_ARRAY, &mut bytes::BytesMut::new())
        .is_err());
    let numeric = vec![
        None,
        Some(u64::MAX.to_string()),
        Some("0.000000000000000000000000000001".into()),
    ];
    let raw = encoded(&numeric.to_value(), &Type::NUMERIC_ARRAY);
    let decoded =
        Vec::<Option<pg_bigdecimal::PgNumeric>>::from_sql(&Type::NUMERIC_ARRAY, &raw).unwrap();
    assert_eq!(
        decoded
            .into_iter()
            .map(|value| value.and_then(|number| number.n))
            .collect::<Vec<_>>(),
        numeric
            .iter()
            .map(|value| value
                .as_ref()
                .map(|text| text.parse::<pg_bigdecimal::BigDecimal>().unwrap()))
            .collect::<Vec<_>>()
    );
}

#[test]
fn stateless_bytea_parameters_are_lossless_and_share_cloned_buffers() {
    for bytes in [vec![], vec![0, b'\\', 255, b'\''], vec![0xa5; 1024 * 1024]] {
        let value = bytes.to_value();
        let cloned = value.clone();
        let (Value::Binary(left), Value::Binary(right)) = (&value, &cloned) else {
            panic!("Binary expected")
        };
        assert_eq!(left.as_ptr(), right.as_ptr());
        assert_eq!(encoded(&value, &Type::BYTEA), bytes);
    }
    let mut raw = bytes::BytesMut::new();
    assert!(matches!(
        Option::<Vec<u8>>::None
            .to_value()
            .to_sql(&Type::BYTEA, &mut raw)
            .unwrap(),
        IsNull::Yes
    ));
    assert!(raw.is_empty());
}

#[test]
fn stateless_bytea_array_parameters_use_native_binary_encoding() {
    let originals = vec![None, Some(vec![]), Some(vec![0, 255, b'\\', b'"'])];
    let value = bytea_array(originals.iter().map(|value| value.as_deref()));
    assert_eq!(
        Vec::<Option<Vec<u8>>>::from_sql(&Type::BYTEA_ARRAY, &encoded(&value, &Type::BYTEA_ARRAY))
            .unwrap(),
        originals
    );
    let Value::BinaryArray(cloned) = value.clone() else {
        panic!("Array expected")
    };
    let Value::BinaryArray(original) = value else {
        panic!("Array expected")
    };
    assert!(std::sync::Arc::ptr_eq(&cloned, &original));
}

#[test]
fn stateless_native_scalar_bindings_preserve_legacy_decimal_spelling_and_checked_sql_widths() {
    let raw = encoded(&0.1_f32.to_value(), &Type::NUMERIC);
    let decimal = pg_bigdecimal::PgNumeric::from_sql(&Type::NUMERIC, &raw)
        .unwrap()
        .n
        .unwrap();
    assert_eq!(decimal, "0.1".parse::<pg_bigdecimal::BigDecimal>().unwrap());
    assert_eq!(
        String::from_sql(&Type::TEXT, &encoded(&0.1_f32.to_value(), &Type::TEXT)).unwrap(),
        "0.1"
    );
    assert_eq!(
        i64::from_sql(&Type::INT8, &encoded(&42_f64.to_value(), &Type::INT8)).unwrap(),
        42
    );
    assert!(42.5_f64
        .to_value()
        .to_sql_checked(&Type::INT8, &mut bytes::BytesMut::new())
        .is_err());
    for (number, expected) in [(0_i32, false), (1, true)] {
        assert_eq!(
            bool::from_sql(&Type::BOOL, &encoded(&number.to_value(), &Type::BOOL)).unwrap(),
            expected
        );
    }
}
