#[test]
fn temporary_connection_wait_is_blue_and_offline_checkout_never_looks_running() {
    let mut row = Row {
        id: RunnerId::new(),
        name: "Runner".into(),
        ip: None,
        status: Status::Current,
        applied: None,
        error: None,
        supported: true,
        pending: false,
        connected: true,
    };
    let mut checkout = wire::RunnerCheckout {
        project: ProjectId::new(),
        runner: row.id,
        report: wire::TargetReport {
            name: "Runner".into(),
            path: "/checkout".into(),
            commit: None,
            phase: wire::TargetPhase::Waiting,
            auto_submit_at_ms: None,
        },
        seen_ms: 0,
        request: None,
        error: Some("Factory transport failed".into()),
        repair_command: None,
    };
    let status = runner_status(&row, Some(&checkout));
    assert_eq!(status, Status::ConnectionWaiting);
    assert_eq!(status.color(), BLUE);
    assert_eq!(status.icon(), egui_phosphor::regular::CLOCK);
    checkout.report.phase = wire::TargetPhase::Syncing;
    checkout.error = None;
    row.connected = false;
    assert_eq!(runner_status(&row, Some(&checkout)), Status::Offline);
}
