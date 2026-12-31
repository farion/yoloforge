use super::*;

pub(super) fn parse_jsonc(source: &[u8]) -> Result<Value> {
    scan_jsonc(source, |_| {})
}

pub(crate) fn scan_jsonc(
    source: &[u8],
    mut literal: impl FnMut(std::ops::Range<usize>),
) -> Result<Value> {
    // Mask comments and trailing commas, keeping quoted literals intact.
    let mut bytes = source.to_vec();
    let mut i = 0;
    let mut comma = None;
    while i < bytes.len() {
        match (bytes[i], bytes.get(i + 1).copied()) {
            (b'"', _) => {
                let start = i;
                comma = None;
                i += 1;
                while i < bytes.len() {
                    match bytes[i] {
                        b'\\' => i += 2,
                        b'"' => {
                            i += 1;
                            literal(start..i);
                            break;
                        }
                        _ => i += 1,
                    }
                }
            }
            (b'/', Some(b'/')) => {
                while i < bytes.len() && !matches!(bytes[i], b'\n' | b'\r') {
                    bytes[i] = b' ';
                    i += 1;
                }
            }
            (b'/', Some(b'*')) => {
                let end = source[i + 2..]
                    .windows(2)
                    .position(|w| w == b"*/")
                    .context("Unclosed comment")?
                    + i
                    + 4;
                for b in &mut bytes[i..end] {
                    if !matches!(*b, b'\n' | b'\r') {
                        *b = b' ';
                    }
                }
                i = end;
            }
            (b',', _) => {
                comma = Some(i);
                i += 1;
            }
            (b']' | b'}', _) => {
                if let Some(previous) = comma.take() {
                    bytes[previous] = b' ';
                }
                i += 1;
            }
            (b, _) if b.is_ascii_whitespace() => i += 1,
            _ => {
                comma = None;
                i += 1;
            }
        }
    }
    let value: Value = serde_json::from_slice(&bytes)?;
    ensure!(value.is_object(), "OpenCode config must be an object");
    Ok(value)
}

pub(super) fn model_field(key: &str) -> bool {
    matches!(
        key,
        "model"
            | "provider"
            | "providers"
            | "small_model"
            | "enabled_providers"
            | "disabled_providers"
    )
}

pub(super) fn policy_field(key: &str, value: &Value) -> bool {
    key == "policies"
        && value.as_array().is_some_and(|rules| {
            rules.iter().any(|rule| {
                rule.get("action")
                    .and_then(Value::as_str)
                    .is_none_or(|action| {
                        action == "*"
                            || action.contains('{')
                            || action.starts_with("provider.")
                            || action.starts_with("model.")
                    })
            })
        })
}

pub(crate) fn validate_config(path: &Path, value: &Value) -> Result<()> {
    for (key, value) in value
        .as_object()
        .context("OpenCode config must be an object")?
    {
        ensure!(
            !key.contains('{'),
            "{}: keine Variablen in OpenCode-Feldnamen erlaubt",
            path.display()
        );
        ensure!(
            !(model_field(key) || policy_field(key, value)),
            "{}: {key} muss in der Factory konfiguriert werden",
            path.display()
        );
        ensure!(
            !matches!(key.as_str(), "plugin" | "plugins"),
            "{}: Repo-Plugins benötigen eine Factory-Freigabe",
            path.display()
        );
        if matches!(key.as_str(), "agent" | "agents" | "command" | "commands") {
            for (name, fields) in value.as_object().into_iter().flatten() {
                for field in fields.as_object().into_iter().flat_map(|f| f.keys()) {
                    ensure!(
                        !model_field(field) && !field.contains('{'),
                        "{}: {key}.{name}.{field} muss in der Factory konfiguriert werden",
                        path.display()
                    );
                }
            }
        }
    }
    Ok(())
}

pub(super) fn validate_markdown(path: &Path) -> Result<()> {
    let source = fs::read_to_string(path)?;
    let mut lines = source.trim_start_matches('\u{feff}').lines();
    if !lines.next().is_some_and(|line| line.trim() == "---") {
        return Ok(());
    }
    let mut frontmatter = String::new();
    for line in lines {
        if matches!(line.trim(), "---" | "...") {
            let fields: serde_yaml::Mapping = if frontmatter.trim().is_empty() {
                serde_yaml::Mapping::new()
            } else {
                serde_yaml::from_str(&frontmatter)
                    .with_context(|| format!("{}: ungültige OpenCode-Metadaten", path.display()))?
            };
            ensure!(
                !fields.keys().any(|key| key
                    .as_str()
                    .is_none_or(|key| key == "<<" || model_field(key))),
                "{}: Modellvorgaben oder YAML-Vererbung sind nicht erlaubt",
                path.display()
            );
            return Ok(());
        }
        frontmatter.push_str(line);
        frontmatter.push('\n');
    }
    bail!("{}: OpenCode-Metadaten nicht abgeschlossen", path.display())
}

