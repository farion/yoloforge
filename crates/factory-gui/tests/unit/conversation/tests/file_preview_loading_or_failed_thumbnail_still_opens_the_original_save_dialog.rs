#[test]
fn file_preview_loading_or_failed_thumbnail_still_opens_the_original_save_dialog() {
    for preview in [None, Some(Err("decode failed".to_string()))] {
        let mut app = crate::tests::fixture();
        let ctx = app.backend.context().clone();
        let image = PromptImage { name: "original.png".into(), mime: "image/png".into(), data: "AA==".into() };
        app.previews.insert("fallback".into(), preview);
        let draw = |app: &mut App, events| ctx.run(egui::RawInput { events, ..Default::default() }, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                app.image_thumbnail(ui, "fallback".into(), &image, egui::vec2(240.0, 180.0));
            });
        });
        let _ = draw(&mut app, vec![]);
        let _ = draw(&mut app, vec![]);
        let bounds = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-image-surface", "fallback")))).unwrap();
        let _ = draw(&mut app, crate::tests::click_events(bounds.center()));
        assert!(app.image_preview.is_some(), "Original save must remain accessible without an inline link");
    }
}

#[test]
fn file_preview_image_attachment_has_no_download_link_below_the_thumbnail() {
    let mut app = crate::tests::fixture();
    let command = CommandId::new();
    let entry = Arc::new(ArchivedMessage { sequence: 1, sample_revision: 1, captured_unix_ms: 0,
        message: json!({"id":"image","type":"assistant","content":[
            {"mime":"image/png","name":"image.png","data":"AA=="}]}) });
    let ctx = app.backend.context().clone();
    let prepared = prepared_archive_attachments(&ctx, &entry);
    assert_eq!(prepared.files.len(), 1);
    let texture = ctx.load_texture("attachment", egui::ColorImage::filled([40, 30], Color32::BLUE), Default::default());
    app.previews.insert(format!("archive/{command}/1/0"), Some(Ok(texture)));
    let draw = |app: &mut App, events| ctx.run(egui::RawInput { events, ..Default::default() }, |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| attachments(ui, app, command, &entry, false, 0));
    });
    let _ = draw(&mut app, vec![]);
    let output = draw(&mut app, vec![]);
    let mut text = vec![];
    for shape in output.shapes { crate::tests::shape_text(&shape.shape, &mut text); }
    assert!(!text.iter().any(|text| text.contains("speichern") || text.contains("save")), "{text:?}");
    let image = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(
        ("test-image-surface", format!("archive/{command}/1/0"))))).unwrap();
    let _ = draw(&mut app, crate::tests::click_events(image.center()));
    assert!(app.image_preview.is_some(), "The image itself must open the dialog with the save action");
}

#[test]
fn file_preview_workspace_image_uses_the_shared_original_detail_viewer() {
    let mut app = crate::tests::fixture();
    app.new_task();
    let ctx = app.backend.context().clone();
    let result = super::FilePreviewResult::default();
    *result.lock().unwrap() = Some(Ok(factory_protocol::file_preview::Preview::Image {
        name: "original.png".into(), mime: "image/png".into(), data: "AA==".into(),
    }));
    let id = egui::Id::new("opencode-file-preview");
    ctx.data_mut(|data| data.insert_temp(id, super::FilePreviewDialog {
        target: "assets/original.png".into(), command: CommandId::new(), request: RequestId::new(),
        generation: app.backend.generation, result,
    }));
    let _ = ctx.run(egui::RawInput::default(), |ctx| super::show_file_preview(ctx, &mut app));
    assert!(app.image_preview.is_some());
    assert!(ctx.data(|data| data.get_temp::<super::FilePreviewDialog>(id)).is_none());
    assert!(app.dialog.is_some(), "The underlying draft is not replaced by image navigation");
    app.image_preview = None;
    super::open_file_preview(&ctx, &mut app, CommandId::new(), "assets/huge.PNG".into());
    assert!(app.image_preview.is_some(), "Known images must open without decoding a server thumbnail first");
    assert!(ctx.data(|data| data.get_temp::<super::FilePreviewDialog>(id)).is_none());
}

#[test]
fn file_preview_unsupported_file_dialog_stays_compact_and_offers_save_without_preview_error() {
    use factory_protocol::file_preview::Preview;
    for viewport in [egui::vec2(640.0, 480.0), egui::vec2(1400.0, 1000.0)] {
        let mut app = crate::tests::fixture();
        let ctx = app.backend.context().clone();
        let result = super::FilePreviewResult::default();
        *result.lock().unwrap() = Some(Ok(Preview::File { name: "archive.zip".into(), bytes: 8_000_000 }));
        ctx.data_mut(|data| data.insert_temp(egui::Id::new("opencode-file-preview"),
            super::FilePreviewDialog { target: "assets/archive.zip".into(), command: CommandId::new(),
                request: RequestId::new(), generation: app.backend.generation, result }));
        let mut visible_frames = 0;
        for _ in 0..3 {
            let output = ctx.run(egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, viewport)), ..Default::default()
            }, |ctx| super::show_file_preview(ctx, &mut app));
            let mut text = vec![];
            for shape in output.shapes { crate::tests::shape_text(&shape.shape, &mut text); }
            if text.is_empty() { continue; } // egui's initial invisible sizing pass
            visible_frames += 1;
            assert!(text.iter().any(|text| text == crate::tr!("Speichern …")), "{text:?}");
            assert!(!text.iter().any(|text| text.contains("256 KiB") || text.contains("UTF-8")));
            let bounds = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-file-preview-bounds"))).unwrap();
            assert!(bounds.height() < 260.0 && bounds.width() <= 490.0, "{bounds:?}");
        }
        assert!(visible_frames > 0);
    }
}

