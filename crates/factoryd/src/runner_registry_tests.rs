//! A runner request may authenticate under the registry read lock, but must
//! release it before awaiting unrelated work. Otherwise slow DB requests block
//! every heartbeat writer and invalidate healthy runners' active transfers.

#[test]
fn stateless_chat_registry_guard_is_released_before_async_work() {
    let source = include_str!("chat_tools.rs");
    let (_, after_lock) = source.split_once("let guard = app.registry.read().await;").unwrap();
    let (before_await, _) = after_lock.split_once(".await").unwrap();
    assert!(before_await.contains("drop(guard);"),
        "Chat authentication must release the registry before awaiting database work");
    assert!(!source.contains("then_some(guard)"),
        "Chat administration must not retain the global registry across a write");
}

#[test]
fn stateless_runner_registry_guards_never_span_async_work() {
    let sources = [
        ("archive_routes", include_str!("archive_routes.rs")),
        ("checkpoint_routes", include_str!("checkpoint_routes.rs")),
        ("compaction_routes", include_str!("compaction_routes.rs")),
        ("direct_routes", include_str!("direct_routes.rs")),
        ("input_purge_routes", include_str!("input_purge_routes.rs")),
        ("mcp_probe", include_str!("mcp_probe.rs")),
        ("project_knowledge_tool", include_str!("project_knowledge_tool.rs")),
        ("project_sync_routes", include_str!("project_sync_routes.rs")),
        ("releases", include_str!("releases.rs")),
        ("settings_values", include_str!("settings_values.rs")),
        ("termination_routes", include_str!("termination_routes.rs")),
        ("work_routes", include_str!("work_routes.rs")),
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
