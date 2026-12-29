//! A runner request may authenticate under the registry read lock, but must
//! release it before awaiting unrelated work. Otherwise slow DB requests block
//! every heartbeat writer and invalidate healthy runners' active transfers.

#[test]
fn stateless_divergent_schema_169_upgrade_converges() {
    let source = include_str!("../../src/store/bootstrap/bridge.rs");
    let upgrade = source.split_once("(169,").unwrap().1.split_once("(170,").unwrap().0;
    for migration in [
        "current/chat_admin.sql",
        "168_statistics_activity_lookup.sql",
        "169_token_assignment_event_lookup.sql",
    ] {
        assert!(upgrade.contains(migration), "Missing convergent migration: {migration}");
    }
    assert!(source.contains("version += 1"));
    assert!(crate::store::SCHEMA_VERSION >= 188,
        "The divergent 169 upgrade must still converge when later migrations are added");
}

#[test]
fn stateless_chat_registry_guard_is_released_before_async_work() {
    let source = include_str!("../../src/chat_tools.rs");
    let (_, after_lock) = source.split_once("let guard = app.registry.read().await;").unwrap();
    let (before_await, _) = after_lock.split_once(".await").unwrap();
    assert!(before_await.contains("drop(guard);"),
        "Chat authentication must release the registry before awaiting database work");
    assert!(!source.contains("then_some(guard)"),
        "Chat administration must not retain the global registry across a write");
}

#[test]
fn stateless_presence_and_check_leases_do_not_wait_for_workflow_writers() {
    let hardware=include_str!("../../src/store/scheduler.rs").split("pub(crate) fn observe_runner_hardware(").nth(1).unwrap()
        .split("drop(db);").next().unwrap();
    let checks=include_str!("../../src/store/project_checks.rs");
    let renewal=checks.split("fn renew_project_check(").nth(1).unwrap()
        .split("pub(super) fn integrator_maintenance_tick_in(").next().unwrap();
    for source in [hardware,renewal] {
        assert!(source.contains(".0.observation()"));
        assert!(source.contains(".observation_transaction()"));
        assert!(!source.contains(".0.get()"));
        assert!(!source.contains("event("));
    }
    // Renewal remains fenced to the exact runner, registration, candidate and
    // unexpired running attempt; no heartbeat can declare a validation success.
    for guard in ["v.runner_id=$2","v.registration=$3","v.state='running'",
        "v.lease_until>=$4","i.status='proposed'","i.resolution_oid=v.commit_oid",
        "FOR UPDATE OF v","offset>length"] {
        assert!(renewal.contains(guard), "Missing lease fence: {guard}");
    }
    assert!(!renewal.contains("SET state="));
    let update=checks.split("pub(crate) fn update_project_check(").nth(1).unwrap()
        .split("fn renew_project_check(").next().unwrap();
    assert!(update.find("input.log.is_empty()").unwrap()<update.find(".0.get()").unwrap());
    let heartbeat=include_str!("../../src/runner_registration.rs").split("async fn heartbeat(").nth(1).unwrap()
        .split("\nasync fn snapshot(").next().unwrap();
    let foreground=heartbeat.split("tokio::task::spawn_blocking(move ||").nth(1).unwrap();
    for recovery in ["autostart_runner_at","recover_local_projects","observe_claude_catalog"] {
        assert!(!foreground.contains(recovery));
    }
    assert!(!heartbeat.contains("app.runner_background.submit"));
    assert!(heartbeat.contains("app.runner_catalog_background.submit"));
    for scan in ["recover_local_projects","autostart_runner_at","observe_mcp_runner"] {
        assert!(!heartbeat.contains(scan),"Idle heartbeats must not run {scan}");
    }
    let scheduler=include_str!("../../src/background.rs");
    assert!(scheduler.contains("self.reconcile_project_runner(item.project)"));
    let migration=include_str!("../../postgres/183_runner_observations.sql");
    for input in ["local_project_recovery","scheduler_policy_runners"] {
        assert!(migration.contains(input),"Missing committed input wakeup: {input}");
    }
    let merger=include_str!("../../src/store/sync_targets.rs").split("fn observe_merger_worker(").nth(1).unwrap()
        .split("pub(super) fn changed(").next().unwrap();
    assert!(!merger.contains("seen_ms"));
    assert!(merger.contains("DO NOTHING"));
    assert!(!include_str!("../../src/store/mcp.rs").contains("live_mcp_runners"));
    let pool=include_str!("../../src/database/pool.rs").split("pub(crate) fn observation(").nth(1).unwrap()
        .split("\n}").next().unwrap();
    assert!(!pool.contains("advisory"));
}

