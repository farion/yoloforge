use super::*;
use tokio_postgres::types::{IsNull, ToSql, Type};

#[test]
fn stateless_validation_claim_binds_nullable_script_start_as_bigint() {
    let runner = RunnerId::new();
    let registration = RegistrationId::new();
    for start_protocol in [false, true] {
        let job = wire::Job {
            id: RequestId::new(),
            project: ProjectId::new(),
            commit: "a6d68b49c76c849261411bf9aac3ee2df5dced88".into(),
            branch: "main".into(),
            lease_token: start_protocol.then(RequestId::new),
        };
        let now = 1_798_817_683_143;
        let values = claim_check_values(runner, registration, &job, 2474, start_protocol, now);
        let types = [
            Type::TEXT,
            Type::TEXT,
            Type::INT8,
            Type::INT8,
            Type::TEXT,
            Type::INT8,
            Type::TEXT,
            Type::TEXT,
            Type::BOOL,
            Type::INT8,
        ];
        assert_eq!(values.len(), types.len());
        for (index, (value, ty)) in values.iter().zip(&types).enumerate() {
            let mut encoded = bytes::BytesMut::new();
            let null = value
                .to_sql_checked(ty, &mut encoded)
                .expect("validation claim parameter must encode with its column type");
            let absent = (index == 7 && !start_protocol) || (index == 9 && start_protocol);
            assert_eq!(matches!(null, IsNull::Yes), absent);
            match index {
                2 => assert_eq!(encoded.as_ref(), (now + 30_000).to_be_bytes()),
                3 => assert_eq!(encoded.as_ref(), now.to_be_bytes()),
                5 => assert_eq!(encoded.as_ref(), 2474_i64.to_be_bytes()),
                8 => assert_eq!(encoded.as_ref(), &[u8::from(start_protocol)]),
                9 if !start_protocol => assert_eq!(encoded.as_ref(), now.to_be_bytes()),
                _ => {}
            }
        }
    }
}