#[test]
fn file_preview_large_text_keeps_save_visible_outside_the_scroll_area() {
    let mut app = crate::tests::fixture();
    let ctx = app.backend.context().clone();
    let result = super::FilePreviewResult::default();
    *result.lock().unwrap() = Some(Ok(factory_protocol::file_preview::Preview::Text {
        content: "long text preview\n".repeat(100),
    }));
    ctx.data_mut(|data| data.insert_temp(egui::Id::new("opencode-file-preview"),
        super::FilePreviewDialog { target: "large.txt".into(), command: CommandId::new(),
            request: RequestId::new(), generation: app.backend.generation, result }));
    for _ in 0..3 {
        let _ = ctx.run(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(640.0, 480.0))),
            ..Default::default()
        }, |ctx| super::show_file_preview(ctx, &mut app));
        let save = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-file-preview-save"))).unwrap();
        let bounds = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-file-preview-bounds"))).unwrap();
        assert!(bounds.height() <= 418.0, "{bounds:?}");
        assert!(bounds.contains_rect(save), "{bounds:?} {save:?}");
    }
}

#[test]
fn expanded_tool_group_render_timing() {
    let command = CommandId::new();
    let rows: Vec<_> = (0..256).map(|sequence| TranscriptRow::Message(command, Arc::new(ArchivedMessage {
        sequence, sample_revision: 1, captured_unix_ms: 0,
        message: json!({"id":format!("tool-{sequence}"),"type":"assistant",
            "content":[{"type":"tool","name":"shell","state":{"status":"completed",
                "input":{"command":format!("command-{sequence} {}", "argument ".repeat(64))},"output":"done"}}]}),
    }))).collect();
    let display = display_rows(&rows, false);
    let [DisplayRow::Activity(items)] = display.as_slice() else { panic!("one activity group"); };
    let ctx = egui::Context::default();
    ctx.data_mut(|data| for item in items { data.insert_temp(item.expansion_key(), true); });
    let mut elapsed = std::time::Duration::ZERO;
    for frame in 0..10 {
        let started = std::time::Instant::now();
        let _ = ctx.run(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1_000.0, 700.0))),
            ..Default::default()
        }, |ctx| {
            ctx.data_mut(|data| data.insert_temp(egui::Id::new("test-compact-layout-count"), 0usize));
            egui::CentralPanel::default().show(ctx, |ui| {
                transcript_style(ui);
                let row_height = line_height(ui) + 8.0;
                let scroll = egui::ScrollArea::vertical().show(ui, |ui| { activity_group(ui, items); });
                assert!(scroll.content_size.y >= 256.0 * row_height,
                    "offscreen rows must retain their complete scroll extent");
            });
            let count = ctx.data(|data| data.get_temp::<usize>(
                egui::Id::new("test-compact-layout-count")).unwrap_or_default());
            assert!(count > 0 && count < 64, "only viewport rows need text layout, got {count}");
        });
        if frame >= 2 { elapsed += started.elapsed(); }
    }
    eprintln!("expanded tool group render: {:.3} ms/frame", elapsed.as_secs_f64() * 1_000.0 / 8.0);
    for offset in [2_000.0, 4_000.0] {
        let _ = ctx.run(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1_000.0, 700.0))),
            ..Default::default()
        }, |ctx| {
            ctx.data_mut(|data| data.insert_temp(egui::Id::new("test-compact-layout-count"), 0usize));
            egui::CentralPanel::default().show(ctx, |ui| {
                transcript_style(ui);
                let scroll = egui::ScrollArea::vertical().animated(false)
                    .vertical_scroll_offset(offset).show(ui, |ui| { activity_group(ui, items); });
                assert!((scroll.state.offset.y - offset).abs() < 1.0);
            });
            let count = ctx.data(|data| data.get_temp::<usize>(
                egui::Id::new("test-compact-layout-count")).unwrap_or_default());
            assert!(count > 0 && count < 64, "scrolled tool rows must remain virtualized: {count}");
            assert!(ctx.data(|data| data.get_temp::<egui::Rect>(
                items.last().unwrap().expansion_key().with("rect"))).is_some(),
                "skipped rows still need positions for history anchoring");
        });
    }
}

#[test]
fn shell_history_projection_with_large_content_arrays() {
    let command = CommandId::new();
    let output = "ordinary completed command output\n".repeat(4_000);
    let rows: Vec<_> = (0..16).map(|sequence| TranscriptRow::Message(command, Arc::new(ArchivedMessage {
        sequence, sample_revision: 1, captured_unix_ms: 0,
        message: json!({"id":format!("shell-{sequence}"),"type":"assistant",
            "content":[{"type":"tool","name":"shell","state":{"status":"completed",
                "input":{"command":"test"},"content":[{"type":"text","text":output}]}}]}),
    }))).collect();
    let started = std::time::Instant::now();
    for _ in 0..8 {
        let display = display_rows(&rows, false);
        assert!(matches!(display.as_slice(), [DisplayRow::Activity(items)] if items.len() == rows.len()));
    }
    eprintln!("large shell history projection: {:.3} ms/frame",
        started.elapsed().as_secs_f64() * 1_000.0 / 8.0);
}

