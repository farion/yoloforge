#[test]
fn file_preview_loading_or_failed_thumbnail_still_opens_the_original_save_dialog() {
    for preview in [None, Some(Err("decode failed".to_string()))] {
        let mut app = crate::tests::fixture();
        let ctx = app.backend.context().clone();
        let image = PromptImage {
            name: "original.png".into(),
            mime: "image/png".into(),
            data: "AA==".into(),
        };
        app.previews.insert("fallback".into(), preview);
        let draw = |app: &mut App, events| {
            ctx.run(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        app.image_thumbnail(
                            ui,
                            "fallback".into(),
                            &image,
                            egui::vec2(240.0, 180.0),
                        );
                    });
                },
            )
        };
        let _ = draw(&mut app, vec![]);
        let _ = draw(&mut app, vec![]);
        let bounds = ctx
            .data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-image-surface", "fallback"))))
            .unwrap();
        let _ = draw(&mut app, crate::tests::click_events(bounds.center()));
        assert!(
            app.image_preview.is_some(),
            "Original save must remain accessible without an inline link"
        );
    }
}

#[test]
fn file_preview_image_attachment_has_no_download_link_below_the_thumbnail() {
    let mut app = crate::tests::fixture();
    let command = CommandId::new();
    let entry = Arc::new(ArchivedMessage {
        sequence: 1,
        sample_revision: 1,
        captured_unix_ms: 0,
        message: json!({"id":"image","type":"assistant","content":[
            {"mime":"image/png","name":"image.png","data":"AA=="}]}),
    });
    let ctx = app.backend.context().clone();
    let prepared = prepared_archive_attachments(&ctx, &entry);
    assert_eq!(prepared.files.len(), 1);
    let texture = ctx.load_texture(
        "attachment",
        egui::ColorImage::filled([40, 30], Color32::BLUE),
        Default::default(),
    );
    app.previews
        .insert(format!("archive/{command}/1/0"), Some(Ok(texture)));
    let draw = |app: &mut App, events| {
        ctx.run(
            egui::RawInput {
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default()
                    .show(ctx, |ui| attachments(ui, app, command, &entry, false, 0));
            },
        )
    };
    let _ = draw(&mut app, vec![]);
    let output = draw(&mut app, vec![]);
    let text = crate::tests::frame_text(&output);
    assert!(
        !text
            .iter()
            .any(|text| text.contains("speichern") || text.contains("save")),
        "{text:?}"
    );
    let image = ctx
        .data(|d| {
            d.get_temp::<egui::Rect>(egui::Id::new((
                "test-image-surface",
                format!("archive/{command}/1/0"),
            )))
        })
        .unwrap();
    let _ = draw(&mut app, crate::tests::click_events(image.center()));
    assert!(
        app.image_preview.is_some(),
        "The image itself must open the dialog with the save action"
    );
}

#[test]
fn file_preview_workspace_image_uses_the_shared_original_detail_viewer() {
    let mut app = crate::tests::fixture();
    app.new_task();
    let ctx = app.backend.context().clone();
    let result = super::FilePreviewResult::default();
    *result.lock().unwrap() = Some(Ok(factory_protocol::file_preview::Preview::Image {
        name: "original.png".into(),
        mime: "image/png".into(),
        data: "AA==".into(),
    }));
    let id = egui::Id::new("opencode-file-preview");
    ctx.data_mut(|data| {
        data.insert_temp(
            id,
            super::FilePreviewDialog {
                target: "assets/original.png".into(),
                command: CommandId::new(),
                request: RequestId::new(),
                generation: app.backend.generation,
                result,
            },
        )
    });
    let _ = ctx.run(egui::RawInput::default(), |ctx| {
        super::show_file_preview(ctx, &mut app)
    });
    assert!(app.image_preview.is_some());
    assert!(ctx
        .data(|data| data.get_temp::<super::FilePreviewDialog>(id))
        .is_none());
    assert!(
        app.dialog.is_some(),
        "The underlying draft is not replaced by image navigation"
    );
    app.image_preview = None;
    super::open_file_preview(&ctx, &mut app, CommandId::new(), "assets/huge.PNG".into());
    assert!(
        app.image_preview.is_some(),
        "Known images must open without decoding a server thumbnail first"
    );
    assert!(ctx
        .data(|data| data.get_temp::<super::FilePreviewDialog>(id))
        .is_none());
}

