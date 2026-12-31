use super::*;
use crate::database::{ToValue, Value};
use tokio_postgres::types::{IsNull, ToSql};

fn numeric(text: &str) -> Vec<u8> {
    let mut raw = bytes::BytesMut::new();
    assert!(matches!(
        Value::Text(text.into())
            .to_sql_checked(&Type::NUMERIC, &mut raw)
            .unwrap(),
        IsNull::No
    ));
    raw.to_vec()
}

#[test]
fn stateless_native_numeric_binding_preserves_full_unsigned_range_and_signed_limits() {
    for value in [0, 1, i64::MAX as u64, i64::MAX as u64 + 1, u64::MAX] {
        let mut raw = bytes::BytesMut::new();
        value
            .to_value()
            .to_sql_checked(&Type::NUMERIC, &mut raw)
            .unwrap();
        assert_eq!(
            Integer::from_sql(&Type::NUMERIC, &raw).unwrap().0,
            i128::from(value)
        );
    }
    for value in [i128::MIN, i128::MAX, i64::MIN as i128] {
        assert_eq!(
            Integer::from_sql(&Type::NUMERIC, &numeric(&value.to_string()))
                .unwrap()
                .0,
            value
        );
    }
    assert_eq!(
        Integer::from_sql(&Type::NUMERIC, &numeric("42.0000"))
            .unwrap()
            .0,
        42
    );
    assert_eq!(
        Integer::from_sql(&Type::NUMERIC, &numeric("12e8"))
            .unwrap()
            .0,
        1_200_000_000
    );
    assert!(u64::try_from(Integer::from_sql(&Type::NUMERIC, &numeric("-1")).unwrap().0).is_err());
    assert!(i64::try_from(
        Integer::from_sql(&Type::NUMERIC, &numeric(&u64::MAX.to_string()))
            .unwrap()
            .0
    )
    .is_err());
    assert!(u64::MAX
        .to_value()
        .to_sql_checked(&Type::INT8, &mut bytes::BytesMut::new())
        .is_err());
}

#[test]
fn stateless_native_numeric_conversion_never_rounds_fractions_or_overflows() {
    for value in [
        "1.5",
        "0.0001",
        "1e-100",
        "18446744073709551615.0000000000000000000000000000000000001",
        "170141183460469231731687303715884105728",
        "-170141183460469231731687303715884105729",
    ] {
        assert!(
            Integer::from_sql(&Type::NUMERIC, &numeric(value)).is_err(),
            "{value}"
        );
    }
    let nan = [0u16, 0, 0xc000, 0]
        .into_iter()
        .flat_map(u16::to_be_bytes)
        .collect::<Vec<_>>();
    assert!(Integer::from_sql(&Type::NUMERIC, &nan).is_err());
    for value in [
        "1e-100",
        "1e100",
        "1234567890123456789012345678901234567890.000000000000000000000001",
    ] {
        let decoded = pg_bigdecimal::PgNumeric::from_sql(&Type::NUMERIC, &numeric(value))
            .unwrap()
            .n
            .unwrap();
        assert_eq!(decoded, value.parse::<pg_bigdecimal::BigDecimal>().unwrap());
    }
}

#[test]
fn stateless_native_integer_decoding_checks_existing_scalar_widths() {
    for (ty, raw, expected) in [
        (
            Type::INT2,
            i16::MIN.to_be_bytes().to_vec(),
            i128::from(i16::MIN),
        ),
        (
            Type::INT4,
            i32::MAX.to_be_bytes().to_vec(),
            i128::from(i32::MAX),
        ),
        (
            Type::INT8,
            i64::MIN.to_be_bytes().to_vec(),
            i128::from(i64::MIN),
        ),
        (Type::BOOL, vec![1], 1),
        (Type::BOOL, vec![0], 0),
    ] {
        assert_eq!(Integer::from_sql(&ty, &raw).unwrap().0, expected);
    }
    assert!(!Integer::accepts(&Type::TEXT));
}
