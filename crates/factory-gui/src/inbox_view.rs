//! One server-paged Inbox. Seen is not resolved; badge counts are server totals.
use crate::{app::{App,AMBER,BLUE,MUTED,RED},backend::Event,design,dialogs::Dialog,model::{Page,server_supports,timestamp}};
use factory_protocol::inbox::{self,Badge,Entry,Kind,Query};
use std::time::{Duration,Instant};

#[derive(Default)]
pub(crate) struct State {
    pub badge: Option<u64>,
    pub project_only: bool,
    search: String,
    archive: bool,
    query: Option<Query>,
    page: inbox::Page,
    serial: u64,
    loading: Option<(u64,Query)>,
    badge_loading: Option<u64>,
    opening: Option<(u64,u64)>,
    page_failed: bool,
    badge_failed: bool,
    next_page: Option<Instant>,
    next_badge: Option<Instant>,
    was_online: bool,
    detail: Option<Entry>,
}

pub(crate) fn supported(app: &App) -> bool {
    app.snapshot.as_deref().is_some_and(|s|server_supports(s,inbox::CAPABILITY))
}

pub(crate) fn header(app:&App,ui:&mut egui::Ui)->egui::Response {
    let count=app.inbox.badge.unwrap_or(0);
    let label=if count>0 {format!("{} · {count}",crate::tr!("Inbox"))}
        else {crate::tr!("Inbox").into()};
    let response=design::flat_icon_button(ui,egui_phosphor::regular::ENVELOPE,
        &label,design::offline(app.online));
    if count>0 {
        let text=if count>99 {"99+".into()} else {count.to_string()};
        let width=if count>99 {25.0} else {19.0};
        let badge=egui::Rect::from_min_size(
            egui::pos2(response.rect.right()-width,response.rect.top()),
            egui::vec2(width,16.0));
        ui.painter().rect_filled(badge,8.0,AMBER);
        ui.painter().text(badge.center(),egui::Align2::CENTER_CENTER,text,
            egui::FontId::proportional(11.0),egui::Color32::BLACK);
        #[cfg(test)]
        ui.data_mut(|data|data.insert_temp(egui::Id::new("test-header-inbox-badge"),(badge,count)));
    }
    #[cfg(test)]
    ui.data_mut(|data|data.insert_temp(egui::Id::new("test-header-inbox"),response.rect));
    response
}

impl State {
    fn serial(&mut self) -> u64 {self.serial=self.serial.wrapping_add(1);self.serial}

    fn request_page(&mut self,app: &App,query: Query,force: bool) {
        if self.query.as_ref()!=Some(&query) {
            let counts=self.query.as_ref().filter(|previous|previous.same_filters(&query))
                .and(self.page.counts);
            self.query=Some(query.clone());
            self.page=inbox::Page {counts,..Default::default()};
            self.loading=None;
            self.page_failed=false;
            self.next_page=None;
            self.detail=None;
            self.opening=None;
        }
        if !app.online||self.loading.is_some()||self.page_failed&&!force {return;}
        if !force&&self.next_page.is_some_and(|next|next>Instant::now()) {return;}
        let serial=self.serial();
        self.loading=Some((serial,query.clone()));
        self.next_page=Some(Instant::now()+Duration::from_secs(3));
        app.backend.inbox(serial,query);
    }

    fn request_badge(&mut self,app: &App,force: bool) {
        if !app.online||self.badge_loading.is_some()||self.badge_failed&&!force {return;}
        if !force&&self.next_badge.is_some_and(|next|next>Instant::now()) {return;}
        let serial=self.serial();
        self.badge_loading=Some(serial);
        self.next_badge=Some(Instant::now()+Duration::from_secs(3));
        app.backend.inbox_badge(serial);
    }

    fn open(&mut self,app: &App,id:u64) {
        if !app.online||self.opening.is_some() {return;}
        let serial=self.serial();
        self.opening=Some((serial,id));
        app.backend.open_inbox_entry(serial,id);
    }
}

