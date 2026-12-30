use super::*;
use crate::database::ToValue;

pub(super) fn confirmed_checkout_base(db: &Connection, project: ProjectId) -> Result<String> {
    db.query_row("SELECT s.head FROM project_sync s JOIN active_projects p ON p.id=s.project_id
        WHERE s.project_id=$1 AND p.repository='factory:managed' AND s.head IS NOT NULL
        AND NOT EXISTS(SELECT 1 FROM project_sync_conflicts c WHERE c.project_id=s.project_id)",
        [project.to_string()], |row| row.get(0)).optional()?
        .ok_or(StoreError::Invalid("Zuerst den bestätigten Factory-Stand in Sync klären."))
}
use factory_protocol::project_sync as wire;
use std::{collections::BTreeMap, fs, path::PathBuf, process::Command, time::Duration};

pub(crate) fn state(db: &Connection, id: ProjectId) -> Result<Option<wire::State>> {
    Ok(super::project_sync_storage::query(db,"WHERE p.project_id=$1",[id.to_string()])?.remove(&id))
}

#[cfg(test)]
#[path = "../../tests/unit/store/project_sync/tests.rs"]
mod tests;

pub(super) fn states(db: &Connection) -> Result<BTreeMap<ProjectId, wire::State>> {
    super::project_sync_storage::query(db,"WHERE EXISTS(SELECT 1 FROM active_projects a WHERE a.id=p.project_id)",[])
}

#[derive(Clone,Default)]
pub(crate) struct Overview {
    states: BTreeMap<ProjectId, wire::State>,
    confirmed: BTreeMap<(RunnerId, ProjectId), (String, u64)>,
}

impl Overview {
    pub(crate) fn header_projects(&self) -> BTreeMap<ProjectId, wire::HeaderProject> {
        self.states.iter().map(|(&id, state)| (id, wire::HeaderProject {
            head: state.head.clone(),
            conflicted: !state.conflict.is_empty(),
            integration: state.integration.clone(),
        })).collect()
    }

