use super::*;
use crate::database::ToValue;

pub(super) fn confirmed_checkout_base(db: &Connection, project: ProjectId) -> Result<String> {
    db.query_row(
        "SELECT s.head FROM project_sync s JOIN active_projects p ON p.id=s.project_id
        WHERE s.project_id=$1 AND p.repository='factory:managed' AND s.head IS NOT NULL
        AND NOT EXISTS(SELECT 1 FROM project_sync_conflicts c WHERE c.project_id=s.project_id)",
        [project.to_string()],
        |row| row.get(0),
    )
    .optional()?
    .ok_or(StoreError::Invalid(
        "Zuerst den bestätigten Factory-Stand in Sync klären.",
    ))
}
use factory_protocol::project_sync as wire;
use std::{collections::BTreeMap, fs, path::PathBuf, process::Command, time::Duration};

pub(crate) fn state(db: &Connection, id: ProjectId) -> Result<Option<wire::State>> {
    Ok(
        super::project_sync_storage::query(db, "WHERE p.project_id=$1", [id.to_string()])?
            .remove(&id),
    )
}

#[cfg(test)]
#[path = "../../tests/unit/store/project_sync/tests.rs"]
mod tests;

pub(super) fn states(db: &Connection) -> Result<BTreeMap<ProjectId, wire::State>> {
    super::project_sync_storage::query(
        db,
        "WHERE EXISTS(SELECT 1 FROM active_projects a WHERE a.id=p.project_id)",
        [],
    )
}

#[derive(Clone, Default)]
pub(crate) struct Overview {
    states: BTreeMap<ProjectId, wire::State>,
    confirmed: BTreeMap<(RunnerId, ProjectId), (String, u64)>,
}

impl Overview {
    pub(crate) fn header_projects(&self) -> BTreeMap<ProjectId, wire::HeaderProject> {
        self.states
            .iter()
            .map(|(&id, state)| {
                (
                    id,
                    wire::HeaderProject {
                        head: state.head.clone(),
                        conflicted: !state.conflict.is_empty(),
                        integration: state.integration.clone(),
                    },
                )
            })
            .collect()
    }

    pub(super) fn refresh(
        db: &Connection,
        previous: Option<&Self>,
        changed: &std::collections::BTreeSet<ProjectId>,
    ) -> Result<Self> {
        let Some(previous) = previous else {
            return Self::load_receipts(db, states(db)?, None);
        };
        let ids = changed.iter().map(ToString::to_string).collect::<Vec<_>>();
        let states = super::project_sync_storage::query(
            db,
            "WHERE p.project_id=ANY($1::text[])
            AND EXISTS(SELECT 1 FROM active_projects a WHERE a.id=p.project_id)",
            [ids.clone()],
        )?;
        let fresh = Self::load_receipts(db, states, Some(ids))?;
        let mut next = previous.clone();
        next.states.retain(|project, _| !changed.contains(project));
        next.confirmed
            .retain(|(_, project), _| !changed.contains(project));
        next.states.extend(fresh.states);
        next.confirmed.extend(fresh.confirmed);
        Ok(next)
    }