pub(crate) fn tick(app: &mut App) {
    if !supported(app) {return;}
    let mut state=std::mem::take(&mut app.inbox);
    if state.was_online!=app.online {
        state.loading=None;
        state.badge_loading=None;
        state.opening=None;
        state.next_badge=None;
        state.next_page=None;
        state.page_failed=false;
        state.badge_failed=false;
        state.was_online=app.online;
    }
    state.request_badge(app,false);
    app.inbox=state;
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    fn entry(app:&App,id:u64)->Entry {
        Entry {id,project_id:app.snapshot.as_ref().unwrap().projects[0].id,
            project_name:"Project A".into(),ticket_id:None,question_id:None,root_id:None,
            kind:Kind::Question,summary:format!("Question {id}"),created_unix_ms:1,
            seen:false,open:true,release_id:None}
    }

    #[test]
    fn page_validation_enforces_cursor_order_scope_archive_and_size() {
        let app=crate::tests::fixture();
        let mut query=Query::default();
        let mut page=inbox::Page {entries:vec![entry(&app,20),entry(&app,19)],next_before:Some(19),counts:None};
        assert!(valid_page(&query,&page));
        query.before=Some(20);
        assert!(!valid_page(&query,&page));
        query.before=Some(21);
        assert!(valid_page(&query,&page));
        query.project=Some(factory_core::ProjectId::new());
        assert!(!valid_page(&query,&page));
        query.project=None;
        query.archive=true;
        assert!(!valid_page(&query,&page));
        for row in &mut page.entries {row.seen=true;row.open=false;}
        assert!(valid_page(&query,&page));
        page.next_before=Some(18);
        assert!(!valid_page(&query,&page));
        page.next_before=None;
        page.entries.swap(0,1);
        assert!(!valid_page(&query,&page));
        page.entries=vec![entry(&app,1);25];
        assert!(!valid_page(&Query::default(),&page));
        page.entries=vec![entry(&app,1)];
        page.entries[0].summary="x".repeat(200_001);
        assert!(!valid_page(&Query::default(),&page));
    }

    #[test]
    fn late_pages_and_badges_cannot_replace_the_current_request() {
        let mut app=crate::tests::fixture();
        let query=Query::default();
        app.inbox.query=Some(query.clone());
        app.inbox.loading=Some((2,query.clone()));
        receive(&mut app,Event::InboxPage(1,query.clone(),Ok(inbox::Page {
            entries:vec![],next_before:None,counts:None})));
        assert_eq!(app.inbox.loading,Some((2,query.clone())));
        let row=entry(&app,20);
        receive(&mut app,Event::InboxPage(2,query.clone(),Ok(inbox::Page {
            entries:vec![row],next_before:Some(20),counts:None})));
        assert_eq!(app.inbox.page.entries[0].id,20);
        assert!(app.inbox.loading.is_none());
        assert_eq!(app.inbox.page.next_before,Some(20),"No automatic following page request");
        app.inbox.badge_loading=Some(4);
        app.inbox.badge=Some(7);
        receive(&mut app,Event::InboxBadge(3,Ok(Badge {count:0})));
        assert_eq!(app.inbox.badge,Some(7));
        receive(&mut app,Event::InboxBadge(4,Ok(Badge {count:6})));
        assert_eq!(app.inbox.badge,Some(6));
    }

    #[test]
    fn tab_counts_render_server_totals_and_survive_paging_but_not_filter_changes() {
        let mut app=crate::tests::fixture();
        app.online=false;
        let query=Query::default();
        app.inbox.query=Some(query.clone());
        app.inbox.page.counts=Some(inbox::TabCounts {open:151,archive:0});
        let ctx=app.backend.context().clone();
        let draw=|app:&mut App| {
            let output=ctx.run(egui::RawInput::default(),|ctx| {
                egui::CentralPanel::default().show(ctx,|ui| {show(app,ui);});
            });
            let mut text=Vec::new();
            for shape in output.shapes {crate::tests::shape_text(&shape.shape,&mut text);}
            text
        };
        let open=format!("{} (151)",crate::tr!("Offen"));
        let archive=format!("{} (0)",crate::tr!("Archiv"));
        let text=draw(&mut app);
        assert!(text.contains(&open)&&text.contains(&archive));

        let mut state=std::mem::take(&mut app.inbox);
        state.request_page(&app,Query {before:Some(50),..query},false);
        app.inbox=state;
        let text=draw(&mut app);
        assert!(text.contains(&open)&&text.contains(&archive));
        app.inbox.archive=true;
        let text=draw(&mut app);
        assert!(text.contains(&open)&&text.contains(&archive));

        app.inbox.search="different search".into();
        let text=draw(&mut app);
        assert!(!text.contains(&open)&&!text.contains(&archive));
        assert!(app.inbox.page.counts.is_none());
    }

    #[test]
    fn seen_open_cases_stay_visible_and_do_not_optimistically_decrement_badge() {
        let mut app=crate::tests::fixture();
        app.online=false;
        app.inbox.badge=Some(3);
        app.dialog=Some(Dialog::Inbox);
        app.inbox.query=Some(Query::default());
        let mut row=entry(&app,10);
        let project=app.settings.project;
        row.project_id=factory_core::ProjectId::new();
        app.inbox.page.entries=vec![row.clone()];
        app.inbox.opening=Some((1,10));
        row.seen=true;
        receive(&mut app,Event::InboxOpened(1,10,Ok(row.clone())));
        assert_eq!(app.inbox.badge,Some(3));
        assert!(app.inbox.page.entries[0].seen&&app.inbox.page.entries[0].open);
        assert!(app.inbox.detail.is_some(),"Orphaned entries retain readable content");
        assert!(matches!(app.dialog,Some(Dialog::Inbox)));
        assert_eq!(app.settings.project,project,"Reading details in the dialog does not navigate");
        app.inbox.opening=Some((2,10));
        row.open=false;
        receive(&mut app,Event::InboxOpened(2,10,Ok(row)));
        assert!(app.inbox.page.entries.is_empty(),"Only seen and closed cases leave active Inbox");
    }

    #[test]
    fn errors_preserve_cached_page_and_offer_explicit_retry() {
        let mut app=crate::tests::fixture();
        let query=Query::default();
        app.inbox.query=Some(query.clone());
        app.inbox.loading=Some((1,query.clone()));
        app.inbox.page.entries=vec![entry(&app,10)];
        receive(&mut app,Event::InboxPage(1,query,Err("HTTP technical detail".into())));
        assert!(app.inbox.page_failed);
        assert_eq!(app.inbox.page.entries.len(),1);
        assert!(app.inbox.loading.is_none());
    }

    #[test]
    fn inbox_renders_equal_width_rows_and_keeps_failures_out_of_content_at_both_sizes() {
        for size in [egui::vec2(820.0,560.0),egui::vec2(1440.0,1000.0)] {
            let mut app=crate::tests::fixture();
            Arc::make_mut(app.snapshot.as_mut().unwrap()).server_capabilities.push(inbox::CAPABILITY.into());
            app.online=false;
            app.inbox.query=Some(Query::default());
            app.query.clear();
            app.show_answered=false;
            app.inbox.page.entries=vec![entry(&app,20),entry(&app,19)];
            app.inbox.page.entries[1].summary="A much longer question title that still occupies exactly the same row width".into();
            app.inbox.page_failed=true;
            let ctx=app.backend.context().clone();
            let output=ctx.run(egui::RawInput {screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,size)),
                ..Default::default()},|ctx| {
                egui::CentralPanel::default().show(ctx,|ui|{ show(&mut app,ui); });
            });
            let mut text=Vec::new();
            for shape in output.shapes {crate::tests::shape_text(&shape.shape,&mut text);}
            assert!(text.iter().any(|text|text==crate::tr!("Erneut versuchen")));
            assert!(!text.iter().any(|text|text.contains("HTTP technical detail")));
            let rect=|id|ctx.data(|data|data.get_temp::<egui::Rect>(egui::Id::new(("test-durable-inbox-row",id)))).unwrap();
            assert!((rect(20u64).width()-rect(19u64).width()).abs()<0.1);
            assert!(app.inbox.loading.is_none(),"Offline rendering performs no requests");
        }
    }

    #[test]
    fn inbox_summary_shows_only_one_tooltip_even_when_elided() {
        let mut app = crate::tests::fixture();
        app.online = true;
        app.inbox.query = Some(Query::default());
        app.inbox.loading = Some((1, Query::default()));
        let mut row = entry(&app, 20);
        row.summary = format!("{}\nOriginal second line", "A long Inbox summary ".repeat(12));
        let summary = row.summary.clone();
        let single_line = design::single_line_title(&summary);
        app.inbox.page.entries = vec![row];

        let ctx = app.backend.context().clone();
        ctx.style_mut(|style| style.interaction.tooltip_delay = 0.0);
        let mut draw = |events| {
            ctx.run(egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(820.0, 560.0))),
                events,
                ..Default::default()
            }, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| { show(&mut app, ui); });
            })
        };
        let _ = draw(vec![]);
        let output = draw(vec![]);
        let pos = output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.text() == single_line && text.galley.elided => {
                Some(text.visual_bounding_rect().center())
            }
            _ => None,
        }).expect("Expected a truncated Inbox summary");
        let _ = draw(vec![egui::Event::PointerMoved(pos)]);
        for _ in 0..7 { let _ = draw(vec![]); }
        let mut text = Vec::new();
        for shape in draw(vec![]).shapes {
            crate::tests::shape_text(&shape.shape, &mut text);
        }
        assert_eq!(text.iter().filter(|s| *s == &summary).count(), 1, "Show the original summary");
        assert_eq!(text.iter().filter(|s| *s == &single_line).count(), 1, "Only the row renders the flattened summary");
    }

    #[test]
    fn inbox_is_global_via_header_mail_icon_not_a_menu_entry_and_works_without_project() {
        assert!(Page::Questions.global());
        for size in [egui::vec2(820.0,560.0),egui::vec2(1440.0,1000.0)] {
            let mut app=crate::tests::fixture();
            Arc::make_mut(app.snapshot.as_mut().unwrap()).server_capabilities.push(inbox::CAPABILITY.into());
            app.online=true;
            app.settings.project=None;
            app.settings.page=Page::Notifications;
            app.inbox.badge=Some(27);
            let ctx=app.backend.context().clone();
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO,size);
            let draw=|app:&mut App,events|ctx.run(egui::RawInput {
                screen_rect:Some(screen),
                events,..Default::default()
            },|ctx| { app.draw_shell(ctx); app.draw_dialog(ctx); });
            for _ in 0..3 {let _=draw(&mut app,vec![]);}
            assert_eq!(app.settings.page,Page::Tasks,"Saved notification destination migrates");
            let rect=|group,page|ctx.data(|data|data.get_temp::<egui::Rect>(
                egui::Id::new((group,page))));
            assert!(rect("test-project-navigation",Page::Questions).is_none());
            assert!(rect("test-factory-navigation",Page::Notifications).is_none());
            assert!(rect("test-factory-navigation",Page::Questions).is_none());
            let inbox=ctx.data(|data|data.get_temp::<egui::Rect>(
                egui::Id::new("test-header-inbox"))).unwrap();
            let settings=ctx.data(|data|data.get_temp::<egui::Rect>(
                egui::Id::new("test-header-settings"))).unwrap();
            assert!(inbox.right()<settings.left(),"Mail icon sits immediately left of Factory settings");
            assert!((settings.left()-inbox.right()-ctx.style().spacing.item_spacing.x).abs()<0.1);
            assert!((inbox.center().y-settings.center().y).abs()<0.1);
            let (badge,count)=ctx.data(|data|data.get_temp::<(egui::Rect,u64)>(
                egui::Id::new("test-header-inbox-badge"))).unwrap();
            assert_eq!(count,27);
            assert!(inbox.contains_rect(badge));
            assert!(screen.contains_rect(inbox));
            assert!(app.inbox.query.is_none(), "The closed dialog does not load a list page");
            let _=draw(&mut app,crate::tests::click_events(inbox.center()));
            assert!(matches!(app.dialog,Some(Dialog::Inbox)));
            assert_eq!(app.page(),Page::Tasks);
            let modal_id=egui::Id::new("factory-inbox-dialog");
            let area = ctx.memory(|m| m.area_rect(modal_id)).unwrap();
            let expected = screen.shrink(design::DIALOG_OUTER_GAP);
            assert!(expected.expand(1.0).contains_rect(area) && area.expand(1.0).contains_rect(expected),
                "First frame must already have the intended size: {area:?}, expected {expected:?}");
            assert_eq!(app.inbox.query.as_ref().unwrap().project,None);
            let query=app.inbox.query.clone().unwrap();
            let serial=app.inbox.loading.as_ref().unwrap().0;
            let mut row=entry(&app,20);
            row.project_name="Another project".into();
            row.project_id=factory_core::ProjectId::new();
            let mut rows = vec![row];
            rows.extend((1..20).rev().map(|id|entry(&app,id)));
            receive(&mut app,Event::InboxPage(serial,query,Ok(inbox::Page {
                entries:rows,next_before:Some(1),counts:None})));
            let output=draw(&mut app,vec![]);
            let mut text=Vec::new();
            for shape in output.shapes {crate::tests::shape_text(&shape.shape,&mut text);}
            assert!(text.iter().any(|text|text=="Another project"));
            assert!(text.iter().any(|text|text=="27"),"Badge is the global server aggregate");
            assert!(app.settings.project.is_none());
            assert_eq!(ctx.memory(|m| m.area_rect(modal_id)).unwrap(),area);
            let (content, close) = ctx.data(|d| d.get_temp::<(egui::Rect,egui::Rect)>(modal_id)).unwrap();
            assert!(area.contains_rect(close) && content.contains(close.center()) && close.top() < content.top());
            let footer = ctx.data(|d|d.get_temp::<egui::Rect>(modal_id.with("pagination"))).unwrap();
            assert!(content.contains_rect(footer),"Pagination stays reachable with a scrolling list");
            let _=draw(&mut app,crate::tests::click_events(close.center()));
            assert!(app.dialog.is_none());
            assert_eq!(app.page(),Page::Tasks);
        }
    }

    #[test]
    fn escape_returns_to_the_same_session_and_a_late_read_does_not_navigate() {
        let mut app=crate::tests::fixture();
        Arc::make_mut(app.snapshot.as_mut().unwrap()).server_capabilities.push(inbox::CAPABILITY.into());
        app.online=true;
        let project=app.settings.project.unwrap();
        let root=app.snapshot.as_ref().unwrap().commands[0].session_root();
        app.open_session(project,root);
        let active_tab=app.active_tab;
        assert!(active_tab > 0);
        app.query="underlying-search".into();
        app.inbox.search="inbox-search".into();
        let page=app.page();
        let ctx=app.backend.context().clone();
        let draw=|app:&mut App,events|ctx.run(egui::RawInput {
            screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1024.0,720.0))),
            events,..Default::default()
        },|ctx| { app.draw_shell(ctx); app.draw_dialog(ctx); });
        for _ in 0..3 { let _=draw(&mut app,vec![]); }
        let inbox=ctx.data(|d|d.get_temp::<egui::Rect>(egui::Id::new("test-header-inbox"))).unwrap();
        let _=draw(&mut app,crate::tests::click_events(inbox.center()));
        let _=draw(&mut app,vec![]);
        assert!(matches!(app.dialog,Some(Dialog::Inbox)));
        assert_eq!(app.inbox.query.as_ref().unwrap().q,"inbox-search");
        app.inbox.opening=Some((10,20));
        let _=draw(&mut app,vec![egui::Event::Key { key:egui::Key::Escape,physical_key:None,
            pressed:true,repeat:false,modifiers:egui::Modifiers::NONE }]);
        assert!(app.dialog.is_none());
        let mut row=entry(&app,20);
        row.kind=Kind::Sync;
        row.seen=true;
        receive(&mut app,Event::InboxOpened(10,20,Ok(row)));
        assert_eq!(app.active_tab,active_tab);
        assert_eq!(app.settings.project,Some(project));
        assert_eq!(app.page(),page);
        assert_eq!(app.query,"underlying-search");
    }

    #[test]
    fn project_filter_is_explicit_and_never_implicitly_selected_by_navigation() {
        let mut app=crate::tests::fixture();
        let project=app.settings.project.unwrap();
        let ctx=app.backend.context().clone();
        let draw=|app:&mut App|ctx.run(egui::RawInput::default(),|ctx|{
            egui::CentralPanel::default().show(ctx,|ui|{ show(app,ui); });
        });
        let _=draw(&mut app);
        assert_eq!(app.inbox.query.as_ref().unwrap().project,None);
        app.inbox.project_only=true;
        let _=draw(&mut app);
        assert_eq!(app.inbox.query.as_ref().unwrap().project,Some(project));
        app.inbox.project_only=false;
        let _=draw(&mut app);
        assert_eq!(app.inbox.query.as_ref().unwrap().project,None);
    }

    #[test]
    fn runner_offline_case_opens_restart_confirmation_without_navigating() {
        for size in [egui::vec2(820.0,560.0),egui::vec2(1440.0,1000.0)] {
            let mut app=crate::tests::fixture();
            let snapshot=Arc::make_mut(app.snapshot.as_mut().unwrap());
            snapshot.server_capabilities.extend([
                inbox::CAPABILITY.to_owned(),inbox::OFFLINE_RESTART_CAPABILITY.to_owned(),
            ]);
            let ticket=snapshot.tickets[0].id;
            app.online=true;
            app.settings.project=None;
            app.dialog=Some(Dialog::Inbox);
            let page=app.page();
            let mut row=entry(&app,20);
            row.kind=Kind::RunnerOffline;
            row.ticket_id=Some(ticket);
            row.seen=true;
            app.inbox.opening=Some((1,row.id));
            receive(&mut app,Event::InboxOpened(1,row.id,Ok(row.clone())));
            assert!(matches!(app.dialog,Some(Dialog::Inbox)));
            assert_eq!(app.settings.project,None);
            assert_eq!(app.page(),page);

            let ctx=app.backend.context().clone();
            let draw=|app:&mut App,events|ctx.run(egui::RawInput {
                screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,size)),
                events,..Default::default()
            },|ctx| {app.draw_dialog(ctx);});
            for _ in 0..3 {let _=draw(&mut app,vec![]);}
            let (button,content)=ctx.data(|d| (
                d.get_temp::<egui::Rect>(egui::Id::new("test-inbox-restart")).unwrap(),
                d.get_temp::<(egui::Rect,egui::Rect)>(egui::Id::new("factory-inbox-dialog")).unwrap().0,
            ));
            assert!(content.contains_rect(button));
            let _=draw(&mut app,crate::tests::click_events(button.center()));
            assert!(matches!(&app.dialog,Some(Dialog::RestartOfflineIntent {case,summary})
                if *case==row.id && summary==&row.summary));
            assert!(app.settings.pending.is_empty(),"Opening confirmation must not send a restart request");
            assert_eq!(app.settings.project,None);
            assert_eq!(app.page(),page);
        }
    }

    #[test]
    fn inbox_sync_receipt_opens_project_sync_even_without_the_linked_intent() {
        let mut app = crate::tests::fixture();
        let project = app.settings.project.unwrap();
        let root = app.snapshot.as_ref().unwrap().commands[0].session_root();
        app.online = true;
        app.open_session(project, root);
        assert!(app.active_tab > 0);

        let sync_project = factory_core::ProjectId::new();
        let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
        let mut other_project = snapshot.projects[0].clone();
        other_project.id = sync_project;
        snapshot.projects.push(other_project);
        snapshot.server_capabilities.push(inbox::CAPABILITY.into());

        // An older page can still show a generic blocker. The open receipt
        // supplies its authoritative destination, without a local Intent row.
        let mut row = entry(&app, 20);
        row.project_id = sync_project;
        row.ticket_id = Some(factory_core::TicketId::new());
        row.kind = Kind::Blocker;
        app.inbox.query = Some(Query::default());
        app.inbox.page.entries = vec![row.clone()];
        app.inbox.opening = Some((1, row.id));
        app.dialog = Some(Dialog::Inbox);
        row.seen = true;
        row.kind = Kind::Sync;
        receive(&mut app, Event::InboxOpened(1, row.id, Ok(row)));

        assert!(app.dialog.is_none());
        assert_eq!(app.settings.project, Some(sync_project));
        assert_eq!(app.page(), Page::Synchronization);
        assert_eq!(app.active_tab, 0);
        assert!(app.notices.is_empty());
    }

    #[test]
    fn inbox_link_selects_its_native_phase_instead_of_the_latest_intent_phase() {
        let mut app=crate::tests::fixture();
        let snapshot=Arc::make_mut(app.snapshot.as_mut().unwrap());
        let discussion=snapshot.commands[0].clone();
        let mut implementation=discussion.clone();
        implementation.id=factory_core::CommandId::new();
        implementation.agent_spec.as_mut().unwrap().continuation=None;
        snapshot.tickets[0].execution_command=Some(implementation.id);
        let ticket=snapshot.tickets[0].id;
        snapshot.commands.push(implementation);
        let root=discussion.session_root();
        let mut row=entry(&app,20);
        row.ticket_id=Some(ticket);
        row.root_id=Some(root);
        row.seen=true;
        app.dialog=Some(Dialog::Inbox);
        app.inbox.opening=Some((1,20));
        receive(&mut app,Event::InboxOpened(1,20,Ok(row)));
        assert!(app.dialog.is_none());
        let tab=&app.tabs[app.active_tab-1];
        assert_eq!(tab.intent,Some(ticket));
        assert_eq!(tab.root,root);
        assert_eq!(tab.selected_execution,Some(root));
    }
}

