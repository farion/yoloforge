//! The sole runtime local format. The bridge is only an import codec, not a read fallback.
use super::*;
use serde_json::Value;

const VERSION: u64 = 1;
const DESKTOP: &str = "yoloforge-desktop";
const CONNECTION: &str = "yoloforge-connection";
static IO: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn read(path: &Path) -> Result<Option<Value>> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(serde_json::from_slice(&bytes).map_err(|error| {
            anyhow::anyhow!("{}: {error}; file unchanged", path.display())
        })?)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error).with_context(|| path.display().to_string()),
    }
}

fn envelope(kind: &str, data: Value) -> Value {
    serde_json::json!({"format":kind, "version":VERSION, "data":data})
}

fn payload<'a>(value: &'a Value, kind: &str) -> Result<&'a Value> {
    let object = value
        .as_object()
        .context("local document must be an object; file unchanged")?;
    ensure!(
        object.get("format").and_then(Value::as_str) == Some(kind),
        "unsupported local format: {}; file unchanged",
        value["format"]
    );
    ensure!(
        object.get("version").and_then(Value::as_u64) == Some(VERSION),
        "unsupported {kind} version: {}; supported: {VERSION}; file unchanged",
        value["version"]
    );
    ensure!(
        object.len() == 3 && object.contains_key("data"),
        "unsupported {kind} envelope fields; file unchanged"
    );
    Ok(&object["data"])
}

fn is_versioned(value: &Value) -> bool {
    value.get("format").is_some() || value.get("version").is_some()
}

fn settings_data(settings: &Settings) -> Result<Value> {
    let mut value = serde_json::to_value(settings)?;
    let object = value.as_object_mut().expect("settings object");
    // Connection choice has exactly one durable source: last-factory.json.
    // These remain runtime fields on Settings, not a second stored profile.
    object.remove("server");
    object.remove("credential_file");
    Ok(value)
}

// Early v1 drafts predate reasoning selection and dependency editing. Only upgrade typed
// draft locations so request bodies and archived JSON remain intact.
fn upgrade_v1_drafts(data: &mut Value) -> Result<()> {
    let inherited = serde_json::to_value(Reasoning::default())?;
    let upgrade = |draft: &mut Value| {
        if let Some(fields) = draft.as_object_mut() {
            // None leaves dependencies untouched; an empty list explicitly clears them.
            fields.entry("depends_on").or_insert(Value::Null);
            fields
                .entry("reasoning")
                .or_insert_with(|| inherited.clone());
            if let Some(base) = fields.get_mut("base").and_then(Value::as_object_mut) {
                base.entry("reasoning").or_insert_with(|| inherited.clone());
            }
        }
    };
    for key in [
        "task_drafts",
        "session_prompts",
        "direct_intent_drafts",
        "offline_tasks",
    ] {
        let Some(items) = data.get_mut(key).and_then(Value::as_array_mut) else {
            continue;
        };
        for item in items {
            if key == "task_drafts" {
                upgrade(item);
            } else {
                if let Some(draft) = item.get_mut("draft") {
                    upgrade(draft);
                }
                if key == "offline_tasks" {
                    if let Some(edit) = item.get_mut("edit") {
                        upgrade(edit);
                    }
                }
            }
        }
    }
    Ok(())
}

// Required keys belong to the on-disk version, not to today's Settings struct.
// Later additive preferences (e.g. workspaces and dismissed archive questions)
// inherit their serde defaults. Making a new key mandatory needs a migration.
const V1_REQUIRED: &[&str] = &[
    "archived_orchestrator_failures",
    "bridge_retired_delivery",
    "cached_projects",
    "desktop_notifications",
    "direct_intent_drafts",
    "executed_direct_actions",
    "form_drafts",
    "hide_overview_session_activity",
    "language",
    "local_copies",
    "local_copy_migrations",
    "local_factory_claude_login",
    "merger_drafts",
    "merger_submissions",
    "offline_tasks",
    "page",
    "pending",
    "pending_chat_prompts",
    "pending_direct_actions",
    "project",
    "project_saves",
    "question_drafts",
    "session_prompts",
    "sidebar_collapsed",
    "task_as_draft",
    "task_drafts",
    "task_keep_open",
];