    fn load_receipts(
        db: &Connection,
        states: BTreeMap<ProjectId, wire::State>,
        projects: Option<Vec<String>>,
    ) -> Result<Self> {
        let filter = if projects.is_some() {
            " AND r.project_id=ANY($2::text[])"
        } else {
            ""
        };
        // A receipt belongs to a registration and immutable head, not a timer.
        // The registry fences it by registered_unix_ms; registration deletes
        // old receipts before admitting that Runner again.
        let mut args = vec![1u64.to_value()];
        if let Some(projects) = projects {
            args.push(projects.to_value());
        }
        let mut stmt = db.prepare(&format!(
            "SELECT r.project_id,r.runner_id,r.oid,r.seen_ms FROM project_sync_ready r
            JOIN active_projects p ON p.id=r.project_id WHERE r.seen_ms>=$1{filter}"
        ))?;
        let rows = stmt.query_map(args, |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, u64>(3)?,
            ))
        })?;
        let confirmed = rows
            .map(|row| {
                let (project, runner, oid, seen) = row?;
                Ok((
                    (
                        runner.parse().map_err(|_| StoreError::Internal)?,
                        project.parse().map_err(|_| StoreError::Internal)?,
                    ),
                    (oid, seen),
                ))
            })
            .collect::<Result<_>>()?;
        Ok(Self { states, confirmed })
    }

    pub(crate) fn status(
        &self,
        runner: RunnerId,
        registered: u64,
        active: impl Fn(ProjectId, &str) -> bool,
    ) -> wire::RunnerStatus {
        let mut status = wire::RunnerStatus {
            projects: self.states.len(),
            ..Default::default()
        };
        let key = runner.to_string();
        for (&project, state) in &self.states {
            let blocked = !state.conflict.is_empty()
                || state.blocked.contains_key(&key)
                || state.repairs.contains_key(&key);
            if !blocked
                && self
                    .confirmed
                    .get(&(runner, project))
                    .is_some_and(|(oid, seen)| {
                        *seen >= registered && state.head.as_ref() == Some(oid)
                    })
            {
                continue;
            }
            status.behind += 1;
            status.blocked += usize::from(blocked);
            status.syncing |= !blocked
                && state
                    .head
                    .as_deref()
                    .is_some_and(|head| active(project, head));
        }
        status
    }

    pub(crate) fn projects(
        &self,
        runner: RunnerId,
        registered: u64,
        active: impl Fn(ProjectId, &str) -> bool,
    ) -> BTreeMap<ProjectId, wire::ProjectStatus> {
        self.states
            .iter()
            .map(|(&id, state)| {
                let receipt = self.confirmed.get(&(runner, id));
                let key = runner.to_string();
                let repair_pending = state.repairs.contains_key(&key);
                (
                    id,
                    wire::ProjectStatus {
                        applied: receipt.map(|(oid, _)| oid.clone()),
                        confirmed: !repair_pending
                            && state.conflict.is_empty()
                            && !state.blocked.contains_key(&key)
                            && receipt.is_some_and(|(oid, seen)| {
                                *seen >= registered && state.head.as_ref() == Some(oid)
                            }),
                        syncing: state.head.as_deref().is_some_and(|head| active(id, head)),
                        repair_pending,
                    },
                )
            })
            .collect()
    }
}

const READY_SQL: &str = "SELECT r.runner_id FROM project_sync_ready r
        JOIN (SELECT runner_id,seen_ms FROM live_automatic_runners
            UNION ALL SELECT w.runner_id,c.seen_ms FROM factory_merger_workers w
                JOIN automatic_runner_contacts c ON c.runner_id=w.runner_id WHERE w.runner_id=$4) a ON a.runner_id=r.runner_id
         WHERE r.project_id=$1 AND r.oid=$2 AND r.seen_ms>0 AND a.seen_ms>=$3
         AND NOT EXISTS(SELECT 1 FROM project_sync_conflicts c WHERE c.project_id=r.project_id)
         AND NOT EXISTS(SELECT 1 FROM project_sync_runner_state s
             WHERE s.project_id=r.project_id AND s.runner_key=r.runner_id
                 AND (s.blocked_reason IS NOT NULL OR s.repair_request IS NOT NULL))
         AND ($4::text IS NULL OR r.runner_id=$4) ORDER BY r.runner_id NULLS FIRST";

pub(super) fn ready(
    db: &Connection,
    id: ProjectId,
    runner: Option<RunnerId>,
    oid: &str,
) -> Result<Vec<RunnerId>> {
    let mut stmt = db.prepare(READY_SQL)?;
    let rows = stmt.query_map(
        params![
            id.to_string(),
            oid,
            super::super::unix_ms().saturating_sub(RUNNER_LEASE_MS),
            runner.map(|r| r.to_string())
        ],
        |r| r.get::<_, String>(0),
    )?;
    let runners: Vec<RunnerId> = rows
        .map(|r| r?.parse().map_err(|_| StoreError::Internal))
        .collect::<Result<_>>()?;
    Ok(runners)
}

fn save(db: &Transaction<'_>, id: ProjectId, s: &wire::State) -> Result<()> {
    super::project_sync_storage::save(db, id, s)?;
    db.sync_project_on_commit(id);
    db.wake_sync_on_commit();
    Ok(())
}

