#[cfg(test)]
pub(crate) fn seed(app: &mut App, default: bool) {
    use factory_core::Revision;
    let access = ModelAccess {
        id: "factory-test".into(),
        name: crate::tr!("OpenAI Arbeit").into(),
        models: vec!["demo".into()],
        transports: Default::default(),
    };
    app.models.setup.value = Some(Setup { managed: true });
    app.models.factory.value = Some(FactoryModelSettings {
        revision: Revision(1),
        accesses: vec![access.clone()],
        roles: RoleModels::default(),
        default_model: default.then(|| ModelSelection {
            access_id: access.id.clone(),
            model_id: "demo".into(),
        }),
    });
    app.models.pane.status.entry(access.id).or_default().value = Some(Status {
        state: "ready".into(),
    });
}
