#[test]
fn windows_never_poll_global_model_configuration_even_after_change_notifications() {
    let mut app = crate::tests::fixture();
    app.online = true;
    seed(&mut app, true);
    for kind in [
        "command.updated",
        "models.factory_changed",
        "models.access_bound",
        "",
    ] {
        changed(&mut app, kind, "factory");
        for _ in 0..100 {
            tick(&mut app);
        }
        assert!(
            app.models.factory.request.is_none(),
            "Only the connection owns global reads"
        );
        assert!(app.models.setup.request.is_none());
        assert!(app
            .models
            .pane
            .status
            .values()
            .all(|status| status.request.is_none()));
    }
}

#[test]
fn global_loading_blocks_online_configuration_but_not_offline_preparation() {
    let mut app = crate::tests::fixture();
    app.models = Models::default();
    app.online = false;
    tick(&mut app);
    assert!(!app.models.setup_pending());
    app.online = true;
    tick(&mut app);
    assert!(app.models.setup_pending());
    assert!(
        app.models.setup.request.is_none(),
        "Waiting for the shared worker must not start a window read"
    );
}

#[test]
fn shared_model_observations_replace_settings_but_never_undo_a_newer_save() {
    let mut app = crate::tests::fixture();
    seed(&mut app, true);
    let boot = app.snapshot.as_ref().unwrap().boot_id;
    let mut settings = app.models.factory.value.clone().unwrap();
    let data = |settings| crate::backend::GlobalModels {
        setup: Ok(json!({"managed":true})),
        settings: Some(Ok(settings)),
        statuses: BTreeMap::from([("factory-test".into(), Ok(json!({"state":"ready"})))]),
        errors: Default::default(),
    };
    settings.revision = factory_core::Revision(3);
    receive_global(&mut app, boot, data(settings.clone()));
    settings.revision = factory_core::Revision(2);
    receive_global(&mut app, boot, data(settings.clone()));
    assert_eq!(
        app.models.factory.value.as_ref().unwrap().revision,
        factory_core::Revision(3)
    );
    receive_global(&mut app, factory_core::BootId::new(), data(settings));
    assert_eq!(
        app.models.factory.value.as_ref().unwrap().revision,
        factory_core::Revision(2)
    );
    assert_eq!(app.models.access_state("factory-test"), Some("ready"));
}
