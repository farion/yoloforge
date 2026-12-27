#[test]
fn end_overlay_is_centered_above_composer_and_restores_following_without_reads() {
    let (mut app,_,root)=setup();
    app.tabs[0].archives.insert(root,vec![message("long-answer",1,&"history line\n".repeat(200))]);
    for _ in 0..4 {draw(&mut app,vec![]);}
    let ctx=app.backend.context().clone();
    let button=|ctx:&egui::Context|ctx.data(|d|d.get_temp::<egui::Rect>(egui::Id::new("test-intent-jump-end")));
    assert!(button(&ctx).is_none(),"no overlay at the end");
    let (id,viewport,_)=ctx.data(|d|d.get_temp::<(egui::Id,egui::Rect,f32)>(
        egui::Id::new("test-intent-history-scroll"))).unwrap();
    let mut state=egui::scroll_area::State::load(&ctx,id).unwrap();
    state.offset.y=0.;
    state.store(&ctx,id);
    app.tabs[0].follow=false;
    for _ in 0..3 {draw(&mut app,vec![]);}
    let rect=button(&ctx).expect("overlay when reading earlier history");
    assert!((rect.center().x-viewport.center().x).abs()<1.);
    assert!(rect.bottom()<=viewport.bottom()-7.);
    assert!(rect.top()>=viewport.top());
    let request=app.next_request;
    draw(&mut app,crate::tests::click_events(rect.center()));
    for _ in 0..4 {draw(&mut app,vec![]);}
    assert!(app.tabs[0].follow);
    assert!(button(&ctx).is_none(),"overlay disappears after jumping");
    assert_eq!(app.next_request,request,"jumping never loads archives");
    let (_,viewport,offset)=ctx.data(|d|d.get_temp::<(egui::Id,egui::Rect,f32)>(
        egui::Id::new("test-intent-history-scroll"))).unwrap();
    let (content,_,_)=ctx.data(|d|d.get_temp::<(egui::Vec2,f32,bool)>(
        egui::Id::new("test-intent-history-geometry"))).unwrap();
    assert!(offset+viewport.height()>=content.y-1.);
}