#[test]
fn file_preview_unsupported_file_dialog_stays_compact_and_offers_save_without_preview_error() {
    use factory_protocol::file_preview::Preview;
    for viewport in [egui::vec2(640.0, 480.0), egui::vec2(1400.0, 1000.0)] {
        let mut app = crate::tests::fixture();
        let ctx = app.backend.context().clone();
        let result = super::FilePreviewResult::default();
        *result.lock().unwrap() = Some(Ok(Preview::File {
            name: "archive.zip".into(),
            bytes: 8_000_000,
        }));
        ctx.data_mut(|data| {
            data.insert_temp(
                egui::Id::new("opencode-file-preview"),
                super::FilePreviewDialog {
                    target: "assets/archive.zip".into(),
                    command: CommandId::new(),
                    request: RequestId::new(),
                    generation: app.backend.generation,
                    result,
                },
            )
        });
        let mut visible_frames = 0;
        for _ in 0..3 {
            let output = ctx.run(crate::tests::frame_input(viewport, vec![]), |ctx| {
                super::show_file_preview(ctx, &mut app)
            });
            let text = crate::tests::frame_text(&output);
            if text.is_empty() {
                continue;
            } // egui's initial invisible sizing pass
            visible_frames += 1;
            assert!(
                text.iter().any(|text| text == crate::tr!("Speichern …")),
                "{text:?}"
            );
            assert!(!text
                .iter()
                .any(|text| text.contains("256 KiB") || text.contains("UTF-8")));
            let bounds = ctx
                .data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-file-preview-bounds")))
                .unwrap();
            assert!(
                bounds.height() < 260.0 && bounds.width() <= 490.0,
                "{bounds:?}"
            );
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
    ctx.data_mut(|data| {
        data.insert_temp(
            egui::Id::new("opencode-file-preview"),
            super::FilePreviewDialog {
                target: "large.txt".into(),
                command: CommandId::new(),
                request: RequestId::new(),
                generation: app.backend.generation,
                result,
            },
        )
    });
    for _ in 0..3 {
        let _ = ctx.run(
            crate::tests::frame_input(egui::vec2(640.0, 480.0), vec![]),
            |ctx| super::show_file_preview(ctx, &mut app),
        );
        let save = ctx
            .data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-file-preview-save")))
            .unwrap();
        let bounds = ctx
            .data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-file-preview-bounds")))
            .unwrap();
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
    let [DisplayRow::Activity(items)] = display.as_slice() else {
        panic!("one activity group");
    };
    let ctx = egui::Context::default();
    ctx.data_mut(|data| {
        for item in items {
            data.insert_temp(item.expansion_key(), true);
        }
    });
    let mut elapsed = std::time::Duration::ZERO;
    for frame in 0..10 {
        let started = std::time::Instant::now();
        let _ = ctx.run(
            crate::tests::frame_input(egui::vec2(1_000.0, 700.0), vec![]),
            |ctx| {
                ctx.data_mut(|data| {
                    data.insert_temp(egui::Id::new("test-compact-layout-count"), 0usize)
                });
                egui::CentralPanel::default().show(ctx, |ui| {
                    transcript_style(ui);
                    let row_height = line_height(ui) + 8.0;
                    let scroll = egui::ScrollArea::vertical().show(ui, |ui| {
                        activity_group(ui, items);
                    });
                    assert!(
                        scroll.content_size.y >= 256.0 * row_height,
                        "offscreen rows must retain their complete scroll extent"
                    );
                });
                let count = ctx.data(|data| {
                    data.get_temp::<usize>(egui::Id::new("test-compact-layout-count"))
                        .unwrap_or_default()
                });
                assert!(
                    count > 0 && count < 64,
                    "only viewport rows need text layout, got {count}"
                );
            },
        );
        if frame >= 2 {
            elapsed += started.elapsed();
        }
    }
    eprintln!(
        "expanded tool group render: {:.3} ms/frame",
        elapsed.as_secs_f64() * 1_000.0 / 8.0
    );
    for offset in [2_000.0, 4_000.0] {
        let _ = ctx.run(
            crate::tests::frame_input(egui::vec2(1_000.0, 700.0), vec![]),
            |ctx| {
                ctx.data_mut(|data| {
                    data.insert_temp(egui::Id::new("test-compact-layout-count"), 0usize)
                });
                egui::CentralPanel::default().show(ctx, |ui| {
                    transcript_style(ui);
                    let scroll = egui::ScrollArea::vertical()
                        .animated(false)
                        .vertical_scroll_offset(offset)
                        .show(ui, |ui| {
                            activity_group(ui, items);
                        });
                    assert!((scroll.state.offset.y - offset).abs() < 1.0);
                });
                let count = ctx.data(|data| {
                    data.get_temp::<usize>(egui::Id::new("test-compact-layout-count"))
                        .unwrap_or_default()
                });
                assert!(
                    count > 0 && count < 64,
                    "scrolled tool rows must remain virtualized: {count}"
                );
                assert!(
                    ctx.data(|data| data.get_temp::<egui::Rect>(
                        items.last().unwrap().expansion_key().with("rect")
                    ))
                    .is_some(),
                    "skipped rows still need positions for history anchoring"
                );
            },
        );
    }
}

#[test]
fn shell_history_projection_with_large_content_arrays() {
    let command = CommandId::new();
    let output = "ordinary completed command output\n".repeat(4_000);
    let rows: Vec<_> = (0..16)
        .map(|sequence| {
            TranscriptRow::Message(
                command,
                Arc::new(ArchivedMessage {
                    sequence,
                    sample_revision: 1,
                    captured_unix_ms: 0,
                    message: json!({"id":format!("shell-{sequence}"),"type":"assistant",
            "content":[{"type":"tool","name":"shell","state":{"status":"completed",
                "input":{"command":"test"},"content":[{"type":"text","text":output}]}}]}),
                }),
            )
        })
        .collect();
    let started = std::time::Instant::now();
    for _ in 0..8 {
        let display = display_rows(&rows, false);
        assert!(
            matches!(display.as_slice(), [DisplayRow::Activity(items)] if items.len() == rows.len())
        );
    }
    eprintln!(
        "large shell history projection: {:.3} ms/frame",
        started.elapsed().as_secs_f64() * 1_000.0 / 8.0
    );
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
        let _ = ctx.run(
            crate::tests::frame_input(egui::vec2(1_000.0, 700.0), vec![]),
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    transcript_style(ui);
                    egui::ScrollArea::vertical()
                        .show(ui, |ui| render_markdown(ui, &mut cache, &text, true));
                });
            },
        );
        if frame >= 2 {
            elapsed += started.elapsed();
        }
    }
    eprintln!(
        "rich markdown render: {:.3} ms/frame",
        elapsed.as_secs_f64() * 1_000.0 / 8.0
    );
}