fn valid_page(query: &Query,page: &inbox::Page) -> bool {
    page.entries.len()<=24
        && page.entries.iter().all(|entry|entry.id>0
            &&query.before.is_none_or(|before|entry.id<before)
            &&query.project.is_none_or(|id|entry.project_id==id)
            &&(entry.seen&&!entry.open)==query.archive)
        &&page.entries.windows(2).all(|pair|pair[0].id>pair[1].id)
        &&page.next_before.is_none_or(|next|page.entries.last().is_some_and(|entry|entry.id==next))
        &&serde_json::to_vec(page).is_ok_and(|bytes|bytes.len()<=200_000)
}

fn failure(app: &mut App,detail: String,message: &'static str) {
    app.record_connection_log(crate::diagnostics::Severity::Error,format!("Inbox: {detail}"));
    app.notice_error(message);
}

pub(crate) fn receive(app: &mut App,event: Event) {
    match event {
        Event::InboxPage(serial,query,result)=>{
            if app.inbox.loading.as_ref()!=Some(&(serial,query.clone()))
                ||app.inbox.query.as_ref()!=Some(&query) {return;}
            app.inbox.loading=None;
            match result {
                Ok(page) if valid_page(&query,&page)=>{
                    app.inbox.page=page;
                    app.inbox.page_failed=false;
                }
                other=>{
                    app.inbox.page_failed=true;
                    let detail=match other {Err(error)=>error,Ok(_)=>"Invalid page boundary or size".into()};
                    failure(app,detail,crate::tr!("Inbox konnte nicht geladen werden. Bitte erneut versuchen."));
                }
            }
        }
        Event::InboxBadge(serial,result)=>{
            if app.inbox.badge_loading!=Some(serial) {return;}
            app.inbox.badge_loading=None;
            match result {
                Ok(Badge {count})=>{app.inbox.badge=Some(count);app.inbox.badge_failed=false;}
                Err(error)=>{
                    app.inbox.badge_failed=true;
                    failure(app,error,crate::tr!("Inbox-Zähler konnte nicht geladen werden. Bitte erneut versuchen."));
                }
            }
        }
        Event::InboxOpened(serial,id,result)=>{
            if app.inbox.opening!=Some((serial,id)) {return;}
            app.inbox.opening=None;
            match result {
                Ok(entry) if entry.id==id&&entry.seen=>{
                    if let Some(row)=app.inbox.page.entries.iter_mut().find(|row|row.id==id) {*row=entry.clone();}
                    if let Some(query)=&app.inbox.query {
                        app.inbox.page.entries.retain(|row|(row.seen&&!row.open)==query.archive);
                    }
                    // A read receipt does not resolve an open case. Refresh the
                    // aggregate, rather than decrementing the badge optimistically.
                    app.inbox.badge_loading=None;
                    app.inbox.next_badge=None;
                    app.inbox.next_page=None;
                    let mut state=std::mem::take(&mut app.inbox);
                    state.request_badge(app,true);
                    app.inbox=state;
                    if matches!(app.dialog, Some(Dialog::Inbox)) {
                        navigate(app,entry);
                    }
                }
                other=>{
                    let detail=match other {Err(error)=>error,Ok(_)=>"Invalid read receipt".into()};
                    failure(app,detail,crate::tr!("Inbox-Eintrag konnte nicht geöffnet werden. Bitte erneut versuchen."));
                }
            }
        }
        _=>unreachable!("Only Inbox events are dispatched to the Inbox controller"),
    }
}

