use super::*;
use serde_json::json;

#[test]
fn shell_lifetime_ignores_factory_completion_and_later_user_turns() {
    let app = crate::tests::fixture();
    let mut snapshot = app.snapshot.as_deref().unwrap().clone();
    let command = snapshot.commands[0].id;
    for state in [
        CommandState::Accepted,
        CommandState::Succeeded,
        CommandState::Failed,
    ] {
        snapshot.commands[0].state = state;
        for background in [false, true] {
            for terminal in [false, true] {
                let mut tool = json!({"type":"tool","name":"shell","state":{
                    "status":if terminal || background {"completed"} else {"running"},
                    "input":{"command":"long command"}}});
                if background {
                    tool["state"]["output"] =
                        json!("Command moved to the background (shell ID: sh_long).");
                }
                let mut messages = vec![
                    json!({"id":"launch","type":"assistant","parts":[tool]}),
                    json!({"id":"idle","type":"idle","outcome":"succeeded"}),
                    json!({"id":"next","type":"user","text":"Continue"}),
                ];
                if background && terminal {
                    messages.push(json!({"id":"result","type":"synthetic","text":
                        "<background-result kind=\"shell\" id=\"sh_long\" state=\"completed\" command=\"long command\">\nFinished\n</background-result>"}));
                }
                let original = messages.clone();
                let rows = messages
                    .into_iter()
                    .enumerate()
                    .map(|(n, message)| {
                        TranscriptRow::Message(
                            command,
                            Arc::new(ArchivedMessage {
                                sequence: n as u64 + 1,
                                sample_revision: 1,
                                captured_unix_ms: 1,
                                message,
                            }),
                        )
                    })
                    .collect::<Vec<_>>();
                let display = display_rows_with_execution(&rows, false, Some(&snapshot));
                let DisplayRow::Activity(items) = &display[0] else {
                    panic!("shell");
                };
                assert_eq!(
                    items[0].running(),
                    !terminal,
                    "{state:?} background={background}"
                );
                let ctx = egui::Context::default();
                let frame = ctx.run(egui::RawInput::default(), |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        activity_group(ui, items);
                    });
                });
                assert_eq!(
                    frame.shapes.iter().any(|shape| matches!(&shape.shape,
                    egui::Shape::Rect(rect) if design::WORK_INDICATOR_COLORS.contains(&rect.fill))),
                    !terminal
                );
                for (row, original) in rows.iter().zip(&original) {
                    let TranscriptRow::Message(_, entry) = row else {
                        unreachable!()
                    };
                    assert_eq!(&entry.message, original);
                }
            }
        }
    }
}

#[test]
fn neutral_factory_action_has_petrol_text_and_no_panel() {
    let ctx = egui::Context::default();
    let output = ctx.run(egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            factory_action(ui, "Factory action", Some("detail"));
        });
    });
    let mut texts = Vec::new();
    fn inspect(shape: &egui::Shape, texts: &mut Vec<(String, Vec<Color32>)>) {
        match shape {
            egui::Shape::Text(text) => texts.push((
                text.galley.text().to_owned(),
                text.galley
                    .job
                    .sections
                    .iter()
                    .map(|section| section.format.color)
                    .collect(),
            )),
            egui::Shape::Vec(shapes) => {
                for shape in shapes {
                    inspect(shape, texts);
                }
            }
            egui::Shape::Rect(rect) => assert_ne!(rect.fill, FACTORY_BACKGROUND),
            _ => {}
        }
    }
    for shape in &output.shapes {
        inspect(&shape.shape, &mut texts);
    }
    for label in ["Factory action", "detail", egui_phosphor::regular::FACTORY] {
        let (_, colors) = texts.iter().find(|(text, _)| text == label).unwrap();
        assert!(colors.iter().all(|color| *color == PETROL));
    }
}