    pub(super) fn refresh(db:&Connection, previous:Option<&Self>, changed:&std::collections::BTreeSet<ProjectId>) -> Result<Self> {
        let Some(previous)=previous else {return Self::load_receipts(db,states(db)?,None);};
        let ids=changed.iter().map(ToString::to_string).collect::<Vec<_>>();
        let states=super::project_sync_storage::query(db,"WHERE p.project_id=ANY($1::text[])
            AND EXISTS(SELECT 1 FROM active_projects a WHERE a.id=p.project_id)",[ids.clone()])?;
        let fresh=Self::load_receipts(db,states,Some(ids))?;
        let mut next=previous.clone();
        next.states.retain(|project,_|!changed.contains(project));
        next.confirmed.retain(|(_,project),_|!changed.contains(project));
        next.states.extend(fresh.states);
        next.confirmed.extend(fresh.confirmed);
        Ok(next)
    }

    fn load_receipts(db: &Connection, states: BTreeMap<ProjectId, wire::State>, projects: Option<Vec<String>>) -> Result<Self> {
        let filter = if projects.is_some() { " AND r.project_id=ANY($2::text[])" } else { "" };
        // A receipt belongs to a registration and immutable head, not a timer.
        // The registry fences it by registered_unix_ms; registration deletes
        // old receipts before admitting that Runner again.
        let mut args = vec![1u64.to_value()];
        if let Some(projects) = projects { args.push(projects.to_value()); }
        let mut stmt = db.prepare(&format!("SELECT r.project_id,r.runner_id,r.oid,r.seen_ms FROM project_sync_ready r
            JOIN active_projects p ON p.id=r.project_id WHERE r.seen_ms>=$1{filter}"))?;
        let rows = stmt.query_map(args, |r| Ok((
            r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, u64>(3)?,
        )))?;
        let confirmed = rows.map(|row| {
            let (project, runner, oid, seen) = row?;
            Ok(((runner.parse().map_err(|_| StoreError::Internal)?,
                project.parse().map_err(|_| StoreError::Internal)?), (oid, seen)))
        }).collect::<Result<_>>()?;
        Ok(Self { states, confirmed })
    }

    pub(crate) fn status(&self, runner: RunnerId, registered: u64, active: impl Fn(ProjectId, &str) -> bool) -> wire::RunnerStatus {
        let mut status = wire::RunnerStatus { projects: self.states.len(), ..Default::default() };
        let key = runner.to_string();
        for (&project, state) in &self.states {
            let blocked = !state.conflict.is_empty() || state.blocked.contains_key(&key) || state.repairs.contains_key(&key);
            if !blocked && self.confirmed.get(&(runner, project)).is_some_and(|(oid, seen)|
                *seen >= registered && state.head.as_ref() == Some(oid))
            {
                continue;
            }
            status.behind += 1;
            status.blocked += usize::from(blocked);
            status.syncing |= !blocked && state.head.as_deref().is_some_and(|head| active(project, head));
        }
        status
    }

    pub(crate) fn projects(&self, runner: RunnerId, registered: u64,
        active: impl Fn(ProjectId, &str) -> bool,
    ) -> BTreeMap<ProjectId, wire::ProjectStatus> {
        self.states.iter().map(|(&id, state)| {
            let receipt = self.confirmed.get(&(runner, id));
            let key = runner.to_string();
            let repair_pending = state.repairs.contains_key(&key);
            (id, wire::ProjectStatus {
                applied: receipt.map(|(oid, _)| oid.clone()),
                confirmed: !repair_pending && state.conflict.is_empty() && !state.blocked.contains_key(&key)
                    && receipt.is_some_and(|(oid, seen)| *seen >= registered && state.head.as_ref() == Some(oid)),
                syncing: state.head.as_deref().is_some_and(|head| active(id, head)),
                repair_pending,
            })
        }).collect()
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

pub(super) fn ready(db: &Connection, id: ProjectId, runner: Option<RunnerId>, oid: &str) -> Result<Vec<RunnerId>> {
    let mut stmt = db.prepare(READY_SQL)?;
    let rows = stmt.query_map(params![id.to_string(), oid, super::super::unix_ms().saturating_sub(RUNNER_LEASE_MS), runner.map(|r|r.to_string())], |r| r.get::<_, String>(0))?;
    let runners: Vec<RunnerId> = rows.map(|r| r?.parse().map_err(|_| StoreError::Internal)).collect::<Result<_>>()?;
    Ok(runners)
}

fn save(db: &Transaction<'_>, id: ProjectId, s: &wire::State) -> Result<()> {
    super::project_sync_storage::save(db,id,s)?;
    db.sync_project_on_commit(id);
    db.wake_sync_on_commit();
    Ok(())
}

pub(super) fn git(repo: &Path, args: &[&str]) -> Result<(bool, String)> {
    git_env(repo, args, &[])
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/store/project_sync/support/commit_distance.rs"));

pub(super) fn commit_distance_result(repo: &Path, copy: &str, head: &str) -> std::result::Result<wire::CommitDistance, String> {
    if !valid_git_oid(copy) || !valid_git_oid(head) || copy.len() != head.len()
        { return Err("Git-Abstand: ungültige Commit-ID".into()); }
    if !repo.join("HEAD").is_file() { return Err("Git-Abstand: Factory-Repository fehlt".into()); }
    if repo.join("shallow").exists() { return Err("Git-Abstand: Repository enthält nur einen Teil der Historie".into()); }
    let text = super::read_observations::git_output_result(repo, &["--no-replace-objects", "rev-list", "--left-right", "--count",
        &format!("{copy}...{head}"), "--"])?;
    let invalid = || "Git-Abstand: ungültige rev-list-Ausgabe".to_owned();
    let (ahead, behind) = text.trim().split_once('\t').ok_or_else(invalid)?;
    Ok(wire::CommitDistance { ahead: ahead.parse().map_err(|_|invalid())?,
        behind: behind.parse().map_err(|_|invalid())? })
}

pub(super) fn git_command(repo: &Path) -> Command {
    let mut command = Command::new("git");
    for (key, _) in std::env::vars_os().filter(|(k,_)| k.to_string_lossy().starts_with("GIT_")) {
        command.env_remove(key);
    }
    // Rust filesystem paths can be verbatim Win32 paths; Git's MSYS parser
    // needs ordinary drive/UNC syntax, also for the working directory.
    let directory=factory_platform::git_path(repo)
        .map(|path|PathBuf::from(path.as_ref())).unwrap_or_else(|_|repo.to_path_buf());
    command.current_dir(directory);
    #[cfg(windows)]
    command.args(["-c","core.longpaths=true"]);
    command.env("GIT_CONFIG_NOSYSTEM", "1").env("GIT_CONFIG_GLOBAL", if cfg!(windows) { "NUL" } else { "/dev/null" });
    command
}

fn git_env(repo: &Path, args: &[&str], env: &[(&str, &str)]) -> Result<(bool, String)> {
    let output=git_output(repo,args,env)?;
    Ok((output.status.success(), String::from_utf8_lossy(&output.stdout).trim().into()))
}

fn git_output(repo: &Path, args: &[&str], env: &[(&str, &str)]) -> Result<std::process::Output> {
    let started=crate::unix_ms();
    let flags=["-c", "core.hooksPath=/dev/null", "-c", "gc.auto=0", "-c", "transfer.fsckObjects=true"];
    let mut command=git_command(repo);
    command.env("GIT_AUTHOR_NAME", "YoloForge").env("GIT_AUTHOR_EMAIL", "factory@yoloforge.invalid")
        .env("GIT_COMMITTER_NAME", "YoloForge").env("GIT_COMMITTER_EMAIL", "factory@yoloforge.invalid")
        .envs(env.iter().copied())
        .args(flags).args(args);
    let output=factory_platform::process::output(&mut command,Duration::from_secs(120));
    super::git_journal::record(repo,&flags.into_iter().chain(args.iter().copied()).collect::<Vec<_>>(),started,&output);
    output.map_err(|_| StoreError::Internal)
}

// Both a real conflict and invalid merge-tree arguments can return exit 1.
// Conflicts/non-ancestry are normal results; diagnostics on stderr indicate a
// failed invocation and must not be relabeled as an agent-resolvable conflict.
// Never turn a broken Git invocation into an invitation to start a model.
fn merge_succeeded(output: &std::process::Output) -> Result<bool> {
    match output.status.code() {
        Some(0)=>Ok(true),
        Some(1) if output.stderr.is_empty()=>Ok(false),
        _=>Err(StoreError::Invalid("Git-Merge konnte nicht ausgeführt werden; Git-Protokoll prüfen")),
    }
}

pub(super) fn checked(repo: &Path, args: &[&str]) -> Result<String> {
    let (ok, out) = git(repo, args)?;
    if ok { Ok(out) } else { Err(StoreError::Invalid("Git-Projektstand konnte nicht synchronisiert werden")) }
}

pub(super) fn keep(repo: &Path, oid: &str) -> Result<()> {
    if !valid_git_oid(oid) || checked(repo, &["cat-file", "-t", oid])? != "commit" {
        return Err(StoreError::Invalid("Ungültiger Basiscommit"));
    }
    checked(repo, &["update-ref", &format!("refs/factory/commits/{oid}"), oid])?;
    Ok(())
}

pub(super) fn ancestor(repo: &Path, left: &str, right: &str) -> Result<bool> {
    if left==right {return Ok(true);}
    merge_succeeded(&git_output(repo,&["merge-base","--is-ancestor",left,right],&[])?)
}

fn evaluate(_repo: &Path, s: &mut wire::State, _now: u64) -> Result<()> {
    let mut tips = s.observed.iter().filter(|(key, tip)| s.replace.get(*key) != Some(*tip))
        .map(|(_, oid)| oid.clone()).collect::<Vec<_>>();
    if let Some(head) = &s.head { tips.push(head.clone()); }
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
        if ancestor(repo, tip, &merged)? { continue; }
        if ancestor(repo, &merged, tip)? {
            merged = tip.clone();
            continue;
        }
        // A conflict belongs to the project Merger, never to another Git trial.
        let output = git_output(repo, &["merge-tree", "--write-tree", &merged, tip], &[])?;
        if !merge_succeeded(&output)? { return Ok(None); }
        let text = String::from_utf8_lossy(&output.stdout);
        let tree = text.trim();
        if !valid_git_oid(tree) {return Err(StoreError::Invalid("Git-Merge hat keinen gültigen Ergebnisbaum geliefert"));}
        merged = merge_commit(repo, tree, &merged, tip)?;
    }
    Ok(Some(merged))
}

fn merge_commit(repo: &Path, tree: &str, left: &str, right: &str) -> Result<String> {
    // Reproducible commits also make retries after a stale DB claim harmless.
    let timestamp = [left, right].into_iter().map(|parent| {
        checked(repo, &["show", "-s", "--format=%ct", parent])?
            .parse::<i64>().map_err(|_| StoreError::Internal)
    }).collect::<Result<Vec<_>>>()?.into_iter().max().unwrap_or(0).saturating_add(1);
    let date = format!("@{timestamp} +0000");
    let (ok, commit) = git_env(repo, &["commit-tree", tree, "-p", left, "-p", right,
        "-m", "Merge Factory project bases"], &[("GIT_AUTHOR_DATE", &date), ("GIT_COMMITTER_DATE", &date)])?;
    if !ok || !valid_git_oid(&commit) { return Err(StoreError::Internal); }
    Ok(commit)
}

fn project(db: &Connection, id: ProjectId) -> Result<Project> {
    super::relational::load_project(db,id)
}

fn mark_managed(db: &Transaction<'_>, mut project: Project, state: &wire::State) -> Result<()> {
    if project.repository == "factory:managed" || state.head.is_none() || !state.conflict.is_empty() {
        return Ok(());
    }
    // Keep old locations and setup data intact for already issued commands.
    if super::work::absolute_runner_path(&project.repository) {
        if let Some(setup) = &project.setup {
            project.mirrors.entry(setup.runner_id).or_insert_with(|| ProjectMirror { path: project.repository.clone() });
        }
    }
    project.repository = "factory:managed".into();
    project.revision.0 = project.revision.0.checked_add(1).ok_or(StoreError::Internal)?;
    super::relational::save_project(db, &project)?;
    event(db, "project.updated", project.id.to_string(), &project)
}

fn sources(p: &Project, runner: RunnerId, state: wire::State) -> wire::Project {
    RunnerSources {
        id:p.id,branch:p.base_branch.clone(),repository:p.repository.clone(),
        binding:p.runner_bindings.get(&runner).map(|b|b.repository_path.clone()),
        mirror:p.mirrors.get(&runner).map(|m|m.path.clone()),
        setup:p.setup.as_ref().filter(|s|s.runner_id==runner).map(|s|s.repository_source.clone()),
        unassigned:p.setup.is_none() && p.runner_bindings.is_empty() && p.mirrors.is_empty(),
    }.resolve(state)
}

struct RunnerSources {
    id:ProjectId,branch:String,repository:String,
    binding:Option<String>,mirror:Option<String>,setup:Option<String>,unassigned:bool,
}

impl RunnerSources {
    fn resolve(self, state:wire::State)->wire::Project {
    let authoritative = state.head.is_some() && state.conflict.is_empty();
    let mut local = Vec::new();
    if let Some(path) = self.binding.filter(|path| super::work::absolute_runner_path(path)) {
        local.push(path);
    }
    if let Some(path) = self.mirror { local.push(path); }
    if super::work::absolute_runner_path(&self.repository) && self.setup.is_some() {
        local.push(self.repository.clone());
    }
    local.sort();
    local.dedup();
    let personal = if authoritative { std::mem::take(&mut local) } else { Vec::new() };
    wire::Project {
        id: self.id, branch: self.branch, local,
        legacy: self.setup.filter(|_| !authoritative),
        initialize: !authoritative && self.repository == "factory:managed" && self.unassigned,
        external: (!authoritative && valid_external(&self.repository)).then_some(self.repository),
        authoritative, personal,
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
    project.runner_bindings.keys().copied().chain(project.mirrors.keys().copied())
        .chain(setup_runner).any(|runner| {
            let spec = sources(project, runner, wire::State::default());
            spec.local.iter().any(|path| !observed.contains_key(&format!(
                "{runner}/local/{:x}", Sha256::digest(path.as_bytes()))))
                || (spec.legacy.is_some() && spec.local.is_empty()
                    && !observed.contains_key(&format!("{runner}/legacy")))
        })
}

fn evaluate_bootstrap(repo: &Path, project: &Project, state: &mut wire::State, now: u64) -> Result<()> {
    let defer = state.head.is_none() && missing_bootstrap_evidence(project, &state.observed);
    evaluate(repo, state, now)?;
    if defer { state.head = None; }
    Ok(())
}

fn valid_external(url: &str) -> bool {
    url.starts_with("https://") || url.starts_with("ssh://") || url.starts_with("git@")
}

impl Store {
    pub(super) fn verify_git_root(&self, root: &Path) -> anyhow::Result<()> {
        let mut db_lease = self.0.read().map_err(|_| anyhow::anyhow!("Cannot verify Factory Git storage"))?;
        let db = db_lease.read_transaction()?;
        // A cutover is explicit startup maintenance, not a scheduler query.
        // Read a bounded page and also check the complete object graph in each copied store.
        let mut cursor = String::new();
        loop {
            let projects = db.prepare("SELECT project_id,head FROM project_sync WHERE project_id>$1 ORDER BY project_id LIMIT 32")?
                .query_map([&cursor], |row| Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?)))?
                .collect::<pg::Result<Vec<_>>>()?;
            if projects.is_empty() { break; }
            for (project, head) in projects {
                let repo = root.join(&project);
                let mut oid_cursor = String::new();
                let mut first = true;
                loop {
                    let oids = db.prepare("SELECT oid FROM (
                        SELECT head AS oid FROM project_sync WHERE project_id=$1 AND head>$2
                        UNION SELECT observed_oid FROM project_sync_sources WHERE project_id=$1 AND observed_oid>$2
                        UNION SELECT replaced_oid FROM project_sync_sources WHERE project_id=$1 AND replaced_oid>$2
                        UNION SELECT oid FROM project_sync_conflicts WHERE project_id=$1 AND oid>$2
                        UNION SELECT oid FROM project_integrations WHERE project_id=$1 AND oid>$2
                        UNION SELECT resolution_oid FROM project_integrations WHERE project_id=$1 AND resolution_oid>$2
                        UNION SELECT result_oid FROM project_integrations WHERE project_id=$1 AND result_oid>$2
                    ) commits ORDER BY oid LIMIT 128")?.query_map(params![project,oid_cursor], |r| r.get::<_, String>(0))?
                        .collect::<pg::Result<Vec<_>>>()?;
                    if oids.is_empty() { break; }
                    if first {
                        first = false;
                        anyhow::ensure!(git(&repo, &["rev-parse", "--is-bare-repository"]).ok() == Some((true,"true".into())),
                            "Cannot switch Factory Git storage: copy the bare repository to {}", repo.display());
                    }
                    for oid in oids {
                        let pin = format!("refs/factory/commits/{oid}");
                        anyhow::ensure!(valid_git_oid(&oid) && git(&repo, &["rev-parse", "--verify", &pin]).ok() == Some((true, oid.clone())),
                            "Cannot switch Factory Git storage: {} lacks retained commit {oid}", repo.display());
                        oid_cursor = oid;
                    }
                }
                if head.is_some() || !first {
                    anyhow::ensure!(git(&repo, &["fsck", "--full", "--no-dangling"]).is_ok_and(|(ok, _)| ok),
                        "Cannot switch Factory Git storage: copy and verify {}", repo.display());
                }
                cursor = project;
            }
        }
        Ok(())
    }

    pub(crate) fn repair_sync(&self, id: ProjectId, input: wire::Repair) -> Result<wire::State> {
        if input.runners.len() > 128 {
            return Err(StoreError::Invalid("Zu viele Runner für einen Sync-Auftrag"));
        }
        let result = self.mutate(input.request_id, &format!("project.sync.repair/{id}"), &input, |db| {
            let config = project(db, id)?;
            let mut s = state(db, id)?.ok_or(StoreError::NotFound)?;
            // Live queue/target activity is read metadata, not part of a repair
            // receipt. Never duplicate it into historical request storage.
            s.integration=Default::default();
            s.local_targets=Default::default();
            if s.revision != input.revision { return Err(StoreError::WorkConflict); }
            let head = if s.head.is_none() && s.conflict.is_empty() && input.selected.is_some() {
                input.selected.clone().filter(|oid| s.observed.values().any(|tip| tip == oid))
            } else if s.conflict.is_empty() {
                if input.selected.is_some() { return Err(StoreError::WorkConflict); }
                s.head.clone()
            } else {
                Some(input.selected.clone().filter(|oid| s.conflict.contains(oid))
                    .ok_or(StoreError::Invalid("In Sync ausdrücklich eine gespeicherte Projektquelle auswählen"))?)
            }
                .ok_or(StoreError::Invalid("Noch kein gespeicherter Projektstand vorhanden"))?;
            let repo = self.sync_repo(id, &head)?;
            keep(&repo, &head)?;
            for (source, tip) in &s.observed {
                if tip != &head { s.replace.insert(source.clone(), tip.clone()); }
            }
            s.head = Some(head);
            s.conflict.clear();
            for runner in &input.runners {
                let key = runner.to_string();
                // This job supersedes the earlier checkout attempt. Keep the queue
                // as the readiness blocker and surface any newly reported failure.
                s.blocked.remove(&key);
                s.repairs.insert(key.clone(), input.request_id);
                db.execute("DELETE FROM project_sync_ready WHERE project_id=$1 AND runner_id=$2",
                    params![id.to_string(), key])?;
            }
            s.revision=s.revision.checked_add(1).ok_or(StoreError::Internal)?;
            save(db, id, &s)?;
            mark_managed(db, config, &s)?;
            append_event(db, "project.sync", &id.to_string(), &s.revision)?;
            Ok(s)
        });
        if result.is_ok() { self.wake_scheduler(); }
        result
    }

    pub(crate) fn complete_sync_repair(&self, runner: RunnerId, id: ProjectId, input: wire::RepairReceipt) -> Result<()> {
        let mut connection = self.0.get().map_err(|_| StoreError::Internal)?;
        let db = connection.transaction()?;
        project(&db, id)?;
        let mut s = state(&db, id)?.ok_or(StoreError::NotFound)?;
        if s.head.as_deref() != Some(&input.oid) || !s.conflict.is_empty() { return Err(StoreError::WorkConflict); }
        if !s.repairs.contains_key(&runner.to_string()) {
            // A replay of an old successful receipt must not refresh readiness
            // or clear a failure reported after that job finished.
            return Ok(());
        }
        if let Some(request) = s.repairs.get(&runner.to_string()) {
            if *request != input.request_id { return Err(StoreError::WorkConflict); }
            s.repairs.remove(&runner.to_string());
            s.blocked.remove(&runner.to_string());
            s.revision=s.revision.checked_add(1).ok_or(StoreError::Internal)?;
            save(&db, id, &s)?;
            append_event(&db, "project.sync", &id.to_string(), &s.revision)?;
        }
        db.execute("INSERT INTO project_sync_ready VALUES($1,$2,$3,$4) ON CONFLICT(project_id,runner_id) DO UPDATE SET oid=excluded.oid,seen_ms=excluded.seen_ms",
            params![id.to_string(), runner.to_string(), input.oid, super::super::unix_ms()])?;
        db.commit()?;
        self.wake_scheduler();
        Ok(())
    }
    pub(crate) fn project_sync_status(&self, project: ProjectId) -> Result<(Option<wire::State>, Overview, bool)> {
        let mut db = self.0.read().map_err(|_| StoreError::Internal)?;
        let tx = db.read_transaction()?;
        let state = state(&tx, project)?;
        let overview = Overview::load_receipts(&tx, state.clone().map(|state| (project, state)).into_iter().collect(), Some(vec![project.to_string()]))?;
        let requires_input = super::project_sync_storage::requires_input(&tx, project)?;
        tx.commit()?;
        Ok((state, overview, requires_input))
    }
    pub(super) fn sync_repo(&self, id: ProjectId, oid: &str) -> Result<PathBuf> {
        let repo = self.2.join(id.to_string());
        fs::create_dir_all(&repo).map_err(|_| StoreError::Internal)?;
        if !repo.join("HEAD").is_file() {
            checked(&repo, &["init", "--bare", if oid.len() == 64 { "--object-format=sha256" } else { "--object-format=sha1" }])?;
        }
        Ok(repo)
    }

    pub(crate) fn git_transport_repository(&self, id: ProjectId, format: &str) -> Result<PathBuf> {
        if !matches!(format,"sha1"|"sha256") {return Err(StoreError::Invalid("Ungültiges Git-Objektformat"));}
        let mut db_lease=self.0.read().map_err(|_|StoreError::Internal)?;
        let db=db_lease.read_transaction().map_err(|_|StoreError::Internal)?;
        let head=db.query_row("SELECT s.head FROM active_projects p LEFT JOIN project_sync s ON s.project_id=p.id
            WHERE p.id=$1",[id.to_string()],|r|r.get::<_,Option<String>>(0))
            .optional()?.ok_or(StoreError::NotFound)?
            .unwrap_or_else(||"0".repeat(if format=="sha256" {64} else {40}));
        drop(db);
        drop(db_lease);
        // Only resolves/initializes the normal project object store. Git's own
        // HTTP backend negotiates and streams directly; no exported copy/cache.
        self.sync_repo(id,&head)
    }

    pub(crate) fn sync_comparison<'a>(&self, id: ProjectId, head: &str,
        commits: impl IntoIterator<Item = &'a str>) -> wire::CommitComparison {
        let commits = commits.into_iter().filter(|oid| *oid != head)
            .collect::<std::collections::BTreeSet<_>>();
        let observations = commits.iter().map(|oid|
            ((*oid).to_owned(),self.distance_observation(id,head,oid))).collect();
        let errors = commits.iter().filter_map(|oid|
            self.distance_error(id,head,oid).map(|error|((*oid).to_owned(),error))).collect();
        let distances = commits.into_iter()
            .filter_map(|oid| self.observed_distance(id, head, oid).map(|distance| (oid.to_owned(), distance)))
            .collect();
        wire::CommitComparison { head: head.into(), distances, observations, errors }
    }

    pub(crate) fn sync_projects(&self, runner: RunnerId) -> Result<Vec<wire::Project>> {
        let mut db_lease = self.0.read().map_err(|_| StoreError::Internal)?;
        let db = db_lease.read_transaction().map_err(|_| StoreError::Internal)?;
        // Only this runner's paths may leave the Factory. Bootstrap, however,
        // must account for assignments to every runner.
        let projects=db.prepare("SELECT p.id,p.base_branch,p.repository,b.repository_path,m.path,
            CASE WHEN s.runner_id=$1 THEN s.repository_source END,
            s.project_id IS NULL AND NOT EXISTS(SELECT 1 FROM project_runner_bindings WHERE project_id=p.id)
                AND NOT EXISTS(SELECT 1 FROM project_mirrors WHERE project_id=p.id)
            FROM projects p LEFT JOIN project_setups s ON s.project_id=p.id
            LEFT JOIN project_runner_bindings b ON b.project_id=p.id AND b.runner_id=$1
            LEFT JOIN project_mirrors m ON m.project_id=p.id AND m.runner_id=$1
            WHERE NOT p.deleted AND (s.runner_id=$1
            OR p.repository='factory:managed' OR p.repository LIKE 'https://%'
             OR p.repository LIKE 'ssh://%' OR p.repository LIKE 'git@%'
             OR b.project_id IS NOT NULL OR m.project_id IS NOT NULL) ORDER BY p.rowid")?
            .query_map([runner.to_string()],|r|Ok(RunnerSources {
                id:r.get::<_,String>(0)?.parse().map_err(|_|pg::Error::Conversion)?,
                branch:r.get(1)?,repository:r.get(2)?,binding:r.get(3)?,mirror:r.get(4)?,
                setup:r.get(5)?,unassigned:r.get(6)?,
            }))?.collect::<pg::Result<Vec<_>>>()?;
        let mut current_states=super::project_sync_storage::query_base(&db,"WHERE p.project_id=ANY($1::text[])",
            [projects.iter().map(|project|project.id.to_string()).collect::<Vec<_>>()])?;
        let mut result = Vec::new();
        for p in projects {
            let s = current_states.remove(&p.id).unwrap_or_default();
            let mut spec = p.resolve(s);
            if spec.initialize {
                let preparing: bool = db.query_row("SELECT EXISTS(SELECT 1 FROM commands c JOIN streams s ON s.id=c.stream_id
                    JOIN command_workspaces w ON w.command_id=c.id
                    WHERE s.project_id=$1 AND c.state IN ('pending','accepted')
                    AND w.setup_source='factory:managed')",
                    [spec.id.to_string()], |r| r.get(0))?;
                spec.initialize = !preparing;
            }
            result.push(spec);
        }
        Ok(result)
    }

    /// Automatic bootstrap/recovery, never called by runner polling. Compute
    /// against a read snapshot, then recheck both inputs in a short transaction.
    pub fn refresh_project_sync_step(&self, id: ProjectId) -> Result<()> {
        let input = {
            let mut db_lease=self.0.read().map_err(|_|StoreError::Internal)?;
            let db=db_lease.read_transaction().map_err(|_|StoreError::Internal)?;
            // A confirmed managed repository has no bootstrap work. In
            // particular checkout receipts cannot change this decision.
            let projects=super::relational::query_projects(&db,"WHERE NOT p.deleted
                AND NOT (p.repository='factory:managed' AND EXISTS(
                    SELECT 1 FROM project_sync s WHERE s.project_id=p.id AND s.head IS NOT NULL
                    AND NOT EXISTS(SELECT 1 FROM project_sync_conflicts c WHERE c.project_id=p.id)))
                AND p.id=$1 AND (
                    EXISTS(SELECT 1 FROM project_setups s WHERE s.project_id=p.id)
                    OR p.repository='factory:managed' OR p.repository LIKE 'https://%'
                    OR p.repository LIKE 'ssh://%' OR p.repository LIKE 'git@%')
                ORDER BY p.id",[id.to_string()])?;
            projects.into_iter().map(|p|Ok((state(&db,p.id)?,p))).collect::<Result<Vec<_>>>()?
        };
        for (before,p) in input {
            let mut next=before.clone().unwrap_or_default();
            if !next.conflict.is_empty() || next.head.is_none() && next.bootstrap_ms!=0 {
                evaluate_bootstrap(&self.2.join(p.id.to_string()),&p,&mut next,crate::unix_ms())?;
            }
            let managed = next.head.as_deref().filter(|_|next.conflict.is_empty() && p.repository!="factory:managed")
                .is_some_and(|head|super::read_observations::git_output(&self.2.join(p.id.to_string()),
                    &["cat-file","-e",&format!("{head}^{{commit}}")]).is_some());
            if before.as_ref()==Some(&next) && !managed {continue;}
            let mut connection=self.0.get().map_err(|_|StoreError::Internal)?;
            let db=connection.transaction()?;
            if project(&db,p.id)?.revision!=p.revision || state(&db,p.id)?!=before {
                // The committed intervening event has queued another pass.
                continue;
            }
            if before.as_ref()!=Some(&next) {
                next.revision=next.revision.checked_add(1).ok_or(StoreError::Internal)?;
                save(&db,p.id,&next)?;
                append_event(&db,"project.sync",&p.id.to_string(),&next.revision)?;
            }
            if managed {mark_managed(&db,p,&next)?;}
            db.commit()?;
        }
        Ok(())
    }

    pub(crate) fn sync_offer(&self, runner: RunnerId, id: ProjectId, input: wire::Input) -> Result<wire::State> {
        let source_key = |spec: &wire::Project| -> Result<String> {
            if spec.authoritative {
                return Err(StoreError::Invalid("Bestätigter Factory-Stand: Änderungen müssen zur Projektintegration eingereicht werden"));
            }
            if input.source == "external" && spec.external.is_some() {
                Ok("external".into())
            } else if input.source == "cache" || (input.source == "legacy" && spec.legacy.is_some()) {
                Ok(format!("{runner}/{}", input.source))
            } else if let Some(index) = input.source.strip_prefix("local-").and_then(|n| n.parse::<usize>().ok()) {
                let path = spec.local.get(index).ok_or(StoreError::NotFound)?;
                Ok(format!("{runner}/local/{:x}", Sha256::digest(path.as_bytes())))
            } else {
                Err(StoreError::Invalid("Unbekannte Git-Quelle"))
            }
        };
        if !valid_git_oid(&input.oid) {
            return Err(StoreError::Invalid("Ungültiger Git-Commit"));
        }
        let mut db_lease = self.0.read().map_err(|_| StoreError::Internal)?;
        let db = db_lease.read_transaction().map_err(|_| StoreError::Internal)?;
        let p = project(&db, id)?;
        let s = state(&db, id)?.unwrap_or_default();
        let key = source_key(&sources(&p, runner, s.clone()))?;
        let previous = s.observed.get(&key).cloned();
        let repo = self.sync_repo(id, &input.oid)?;
        drop(db);
        drop(db_lease);
        if !git(&repo, &["cat-file", "-e", &format!("{}^{{commit}}", input.oid)])?.0 {
            return Err(StoreError::Invalid("Git-Commit fehlt; zuerst über den Factory-Git-Remote pushen"));
        }
        keep(&repo, &input.oid)?;
        let mut connection = self.0.get().map_err(|_| StoreError::Internal)?;
        let db = connection.transaction()?;
        let current = project(&db, id)?;
        let mut s = state(&db, id)?.unwrap_or_default();
        if p.repository != current.repository || p.base_branch != current.base_branch
            || source_key(&sources(&current, runner, s.clone()))? != key {
            return Err(StoreError::WorkConflict);
        }
        let changed = s.observed.get(&key) != Some(&input.oid);
        if changed {
            if s.observed.get(&key) != previous.as_ref() { return Err(StoreError::WorkConflict); }
            // Keep the losing tip suppressed until that source reports a different value.
            s.replace.remove(&key);
            s.observed.insert(key, input.oid);
            let now = super::super::unix_ms();
            if s.bootstrap_ms == 0 { s.bootstrap_ms = now; }
            evaluate_bootstrap(&repo, &current, &mut s, now)?;
            s.revision=s.revision.checked_add(1).ok_or(StoreError::Internal)?;
            save(&db, id, &s)?;
            append_event(&db, "project.sync", &id.to_string(), &s.revision)?;
        }
        db.commit()?;
        drop(connection);
        if changed { self.wake_scheduler(); }
        Ok(s)
    }

    

    pub(crate) fn sync_report(&self, runner: RunnerId, id: ProjectId, oid: &str, error: Option<&str>) -> Result<()> {
        if error.is_some_and(|text| text.is_empty() || text.len() > 16_384) {
            return Err(StoreError::Invalid("Ungültiger Projekt-Sync-Blocker"));
        }
        let mut connection = self.0.get().map_err(|_| StoreError::Internal)?;
        let db = connection.transaction()?;
        // Serialize the acknowledgement with head changes. Never rewrite
        // other runners, bootstrap sources or conflicts to record a receipt.
        let (head,conflict)=db.query_row("SELECT COALESCE(s.head,''),EXISTS(
            SELECT 1 FROM project_sync_conflicts c WHERE c.project_id=s.project_id)
            FROM project_sync s JOIN active_projects p ON p.id=s.project_id
            WHERE s.project_id=$1 FOR NO KEY UPDATE OF s",[id.to_string()],
            |r|Ok((r.get::<_,String>(0)?,r.get::<_,bool>(1)?))).optional()?.ok_or(StoreError::NotFound)?;
        if head!=oid || error.is_none() && conflict {return Err(StoreError::WorkConflict);}
        let changed=if let Some(reason)=error {
            db.execute("INSERT INTO project_sync_runner_state AS r(project_id,runner_key,blocked_reason)
                VALUES($1,$2,$3) ON CONFLICT(project_id,runner_key) DO UPDATE SET blocked_reason=excluded.blocked_reason
                WHERE r.blocked_reason IS DISTINCT FROM excluded.blocked_reason",
                params![id.to_string(),runner.to_string(),reason])?>0
        } else {
            db.query_row("WITH cleared AS (DELETE FROM project_sync_runner_state
                WHERE project_id=$1 AND runner_key=$2 AND repair_request IS NULL RETURNING 1),
                retained AS (UPDATE project_sync_runner_state SET blocked_reason=NULL
                WHERE project_id=$1 AND runner_key=$2 AND repair_request IS NOT NULL AND blocked_reason IS NOT NULL RETURNING 1)
                SELECT EXISTS(SELECT 1 FROM cleared) OR EXISTS(SELECT 1 FROM retained)",
                params![id.to_string(),runner.to_string()],|r|r.get::<_,bool>(0))?
        };
        if changed {
            super::sync_targets::changed(&db,id)?;
        }
        if error.is_some() {
            db.execute("DELETE FROM project_sync_ready WHERE project_id=$1 AND runner_id=$2",
                params![id.to_string(), runner.to_string()])?;
            db.commit()?;
            return Ok(());
        }
        if !valid_git_oid(oid) { return Err(StoreError::WorkConflict); }
        let now = super::super::unix_ms();
        let was_ready=db.execute("INSERT INTO project_sync_ready AS r VALUES($1,$2,$3,$4)
            ON CONFLICT(project_id,runner_id) DO UPDATE SET oid=excluded.oid,seen_ms=excluded.seen_ms
            WHERE r.oid IS DISTINCT FROM excluded.oid OR r.seen_ms=0",
            params![id.to_string(),runner.to_string(),oid,now])?==0;
        if !was_ready {
            db.sync_project_on_commit(id);
            db.query_row("SELECT factory_background_project($1)",[id.to_string()],|_|Ok(()))?;
            db.wake_inbox_on_commit(runner);
        }
        db.commit()?;
        drop(connection);
        if !was_ready { self.wake_scheduler(); }
        Ok(())
    }

    pub(crate) fn resolve_sync(&self, id: ProjectId, input: wire::Resolve) -> Result<wire::State> {
        let selected = input.commit.ok_or(StoreError::Invalid("In Sync ausdrücklich eine gespeicherte Projektquelle auswählen"))?;
        self.repair_sync(id, wire::Repair { request_id: RequestId::new(), revision: input.revision, runners: vec![], selected: Some(selected) })
    }
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/store/project_sync/support/impl_Store.rs"));
