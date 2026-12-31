use super::problems::intent_problem_lookup_values;
use super::*;
use tokio_postgres::types::{IsNull, ToSql, Type};

#[test]
fn stateless_intent_problem_lookup_binds_reason_as_lossless_bytea() {
    for reason in [
        "",
        "Validierung fehlgeschlagen: Größe ≠ erwartet",
        "NUL\0bleibt erhalten",
    ] {
        for solution in [None, Some("retry".to_owned())] {
            let values = intent_problem_lookup_values(
                TicketId::new(),
                CommandId::new(),
                solution.clone(),
                reason,
            );
            let types = [Type::TEXT, Type::TEXT, Type::TEXT, Type::TEXT, Type::BYTEA];
            assert_eq!(values.len(), types.len());
            for (index, (value, ty)) in values.iter().zip(&types).enumerate() {
                let mut encoded = bytes::BytesMut::new();
                let null = value
                    .to_sql_checked(ty, &mut encoded)
                    .expect("native PostgreSQL parameter type");
                if index == 3 && solution.is_none() {
                    assert!(matches!(null, IsNull::Yes));
                } else {
                    assert!(matches!(null, IsNull::No));
                }
                if index == 4 {
                    assert_eq!(encoded.as_ref(), reason.as_bytes());
                }
            }
        }
    }
}