#[test]
fn stateless_only_workflow_writers_queue_work_for_every_project() {
    let hardware=include_str!("../../src/store/scheduler.rs").split("pub(crate) fn observe_runner_hardware(").nth(1).unwrap()
        .split("\n    }\n").next().unwrap();
    let (lease,change)=hardware.split_once("drop(db);").unwrap();
    assert!(!lease.contains("INTO background_work"));
    assert!(change.find("self.0.get()").unwrap()<change.find("INTO background_work").unwrap());
    assert!(change.contains("connection.transaction()?"));
    let presence=include_str!("../../src/store/scheduler/runner_recovery.rs").split("fn set_runner_presence(").nth(1).unwrap()
        .split("pub(crate) fn reconcile_project_runner(").next().unwrap();
    assert!(presence.contains("self.0.get()"));
    assert!(presence.contains("connection.transaction()?"));
    assert!(!presence.contains("observation"));
    let bootstrap=include_str!("../../src/database/background_notifications.rs");
    assert!(bootstrap.contains("{WORKFLOW_LOCK}; INSERT INTO background_work"));
}

#[test]
fn stateless_runner_registry_guards_never_span_async_work() {
    let sources = [
        ("archive_routes", include_str!("../../src/archive_routes.rs")),
        ("checkpoint_routes", include_str!("../../src/checkpoint_routes.rs")),
        ("compaction_routes", include_str!("../../src/compaction_routes.rs")),
        ("direct_routes", include_str!("../../src/direct_routes.rs")),
        ("input_purge_routes", include_str!("../../src/input_purge_routes.rs")),
        ("mcp_probe", include_str!("../../src/mcp_probe.rs")),
        ("project_knowledge_tool", include_str!("../../src/project_knowledge_tool.rs")),
        ("project_sync_routes", include_str!("../../src/project_sync_routes.rs")),
        ("releases", include_str!("../../src/releases.rs")),
        ("settings_values", include_str!("../../src/settings_values.rs")),
        ("termination_routes", include_str!("../../src/termination_routes.rs")),
        ("work_routes", include_str!("../../src/work_routes.rs")),
    ];
    let mut checked = 0;
    for (name, source) in sources {
        for (start, _) in source.match_indices("runner_access(&app,") {
            let prefix = &source[..start];
            let Some(declaration) = prefix.rsplit_once("let ").map(|(_, tail)| tail) else { continue; };
            let Some((variable, assignment)) = declaration.split_once('=') else { continue; };
            if !assignment.trim_start().starts_with("match ") { continue; }
            let variable = variable.trim();
            let Some((_, rest)) = source[start..].split_once("};") else { continue; };
            let body = rest.split("\n}").next().unwrap();
            let Some((before_await, _)) = body.split_once(".await") else { continue; };
            let compact: String = before_await.chars().filter(|c| !c.is_whitespace()).collect();
            assert!(compact.contains(&format!("drop({variable});")),
                "{name}: {variable} retains the global runner registry while awaiting work");
            checked += 1;
        }
    }
    assert!(checked >= 50, "Keep the guard audit scoped to all runner request paths");
}
