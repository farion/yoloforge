use super::*;

#[test]
fn stateless_reasoning_inherits_without_changing_model_and_default_is_explicit() {
    let model = ModelSelection {
        access_id: "test".into(),
        model_id: "fast".into(),
    };
    let mut factory = FactoryModelSettings {
        revision: Revision(0),
        default_model: Some(model.clone()),
        roles: RoleModels::default(),
        accesses: vec![ModelAccess {
            id: "test".into(),
            name: "OpenAI".into(),
            models: vec!["fast".into()],
            transports: Default::default(),
            details: BTreeMap::from([(
                "fast".into(),
                ModelDetails {
                    name: "Fast".into(),
                    variants: vec!["low".into(), "high".into()],
                },
            )]),
        }],
        reasoning: BTreeMap::from([("default".into(), Reasoning::Variant { id: "high".into() })]),
    };
    let mut project = ProjectModelSettings {
        revision: Revision(0),
        roles: RoleModels::default(),
        reasoning: BTreeMap::new(),
    };
    assert_eq!(
        effective(
            &factory,
            &project,
            "implementer",
            &model,
            &Reasoning::Inherit
        )
        .variant(),
        Some("high")
    );
    project.reasoning.insert(
        "implementer".into(),
        Reasoning::Variant { id: "low".into() },
    );
    assert_eq!(
        effective(
            &factory,
            &project,
            "implementer",
            &model,
            &Reasoning::Inherit
        )
        .variant(),
        Some("low")
    );
    assert_eq!(
        effective(&factory, &project, "direct", &model, &Reasoning::Inherit).variant(),
        Some("low")
    );
    assert_eq!(
        effective(
            &factory,
            &project,
            "release-agent",
            &model,
            &Reasoning::Inherit
        )
        .variant(),
        Some("low")
    );
    assert_eq!(
        effective(
            &factory,
            &project,
            "implementer",
            &model,
            &Reasoning::ModelDefault
        ),
        Reasoning::ModelDefault
    );
    factory.accesses[0]
        .details
        .get_mut("fast")
        .unwrap()
        .variants
        .clear();
    assert_eq!(
        effective(
            &factory,
            &project,
            "implementer",
            &model,
            &Reasoning::Inherit
        ),
        Reasoning::ModelDefault
    );
}