#[test]
fn repeated_rich_markdown_render_timing() {
    let ctx = egui::Context::default();
    let mut cache = CommonMarkCache::default();
    let paragraph = "## Native output\n\n**Result:** [workspace file](file:///workspace/src/main.rs) and [documentation](https://example.test/long/path?q=value).\n\n\
        | Stage | Result |\n| --- | --- |\n| Parse | **Ready** |\n\n\
        ```rust\nfn main() { println!(\"ready\"); }\n```\n\n";
    let text = paragraph.repeat(48);
    let mut elapsed = std::time::Duration::ZERO;
    for frame in 0..10 {
        let started = std::time::Instant::now();
        let _ = ctx.run(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1_000.0, 700.0))),
            ..Default::default()
        }, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                transcript_style(ui);
                egui::ScrollArea::vertical().show(ui, |ui| render_markdown(ui, &mut cache, &text, true));
            });
        });
        if frame >= 2 { elapsed += started.elapsed(); }
    }
    eprintln!("rich markdown render: {:.3} ms/frame", elapsed.as_secs_f64() * 1_000.0 / 8.0);
}

#[test]
fn inline_attachment_preparation_is_reused_and_evicted_with_visible_rows() {
    use base64::Engine as _;
    let ctx = egui::Context::default();
    let mut entry = Arc::new(ArchivedMessage {
        sequence: 1, sample_revision: 1, captured_unix_ms: 0,
        message: json!({"content":[{"mime":"image/png","name":"image.png",
            "data":base64::engine::general_purpose::STANDARD.encode(vec![42; 256 * 1024])}]}),
    });
    let mut previous = None;
    for _ in 0..16 {
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            let prepared = prepared_archive_attachments(ctx, &entry);
            assert_eq!(prepared.files.len(), 1);
            assert_eq!(prepared.files[0].status, "captured");
            assert_eq!(prepared.images[0].as_ref().unwrap().name, "image.png");
            if let Some(previous) = &previous { assert!(Arc::ptr_eq(previous, &prepared)); }
            previous = Some(prepared);
        });
    }
    // Even a replacement with unchanged sequence/revision must not reuse
    // stale attachment data. COW creates a distinct immutable source.
    Arc::make_mut(&mut entry).message["content"][0]["data"] = json!("invalid");
    let _ = ctx.run(egui::RawInput::default(), |ctx| {
        let prepared = prepared_archive_attachments(ctx, &entry);
        assert!(!Arc::ptr_eq(previous.as_ref().unwrap(), &prepared));
        assert_eq!(prepared.files[0].status, "invalid_inline_data_or_over_limit");
        assert!(prepared.images[0].is_none());
        previous = Some(prepared);
    });
    let retired = Arc::downgrade(previous.as_ref().unwrap());
    drop(previous);
    for _ in 0..3 {
        let _ = ctx.run(egui::RawInput::default(), |_| {});
    }
    assert!(retired.upgrade().is_none(), "offscreen attachment buffers must be released");
}

#[test]
fn inline_image_history_projection_preserves_attachments_without_payload_work() {
    use base64::Engine as _;
    let command = CommandId::new();
    let data = base64::engine::general_purpose::STANDARD.encode(vec![42; 256 * 1024]);
    let rows: Vec<_> = (0..8).map(|sequence| TranscriptRow::Message(command, Arc::new(ArchivedMessage {
        sequence, sample_revision: 1, captured_unix_ms: 0,
        message: json!({"id":format!("image-{sequence}"),"type":"assistant",
            "content":[{"type":"file","mime":"image/png","name":"image.png",
                "uri":format!("data:image/png;base64,{data}")}]}),
    }))).collect();
    let started = std::time::Instant::now();
    for _ in 0..4 {
        let display = display_rows(&rows, false);
        assert_eq!(display.len(), rows.len());
    }
    eprintln!("inline image history projection: {:.3} ms/frame",
        started.elapsed().as_secs_f64() * 1_000.0 / 4.0);
}

#[test]
fn transcript_cache_reuses_large_history_across_animation_frames() {
    let command = CommandId::new();
    let sources: Vec<_> = (0..1_000).map(|sequence| (command, Arc::new(ArchivedMessage {
        sequence, sample_revision: 1, captured_unix_ms: 0,
        message: json!({"id":format!("message-{sequence}"),"type":"assistant",
            "content":[{"type":"tool","name":"read","state":{"output":"large output\n".repeat(100)}}]}),
    }))).collect();
    let original = sources[0].1.clone();
    let positions = BTreeMap::new();
    let questions = BTreeMap::new();
    let context = (command, None, None, false);
    let mut cache = TranscriptCache::default();
    let first = cache.prepare(None, sources.clone(), &positions, &questions, context, || {
        sources.iter().map(|(command, entry)| TranscriptRow::Message(*command, entry.clone())).collect()
    });
    for _ in 0..120 {
        let next = cache.prepare(None, sources.clone(), &positions, &questions, context,
            || panic!("unchanged animation frame must not rebuild history"));
        assert!(Arc::ptr_eq(&first, &next));
    }
    assert!(Arc::ptr_eq(&original, &sources[0].1));
    assert!(original.message.get("_factory_turn_marker").is_none());
}