fn decode_settings(value: &Value) -> Result<Settings> {
    let mut data = payload(value, DESKTOP)?.clone();
    upgrade_v1_drafts(&mut data)?;
    for key in V1_REQUIRED {
        ensure!(
            data.get(*key).is_some(),
            "desktop.data.{key}: missing field; file unchanged"
        );
    }
    let settings = Settings::deserialize(&data)
        .map_err(|error| anyhow::anyhow!("desktop.data: {error}; file unchanged"))?;
    let normalized = settings_data(&settings)?;
    // Nothing already on disk may disappear or change. Cached Factory projects
    // follow the wire schema: serde may add fields with declared defaults as
    // that schema evolves. Keep the desktop document itself strictly versioned.
    check_preserved(&data, &normalized, "desktop.data")?;
    for (key, value) in normalized.as_object().expect("settings object") {
        let Some(stored) = data.get(key) else {
            continue;
        };
        if key != "cached_projects" {
            check_preserved(value, stored, &format!("desktop.data.{key}"))?;
        }
    }
    Ok(settings)
}

fn decode_connection(value: &Value) -> Result<RememberedConnection> {
    let data = payload(value, CONNECTION)?;
    let connection = if data.is_null() {
        RememberedConnection::Disconnected(())
    } else {
        RememberedConnection::Connected(
            serde_json::from_value(data.clone())
                .map_err(|error| anyhow::anyhow!("connection.data: {error}; file unchanged"))?,
        )
    };
    if let RememberedConnection::Connected(profile) = &connection {
        ensure!(
            profile.local.is_some(),
            "connection.data.local: explicit boolean required; file unchanged"
        );
    }
    check_preserved(data, &serde_json::to_value(&connection)?, "connection.data")?;
    Ok(connection)
}

/// Reject fields a typed decoder would discard, including inside cached projects
/// and attachments. JSON-valued history remains an opaque, lossless document.
pub(super) fn check_preserved(source: &Value, target: &Value, path: &str) -> Result<()> {
    match (source, target) {
        (Value::Object(source), Value::Object(target)) => {
            for (key, value) in source {
                let next = format!("{path}.{key}");
                match target.get(key) {
                    Some(target) => check_preserved(value, target, &next)?,
                    None => anyhow::bail!("{next}: unsupported or missing field; file unchanged"),
                }
            }
        }
        (Value::Array(source), Value::Array(target)) => {
            ensure!(
                source.len() == target.len(),
                "{path}: unsupported array; file unchanged"
            );
            for (index, (source, target)) in source.iter().zip(target).enumerate() {
                check_preserved(source, target, &format!("{path}[{index}]"))?;
            }
        }
        _ => ensure!(
            source == target,
            "{path}: unsupported value; file unchanged"
        ),
    }
    Ok(())
}

fn atomic_write(path: &Path, value: &Value) -> Result<()> {
    let directory = path.parent().context("local document directory missing")?;
    let mut temporary = tempfile::NamedTempFile::new_in(directory)?;
    factory_platform::private_file(temporary.path())?;
    // Avoid a separate Windows file write for every JSON token and indent.
    let mut buffer = std::io::BufWriter::new(temporary.as_file_mut());
    serde_json::to_writer_pretty(&mut buffer, value)?;
    buffer.flush()?;
    drop(buffer);
    temporary.as_file().sync_all()?;
    temporary
        .persist(path)
        .with_context(|| path.display().to_string())?;
    factory_platform::sync_dir(directory)
}