pub(super) fn git(repo: &Path, args: &[&str]) -> Result<(bool, String)> {
    git_env(repo, args, &[])
}

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/store/project_sync/support/commit_distance.rs"
));

pub(super) fn commit_distance_result(
    repo: &Path,
    copy: &str,
    head: &str,
) -> std::result::Result<wire::CommitDistance, String> {
    if !valid_git_oid(copy) || !valid_git_oid(head) || copy.len() != head.len() {
        return Err("Git-Abstand: ungültige Commit-ID".into());
    }
    if !repo.join("HEAD").is_file() {
        return Err("Git-Abstand: Factory-Repository fehlt".into());
    }
    if repo.join("shallow").exists() {
        return Err("Git-Abstand: Repository enthält nur einen Teil der Historie".into());
    }
    let text = super::read_observations::git_output_result(
        repo,
        &[
            "--no-replace-objects",
            "rev-list",
            "--left-right",
            "--count",
            &format!("{copy}...{head}"),
            "--",
        ],
    )?;
    let invalid = || "Git-Abstand: ungültige rev-list-Ausgabe".to_owned();
    let (ahead, behind) = text.trim().split_once('\t').ok_or_else(invalid)?;
    Ok(wire::CommitDistance {
        ahead: ahead.parse().map_err(|_| invalid())?,
        behind: behind.parse().map_err(|_| invalid())?,
    })
}

pub(super) fn git_command(repo: &Path) -> Command {
    let mut command = Command::new("git");
    for (key, _) in std::env::vars_os().filter(|(k, _)| k.to_string_lossy().starts_with("GIT_")) {
        command.env_remove(key);
    }
    // Rust filesystem paths can be verbatim Win32 paths; Git's MSYS parser
    // needs ordinary drive/UNC syntax, also for the working directory.
    let directory = factory_platform::git_path(repo)
        .map(|path| PathBuf::from(path.as_ref()))
        .unwrap_or_else(|_| repo.to_path_buf());
    command.current_dir(directory);
    #[cfg(windows)]
    command.args(["-c", "core.longpaths=true"]);
    command.env("GIT_CONFIG_NOSYSTEM", "1").env(
        "GIT_CONFIG_GLOBAL",
        if cfg!(windows) { "NUL" } else { "/dev/null" },
    );
    command
}

fn git_env(repo: &Path, args: &[&str], env: &[(&str, &str)]) -> Result<(bool, String)> {
    let output = git_output(repo, args, env)?;
    Ok((
        output.status.success(),
        String::from_utf8_lossy(&output.stdout).trim().into(),
    ))
}

fn git_output(repo: &Path, args: &[&str], env: &[(&str, &str)]) -> Result<std::process::Output> {
    let started = crate::unix_ms();
    let flags = [
        "-c",
        "core.hooksPath=/dev/null",
        "-c",
        "gc.auto=0",
        "-c",
        "transfer.fsckObjects=true",
    ];
    let mut command = git_command(repo);
    command
        .env("GIT_AUTHOR_NAME", "YoloForge")
        .env("GIT_AUTHOR_EMAIL", "factory@yoloforge.invalid")
        .env("GIT_COMMITTER_NAME", "YoloForge")
        .env("GIT_COMMITTER_EMAIL", "factory@yoloforge.invalid")
        .envs(env.iter().copied())
        .args(flags)
        .args(args);
    // Factory repositories are keyed by project UUID, not a local-copy path.
    let project = repo
        .file_name()
        .and_then(|name| name.to_str())
        .and_then(|name| name.parse::<factory_core::ProjectId>().ok())
        .map(|project| project.to_string());
    let output = factory_platform::process::output_observed(
        &mut command,
        Duration::from_secs(120),
        project.as_deref(),
    );
    super::git_journal::record(
        repo,
        &flags
            .into_iter()
            .chain(args.iter().copied())
            .collect::<Vec<_>>(),
        started,
        &output,
    );
    output.map_err(|_| StoreError::Internal)
}