#[test]
fn transcript_cache_invalidates_every_presentation_dependency() {
    let app = crate::tests::fixture();
    let mut snapshot = app.snapshot.clone();
    let command = snapshot.as_ref().unwrap().commands[0].id;
    let mut context = (command, None, None, false);
    let entry = Arc::new(ArchivedMessage { sequence: 1, sample_revision: 1,
        captured_unix_ms: 0, message: json!({"id":"message","type":"user","text":"old"}) });
    let mut sources = vec![(command, entry)];
    let mut positions = BTreeMap::new();
    let mut questions = BTreeMap::new();
    let mut cache = TranscriptCache::default();
    let mut previous = cache.prepare(snapshot.as_ref(), sources.clone(), &positions, &questions, context, Vec::new);
    for change in 0..13 {
        match change {
            0 => Arc::make_mut(&mut sources[0].1).message["text"] = json!("streamed update"),
            1 => sources.push((command, Arc::new((*sources[0].1).clone()))),
            2 => { sources.remove(0); }
            3 => { positions.insert("message".into(), 5); }
            4 => { let question = snapshot.as_ref().unwrap().questions[0].clone();
                questions.insert(question.id, question); }
            5 => questions.values_mut().next().unwrap().external.payload["title"] = json!("loaded details"),
            6 => context.3 = true,
            7 => context.1 = Some(CommandId::new()),
            8 => context.2 = Some(TicketId::new()),
            9 => snapshot = snapshot.map(|snapshot| Arc::new((*snapshot).clone())),
            10 => Arc::make_mut(snapshot.as_mut().unwrap()).questions.clear(),
            11 => snapshot = None,
            12 => sources[0].0 = CommandId::new(),
            _ => unreachable!(),
        }
        let next = cache.prepare(snapshot.as_ref(), sources.clone(), &positions, &questions, context, Vec::new);
        assert!(!Arc::ptr_eq(&previous, &next), "dependency {change} must rebuild");
        let reused = cache.prepare(snapshot.as_ref(), sources.clone(), &positions, &questions, context,
            || panic!("updated inputs must be cached too"));
        assert!(Arc::ptr_eq(&next, &reused));
        previous = next;
    }
}

#[test]
fn generic_tool_json_is_pretty_highlighted_and_capture_is_unchanged() {
    use super::*;
    let raw = r#"{"runners":[{"name":"Laptop","online":true,"count":42}]}"#;
    let expected = pretty_json_text(raw).unwrap();
    for output in [json!(raw), serde_json::from_str(raw).unwrap(),
        json!([{"type":"text","text":raw}])] {
        let part = json!({"name":"factory_list_runners","state":{"status":"completed",
            "input":{"filter":["online"]},"output":output}});
        let original = part.clone();
        let ctx = egui::Context::default();
        let frame = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                transcript_style(ui);
                tool_row(ui, &part);
            });
        });
        let text = frame.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.text() == expected => Some(text),
            _ => None,
        }).expect("pretty JSON output");
        let colors: std::collections::BTreeSet<_> = text.galley.job.sections.iter()
            .map(|section| section.format.color.to_array()).collect();
        assert!(colors.len() >= 3, "JSON syntax colors: {colors:?}");
        assert_eq!(part, original);
        assert_eq!(serde_json::from_str::<Value>(&expected).unwrap(),
            serde_json::from_str::<Value>(raw).unwrap());
    }
}

#[test]
fn generic_tool_json_preserves_non_json_and_specialized_output() {
    use super::*;
    let array = json!([{"name":"Laptop"}, {"name":"Server"}]);
    let part = json!({"state":{"output":array}});
    assert_eq!(serde_json::from_str::<Value>(&tool_output(&part)).unwrap(), array);
    for raw in ["plain output", r#"{"unfinished":"#, r#"{"ok":true} trailing"#, "42"] {
        assert!(pretty_json_text(raw).is_none());
    }
    let raw = r#"{"ok":true}"#;
    for name in ["shell", "bash", "read", "read_file"] {
        let ctx = egui::Context::default();
        let frame = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                tool_row(ui, &json!({"name":name,"state":{"output":raw}}));
            });
        });
        let mut text = Vec::new();
        for shape in &frame.shapes { crate::tests::shape_text(&shape.shape, &mut text); }
        assert!(text.iter().any(|text| text == raw), "{name}: {text:?}");
    }
}