fn navigate(app: &mut App,entry: Entry) {
    if entry.kind == Kind::RunnerOffline {
        app.inbox.detail=Some(entry);
        return;
    }
    if entry.release_id.is_none() && entry.kind != Kind::Sync && entry.ticket_id.is_none() && entry.root_id.is_none() {
        // A cleanup error may outlive its deleted Intent. Keep the actual case
        // readable instead of guessing an unrelated session or silently failing.
        app.inbox.detail=Some(entry);
        return;
    }
    app.dialog = None;
    app.set_project(Some(entry.project_id));
    if let Some(release)=entry.release_id {crate::releases::open(app,entry.project_id,release);return;}
    if entry.kind==Kind::Sync {app.set_page(Page::Synchronization);return;}
    if let Some(ticket)=entry.ticket_id {
        app.view_intent_run(ticket,entry.root_id);
    } else if let Some(root)=entry.root_id {
        app.open_question_session(entry.project_id,root);
    }
}

fn kind(kind:Kind) -> (&'static str,egui::Color32) {
    match kind {
        Kind::Question=>(crate::tr!("Frage"),AMBER),
        Kind::AnswerDelivery=>(crate::tr!("Antwortzustellung"),AMBER),
        Kind::Discussion=>(crate::tr!("Diskussion"),AMBER),
        Kind::Blocker=>(crate::tr!("Blockiert"),RED),
        Kind::Sync=>(crate::tr!("Synchronisierung"),BLUE),
        Kind::Error=>(crate::tr!("Fehler"),RED),
        Kind::RunnerOffline=>(crate::tr!("Runner offline"),AMBER),
    }
}

