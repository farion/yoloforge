//! One-time import of the unversioned 0.2.142+ local documents.
//! Remove explicitly after the bridge support window; never by a clock switch.
use super::*;
use serde_json::Value;

pub(super) fn settings(mut value: Value) -> Result<Settings> {
    let object = value
        .as_object_mut()
        .context("desktop.json: expected 0.2.142+ settings object; file unchanged")?;
    ensure!(
        !object.contains_key("bridge_retired_delivery"),
        "desktop.json: unversioned document contains bridge fields; file unchanged"
    );
    // Historical operations are JSON documents, not current requests. Extract
    // before decoding Settings so retired request types can neither reject old
    // payloads nor silently erase their formerly supported fields.
    let mut retired = take_delivery_history(object)?;
    if let Some(value) = object.remove("task_include_project_knowledge") {
        ensure!(
            value.is_boolean(),
            "desktop.task_include_project_knowledge: expected historical boolean; file unchanged"
        );
        retired.insert(
            "retired_preferences".into(),
            serde_json::json!({"task_include_project_knowledge":value}),
        );
    }
    // Release 0.2.142 (771da7c5) accepted missing known fields via Settings'
    // defaults. Only this import path may normalize such documents; the current
    // versioned reader requires the complete canonical shape.
    if let Some(page) = object.get_mut("page") {
        if let Some(name) = page.as_str() {
            *page = Value::String(
                match name {
                    "Orchestrator" | "Reviewer" | "Merger" | "Questions" | "Notifications" => {
                        "Tasks"
                    }
                    "Supervisor" | "Memorizer" => "ProjectActivity",
                    "Directs" => "Sessions",
                    "Infrastructure" | "Runners" => "Overview",
                    name => name,
                }
                .into(),
            );
        }
    }
    normalize_cached_projects(&mut value);
    let mut settings: Settings = serde_json::from_value(value.clone())
        .map_err(|error| anyhow::anyhow!("desktop.json: {error}; file unchanged"))?;
    // Validate the remaining live preferences and drafts without projecting
    // historical operations through current PendingWrite/StoredSave types.
    super::format::check_preserved(&value, &serde_json::to_value(&settings)?, "desktop")?;
    retired.insert(
        "offline_sync_requests".into(),
        Value::Array(
            settings
                .offline_tasks
                .iter()
                .filter_map(|task| {
                    task.sync_request
                        .map(|request| serde_json::json!({"id":task.id, "request":request}))
                })
                .collect(),
        ),
    );
    settings.bridge_retired_delivery = Some(Value::Object(retired));
    for offline in &mut settings.offline_tasks {
        offline.sync_request = None;
    }
    Ok(settings)
}

fn take_delivery_history(
    object: &mut serde_json::Map<String, Value>,
) -> Result<serde_json::Map<String, Value>> {
    let mut retired = serde_json::Map::new();
    for (name, array) in [
        ("pending", true),
        ("project_saves", true),
        ("merger_submissions", true),
        ("pending_chat_prompts", false),
        ("pending_direct_actions", false),
    ] {
        let value = object.remove(name).unwrap_or_else(|| {
            if array {
                Value::Array(Vec::new())
            } else {
                Value::Object(serde_json::Map::new())
            }
        });
        if array {
            let entries = value.as_array().with_context(|| {
                format!("desktop.{name}: expected history array; file unchanged")
            })?;
            for (index, entry) in entries.iter().enumerate() {
                ensure!(
                    entry.is_object(),
                    "desktop.{name}[{index}]: expected historical operation object; file unchanged"
                );
            }
        } else {
            ensure!(
                value.is_object(),
                "desktop.{name}: expected historical map; file unchanged"
            );
        }
        retired.insert(name.into(), value);
    }
    Ok(retired)
}

fn normalize_cached_projects(value: &mut Value) {
    let Some(caches) = value
        .get_mut("cached_projects")
        .and_then(Value::as_array_mut)
    else {
        return;
    };
    for cache in caches {
        let Some(projects) = cache.get_mut("projects").and_then(Value::as_array_mut) else {
            continue;
        };
        for project in projects {
            let Some(object) = project.as_object_mut() else {
                continue;
            };
            // These omissions belong only to the 142+ import codec, not the
            // canonical versioned reader. Unknown empty fields still reject.
            object.retain(|key, value| !match key.as_str() {
                "logo" | "runner_mapping" | "setup" => value.is_null(),
                "key" => value.as_str() == Some(""),
                "runner_bindings" | "mirrors" => value.as_object().is_some_and(|v| v.is_empty()),
                _ => false,
            });
        }
    }
}

pub(super) fn connection(value: Value) -> Result<RememberedConnection> {
    let mut connection = if value.is_null() {
        RememberedConnection::Disconnected(())
    } else {
        RememberedConnection::Connected(
            serde_json::from_value(value.clone())
                .map_err(|error| anyhow::anyhow!("last-factory.json: {error}; file unchanged"))?,
        )
    };
    if let RememberedConnection::Connected(profile) = &mut connection {
        if profile.local.is_none() {
            profile.local = Some(profile.server.trim_end_matches('/') == LOCAL_FACTORY_URL);
        }
    }
    super::format::check_preserved(&value, &serde_json::to_value(&connection)?, "connection")?;
    Ok(connection)
}

/// Older desktops could remember credentials in desktop.json alone.
/// Import that choice once, never use it as a runtime fallback.
pub(super) fn settings_connection(settings: &Settings) -> Option<RememberedConnection> {
    let credential_file = settings.credential_file.clone()?;
    if settings.server.is_empty() {
        return None;
    }
    Some(RememberedConnection::Connected(RememberedFactory {
        local: Some(settings.server.trim_end_matches('/') == LOCAL_FACTORY_URL),
        server: settings.server.clone(),
        credential_file,
    }))
}
