use super::*;
use rusqlite::{functions::FunctionFlags, Transaction};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashMap},
    sync::Arc,
};

#[derive(Clone)]
pub(crate) struct References(Arc<HashMap<String, String>>);

impl References {
    pub(super) fn new(plan: &Plan) -> Result<Self> {
        let mut map = HashMap::new();
        for (old, new) in &plan.mappings {
            let old = git_path(old)?.to_lowercase();
            let new = git_path(new)?.into_owned();
            if let Some(other) = map.insert(old, new.clone()) {
                ensure!(other == new, "Conflicting runner path mapping");
            }
        }
        Ok(Self(Arc::new(map)))
    }

    // Match complete components only. Keep the caller's spelling: the journal
    // uses verbatim paths, Git uses slashes, OpenCode uses Windows paths.
    fn path(&self, value: &str) -> String {
        if let Some(path) = value.strip_prefix("file:///") {
            let updated = self.path(path);
            return format!("file:///{updated}");
        }
        if !Path::new(value).is_absolute() {
            return value.to_owned();
        }
        let Ok(raw) = git_path(Path::new(value)) else {
            return value.to_owned();
        };
        let mut end = raw.len();
        loop {
            if let Some(base) = self.0.get(&raw[..end].to_lowercase()) {
                let result = format!("{base}{}", &raw[end..]);
                if value.contains('\\') {
                    let result = result.replace('/', "\\");
                    return if value.starts_with(r"\\?\") {
                        format!(r"\\?\{result}")
                    } else {
                        result
                    };
                }
                return result;
            }
            let Some(i) = raw[..end].rfind('/') else {
                break;
            };
            end = i;
        }
        value.to_owned()
    }

    fn json(&self, value: &mut Value) {
        match value {
            Value::String(s) => *s = self.path(s),
            Value::Array(values) => {
                for v in values {
                    self.json(v)
                }
            }
            Value::Object(fields) => {
                for v in fields.values_mut() {
                    self.json(v)
                }
            }
            _ => (),
        }
    }

    fn text(&self, value: String) -> String {
        if value.starts_with(['{', '[']) {
            if let Ok(mut json) = serde_json::from_str::<Value>(&value) {
                let original = json.clone();
                self.json(&mut json);
                if json != original {
                    return json.to_string();
                }
            }
        }
        self.path(&value)
    }

    pub fn config(&self, file: &Path) -> Result<()> {
        if !file.try_exists()? {
            return Ok(());
        }
        ensure!(
            fs::symlink_metadata(file)?.is_file(),
            "Configuration replaced: {}",
            file.display()
        );
        let data = fs::read(file)?;
        let mut literals = Vec::new();
        crate::managed_opencode::scan_jsonc(&data, |range| literals.push(range))
            .with_context(|| format!("Reading {}", file.display()))?;
        // Keep comments, formatting and unrelated literals byte-for-byte.
        let mut updated = Vec::new();
        let mut offset = 0;
        for range in literals {
            let value: String = serde_json::from_slice(&data[range.clone()])?;
            let new = self.path(&value);
            if new != value {
                updated.extend_from_slice(&data[offset..range.start]);
                serde_json::to_writer(&mut updated, &new)?;
                offset = range.end;
            }
        }
        if offset != 0 {
            updated.extend_from_slice(&data[offset..]);
            replace_private(file, &updated)?;
        }
        Ok(())
    }