pub(super) fn load_settings_in(directory: &Path) -> Result<Settings> {
    let _guard = IO.lock().unwrap_or_else(|p| p.into_inner());
    let path = directory.join("desktop.json");
    let (mut settings, write_settings, imported) = match read(&path)? {
        None => (Settings::default(), true, false),
        Some(value) if is_versioned(&value) => (decode_settings(&value)?, false, false),
        Some(value) => (super::bridge::settings(value)?, true, true),
    };
    let connection_path = directory.join("last-factory.json");
    // Validate both documents before the first migration write. A future
    // connection profile must not leave desktop.json partially migrated.
    let (connection, write_connection) = match read(&connection_path)? {
        Some(value) if is_versioned(&value) => (Some(decode_connection(&value)?), false),
        Some(value) => (Some(super::bridge::connection(value)?), true),
        None if imported => {
            let connection = super::bridge::settings_connection(&settings);
            let write = connection.is_some();
            (connection, write)
        }
        None => (None, false),
    };
    if write_connection {
        atomic_write(
            &connection_path,
            &envelope(
                CONNECTION,
                serde_json::to_value(connection.as_ref().expect("imported connection"))?,
            ),
        )?;
    }
    settings.server.clear();
    settings.credential_file = None;
    if let Some(connection) = connection {
        settings.apply_remembered_factory(connection);
    }
    if write_settings {
        atomic_write(&path, &envelope(DESKTOP, settings_data(&settings)?))?;
    }
    Ok(settings)
}

pub(super) fn save_settings_in(directory: &Path, settings: &Settings) -> Result<()> {
    if let Some(reason) = &settings.load_error {
        anyhow::bail!(
            "{}",
            crate::tr!(
                "Einstellungen konnten nicht geladen werden: {e}",
                e = reason
            )
        );
    }
    let _guard = IO.lock().unwrap_or_else(|p| p.into_inner());
    let path = directory.join("desktop.json");
    if let Some(existing) = read(&path)? {
        // A failed load followed by UI defaults must never overwrite the installation.
        decode_settings(&existing)?;
    }
    if let Some(existing) = read(&directory.join("last-factory.json"))? {
        decode_connection(&existing)?;
    }
    let value = envelope(DESKTOP, settings_data(settings)?);
    decode_settings(&value)?;
    atomic_write(&path, &value)
}

pub(super) fn load_connection_in(directory: &Path) -> Result<Option<RememberedConnection>> {
    let _guard = IO.lock().unwrap_or_else(|p| p.into_inner());
    let path = directory.join("last-factory.json");
    match read(&path)? {
        None => Ok(None),
        Some(value) if is_versioned(&value) => decode_connection(&value).map(Some),
        Some(value) => {
            let connection = super::bridge::connection(value)?;
            validate_desktop_before_connection_write(directory)?;
            atomic_write(
                &path,
                &envelope(CONNECTION, serde_json::to_value(&connection)?),
            )?;
            Ok(Some(connection))
        }
    }
}

pub(super) fn save_connection_in(
    directory: &Path,
    connection: &RememberedConnection,
) -> Result<()> {
    let _guard = IO.lock().unwrap_or_else(|p| p.into_inner());
    let path = directory.join("last-factory.json");
    if let Some(existing) = read(&path)? {
        decode_connection(&existing)?;
    }
    validate_desktop_before_connection_write(directory)?;
    let value = envelope(CONNECTION, serde_json::to_value(connection)?);
    decode_connection(&value)?;
    atomic_write(&path, &value)
}

fn validate_desktop_before_connection_write(directory: &Path) -> Result<()> {
    if let Some(value) = read(&directory.join("desktop.json"))? {
        if is_versioned(&value) {
            decode_settings(&value)?;
        } else {
            super::bridge::settings(value)?;
        }
    }
    Ok(())
}

pub(super) fn validate_before_identity_or_token_write(directory: &Path) -> Result<()> {
    let _guard = IO.lock().unwrap_or_else(|p| p.into_inner());
    validate_desktop_before_connection_write(directory)?;
    if let Some(value) = read(&directory.join("last-factory.json"))? {
        if is_versioned(&value) {
            decode_connection(&value)?;
        } else {
            super::bridge::connection(value)?;
        }
    }
    Ok(())
}
