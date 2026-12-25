use super::*;

fn encoded(weight: i16, sign: u16, scale: u16, digits: &[u16]) -> Vec<u8> {
    [digits.len() as u16, weight as u16, sign, scale]
        .into_iter().chain(digits.iter().copied())
        .flat_map(u16::to_be_bytes).collect()
}

fn decode(raw: &[u8]) -> i128 {
    Integer::from_sql(&Type::NUMERIC, raw).unwrap().0
}

#[test]
fn stateless_numeric_integer_decodes_command_timestamps_and_full_unsigned_range() {
    assert_eq!(decode(&encoded(3, 0, 0, &[1, 7980, 5659, 3788])), 1_798_056_593_788);
    for value in [0, 1, i64::MAX as u64, i64::MAX as u64 + 1, u64::MAX] {
        let mut remaining = value;
        let mut digits = Vec::new();
        while remaining != 0 {
            digits.push((remaining % 10_000) as u16);
            remaining /= 10_000;
        }
        digits.reverse();
        let raw = encoded(digits.len() as i16 - 1, 0, 0, &digits);
        assert_eq!(u64::try_from(decode(&raw)).unwrap(), value);
    }
    assert_eq!(decode(&encoded(2, 0, 0, &[12])), 1_200_000_000);
    assert_eq!(decode(&encoded(0, 0x4000, 0, &[42])), -42);
    assert_eq!(decode(&encoded(0, 0, 4, &[42, 0])), 42);
    assert!(u64::try_from(decode(&encoded(0, 0x4000, 0, &[1]))).is_err());
    assert!(u64::try_from(decode(&encoded(4, 0, 0, &[1844, 6744, 737, 955, 1616]))).is_err());
}

#[test]
fn stateless_numeric_integer_rejects_fraction_nonfinite_malformed_and_overflow() {
    for raw in [
        vec![], vec![0; 7],
        encoded(0, 0, 1, &[1, 1000]),
        encoded(-1, 0, 4, &[1]),
        encoded(0, 0xc000, 0, &[]),
        encoded(0, 0xd000, 0, &[]),
        encoded(0, 0xf000, 0, &[]),
        encoded(0, 0, 0, &[10_000]),
        encoded(0, 0, 0x4000, &[1]),
        encoded(i16::MAX, 0, 0, &[1]),
        encoded(10, 0, 0, &[9999; 11]),
    ] {
        assert!(Integer::from_sql(&Type::NUMERIC, &raw).is_err(), "{raw:?}");
    }
    let mut truncated = encoded(0, 0, 0, &[1]);
    truncated.pop();
    assert!(Integer::from_sql(&Type::NUMERIC, &truncated).is_err());
    let mut trailing = encoded(0, 0, 0, &[1]);
    trailing.push(0);
    assert!(Integer::from_sql(&Type::NUMERIC, &trailing).is_err());
}

#[test]
fn stateless_integer_preserves_existing_postgres_scalar_types_and_checked_ranges() {
    for (ty, raw, expected) in [
        (Type::INT2, i16::MIN.to_be_bytes().to_vec(), i128::from(i16::MIN)),
        (Type::INT4, i32::MAX.to_be_bytes().to_vec(), i128::from(i32::MAX)),
        (Type::INT8, i64::MIN.to_be_bytes().to_vec(), i128::from(i64::MIN)),
        (Type::BOOL, vec![1], 1),
        (Type::BOOL, vec![0], 0),
    ] {
        assert!(Integer::accepts(&ty));
        assert_eq!(Integer::from_sql(&ty, &raw).unwrap().0, expected);
    }
    assert!(!Integer::accepts(&Type::TEXT));
    assert!(Integer::from_sql(&Type::TEXT, b"42").is_err());
    assert!(i64::try_from(decode(&encoded(4, 0, 0, &[1844, 6744, 737, 955, 1615]))).is_err());
}
