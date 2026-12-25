#[test]
fn idle_model_configuration_has_no_refresh_clock_and_real_events_refresh_once() {
    let mut app=crate::tests::fixture();
    app.online=true;
    seed(&mut app,true);
    app.models.next_status=Some(Instant::now()+Duration::from_secs(300));
    for _ in 0..100 {tick(&mut app);}
    assert!(app.models.factory.request.is_none(),"An idle GUI must not poll model configuration");
    assert!(app.models.next_refresh.is_none());
    changed(&mut app,"command.updated","unrelated");
    tick(&mut app);
    assert!(app.models.factory.request.is_none());
    changed(&mut app,"models.factory_changed","factory");
    tick(&mut app);
    let request=app.models.factory.request.expect("A real model change must refresh its configuration");
    assert!(app.models.next_refresh.is_none());
    let settings=app.models.factory.value.as_ref().unwrap();
    app.responses.insert(request,Ok(serde_json::to_value(settings).unwrap()));
    tick(&mut app);
    assert!(app.models.factory.request.is_none());
    for _ in 0..100 {tick(&mut app);}
    assert!(app.models.factory.request.is_none());
}

#[test]
fn model_change_during_a_read_is_not_lost_and_reconnect_reconciles_cached_settings() {
    let mut app=crate::tests::fixture();
    app.online=true;
    seed(&mut app,true);
    changed(&mut app,"models.factory_changed","factory");
    tick(&mut app);
    let first=app.models.factory.request.unwrap();
    changed(&mut app,"models.access_bound","new-access");
    tick(&mut app);
    assert_eq!(app.models.factory.request,Some(first),"Do not duplicate an in-flight read");
    let saved=serde_json::to_value(app.models.factory.value.as_ref().unwrap()).unwrap();
    app.responses.insert(first,Ok(saved.clone()));
    tick(&mut app);
    let second=app.models.factory.request.expect("Read inputs changed while the first response was in flight");
    assert_ne!(first,second);
    app.responses.insert(second,Ok(saved));
    tick(&mut app);
    assert!(app.models.factory.request.is_none());
    changed(&mut app,"","");
    tick(&mut app);
    assert!(app.models.factory.request.is_some(),"Reconnect must recover missed model events");
}