#[test]
fn file_preview_initial_read_uses_history_skeleton_and_completion_removes_it() {
    let mut app = crate::tests::fixture();
    let ctx = app.backend.context().clone();
    let result = super::FilePreviewResult::default();
    ctx.data_mut(|data| data.insert_temp(egui::Id::new("opencode-file-preview"),
        super::FilePreviewDialog {
            target: "src/main.rs".into(), command: CommandId::new(), request: factory_core::RequestId::new(),
            generation: app.backend.generation, result: result.clone(),
        }));
    let mut draw = || ctx.run(egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1000.0, 720.0))),
        ..Default::default()
    }, |ctx| super::show_file_preview(ctx, &mut app));
    let bars = |output: &egui::FullOutput| output.shapes.iter().filter(|shape| matches!(
        &shape.shape, egui::Shape::Rect(rect) if rect.rect.height() == 10.0)).count();
    draw();
    assert!(bars(&draw()) > 4);
    *result.lock().unwrap() = Some(Ok(factory_protocol::file_preview::Preview::Text {
        content: "fn main() {}".into(),
    }));
    assert_eq!(bars(&draw()), 0);
}

#[test]
fn action_lifecycle_keeps_previous_offers_and_archived_receipts() {
    use super::*;
    use factory_protocol::directs::{Direct, DirectState};
    let mut app = crate::tests::fixture();
    let command = app.snapshot.as_ref().unwrap().commands[0].id;
    let direct = Direct {
        deferred_release_command_id: None,
        follow_ups: Default::default(), checkout_sync: None, queue_wait: None, decision_pending: false, reference: None, release_agent: false,
        id: CommandId::new(), project_id: app.settings.project.unwrap(), state: DirectState::Open,
        created_unix_ms: 1, stream_id: None, selection: None,
        root_command_id: Some(command), current_command_id: Some(command), preparation_failed: false,
    };
    let current = &mut Arc::make_mut(app.snapshot.as_mut().unwrap()).commands[0];
    current.state = CommandState::Accepted;
    current.agent_progress = Some(AgentProgress {
        session_id: current.session_id(), message_id: agent_message_id(command),
        phase: AgentPhase::Finalizing, summary: "Snapshot wird gespeichert".into(),
    });
    Arc::make_mut(app.snapshot.as_mut().unwrap()).questions.clear();
    Arc::make_mut(app.snapshot.as_mut().unwrap()).directs.push(direct.clone());
    assert!(crate::directs::status(app.snapshot.as_ref().unwrap(), &direct, true, false, false).working);
    app.open_direct(&direct);
    let entry = Arc::new(ArchivedMessage { sequence: 1, sample_revision: 1, captured_unix_ms: 1,
        message: serde_json::json!({"id":"answer","type":"assistant","finish":"stop",
            "model":{"name":"test-model"},"time":{"created":1000,"completed":2000},
            "text":"Briefing bleibt sichtbar.\n\n[Folge-Intent erstellen](yoloforge://direct/follow-up)"}) });
    let index = app.active_tab - 1;
    app.tabs[index].archives.insert(command, vec![entry.clone()]);
    let ctx = app.backend.context().clone();
    let draw = |app: &mut App| ctx.run(egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            message_content(ui, app, command, &entry, false, None, true, false);
        });
    });
    let texts = |output: &egui::FullOutput| output.shapes.iter().filter_map(|s| match &s.shape {
        egui::Shape::Text(t) => Some(t.galley.text().to_owned()), _ => None,
    }).collect::<Vec<_>>().join("\n");
    let output = draw(&mut app);
    assert!(texts(&output).contains(crate::tr!("Folge-Intent erstellen …")));
    let text_rect = |needle: &str| output.shapes.iter().find_map(|s| match &s.shape {
        egui::Shape::Text(t) if t.galley.text().contains(needle) =>
            Some(egui::Rect::from_min_size(t.pos, t.galley.size())),
        _ => None,
    }).unwrap();
    let footer = text_rect("test-model");
    let link = text_rect(crate::tr!("Folge-Intent erstellen …"));
    assert!((link.top() - footer.bottom() - footer.height()).abs() < 1.0,
        "exactly one monospace blank line before the action: {footer:?} {link:?}");
    app.tabs[index].archives.get_mut(&command).unwrap().push(Arc::new(ArchivedMessage {
        sequence: 2, sample_revision: 1, captured_unix_ms: 2,
        message: serde_json::json!({"id":"next","type":"user","text":"Weiter"}),
    }));
    let output = draw(&mut app);
    assert!(texts(&output).contains("Briefing bleibt sichtbar."));
    assert!(texts(&output).contains(crate::tr!("Folge-Intent erstellen …")));
    let ticket = factory_core::TicketId::new();
    let key = (app.server.clone(), direct.id, "answer".to_owned());
    crate::directs::confirmed_follow_up(&mut app, &key, &serde_json::json!({"id":ticket,"title":"Fix A"}));
    let restored: Direct = serde_json::from_value(serde_json::to_value(
        &app.snapshot.as_ref().unwrap().directs[0]).unwrap()).unwrap();
    assert_eq!(restored.follow_ups["answer"].ticket_id, ticket);
    assert!(!restored.follow_ups.contains_key("next"));
    Arc::make_mut(app.snapshot.as_mut().unwrap()).directs[0] = restored;
    for state in [DirectState::Open, DirectState::Archived] {
        Arc::make_mut(app.snapshot.as_mut().unwrap()).directs[0].state = state;
        let output = texts(&draw(&mut app));
        assert!(output.contains(egui_phosphor::regular::CHECK));
        assert!(output.contains(crate::tr!("Folge-Intent erstellt ·")));
        assert!(output.contains("Fix A"));
        assert!(!output.contains(crate::tr!("Folge-Intent erstellen …")));
    }
    Arc::make_mut(app.snapshot.as_mut().unwrap()).directs[0].follow_ups.clear();
    app.tabs[index].archives.get_mut(&command).unwrap().pop();
    Arc::make_mut(app.snapshot.as_mut().unwrap()).directs[0].state = DirectState::Archived;
    let output = draw(&mut app);
    assert!(texts(&output).contains("Briefing bleibt sichtbar."));
    assert!(!texts(&output).contains("Folge-Intent"));
    let mut loaded = app.snapshot.as_ref().unwrap().tickets[0].clone();
    loaded.id = ticket;
    loaded.project_id = direct.project_id;
    loaded.draft = false;
    loaded.execution_command = None;
    app.opening_archived_intent = Some((42, ticket, direct.project_id, crate::app::IntentOrigin::Chat(direct.id)));
    app.backend.emit_for_test(crate::backend::Event::OpenArchivedIntent(42, Ok(loaded)));
    app.receive();
    assert_eq!(app.tabs[app.active_tab - 1].intent, Some(ticket));
}

