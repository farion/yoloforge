#[test]
fn stateless_provider_edit_preserves_omitted_credentials_and_validates_replacements() {
    let previous = || {
        Some(KeyCredential {
            key: "stored-secret".into(),
            endpoint: Some("http://localhost:4000".into()),
            custom: true,
        })
    };
    let kept = updated_credential(Provider::LiteLlm, previous(), None, None).unwrap();
    assert_eq!(kept.key, "stored-secret");
    assert_eq!(kept.endpoint.as_deref(), Some("http://localhost:4000"));
    assert!(kept.custom);
    let key = updated_credential(
        Provider::LiteLlm,
        previous(),
        Some("new-secret".into()),
        None,
    )
    .unwrap();
    assert_eq!(key.key, "new-secret");
    assert_eq!(key.endpoint, kept.endpoint);
    let url = updated_credential(
        Provider::LiteLlm,
        previous(),
        None,
        Some("http://localhost:5000/v1".into()),
    )
    .unwrap();
    assert_eq!(url.key, "stored-secret");
    assert_eq!(url.endpoint.as_deref(), Some("http://localhost:5000"));
    assert!(
        updated_credential(Provider::Gemini, previous(), Some("bad key".into()), None).is_err()
    );
    assert!(updated_credential(Provider::Gemini, previous(), Some("".into()), None).is_err());
    assert!(updated_credential(
        Provider::Gemini,
        previous(),
        None,
        Some("https://example.com".into())
    )
    .is_err());
    assert!(updated_credential(
        Provider::LiteLlm,
        previous(),
        None,
        Some("file:///etc".into())
    )
    .is_err());
    assert!(updated_credential(Provider::Gemini, None, None, None).is_err());
    assert!(serde_json::from_value::<Update>(json!({"name":"Arbeit","models":[]})).is_err());
}