pub(crate) fn show_dialog(ctx: &egui::Context, app: &mut App) -> bool {
    if !supported(app) {
        return true;
    }
    let id = egui::Id::new("factory-inbox-dialog");
    let viewport = ctx.content_rect();
    let outer = viewport.shrink(design::DIALOG_OUTER_GAP);
    let frame = egui::Frame::window(&ctx.style()).inner_margin(design::DIALOG_PADDING);
    let size = (outer.size() - frame.total_margin().sum()).max(egui::Vec2::ZERO);
    let modal = egui::Modal::new(id)
        .area(egui::Modal::default_area(id)
            .anchor(egui::Align2::LEFT_TOP, egui::Vec2::ZERO)
            .constrain_to(outer).default_size(outer.size()).fade_in(false))
        .frame(frame)
        .show(ctx, |ui| {
            let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
            let mut content = ui.new_child(egui::UiBuilder::new().id_salt("inbox").max_rect(rect));
            let close = design::dialog_header(&mut content, crate::tr!("Inbox"));
            #[cfg(test)]
            ctx.data_mut(|data| data.insert_temp(id, (rect, close.rect)));
            content.separator();
            let navigated = show(app, &mut content);
            close.clicked() || navigated
        });
    let close = modal.inner || modal.should_close();
    if close && app.inbox.opening.take().is_some() {
        // A read already submitted can still finish, but closing must not
        // let its delayed response open a destination (even after reopening).
        app.inbox.next_page = None;
        app.inbox.next_badge = None;
    }
    close
}