#[test]
fn latest_action_message_excludes_previous_turns_and_partial_replies() {
    use super::*;
    let answer = serde_json::json!({"id":"answer","type":"assistant","finish":"stop",
        "text":"Weiter.\n\n[Folge-Intent erstellen](yoloforge://direct/follow-up)"});
    let user = serde_json::json!({"type":"user","text":"Weiter"});
    let idle = serde_json::json!({"type":"idle"});
    let partial = serde_json::json!({"type":"assistant","text":"Arbeite"});
    assert_eq!(latest_action_message([&answer, &idle].into_iter()), Some(&answer));
    assert!(latest_action_message([&answer, &user, &idle].into_iter()).is_none());
    assert!(latest_action_message([&answer, &partial].into_iter()).is_none());
    assert_eq!(latest_action_message([&user, &answer, &idle].into_iter()), Some(&answer));
}

#[test]
fn internal_action_links_never_open_a_browser() {
    use super::*;
    let ctx = egui::Context::default();
    let mut cache = CommonMarkCache::default();
    let mut targets = Vec::new();
    let mut draw = |events| ctx.run(egui::RawInput {
        events, screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(820.0,720.0))), ..Default::default()
    }, |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            render_markdown_links(ui, &mut cache, "[Veraltet](yoloforge://direct/follow-up)", false,
                &mut |target, _| targets.push(target.to_owned()));
        });
    });
    let frame = draw(vec![]);
    let pos = frame.shapes.iter().find_map(|s| match &s.shape {
        egui::Shape::Text(t) if t.galley.text() == "Veraltet" => Some(t.pos + t.galley.size() * 0.5),
        _ => None,
    }).expect("rendered internal link");
    let click = |pressed| egui::Event::PointerButton {
        pos, pressed, button: egui::PointerButton::Primary, modifiers: egui::Modifiers::NONE,
    };
    draw(vec![egui::Event::PointerMoved(pos), click(true)]);
    let clicked = draw(vec![click(false)]);
    assert!(targets.is_empty());
    assert!(!clicked.platform_output.commands.iter().any(|c| matches!(c, egui::OutputCommand::OpenUrl(_))));
}

#[test]
fn worktree_file_link_calls_preview_instead_of_opening_a_browser() {
    use super::*;
    let ctx = egui::Context::default();
    let mut cache = CommonMarkCache::default();
    let mut targets = Vec::new();
    let target = format!("docs/{}/direct-start-latency.md#L4", "nested/".repeat(60));
    let source = format!("[Latenzbericht]({target}) und [Website](https://example.com)");
    let mut draw = |events| ctx.run(egui::RawInput {
        events, screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(820.0,720.0))), ..Default::default()
    }, |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            transcript_style(ui);
            render_markdown_links(ui, &mut cache, &source, false,
                &mut |target, _| targets.push(target.to_owned()));
        });
    });
    let frame = draw(vec![]);
    let pos = frame.shapes.iter().find_map(|s| match &s.shape {
        egui::Shape::Text(t) if t.galley.text() == "Latenzbericht" => Some(t.pos + t.galley.size() * 0.5),
        _ => None,
    }).expect("rendered project link");
    let click = |pressed| egui::Event::PointerButton {
        pos, pressed, button: egui::PointerButton::Primary, modifiers: egui::Modifiers::NONE,
    };
    draw(vec![egui::Event::PointerMoved(pos), click(true)]);
    let clicked = draw(vec![click(false)]);
    assert_eq!(targets, [target]);
    assert!(!clicked.platform_output.commands.iter().any(|c| matches!(c, egui::OutputCommand::OpenUrl(_))));
}

#[test]
fn tool_preview_shares_twenty_lines_across_input_and_output_without_splitting_utf8() {
    use super::*;
    let output = (1..=20).map(|n| format!("output {n}")).collect::<Vec<_>>().join("\n");
    let mut budget = ToolPreview::new(true);
    assert_eq!(budget.take("$ tool\nargument"), Some("$ tool\nargument"));
    let shown = budget.take(&output).unwrap();
    assert_eq!(shown.lines().count(), 18);
    assert!(shown.ends_with("output 18"));
    assert!(budget.cut);
    assert_eq!(budget.take("error"), None);

    let mut exact = ToolPreview::new(true);
    assert_eq!(exact.take(&output), Some(output.as_str()));
    assert!(!exact.cut);
    let mut unicode = ToolPreview::new(true);
    let long = format!("{}é", "x".repeat(4095));
    assert_eq!(unicode.take(&long).unwrap().len(), 4095);
    assert!(unicode.cut);
}