#[test]
fn inline_attachment_preparation_is_reused_and_evicted_with_visible_rows() {
    use base64::Engine as _;
    let ctx = egui::Context::default();
    let mut entry = Arc::new(ArchivedMessage {
        sequence: 1,
        sample_revision: 1,
        captured_unix_ms: 0,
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
            if let Some(previous) = &previous {
                assert!(Arc::ptr_eq(previous, &prepared));
            }
            previous = Some(prepared);
        });
    }
    // Even a replacement with unchanged sequence/revision must not reuse
    // stale attachment data. COW creates a distinct immutable source.
    Arc::make_mut(&mut entry).message["content"][0]["data"] = json!("invalid");
    let _ = ctx.run(egui::RawInput::default(), |ctx| {
        let prepared = prepared_archive_attachments(ctx, &entry);
        assert!(!Arc::ptr_eq(previous.as_ref().unwrap(), &prepared));
        assert_eq!(
            prepared.files[0].status,
            "invalid_inline_data_or_over_limit"
        );
        assert!(prepared.images[0].is_none());
        previous = Some(prepared);
    });
    let retired = Arc::downgrade(previous.as_ref().unwrap());
    drop(previous);
    for _ in 0..3 {
        let _ = ctx.run(egui::RawInput::default(), |_| {});
    }
    assert!(
        retired.upgrade().is_none(),
        "offscreen attachment buffers must be released"
    );
}

