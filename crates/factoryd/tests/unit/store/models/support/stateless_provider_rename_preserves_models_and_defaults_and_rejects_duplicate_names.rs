#[test]
fn stateless_provider_rename_preserves_models_and_defaults_and_rejects_duplicate_names() {
    let model = ModelSelection {
        access_id: "one".into(),
        model_id: "model".into(),
    };
    let mut settings = FactoryModelSettings {
        reasoning: Default::default(),
        revision: Revision(7),
        default_model: Some(model.clone()),
        roles: RoleModels::default(),
        accesses: vec![
            ModelAccess {
                details: Default::default(),
                id: "one".into(),
                name: "Arbeit".into(),
                models: vec!["model".into()],
                transports: Default::default(),
            },
            ModelAccess {
                details: Default::default(),
                id: "two".into(),
                name: "Privat".into(),
                models: vec!["other".into()],
                transports: Default::default(),
            },
        ],
    };
    let before = settings.clone();
    rename_model_access(&mut settings, "one", "Arbeit").unwrap();
    assert_eq!(settings, before);
    rename_model_access(&mut settings, "one", "Neuer Name").unwrap();
    let mut expected = before;
    expected.accesses[0].name = "Neuer Name".into();
    assert_eq!(settings, expected);
    assert!(rename_model_access(&mut settings, "one", "pRiVaT").is_err());
    assert!(rename_model_access(&mut settings, "missing", "Name").is_err());
    assert!(rename_model_access(&mut settings, "one", "").is_err());
    assert_eq!(settings, expected);
}