fn show(app: &mut App,ui: &mut egui::Ui) -> bool {
    let mut state=std::mem::take(&mut app.inbox);
    if let Some(entry)=&state.detail {
        let mut destination = None;
        let mut restart = false;
        let back = ui.horizontal_wrapped(|ui| {
            let back = ui.button(crate::tr!("Zurück")).clicked();
            let blocked = design::offline(app.online);
            if design::button(ui, egui::Button::new(crate::tr!("Intents")), blocked).clicked() {
                destination = Some(Page::Tasks);
            }
            if ui.button("Log").clicked() { destination = Some(Page::Diagnostics); }
            if entry.kind == Kind::RunnerOffline && entry.open {
                let path = format!("/v1/inbox/{}/restart", entry.id);
                let pending = app.settings.pending.iter().any(|r| r.server == app.server && r.path == path);
                let incompatible = app.snapshot.as_deref().is_none_or(|snapshot|
                    !server_supports(snapshot, inbox::OFFLINE_RESTART_CAPABILITY));
                let response = design::button(ui, egui::Button::new(crate::tr!("Auf anderem Runner neu starten")),
                    blocked.or(design::pending(pending)).or(design::incompatible(incompatible)));
                #[cfg(test)]
                ui.data_mut(|d| d.insert_temp(egui::Id::new("test-inbox-restart"), response.rect));
                restart = response.clicked();
            }
            back
        }).inner;
        egui::ScrollArea::vertical().id_salt("inbox-detail").show(ui, |ui| {
            ui.label(egui::RichText::new(&entry.project_name).strong());
            ui.label(&entry.summary);
        });
        if let Some(page) = destination {
            if app.online { app.set_project(Some(entry.project_id)); }
            app.set_page(page);
        }
        if restart {
            app.dialog = Some(Dialog::RestartOfflineIntent { case: entry.id, summary: entry.summary.clone() });
        }
        if back || destination.is_some() || restart { state.detail = None; }
        app.inbox=state;
        return destination.is_some() || restart;
    }
    let mut archive=state.archive;
    if app.settings.project.is_none() {state.project_only=false;}
    let project=state.project_only.then_some(app.settings.project).flatten();
    ui.horizontal_wrapped(|ui|{
        ui.add(design::singleline(&mut state.search).hint_text(design::input_hint(crate::tr!("Inbox durchsuchen …"))))
            .on_hover_text(crate::tr!("Inbox durchsuchen …"));
        let counts=state.query.as_ref().filter(|query|query.project==project&&query.q==state.search)
            .and(state.page.counts);
        let labels=[(crate::tr!("Offen"),counts.map(|c|c.open)),(crate::tr!("Archiv"),counts.map(|c|c.archive))]
            .map(|(title,count)|count.map_or_else(||title.to_owned(),|count|format!("{title} ({count})")));
        let width=design::section_tab_width(ui,labels.iter().map(String::as_str));
        for (closed,label) in [false,true].into_iter().zip(&labels) {
            if design::tab(ui,label,archive==closed,width,false).0.clicked() {archive=closed;}
        }
        let blocked=app.settings.project.is_none().then_some(crate::tr!("Wähle zuerst ein Projekt aus."));
        let checkbox=ui.add_enabled(blocked.is_none(),
            egui::Checkbox::new(&mut state.project_only,crate::tr!("Nur dieses Projekt")));
        design::disabled_tooltip(checkbox,blocked);
    });
    state.archive=archive;
    if state.search.len()>512 {
        ui.label(crate::tr!("Die Suche darf höchstens 512 Bytes enthalten."));
        app.inbox=state;return false;
    }
    let same=state.query.as_ref().is_some_and(|query|query.archive==archive
        &&query.project==state.project_only.then_some(app.settings.project).flatten()&&query.q==state.search);
    let query=Query {archive,project:state.project_only.then_some(app.settings.project).flatten(),
        q:state.search.clone(),before:if same {state.query.as_ref().and_then(|query|query.before)} else {None}};
    state.request_page(app,query.clone(),false);
    ui.add_space(12.0);
    if state.page_failed||state.badge_failed {
        if design::button(ui,egui::Button::new(crate::tr!("Erneut versuchen")),design::offline(app.online)).clicked() {
            state.page_failed=false;state.badge_failed=false;
            state.request_page(app,query.clone(),true);state.request_badge(app,true);
        }
    }
    let mut open=None;
    let footer = if query.before.is_some() || state.page.next_before.is_some() {
        ui.spacing().interact_size.y + ui.spacing().item_spacing.y
    } else { 0.0 };
    egui::ScrollArea::vertical().id_salt("durable-inbox-page")
        .max_height((ui.available_height() - footer).max(0.0))
        .auto_shrink([false, false]).show(ui,|ui|{
        if state.page.entries.is_empty() {
            if state.loading.is_some() {ui.spinner();}
            else {design::list_empty_state(ui,egui_phosphor::regular::TRAY,
                if archive {crate::tr!("Keine archivierten Inbox-Einträge")} else {crate::tr!("Keine Inbox-Einträge")});}
        }
        for entry in &state.page.entries {
            let blocked=design::offline(app.online).or(design::pending(state.opening.is_some()));
            let row=ui.add_enabled_ui(blocked.is_none(),|ui|design::selectable_list_row(ui,false,|ui|{
                ui.set_min_width(ui.available_width());
                ui.horizontal_wrapped(|ui|{
                    let (label,color)=kind(entry.kind);
                    ui.colored_label(color,label);
                    ui.label(&entry.project_name);
                    ui.colored_label(MUTED,timestamp(entry.created_unix_ms));
                    if !entry.seen {ui.colored_label(AMBER,crate::tr!("Neu"));}
                    if entry.open {ui.colored_label(AMBER,crate::tr!("Offen"));}
                });
                ui.add(egui::Label::new(egui::RichText::new(design::single_line_title(&entry.summary)).strong())
                    .truncate().show_tooltip_when_elided(false)).on_hover_text(&entry.summary);
            })).inner.response;
            let row=design::disabled_tooltip(row,blocked);
            #[cfg(test)]
            ui.data_mut(|data|data.insert_temp(egui::Id::new(("test-durable-inbox-row",entry.id)),row.rect));
            if row.clicked() {open=Some(entry.id);}
        }
    });
    let _pagination=ui.horizontal_wrapped(|ui|{
        if query.before.is_some()&&ui.button(crate::tr!("Erste Seite")).clicked() {
            let mut query=query.clone();query.before=None;state.request_page(app,query,true);
        }
        if let Some(before)=state.page.next_before {
            let blocked=design::offline(app.online).or(design::pending(state.loading.is_some()));
            if design::button(ui,egui::Button::new(crate::tr!("Nächste Seite")),blocked).clicked() {
                let mut query=query.clone();query.before=Some(before);state.request_page(app,query,true);
            }
        }
    });
    #[cfg(test)]
    ui.data_mut(|d|d.insert_temp(egui::Id::new("factory-inbox-dialog").with("pagination"),_pagination.response.rect));
    if let Some(id)=open {state.open(app,id);}
    app.inbox=state;
    false
}