#[test]
fn inline_image_history_projection_preserves_attachments_without_payload_work() {
    use base64::Engine as _;
    let command = CommandId::new();
    let data = base64::engine::general_purpose::STANDARD.encode(vec![42; 256 * 1024]);
    let rows: Vec<_> = (0..8)
        .map(|sequence| {
            TranscriptRow::Message(
                command,
                Arc::new(ArchivedMessage {
                    sequence,
                    sample_revision: 1,
                    captured_unix_ms: 0,
                    message: json!({"id":format!("image-{sequence}"),"type":"assistant",
            "content":[{"type":"file","mime":"image/png","name":"image.png",
                "uri":format!("data:image/png;base64,{data}")}]}),
                }),
            )
        })
        .collect();
    let started = std::time::Instant::now();
    for _ in 0..4 {
        let display = display_rows(&rows, false);
        assert_eq!(display.len(), rows.len());
    }
    eprintln!(
        "inline image history projection: {:.3} ms/frame",
        started.elapsed().as_secs_f64() * 1_000.0 / 4.0
    );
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
    let first = cache.prepare(
        None,
        sources.clone(),
        &positions,
        &questions,
        context,
        || {
            sources
                .iter()
                .map(|(command, entry)| TranscriptRow::Message(*command, entry.clone()))
                .collect()
        },
    );
    for _ in 0..120 {
        let next = cache.prepare(
            None,
            sources.clone(),
            &positions,
            &questions,
            context,
            || panic!("unchanged animation frame must not rebuild history"),
        );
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
    let entry = Arc::new(ArchivedMessage {
        sequence: 1,
        sample_revision: 1,
        captured_unix_ms: 0,
        message: json!({"id":"message","type":"user","text":"old"}),
    });
    let mut sources = vec![(command, entry)];
    let mut positions = BTreeMap::new();
    let mut questions = BTreeMap::new();
    let mut cache = TranscriptCache::default();
    let mut previous = cache.prepare(
        snapshot.as_ref(),
        sources.clone(),
        &positions,
        &questions,
        context,
        Vec::new,
    );
    for change in 0..13 {
        match change {
            0 => Arc::make_mut(&mut sources[0].1).message["text"] = json!("streamed update"),
            1 => sources.push((command, Arc::new((*sources[0].1).clone()))),
            2 => {
                sources.remove(0);
            }
            3 => {
                positions.insert("message".into(), 5);
            }
            4 => {
                let question = snapshot.as_ref().unwrap().questions[0].clone();
                questions.insert(question.id, question);
            }
            5 => {
                questions.values_mut().next().unwrap().external.payload["title"] =
                    json!("loaded details")
            }
            6 => context.3 = true,
            7 => context.1 = Some(CommandId::new()),
            8 => context.2 = Some(TicketId::new()),
            9 => snapshot = snapshot.map(|snapshot| Arc::new((*snapshot).clone())),
            10 => Arc::make_mut(snapshot.as_mut().unwrap()).questions.clear(),
            11 => snapshot = None,
            12 => sources[0].0 = CommandId::new(),
            _ => unreachable!(),
        }
        let next = cache.prepare(
            snapshot.as_ref(),
            sources.clone(),
            &positions,
            &questions,
            context,
            Vec::new,
        );
        assert!(
            !Arc::ptr_eq(&previous, &next),
            "dependency {change} must rebuild"
        );
        let reused = cache.prepare(
            snapshot.as_ref(),
            sources.clone(),
            &positions,
            &questions,
            context,
            || panic!("updated inputs must be cached too"),
        );
        assert!(Arc::ptr_eq(&next, &reused));
        previous = next;
    }
}

#[test]
fn generic_tool_json_is_pretty_highlighted_and_capture_is_unchanged() {
    use super::*;
    let raw = r#"{"runners":[{"name":"Laptop","online":true,"count":42}]}"#;
    let expected = pretty_json_text(raw).unwrap();
    for output in [
        json!(raw),
        serde_json::from_str(raw).unwrap(),
        json!([{"type":"text","text":raw}]),
    ] {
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
        let text = frame
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.text() == expected => Some(text),
                _ => None,
            })
            .expect("pretty JSON output");
        let colors: std::collections::BTreeSet<_> = text
            .galley
            .job
            .sections
            .iter()
            .map(|section| section.format.color.to_array())
            .collect();
        assert!(colors.len() >= 3, "JSON syntax colors: {colors:?}");
        assert_eq!(part, original);
        assert_eq!(
            serde_json::from_str::<Value>(&expected).unwrap(),
            serde_json::from_str::<Value>(raw).unwrap()
        );
    }
}

#[test]
fn generic_tool_json_preserves_non_json_and_specialized_output() {
    use super::*;
    let array = json!([{"name":"Laptop"}, {"name":"Server"}]);
    let part = json!({"state":{"output":array}});
    assert_eq!(
        serde_json::from_str::<Value>(&tool_output(&part)).unwrap(),
        array
    );
    for raw in [
        "plain output",
        r#"{"unfinished":"#,
        r#"{"ok":true} trailing"#,
        "42",
    ] {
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
        let text = crate::tests::frame_text(&frame);
        assert!(text.iter().any(|text| text == raw), "{name}: {text:?}");
    }
}

#[test]
fn file_preview_initial_read_uses_history_skeleton_and_completion_removes_it() {
    let mut app = crate::tests::fixture();
    let ctx = app.backend.context().clone();
    let result = super::FilePreviewResult::default();
    ctx.data_mut(|data| {
        data.insert_temp(
            egui::Id::new("opencode-file-preview"),
            super::FilePreviewDialog {
                target: "src/main.rs".into(),
                command: CommandId::new(),
                request: factory_core::RequestId::new(),
                generation: app.backend.generation,
                result: result.clone(),
            },
        )
    });
    let mut draw = || {
        ctx.run(
            crate::tests::frame_input(egui::vec2(1000.0, 720.0), vec![]),
            |ctx| super::show_file_preview(ctx, &mut app),
        )
    };
    let bars = |output: &egui::FullOutput| {
        output
            .shapes
            .iter()
            .filter(|shape| {
                matches!(
        &shape.shape, egui::Shape::Rect(rect) if rect.rect.height() == 10.0)
            })
            .count()
    };
    draw();
    assert!(bars(&draw()) > 4);
    *result.lock().unwrap() = Some(Ok(factory_protocol::file_preview::Preview::Text {
        content: "fn main() {}".into(),
    }));
    assert_eq!(bars(&draw()), 0);
}
