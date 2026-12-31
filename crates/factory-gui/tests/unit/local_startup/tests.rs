use super::*;

#[test]
fn progress_only_checks_completed_milestones_and_keeps_failures_visible() {
    let mut progress = Progress::default();
    assert_eq!(progress.status(Step::Environment), Status::Active);
    assert_eq!(progress.status(Step::Server), Status::Pending);
    progress.advance(Step::Access);
    assert_eq!(progress.status(Step::Server), Status::Done);
    progress.fail("HTTP 401".into());
    assert_eq!(progress.status(Step::Access), Status::Failed);
    assert_eq!(progress.status(Step::Runner), Status::Pending);
    let mut progress = Progress::default();
    progress.advance(Step::Connection);
    progress.runner_warning = Some("Runner start failed".into());
    assert_eq!(progress.status(Step::Connection), Status::Active);
    assert_eq!(progress.status(Step::Runner), Status::Warning);
    progress.connected();
    assert_eq!(progress.status(Step::Connection), Status::Done);
    assert_eq!(progress.status(Step::Runner), Status::Warning);
}

#[test]
fn automatic_close_requires_a_connected_factory_without_errors_or_runner_warnings() {
    let mut progress = Progress::default();
    assert!(progress.auto_close_at().is_none());
    progress.advance(Step::Connection);
    assert!(progress.auto_close_at().is_none());
    progress.connected();
    assert!(progress.auto_close_at().unwrap() > progress.connected_at.unwrap());
    progress.runner_warning = Some("Runner failed to start".into());
    assert!(progress.auto_close_at().is_none());
    progress.runner_warning = None;
    progress.fail("HTTP 401".into());
    assert!(progress.auto_close_at().is_none());
}

#[test]
fn successful_start_never_renders_the_open_button_while_waiting_to_close() {
    let ctx = egui::Context::default();
    let mut progress = Progress::default();
    progress.connected();
    let mut result = None;
    let _ = ctx.run(egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            result = Some(progress.show_actions(ui));
        });
    });
    assert_eq!(result, Some((false, false)));
    assert!(ctx
        .data_mut(|data| data.get_temp::<egui::Rect>(egui::Id::new("test-local-startup-open")))
        .is_none());
    progress.connected_at = Some(Instant::now() - std::time::Duration::from_secs(1));
    let _ = ctx.run(egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            result = Some(progress.show_actions(ui));
        });
    });
    assert_eq!(result, Some((false, true)));
}
