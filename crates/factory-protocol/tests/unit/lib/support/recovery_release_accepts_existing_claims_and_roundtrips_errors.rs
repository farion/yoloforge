#[test]
fn recovery_release_accepts_existing_claims_and_roundtrips_errors() {
    let grant_id = RequestId::new();
    let legacy = serde_json::to_value(PublicationRecoveryClaim { grant_id }).unwrap();
    let release: PublicationRecoveryRelease = serde_json::from_value(legacy.clone()).unwrap();
    assert!(release.error.is_none());
    assert_eq!(serde_json::to_value(release).unwrap(), legacy);
    let release = PublicationRecoveryRelease {
        grant_id,
        error: Some("Git add timed out".into()),
    };
    let decoded: PublicationRecoveryRelease =
        serde_json::from_value(serde_json::to_value(release).unwrap()).unwrap();
    assert_eq!(decoded.error.as_deref(), Some("Git add timed out"));
}
