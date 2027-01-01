#[test]
fn each_rework_event_jumps_to_its_own_loaded_review_answer() {
    let (mut app, _, root) = setup();
    let template = app.tabs[0].intent_history.commands[&root].clone();
    let mut reviews = Vec::new();
    for (n, role) in ["reviewer", "implementer", "reviewer", "implementer"]
        .into_iter()
        .enumerate()
    {
        let mut command = template.clone();
        command.id = CommandId::new();
        command.created_unix_ms += n as u64 + 1;
        command.state = CommandState::Succeeded;
        command.agent_spec.as_mut().unwrap().role = role.into();
        let sequence = 10 + n as u64 * 10;
        let entries = if role == "reviewer" {
            let decision = json!({
                "action":"rework", "problem":format!("Finding of review {n}"),
                "evidence":format!("Evidence of review {n}"), "followup":format!("Apply change {n}"),
            });
            let mut answer = message(
                &format!("review-answer-{n}"),
                sequence,
                &decision.to_string(),
            );
            Arc::make_mut(&mut answer).message["finish"] = json!("stop");
            let Row::Event(mut fact) = event(sequence, u64::MAX - 100 + sequence, command.id)
            else {
                unreachable!()
            };
            fact.message = format!("Rework receipt {n}");
            fact.review_rework = true;
            reviews.push((fact.message.clone(), n, decision.to_string()));
            app.tabs[0]
                .intent_history
                .events
                .insert(fact.sequence, fact);
            vec![answer]
        } else {
            vec![message(
                &format!("implementation-{n}"),
                sequence,
                &"Implementation output\n\n".repeat(90),
            )]
        };
        let tab = &mut app.tabs[0];
        tab.intent_history
            .commands
            .insert(command.id, command.clone());
        tab.initialized.insert(command.id);
        tab.archives.insert(command.id, entries);
        app.fixture_snapshot_mut().commands.push(command);
    }

    fn text_center(shape: &egui::Shape, clip: egui::Rect, label: &str) -> Option<egui::Pos2> {
        match shape {
            egui::Shape::Vec(children) => children
                .iter()
                .find_map(|child| text_center(child, clip, label)),
            egui::Shape::Text(text) if text.galley.text() == label => {
                let center = text.visual_bounding_rect().center();
                clip.contains(center).then_some(center)
            }
            _ => None,
        }
    }

    let size = egui::vec2(1360., 900.);
    for _ in 0..4 {
        draw(&mut app, vec![]);
    }
    let request = app.next_request;
    for (label, run, original) in reviews {
        app.tabs[0].scroll_to_end = true;
        for _ in 0..4 {
            draw(&mut app, vec![]);
        }
        let frame = crate::tests::shell_frame(&mut app, size, vec![]);
        let point = frame
            .shapes
            .iter()
            .find_map(|shape| text_center(&shape.shape, shape.clip_rect, &label))
            .unwrap_or_else(|| panic!("{label}: {:?}", crate::tests::frame_text(&frame)));
        draw(&mut app, crate::tests::click_events(point));
        let mut visible = vec![];
        for _ in 0..4 {
            visible = draw(&mut app, vec![]);
        }
        assert!(
            visible
                .iter()
                .any(|text| text.contains(&format!("Finding of review {run}"))),
            "{visible:?}"
        );
        assert!(
            visible
                .iter()
                .any(|text| text.contains(&format!("Apply change {run}"))),
            "{visible:?}"
        );
        assert!(
            visible
                .iter()
                .all(|text| !text.contains(&format!("Finding of review {}", 2 - run))),
            "{visible:?}"
        );
        assert!(!visible.iter().any(|text| text == &original));
        let frame = crate::tests::shell_frame(&mut app, size, vec![]);
        let disclosure = frame
            .shapes
            .iter()
            .find_map(|shape| {
                text_center(
                    &shape.shape,
                    shape.clip_rect,
                    crate::tr!("Unveränderte Reviewer-Antwort"),
                )
            })
            .expect("the linked answer offers its original text");
        draw(&mut app, crate::tests::click_events(disclosure));
        assert!(draw(&mut app, vec![]).iter().any(|text| text == &original));
        assert_eq!(app.next_request, request);
        assert!(app.tabs[0].loading.is_empty());
        assert!(!app.tabs[0].follow);
    }
}