// Both a real conflict and invalid merge-tree arguments can return exit 1.
// Conflicts/non-ancestry are normal results; diagnostics on stderr indicate a
// failed invocation and must not be relabeled as an agent-resolvable conflict.
// Never turn a broken Git invocation into an invitation to start a model.
fn merge_succeeded(output: &std::process::Output) -> Result<bool> {
    match output.status.code() {
        Some(0) => Ok(true),
        Some(1) if output.stderr.is_empty() => Ok(false),
        _ => Err(StoreError::Invalid(
            "Git-Merge konnte nicht ausgeführt werden; Git-Protokoll prüfen",
        )),
    }
}

pub(super) fn checked(repo: &Path, args: &[&str]) -> Result<String> {
    let (ok, out) = git(repo, args)?;
    if ok {
        Ok(out)
    } else {
        Err(StoreError::Invalid(
            "Git-Projektstand konnte nicht synchronisiert werden",
        ))
    }
}

pub(super) fn keep(repo: &Path, oid: &str) -> Result<()> {
    if !valid_git_oid(oid) || checked(repo, &["cat-file", "-t", oid])? != "commit" {
        return Err(StoreError::Invalid("Ungültiger Basiscommit"));
    }
    checked(
        repo,
        &["update-ref", &format!("refs/factory/commits/{oid}"), oid],
    )?;
    Ok(())
}

pub(super) fn ancestor(repo: &Path, left: &str, right: &str) -> Result<bool> {
    if left == right {
        return Ok(true);
    }
    merge_succeeded(&git_output(
        repo,
        &["merge-base", "--is-ancestor", left, right],
        &[],
    )?)
}

fn evaluate(_repo: &Path, s: &mut wire::State, _now: u64) -> Result<()> {
    let mut tips = s
        .observed
        .iter()
        .filter(|(key, tip)| s.replace.get(*key) != Some(*tip))
        .map(|(_, oid)| oid.clone())
        .collect::<Vec<_>>();
    if let Some(head) = &s.head {
        tips.push(head.clone());
    }
    tips.sort();
    tips.dedup();
    if tips.len() == 1 {
        s.head = tips.first().cloned();
    }
    s.conflict = if tips.len() > 1 { tips } else { Vec::new() };
    Ok(())
}

pub(super) fn merge_tips(repo: &Path, base: &str, tips: &[String]) -> Result<Option<String>> {
    let mut merged = base.to_owned();
    for tip in tips {
        if ancestor(repo, tip, &merged)? {
            continue;
        }
        if ancestor(repo, &merged, tip)? {
            merged = tip.clone();
            continue;
        }
        // A conflict belongs to the project Merger, never to another Git trial.
        let output = git_output(repo, &["merge-tree", "--write-tree", &merged, tip], &[])?;
        if !merge_succeeded(&output)? {
            return Ok(None);
        }
        let text = String::from_utf8_lossy(&output.stdout);
        let tree = text.trim();
        if !valid_git_oid(tree) {
            return Err(StoreError::Invalid(
                "Git-Merge hat keinen gültigen Ergebnisbaum geliefert",
            ));
        }
        merged = merge_commit(repo, tree, &merged, tip)?;
    }
    Ok(Some(merged))
}

fn merge_commit(repo: &Path, tree: &str, left: &str, right: &str) -> Result<String> {
    // Reproducible commits also make retries after a stale DB claim harmless.
    let timestamp = [left, right]
        .into_iter()
        .map(|parent| {
            checked(repo, &["show", "-s", "--format=%ct", parent])?
                .parse::<i64>()
                .map_err(|_| StoreError::Internal)
        })
        .collect::<Result<Vec<_>>>()?
        .into_iter()
        .max()
        .unwrap_or(0)
        .saturating_add(1);
    let date = format!("@{timestamp} +0000");
    let (ok, commit) = git_env(
        repo,
        &[
            "commit-tree",
            tree,
            "-p",
            left,
            "-p",
            right,
            "-m",
            "Merge Factory project bases",
        ],
        &[("GIT_AUTHOR_DATE", &date), ("GIT_COMMITTER_DATE", &date)],
    )?;
    if !ok || !valid_git_oid(&commit) {
        return Err(StoreError::Internal);
    }
    Ok(commit)
}

fn project(db: &Connection, id: ProjectId) -> Result<Project> {
    super::relational::load_project(db, id)
}