pub(super) fn scan_markdown(dir: &Path, depth: usize) -> Result<()> {
    ensure!(
        depth <= 16,
        "{}: OpenCode-Konfiguration zu tief verschachtelt",
        dir.display()
    );
    if !exists(dir)? {
        return Ok(());
    }
    ensure!(
        !fs::symlink_metadata(dir)?.file_type().is_symlink(),
        "{}: Symlink nicht erlaubt",
        dir.display()
    );
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        let path = entry.path();
        ensure!(
            !kind.is_symlink(),
            "{}: Symlink nicht erlaubt",
            path.display()
        );
        if kind.is_dir() {
            scan_markdown(&path, depth + 1)?;
        } else if path.extension().is_some_and(|ext| ext == "md") {
            ensure!(kind.is_file(), "{}: keine reguläre Datei", path.display());
            validate_markdown(&path)?;
        }
    }
    Ok(())
}

pub(crate) fn validate_workspace(workspace: &Path) -> Result<()> {
    validate_workspace_with_profile(workspace, false)
}

pub(crate) fn validate_workspace_with_profile(
    workspace: &Path,
    managed_integrations: bool,
) -> Result<()> {
    let workspace = workspace.canonicalize()?;
    let oc = workspace.join(".opencode");
    if exists(&oc)? {
        ensure!(
            fs::symlink_metadata(&oc)?.is_dir(),
            ".opencode: muss ein reguläres Verzeichnis sein"
        );
    }
    for name in ["plugin", "plugins"] {
        ensure!(
            !exists(&oc.join(name))?,
            ".opencode/{name}: Repo-Plugins benötigen eine Factory-Freigabe"
        );
    }
    for relative in CONFIGS {
        let path = workspace.join(relative);
        if exists(&path)? {
            let metadata = fs::symlink_metadata(&path)?;
            ensure!(
                metadata.is_file() && metadata.len() <= 1024 * 1024,
                "{relative}: ungültige Konfigurationsdatei"
            );
            let value = parse_jsonc(&fs::read(&path)?)
                .with_context(|| format!("{relative}: ungültige OpenCode-Konfiguration"))?;
            validate_config(Path::new(relative), &value)?;
            ensure!(
                !managed_integrations || (value.get("skills").is_none() && value.get("mcp").is_none()),
                "{relative}: externe Skill-Quellen und Repo-MCPs sind mit verwalteten Integrationen nicht erlaubt"
            );
        }
    }
    for name in ["agent", "agents", "command", "commands"] {
        scan_markdown(&oc.join(name), 0)?;
    }
    Ok(())
}

pub(super) fn build_budget_env(
    mut get: impl FnMut(&str) -> Option<std::ffi::OsString>,
) -> Vec<(std::ffi::OsString, std::ffi::OsString)> {
    // env_clear deliberately isolates native OpenCode. Explicit operator build
    // budgets must nevertheless reach its shell children, not disappear here.
    // Never inherit the whole runner environment (Factory credentials, etc.).
    ["CARGO_BUILD_JOBS", "GRADLE_OPTS"]
        .into_iter()
        .filter_map(|key| get(key).map(|value| (key.into(), value)))
        .collect()
}

pub(super) fn toolchain_env(
    mut get: impl FnMut(&str) -> Option<std::ffi::OsString>,
) -> Vec<(&'static str, std::ffi::OsString)> {
    // Restrict inheritance to SDK discovery and compiler search paths.
    [
        "JAVA_HOME",
        "ANDROID_HOME",
        "ANDROID_SDK_ROOT",
        "INCLUDE",
        "LIB",
        "LIBPATH",
        "WindowsSdkDir",
        "WindowsSDKVersion",
        "VCToolsInstallDir",
        "SystemDrive",
        "ProgramData",
        "ProgramFiles",
        "ProgramFiles(x86)",
        "ProgramW6432",
    ]
    .into_iter()
    .filter_map(|key| get(key).filter(|v| !v.is_empty()).map(|v| (key, v)))
    .collect()
}

// Python and compiler subprocesses can misinterpret a canonical \\?\ prefix
// in profile variables. Use the same drive and UNC conversion as native Git.
#[cfg(windows)]
pub(super) fn profile_path(path: &Path) -> Result<PathBuf> {
    Ok(PathBuf::from(
        factory_platform::git_path(path)?.replace('/', "\\"),
    ))
}

pub(super) fn rustup_env(
    mut get: impl FnMut(&str) -> Option<std::ffi::OsString>,
) -> Vec<(std::ffi::OsString, std::ffi::OsString)> {
    // PATH still points at the runner's rustup proxies. Resolve their toolchain
    // home before replacing HOME/USERPROFILE with OpenCode's private home.
    // Cargo's home stays private: it can contain registry credentials.
    let home = get("RUSTUP_HOME")
        .filter(|value| !value.is_empty())
        .or_else(|| {
            get(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
                .filter(|value| !value.is_empty())
                .map(|home| PathBuf::from(home).join(".rustup").into_os_string())
        });
    let mut env = Vec::new();
    if let Some(home) = home {
        env.push(("RUSTUP_HOME".into(), home));
    }
    if let Some(toolchain) = get("RUSTUP_TOOLCHAIN").filter(|value| !value.is_empty()) {
        env.push(("RUSTUP_TOOLCHAIN".into(), toolchain));
    }
    env
}

pub(super) fn cargo_build_env(
    target: Option<std::ffi::OsString>,
) -> Vec<(std::ffi::OsString, std::ffi::OsString)> {
    let mut env: Vec<_> = CARGO_BUILD_ENV
        .iter()
        .map(|(key, value)| ((*key).into(), (*value).into()))
        .collect();
    if let Some(target) = target {
        env.push(("CARGO_TARGET_DIR".into(), target));
    }
    env
}