#[test]
fn tool_dialog_tracks_the_selected_call_across_live_revisions_and_reordering() {
    use super::*;
    let command = crate::tests::fixture().snapshot.as_ref().unwrap().commands[0].id;
    let entry = |sequence, parts| Arc::new(ArchivedMessage { sequence, sample_revision: sequence,
        captured_unix_ms: sequence, message: serde_json::json!({"id":"m", "type":"assistant", "content":parts}) });
    let original = entry(1, serde_json::json!([
        {"type":"tool","callId":"selected","name":"shell","state":{"status":"running","output":"start"}},
        {"type":"tool","callId":"neighbor","name":"shell","state":{"status":"running","output":"other"}}
    ]));
    let latest = entry(2, serde_json::json!([
        {"type":"tool","callId":"neighbor","name":"shell","state":{"status":"running","output":"other"}},
        {"type":"tool","callId":"selected","name":"shell","state":{"status":"completed","output":"final live output"}}
    ]));
    let tool = archived_tool(&original,0).unwrap();
    let live = ToolSelection::new(command, &original, Some(0), tool, false);
    let archived = ToolSelection::new(command, &original, Some(0), tool, true);
    let rows = [TranscriptRow::Message(command, original), TranscriptRow::Message(command, latest)];
    assert_eq!(tool_output(live.resolve(&rows).unwrap()), "final live output");
    assert_eq!(tool_status(live.resolve(&rows).unwrap()), "completed");
    assert_eq!(tool_output(archived.resolve(&rows).unwrap()), "start");
}

#[test]
fn tool_dialog_fills_the_available_space_with_a_black_output_viewport() {
    use super::*;
    for size in [egui::vec2(520.0, 360.0), egui::vec2(1440.0, 1000.0)] {
        let ctx = egui::Context::default();
        ctx.style_mut(|style| style.animation_time = 0.0);
        let command = CommandId::new();
        let entry = Arc::new(ArchivedMessage {
            sequence: 1, sample_revision: 1, captured_unix_ms: 1,
            message: json!({"id":"m","type":"assistant","content":[{
                "type":"tool","callId":"call","name":"example",
                "state":{"status":"completed","output":"short output"}
            }]}),
        });
        let selection = ToolSelection::new(command, &entry, Some(0), archived_tool(&entry, 0).unwrap(), false);
        let rows = [TranscriptRow::Message(command, entry)];
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, size);
        ctx.data_mut(|data| data.insert_temp(tool_dialog_id(), selection));

        let viewport = (0..4).find_map(|_| {
            let output = ctx.run(egui::RawInput { screen_rect: Some(screen), ..Default::default() },
                |ctx| show_tool_dialog(ctx, &rows, true));
            output.shapes.into_iter().find_map(|shape| match shape.shape {
                egui::Shape::Rect(rect) if rect.fill == Color32::BLACK => Some(rect.rect),
                _ => None,
            })
        }).expect("visible black output viewport");
        let dialog = ctx.memory(|memory| memory.area_rect(tool_dialog_id())).expect("dialog bounds");
        let edge_gap = design::DIALOG_OUTER_GAP;
        assert!(screen.shrink(edge_gap - 2.0).contains_rect(dialog), "{screen:?}: {dialog:?}");
        assert!((dialog.size() - (size - egui::Vec2::splat(2.0 * edge_gap))).abs().max_elem() <= 2.0,
            "{screen:?}: {dialog:?}");
        assert!(dialog.contains_rect(viewport), "{dialog:?}: {viewport:?}");
        assert!(viewport.height() > design::wide_dialog_content_size(size).y - 60.0,
            "{screen:?}: {viewport:?}");
    }
}

#[test]
fn compact_instructions_open_complete_original_content() {
    for (role, title) in [
        ("system", "Instructions updated: core/mcp-guidance"),
        ("skill", "Loaded crates/factory-gui/AGENTS.md"),
        ("synthetic", "Instructions from: /repo/AGENTS.md"),
    ] {
        let ctx = egui::Context::default();
        let command = CommandId::new();
        let original = format!("{title}\n\nOriginal rules\nlast rule");
        let mut message = json!({"id":"instruction","type":role,"text":original});
        if role != "synthetic" { message["name"] = json!(title); }
        let entry = Arc::new(ArchivedMessage { sequence: 1, sample_revision: 1, captured_unix_ms: 1, message });
        let rows = [TranscriptRow::Message(command, entry.clone())];
        let draw = |events, preview| ctx.run(egui::RawInput {
            events, screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(820.0,720.0))),
            ..Default::default()
        }, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                transcript_style(ui);
                if preview {
                    let before = ui.next_widget_position().y;
                    native_activity(ui, &entry.message,
                        Some(ToolSelection::new(command, &entry, None, &entry.message, false)), TOOL_BACKGROUND);
                    assert!(ui.next_widget_position().y - before <= line_height(ui) + 9.0);
                }
            });
            show_tool_dialog(ctx, &rows, true);
        });
        let frame = draw(vec![], true);
        let call = frame.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.text() == title => Some(text),
            _ => None,
        }).expect("one instruction row");
        assert_eq!(call.galley.rows.len(), 1);
        assert!(!frame.shapes.iter().any(|shape| matches!(&shape.shape,
            egui::Shape::Text(text) if text.galley.text().contains("last rule"))));
        let pos = call.pos + call.galley.size() * 0.5;
        let click = |pressed| egui::Event::PointerButton {
            pos, pressed, button: egui::PointerButton::Primary, modifiers: egui::Modifiers::NONE,
        };
        draw(vec![egui::Event::PointerMoved(pos), click(true)], true);
        draw(vec![click(false)], true);
        let frame = draw(vec![], false);
        let mut text = Vec::new();
        for shape in &frame.shapes { crate::tests::shape_text(&shape.shape, &mut text); }
        assert!(text.join("\n").contains("last rule"));
        let selection = ctx.data(|data| data.get_temp::<ToolSelection>(tool_dialog_id())).unwrap();
        assert_eq!(selection.resolve(&rows).unwrap()["text"], original);
    }
}

