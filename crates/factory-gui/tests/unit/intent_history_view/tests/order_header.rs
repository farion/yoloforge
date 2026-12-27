#[test]
fn order_header_has_a_user_icon_without_an_extra_blank_line_before_the_prompt() {
    fn marker(shape:&egui::Shape)->Option<egui::Rect> {
        match shape {
            egui::Shape::Vec(shapes)=>shapes.iter().find_map(marker),
            egui::Shape::Rect(r) if r.fill==crate::app::BLUE=>Some(r.rect),
            _=>None,
        }
    }
    let (mut app,_,_)=setup();
    let mut ticket=app.tabs[0].intent_history.payload.value.clone().unwrap();
    ticket.prompt=Some("Unique order body".into());
    let ctx=app.backend.context().clone();
    for width in [320.0,1360.0] {
        let mut line_height=0.0;
        let output=ctx.run(egui::RawInput {
            screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(width,900.0))),
            ..Default::default()
        },|ctx|{
            egui::CentralPanel::default().show(ctx,|ui|{
                ui.spacing_mut().item_spacing.y=0.0;
                line_height=conversation::line_height(ui);
                Row::Order(ticket.clone()).show(ui,&mut app,0);
            });
        });
        let text=output.shapes.iter().filter_map(|s|match &s.shape {
            egui::Shape::Text(t)=>Some(t),_=>None,
        }).collect::<Vec<_>>();
        let icon=text.iter().find(|t|t.galley.text()==egui_phosphor::regular::USER).unwrap();
        let title=text.iter().find(|t|t.galley.text()==crate::tr!("Auftrag")).unwrap();
        assert!(icon.pos.x<title.pos.x);
        assert!((icon.pos.y-title.pos.y).abs()<2.0);
        let prompt=output.shapes.iter().find_map(|s|marker(&s.shape)).unwrap();
        let heading_bottom=text.iter().filter(|t|t.pos.y<prompt.top())
            .map(|t|t.pos.y+t.galley.size().y).fold(0.0,f32::max);
        assert!((prompt.top()-heading_bottom).abs()<1.0,
             "width {width}: prompt {prompt:?}, heading bottom {heading_bottom}, line {line_height}");
        let body=text.iter().find(|t|t.galley.text()=="Unique order body").unwrap();
        assert!((body.pos.y-prompt.top()-line_height).abs()<1.0,
            "width {width}: the prompt must retain exactly one background-filled blank line");
    }
}