    fn columns(&self, tx: &Transaction<'_>) -> Result<()> {
        let mut stmt = tx.prepare(
            "SELECT m.name,c.name FROM sqlite_master m,pragma_table_info(m.name) c
            WHERE m.type='table' AND m.name NOT LIKE 'sqlite_%'",
        )?;
        let columns = stmt
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        drop(stmt);
        let refs = self.clone();
        tx.create_scalar_function(
            "yf_relocate",
            1,
            FunctionFlags::SQLITE_DETERMINISTIC,
            move |ctx| Ok(refs.text(ctx.get(0)?)),
        )?;
        for (table, column) in columns {
            let selected = table != "workspace_specs"
                && matches!(
                    column.as_str(),
                    "repository_path"
                        | "binding_directory"
                        | "repository"
                        | "path"
                        | "common_dir"
                        | "workspace_path"
                        | "workspace"
                        | "directory"
                        | "target"
                        | "merger_target"
                        | "origin_repository"
                        | "origin_path"
                        | "bundle_path"
                        | "manifest_path"
                        | "log_path"
                        | "spool_path"
                        | "import_registration"
                        | "final_after_path"
                        | "push_url"
                        | "source"
                );
            if selected {
                let table = table.replace('"', "\"\"");
                let column = column.replace('"', "\"\"");
                tx.execute(
                    &format!(
                        "UPDATE \"{table}\" SET \"{column}\"=yf_relocate(\"{column}\")
                    WHERE typeof(\"{column}\")='text' AND \"{column}\"<>yf_relocate(\"{column}\")"
                    ),
                    [],
                )
                .with_context(|| format!("Migrating {table}.{column}"))?;
            }
        }
        tx.remove_function("yf_relocate", 1)?;
        Ok(())
    }

    pub fn journal(&self, journal: &Journal) -> Result<()> {
        let tx = journal.db.unchecked_transaction()?;
        tx.execute_batch("PRAGMA defer_foreign_keys=ON")?;
        let mut guards = Vec::new();
        for name in ["repository_identity_guard", "command_repository_guard"] {
            guards.push(tx.query_row(
                "SELECT sql FROM sqlite_master WHERE type='trigger' AND name=?1",
                [name],
                |r| r.get::<_, String>(0),
            )?);
            tx.execute_batch(&format!("DROP TRIGGER {name}"))?;
        }
        crate::journal::relocate::specs(&tx, |s| self.path(s))?;
        self.columns(&tx)?;
        for sql in guards {
            tx.execute_batch(&sql)?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn archives(&self, journal: &Journal) -> Result<()> {
        for file in entries(&journal.path().with_extension("archives"))? {
            if file.extension().is_none_or(|ext| ext != "sqlite3")
                || !fs::symlink_metadata(&file)?.is_file()
            {
                continue;
            }
            let mut db = rusqlite::Connection::open_with_flags(
                &file,
                rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE,
            )?;
            let tx = db.transaction()?;
            let mut stmt = tx.prepare("SELECT DISTINCT spool_path FROM archive_blobs")?;
            let paths = stmt
                .query_map([], |r| r.get::<_, String>(0))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            drop(stmt);
            for path in paths {
                let new = self.path(&path);
                if new != path {
                    tx.execute(
                        "UPDATE archive_blobs SET spool_path=?1 WHERE spool_path=?2",
                        [new, path],
                    )?;
                }
            }
            tx.commit()?;
        }
        Ok(())
    }

    pub fn runtime(&self, root: &Path) -> Result<()> {
        let runtime = root.join("o");
        let config = runtime.join("config/opencode");
        for file in [
            runtime.join("registration.json"),
            config.join("opencode.jsonc"),
            config.join("opencode.json"),
        ] {
            self.config(&file)?;
        }
        let index = config.join("yoloforge-build-cache/worktrees");
        for file in entries(&index)? {
            if file.extension().is_none_or(|e| e != "json") {
                continue;
            }
            let mut entry: Value = serde_json::from_slice(&fs::read(&file)?)?;
            self.json(&mut entry);
            let Some(worktree) = entry["worktree"].as_str() else {
                continue;
            };
            let key = Sha256::digest(worktree.as_bytes());
            let dest = index.join(format!("{key:x}.json"));
            replace_private(&dest, &serde_json::to_vec(&entry)?)?;
            if dest != file {
                fs::remove_file(file)?;
            }
        }
        if runtime.is_dir() && !self.0.is_empty() {
            replace_private(
                &runtime.join(".session-moves.json"),
                &serde_json::to_vec(self.0.as_ref())?,
            )?;
        }
        Ok(())
    }

    pub async fn sessions(runtime: &Path, client: &factory_opencode::OpenCodeClient) -> Result<()> {
        let pending = runtime.join(".session-moves.json");
        if !pending.try_exists()? {
            return Ok(());
        }
        let refs = Self(Arc::new(serde_json::from_slice(&fs::read(&pending)?)?));
        client
            .relocate_sessions(|old| {
                let path = refs.path(old);
                (path != old && Path::new(&path).is_dir()).then_some(path)
            })
            .await?;
        fs::remove_file(pending)?;
        Ok(())
    }

    fn repository(&self, common: &Path) -> Result<()> {
        let config = common.join("config");
        if !config.try_exists()? {
            return Ok(());
        }
        let location = git_path(&config)?;
        let fields = git(common, &["config", "--file", &location, "-z", "--list"])?;
        for field in fields.split('\0') {
            let Some((key, value)) = field.split_once('\n') else {
                continue;
            };
            let updated = self.path(value);
            if updated != value {
                git(
                    common,
                    &[
                        "config",
                        "--file",
                        &location,
                        "--fixed-value",
                        "--replace-all",
                        key,
                        &updated,
                        value,
                    ],
                )?;
            }
        }
        let alternates = common.join("objects/info/alternates");
        if alternates.try_exists()? {
            let data = fs::read_to_string(&alternates)?;
            let lines = data.lines().map(|line| self.path(line)).collect::<Vec<_>>();
            if lines.iter().map(String::as_str).ne(data.lines()) {
                replace_private(&alternates, format!("{}\n", lines.join("\n")).as_bytes())?;
            }
        }
        Ok(())
    }

    pub(super) fn repair_git(&self, plan: &Plan) -> Result<()> {
        let mut linked = BTreeMap::<PathBuf, Vec<&Path>>::new();
        for repo in &plan.repositories {
            self.repository(repo)?;
        }
        for checkout in &plan.checkouts {
            let dot = checkout.join(".git");
            if !dot.try_exists()? {
                continue;
            }
            let meta = fs::symlink_metadata(&dot)?;
            if meta.is_dir() {
                self.repository(&dot)?;
                continue;
            }
            ensure!(meta.is_file(), "Invalid Git link {}", dot.display());
            let data = fs::read_to_string(&dot)?;
            let old = data
                .trim()
                .strip_prefix("gitdir: ")
                .context("Invalid Git worktree link")?;
            let admin = checkout.join(self.path(old));
            let Some(worktrees) = admin.parent().filter(|p| p.ends_with("worktrees")) else {
                continue;
            };
            let common = worktrees.parent().context("Worktree repository missing")?;
            let backlink = fs::read_to_string(admin.join("gitdir"))
                .with_context(|| format!("Git worktree {}", admin.display()))?;
            let previous = admin.join(self.path(backlink.trim()));
            ensure!(
                previous.canonicalize()? == dot.canonicalize()?,
                "Git worktree owner differs: {}",
                dot.display()
            );
            linked.entry(common.to_owned()).or_default().push(checkout);
        }
        for (common, worktrees) in linked {
            for checkout in worktrees {
                git(&common, &["worktree", "repair", "--", &git_path(checkout)?])?;
                ensure!(
                    crate::workspace::common_dir(checkout)? == common.canonicalize()?,
                    "Worktree repair failed for {}",
                    checkout.display()
                );
            }
        }
        Ok(())
    }
}