#[test]
fn compact_patch_tool_rows_show_file_paths_without_patch_bodies() {
    let ctx = egui::Context::default();
    let patch = "*** Begin Patch\r\n*** Update File: src/Grüße.rs\r\n@@\r\n-old\r\n+secret body\r\n*** Move to: src/neu.rs\r\n*** Add File: notes.txt\r\n+secret body\r\n*** Delete File: obsolete.txt\r\n*** End Patch";
    for name in ["patch", "apply_patch"] {
        for status in ["pending", "streaming", "running", "completed", "error"] {
            for input in [json!({"patchText":patch, "description":"not the file"}), json!(patch)] {
                let part = json!({"name":name,"state":{"status":status,"input":input}});
                let entry = ArchivedMessage {
                    sequence: 1, sample_revision: 1, captured_unix_ms: 1,
                    message: json!({"id":"m","type":"assistant","content":[part.clone()]}),
                };
                let frame = ctx.run(egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1600.0,300.0))),
                    ..Default::default()
                }, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        transcript_style(ui);
                        archived_tool_row(ui, &part, CommandId::new(), &entry, Some(0), false);
                    });
                });
                let mut text = Vec::new();
                for shape in &frame.shapes { crate::tests::shape_text(&shape.shape, &mut text); }
                let text = text.join("\n");
                assert!(text.contains(&format!("{name} src/Grüße.rs, src/neu.rs, notes.txt, obsolete.txt")), "{text}");
                assert!(!text.contains("secret body"));
                assert!(!text.contains("not the file"));
            }
        }
    }
}

#[test]
fn compact_tool_row_opens_running_call_and_dialog_tracks_live_output() {
    let ctx = egui::Context::default();
    let command = CommandId::new();
    let row = |sequence, status, tail| TranscriptRow::Message(command, Arc::new(ArchivedMessage {
        sequence, sample_revision: sequence, captured_unix_ms: sequence,
        message: json!({"id":"m","type":"assistant","content":[{"type":"tool","callId":"call","name":"example",
            "state":{"status":status,"input":{"path":"file","flag":true},
                "output":format!("{}\n{tail}",(1..=25).map(|i|format!("line {i}")).collect::<Vec<_>>().join("\n"))}}]}),
    }));
    let draw = |row: &TranscriptRow, events, show_preview| ctx.run(egui::RawInput {
        events, screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(820.0,720.0))), ..Default::default()
    }, |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            if show_preview {
                let TranscriptRow::Message(_, entry) = row else { unreachable!() };
                transcript_style(ui);
                archived_tool_row(ui, archived_tool(entry,0).unwrap(), command, entry, Some(0), false);
            }
        });
        show_tool_dialog(ctx, std::slice::from_ref(row), true);
    });
    let painted = |output: &egui::FullOutput| {
        let mut text = Vec::new();
        for shape in &output.shapes { crate::tests::shape_text(&shape.shape, &mut text); }
        text.join("\n")
    };
    let initial = row(1, "running", "old tail");
    let frame = draw(&initial, vec![], true);
    assert!(painted(&frame).contains("example file"));
    assert!(!painted(&frame).contains("line 18"));
    assert!(!painted(&frame).contains("line 19"));
    assert!(!painted(&frame).contains("old tail"));
    let link = frame.shapes.iter().find_map(|s| match &s.shape {
        egui::Shape::Text(t) if t.galley.text() == "example file" =>
            Some(t.pos + t.galley.size() * 0.5),
        _ => None,
    }).expect("clickable call row");
    let click = |pressed| egui::Event::PointerButton {
        pos: link, pressed, button: egui::PointerButton::Primary, modifiers: egui::Modifiers::NONE,
    };
    draw(&initial, vec![egui::Event::PointerMoved(link), click(true)], true);
    draw(&initial, vec![click(false)], true);
    assert!(painted(&draw(&initial, vec![], false)).contains("old tail"));
    let updated = row(2, "completed", "final tail");
    let text = painted(&draw(&updated, vec![], false));
    assert!(text.contains("final tail"));
    assert!(!text.contains("old tail"));
}