fn mark_managed(db: &Transaction<'_>, mut project: Project, state: &wire::State) -> Result<()> {
    if project.repository == "factory:managed" || state.head.is_none() || !state.conflict.is_empty()
    {
        return Ok(());
    }
    // Keep old locations and setup data intact for already issued commands.
    if super::work::absolute_runner_path(&project.repository) {
        if let Some(setup) = &project.setup {
            project
                .mirrors
                .entry(setup.runner_id)
                .or_insert_with(|| ProjectMirror {
                    path: project.repository.clone(),
                });
        }
    }
    project.repository = "factory:managed".into();
    project.revision.0 = project
        .revision
        .0
        .checked_add(1)
        .ok_or(StoreError::Internal)?;
    super::relational::save_project(db, &project)?;
    event(db, "project.updated", project.id.to_string(), &project)
}

fn sources(p: &Project, runner: RunnerId, state: wire::State) -> wire::Project {
    RunnerSources {
        id: p.id,
        branch: p.base_branch.clone(),
        repository: p.repository.clone(),
        binding: p
            .runner_bindings
            .get(&runner)
            .map(|b| b.repository_path.clone()),
        mirror: p.mirrors.get(&runner).map(|m| m.path.clone()),
        setup: p
            .setup
            .as_ref()
            .filter(|s| s.runner_id == runner)
            .map(|s| s.repository_source.clone()),
        unassigned: p.setup.is_none() && p.runner_bindings.is_empty() && p.mirrors.is_empty(),
    }
    .resolve(state)
}

struct RunnerSources {
    id: ProjectId,
    branch: String,
    repository: String,
    binding: Option<String>,
    mirror: Option<String>,
    setup: Option<String>,
    unassigned: bool,
}

impl RunnerSources {
    fn resolve(self, state: wire::State) -> wire::Project {
        let authoritative = state.head.is_some() && state.conflict.is_empty();
        let mut local = Vec::new();
        if let Some(path) = self
            .binding
            .filter(|path| super::work::absolute_runner_path(path))
        {
            local.push(path);
        }
        if let Some(path) = self.mirror {
            local.push(path);
        }
        if super::work::absolute_runner_path(&self.repository) && self.setup.is_some() {
            local.push(self.repository.clone());
        }
        local.sort();
        local.dedup();
        let personal = if authoritative {
            std::mem::take(&mut local)
        } else {
            Vec::new()
        };
        wire::Project {
            id: self.id,
            branch: self.branch,
            local,
            legacy: self.setup.filter(|_| !authoritative),
            initialize: !authoritative && self.repository == "factory:managed" && self.unassigned,
            external: (!authoritative && valid_external(&self.repository))
                .then_some(self.repository),
            authoritative,
            personal,
            state,
        }
    }
}

fn missing_bootstrap_evidence(project: &Project, observed: &BTreeMap<String, String>) -> bool {
    if valid_external(&project.repository) && !observed.contains_key("external") {
        return true;
    }
    let setup_runner = project.setup.as_ref().map(|setup| setup.runner_id);
    if super::work::absolute_runner_path(&project.repository) && setup_runner.is_none() {
        return true;
    }
    project
        .runner_bindings
        .keys()
        .copied()
        .chain(project.mirrors.keys().copied())
        .chain(setup_runner)
        .any(|runner| {
            let spec = sources(project, runner, wire::State::default());
            spec.local.iter().any(|path| {
                !observed.contains_key(&format!(
                    "{runner}/local/{:x}",
                    Sha256::digest(path.as_bytes())
                ))
            }) || (spec.legacy.is_some()
                && spec.local.is_empty()
                && !observed.contains_key(&format!("{runner}/legacy")))
        })
}

fn evaluate_bootstrap(
    repo: &Path,
    project: &Project,
    state: &mut wire::State,
    now: u64,
) -> Result<()> {
    let defer = state.head.is_none() && missing_bootstrap_evidence(project, &state.observed);
    evaluate(repo, state, now)?;
    if defer {
        state.head = None;
    }
    Ok(())
}

fn valid_external(url: &str) -> bool {
    url.starts_with("https://") || url.starts_with("ssh://") || url.starts_with("git@")
}

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/store/project_sync/support/impl_Store.rs"
));

mod operations;
