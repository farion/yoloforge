use super::*;
use factory_protocol::project_sync as wire;
use std::{collections::BTreeMap, fs, path::PathBuf, process::Command};

pub(crate) fn state(db: &Connection, id: ProjectId) -> Result<Option<wire::State>> {
    Ok(super::project_sync_storage::query(db,"WHERE p.project_id=$1",[id.to_string()])?.remove(&id))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stateless_sync_readiness_selects_only_receipts_conflicts_and_runner_blockers() {
        for forbidden in ["json","data","observed_oid","replaced_oid","SELECT *"] {
            assert!(!READY_SQL.contains(forbidden),"Readiness must not load {forbidden}");
        }
        assert!(READY_SQL.contains("r.project_id=$1 AND r.oid=$2"));
        assert!(READY_SQL.contains("r.seen_ms>=$3 AND a.seen_ms>=$3"));
        assert!(READY_SQL.contains("project_sync_conflicts"));
        assert!(READY_SQL.contains("s.blocked_reason IS NOT NULL OR s.repair_request IS NOT NULL"));
        assert!(READY_SQL.contains("$4::text IS NULL OR r.runner_id=$4"));
    }

    // Compile-only without explicit database test permission.
    #[test]
    fn relational_sync_readiness_preserves_exact_oid_freshness_conflicts_and_pending_repairs() {
        let db=Connection::open_test(std::path::Path::new(":memory:")).unwrap();
        let sql=format!("WITH cases AS (SELECT n FROM generate_series(0,63) n),
            project_sync_ready AS (SELECT 'p'::text AS project_id,n::text AS runner_id,
                CASE WHEN n&1=0 THEN 'tip' ELSE 'other' END AS oid,
                CASE WHEN n&2=0 THEN 1000 ELSE 1 END AS seen_ms FROM cases),
            live_automatic_runners AS (SELECT n::text AS runner_id,
                CASE WHEN n&4=0 THEN 1000 ELSE 1 END AS seen_ms FROM cases),
            project_sync_conflicts AS (SELECT 'p'::text AS project_id WHERE $5::boolean
                UNION ALL SELECT 'unrelated'),
            project_sync_runner_state AS (SELECT 'p'::text AS project_id,n::text AS runner_key,
                CASE WHEN n&8<>0 THEN ''::text END AS blocked_reason,
                CASE WHEN n&16<>0 THEN 'request'::text END AS repair_request FROM cases
                UNION ALL SELECT 'unrelated','0','blocked','pending')
            {READY_SQL}");
        let mut statement=db.prepare(&sql).unwrap();
        for conflict in [false,true] {
            for runner in [None,Some("0"),Some("32"),Some("missing")] {
                let actual=statement.query_map(params!["p","tip",100,runner,conflict],|row|row.get::<_,String>(0))
                    .unwrap().collect::<pg::Result<Vec<_>>>().unwrap();
                let expected=if conflict {Vec::new()} else {
                    ["0","32"].into_iter().filter(|id|runner.is_none_or(|runner|runner==*id))
                        .map(str::to_string).collect()
                };
                assert_eq!(actual,expected,"conflict={conflict}, runner={runner:?}");
            }
        }
    }

    fn save_fixture(store: &Store,id: ProjectId,state: &wire::State) {
        let mut connection=store.0.get().unwrap();
        let tx=connection.transaction().unwrap();
        save(&tx,id,state).unwrap();
        tx.commit().unwrap();
    }

    fn history() -> (tempfile::TempDir, String, String, String) {
        let dir = tempfile::tempdir().unwrap();
        let repo = dir.path();
        checked(repo, &["init", "--bare"]).unwrap();
        let tree = checked(repo, &["mktree"]).unwrap();
        let root = checked(repo, &["commit-tree", &tree, "-m", "base"]).unwrap();
        let left = checked(repo, &["commit-tree", &tree, "-p", &root, "-m", "left"]).unwrap();
        let right = checked(repo, &["commit-tree", &tree, "-p", &root, "-m", "right"]).unwrap();
        (dir, root, left, right)
    }

    #[test]
    fn bootstrap_merges_compatible_histories_and_keeps_both_tips() {
        let (dir, root, left, right) = history();
        let mut s = wire::State { bootstrap_ms: 1, ..Default::default() };
        s.observed.insert("one/cache".into(), left.clone());
        evaluate(dir.path(), &mut s, 2).unwrap();
        assert!(s.head.is_none());
        s.observed.insert("two/cache".into(), right.clone());
        evaluate(dir.path(), &mut s, 3).unwrap();
        let merged = s.head.as_deref().unwrap();
        assert_ne!(merged, root);
        assert!(ancestor(dir.path(), &left, merged).unwrap());
        assert!(ancestor(dir.path(), &right, merged).unwrap());
        assert!(s.conflict.is_empty());
        let before = s.clone();
        evaluate(dir.path(), &mut s, 4).unwrap();
        assert_eq!(s, before, "Repeated observations must not create merge churn");
    }

    #[test]
    fn selection_does_not_readopt_losing_branch_and_keeps_last_confirmed_base() {
        let (dir, root, left, right) = history();
        let mut s = wire::State { head: Some(root.clone()), ..Default::default() };
        s.observed.insert("one/cache".into(), left.clone());
        s.observed.insert("external".into(), right.clone());
        evaluate(dir.path(), &mut s, 10_000).unwrap();
        assert!(ancestor(dir.path(), &left, s.head.as_deref().unwrap()).unwrap());
        s.head = Some(left.clone());
        s.replace.insert("external".into(), right);
        evaluate(dir.path(), &mut s, 11_000).unwrap();
        assert_eq!(s.head, Some(left));
        assert!(s.conflict.is_empty());
    }

    #[test]
    fn content_conflicts_keep_the_confirmed_main_and_both_source_tips() {
        let (dir, root, _, _) = history();
        let mut tips = Vec::new();
        for content in ["left", "right"] {
            let file = dir.path().join("blob");
            fs::write(&file, content).unwrap();
            let blob = checked(dir.path(), &["hash-object", "-w", file.to_str().unwrap()]).unwrap();
            checked(dir.path(), &["read-tree", "--empty"]).unwrap();
            checked(dir.path(), &["update-index", "--add", "--cacheinfo", "100644", &blob, "same-file"]).unwrap();
            let tree = checked(dir.path(), &["write-tree"]).unwrap();
            tips.push(checked(dir.path(), &["commit-tree", &tree, "-p", &root, "-m", content]).unwrap());
        }
        let mut s = wire::State { head: Some(root.clone()), ..Default::default() };
        s.observed.insert("a/cache".into(), tips[0].clone());
        s.observed.insert("b/cache".into(), tips[1].clone());
        evaluate(dir.path(), &mut s, 10_000).unwrap();
        assert_eq!(s.head, Some(root));
        assert_eq!(s.conflict.len(), 2);
        assert!(tips.iter().all(|tip| s.conflict.contains(tip)));
        let before = s.clone();
        evaluate(dir.path(), &mut s, 20_000).unwrap();
        assert_eq!(s, before, "A failed merge must not silently pick a winner");
    }

    #[test]
    fn bundle_offer_and_readiness_are_scoped_to_exact_confirmed_commit() {
        use futures_util::FutureExt;
        let (gitdir, root, left, _) = history();
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open_test(&dir.path().join("state.db")).unwrap();
        let project = store.create_project(CreateProject {
            request_id: RequestId::new(), name: "Sync".into(), key: None, logo: None,
            repository: "factory:managed".into(), base_branch: "main".into(), runner_mapping: None,
        }).unwrap();
        let a = RunnerId::new();
        let b = RunnerId::new();
        for runner in [a,b] { store.observe_automatic_runner_location(runner, true, false, false, false).unwrap(); }
        store.sync_projects(a).unwrap();
        let offer = |oid: &str| {
            keep(gitdir.path(), oid).unwrap();
            let path = dir.path().join(format!("{oid}.bundle"));
            checked(gitdir.path(), &["bundle", "create", path.to_str().unwrap(), &format!("refs/factory/commits/{oid}")]).unwrap();
            store.sync_offer(a, project.id, wire::Input { registration: RegistrationId::new(), source: "cache".into(), oid: oid.into(), error: None }, Some(&path)).unwrap()
        };
        assert!(offer(&root).head.is_none());
        let wake = store.scheduler_wakeup();
        assert!(wake.notified().now_or_never().is_some());
        assert!(offer(&root).head.is_none());
        assert!(wake.notified().now_or_never().is_none());
        {
            let mut db = store.0.get().unwrap();
            let mut s = state(&db, project.id).unwrap().unwrap();
            s.bootstrap_ms = 1;
            let tx=db.transaction().unwrap();
            save(&tx, project.id, &s).unwrap();
            tx.commit().unwrap();
        }
        assert_eq!(store.sync_projects(b).unwrap()[0].state.head.as_deref(), Some(root.as_str()));
        assert!(store.sync_download(project.id, &root, None).unwrap().2 > 0);
        store.sync_ack(b, project.id, &root).unwrap();
        assert!(wake.notified().now_or_never().is_some());
        store.sync_ack(b, project.id, &root).unwrap();
        assert!(wake.notified().now_or_never().is_none());
        store.0.get().unwrap().execute(
            "UPDATE project_sync_ready SET seen_ms=0 WHERE project_id=$1",
            [project.id.to_string()],
        ).unwrap();
        store.sync_ack(b, project.id, &root).unwrap();
        assert!(wake.notified().now_or_never().is_some());
        assert_eq!(ready(&store.0.get().unwrap(), project.id, None, &root).unwrap(), vec![b]);
        assert_eq!(offer(&left).head.as_deref(), Some(left.as_str()));
        assert!(store.sync_ack(b, project.id, &root).is_err());
        assert!(ready(&store.0.get().unwrap(), project.id, None, &left).unwrap().is_empty());
        store.sync_ack(a, project.id, &left).unwrap();
        assert_eq!(ready(&store.0.get().unwrap(), project.id, None, &left).unwrap(), vec![a]);
        store.sync_ack(b, project.id, &left).unwrap();
        assert_eq!(ready(&store.0.get().unwrap(), project.id, None, &left).unwrap().len(), 2);
        store.sync_report(b, project.id, &left, Some("Local edits: commit or save them; sync retries automatically")).unwrap();
        let blocked = state(&store.0.get().unwrap(), project.id).unwrap().unwrap();
        assert!(blocked.blocked.contains_key(&b.to_string()));
        assert_eq!(ready(&store.0.get().unwrap(), project.id, None, &left).unwrap(), vec![a]);
        store.sync_report(b, project.id, &root, None).unwrap_err();
        assert_eq!(state(&store.0.get().unwrap(), project.id).unwrap().unwrap(), blocked);
        store.sync_report(b, project.id, &left, Some("Local edits: commit or save them; sync retries automatically")).unwrap();
        assert_eq!(state(&store.0.get().unwrap(), project.id).unwrap().unwrap(), blocked,
            "Repeated failures must not flood project events");
        store.sync_ack(b, project.id, &left).unwrap();
        assert!(state(&store.0.get().unwrap(), project.id).unwrap().unwrap().blocked.is_empty());
        assert_eq!(ready(&store.0.get().unwrap(), project.id, None, &left).unwrap().len(), 2);
        let mut conflict = state(&store.0.get().unwrap(), project.id).unwrap().unwrap();
        conflict.conflict = vec![root, left.clone()];
        save_fixture(&store,project.id,&conflict);
        assert!(ready(&store.0.get().unwrap(), project.id, None, &left).unwrap().is_empty(),
            "Previously acknowledged runners must not start fresh work on a conflicted main");
        assert!(store.sync_ack(a, project.id, &left).is_err());
    }

    #[test]
    fn explicit_repairs_keep_factory_head_survive_restart_and_require_the_exact_receipt() {
        let (history, root, left, right) = history();
        let directory = tempfile::tempdir().unwrap();
        let database = directory.path().join("repair.db");
        let store = Store::open_test(&database).unwrap();
        let project = store.create_project(CreateProject {
            request_id: RequestId::new(), name: "Repair all".into(), key: None, logo: None,
            repository: "factory:managed".into(), base_branch: "main".into(), runner_mapping: None,
        }).unwrap();
        let runners = [RunnerId::new(), RunnerId::new()];
        for runner in runners { store.observe_automatic_runner_location(runner, true, false, false, false).unwrap(); }
        let repo = store.sync_repo(project.id, &root).unwrap();
        for oid in [&root, &left, &right] {
            checked(&repo, &["-c", "protocol.file.allow=always", "fetch", history.path().to_str().unwrap(), oid]).unwrap();
            keep(&repo, oid).unwrap();
        }
        let initial = wire::State {
            head: Some(root.clone()), conflict: vec![left.clone(), right.clone()], revision: 3,
            observed: [(format!("{}/cache", runners[0]), left.clone()), (format!("{}/cache", runners[1]), right.clone())].into(),
            blocked: [(runners[0].to_string(), "Local conflict".into())].into(),
            ..Default::default()
        };
        save_fixture(&store,project.id,&initial);
        let request = RequestId::new();
        let repair = || wire::Repair { request_id: request, revision: 3, runners: runners.to_vec() };
        let queued = store.repair_sync(project.id, repair()).unwrap();
        assert_eq!(queued.head, Some(root.clone()), "The confirmed base wins, not an arbitrary conflict tip");
        assert!(queued.conflict.is_empty());
        assert_eq!(queued.repairs.len(), 2);
        assert!(queued.blocked.is_empty(), "Old checkout failures are superseded by the pending repair");
        assert_eq!(store.repair_sync(project.id, repair()).unwrap(), queued, "UI retries must be idempotent");
        for tip in [&left, &right] { checked(&repo, &["cat-file", "-e", tip]).unwrap(); }
        drop(store);
        let store = Store::open_test(&database).unwrap();
        for runner in runners { store.observe_automatic_runner_location(runner, true, false, false, false).unwrap(); }
        assert_eq!(state(&store.0.get().unwrap(), project.id).unwrap().unwrap(), queued);
        let receipt = |request_id, oid: &str| wire::RepairReceipt { request_id, oid: oid.into() };
        assert!(store.complete_sync_repair(runners[0], project.id, receipt(RequestId::new(), &root)).is_err());
        assert!(store.complete_sync_repair(runners[0], project.id, receipt(request, &left)).is_err());
        store.sync_report(runners[0], project.id, &root, Some("Repair attempt failed")).unwrap();
        let failed = state(&store.0.get().unwrap(), project.id).unwrap().unwrap();
        assert!(failed.blocked.contains_key(&runners[0].to_string()) && failed.repairs.len() == 2,
            "A new blocker stays visible while the durable repair can retry");
        // Even a concurrent ordinary ACK must not bypass the pending repair.
        store.sync_ack(runners[0], project.id, &root).unwrap();
        assert!(ready(&store.0.get().unwrap(), project.id, None, &root).unwrap().is_empty());
        store.complete_sync_repair(runners[0], project.id, receipt(request, &root)).unwrap();
        assert_eq!(ready(&store.0.get().unwrap(), project.id, None, &root).unwrap(), vec![runners[0]]);
        assert_eq!(state(&store.0.get().unwrap(), project.id).unwrap().unwrap().repairs.len(), 1);
        store.complete_sync_repair(runners[1], project.id, receipt(request, &root)).unwrap();
        let finished = state(&store.0.get().unwrap(), project.id).unwrap().unwrap();
        assert!(finished.repairs.is_empty() && finished.blocked.is_empty());
        store.repair_sync(project.id, repair()).unwrap();
        assert_eq!(state(&store.0.get().unwrap(), project.id).unwrap().unwrap(), finished,
            "A lost UI confirmation must not recreate finished repair jobs");
        store.sync_report(runners[0], project.id, &root, Some("A later checkout failure")).unwrap();
        store.complete_sync_repair(runners[0], project.id, receipt(request, &root)).unwrap();
        assert!(state(&store.0.get().unwrap(), project.id).unwrap().unwrap().blocked.contains_key(&runners[0].to_string()));
        assert!(!ready(&store.0.get().unwrap(), project.id, None, &root).unwrap().contains(&runners[0]),
            "An old repair receipt cannot hide a new sync failure");
    }

    #[test]
    fn sync_changes_preserve_pending_delivery_and_continuations_but_fence_fresh_work() {
        for role in ["merger", "continuation", "manual", "fresh"] {
            for runner_changed in [false, true] {
                let dir = tempfile::tempdir().unwrap();
                let store = Store::open_test(&dir.path().join("state.db")).unwrap();
                let runner = RunnerId::new();
                let project = store.create_project(CreateProject {
                    request_id: RequestId::new(), name: "Sync recovery".into(), key: None, logo: None,
                    repository: "factory:managed".into(), base_branch: "main".into(), runner_mapping: None,
                }).unwrap();
                store.update_profile(project.id, UpdateProfile {
                    request_id: RequestId::new(), expected_revision: project.revision,
                    profile: ExecutionProfile { provider_id: "test".into(), model_id: "test".into(), ..Default::default() },
                }).unwrap();
                let ticket = store.save_task(SaveTask {
                    request_id: RequestId::new(), id: None, expected_revision: Revision(0),
                    project_id: project.id, requested_session: None, prompt: "Keep my work".into(), images: vec![],
                }).unwrap();
                let owner = store.create_stream(CreateStream {
                    request_id: RequestId::new(), project_id: project.id, runner_id: runner,
                    goal: ticket.title.clone(), ticket_ids: vec![ticket.id],
                }).unwrap();
                let prepare = store.enqueue(owner.id, EnqueueCommand {
                    request_id: RequestId::new(), expected_revision: owner.revision,
                    kind: CommandKind::PrepareWorkspace, prompt: None,
                }).unwrap();
                store.acknowledge(runner, prepare.id, AckCommand {
                    request_id: RequestId::new(), ownership_epoch: prepare.ownership_epoch,
                }).unwrap();
                store.complete(runner, prepare.id, CommandResult {
                    request_id: RequestId::new(), ownership_epoch: prepare.ownership_epoch,
                    result: CommandOutput::Workspace { workspace: Workspace {
                        path: "/test/worktree".into(), branch: owner.branch.clone(), base_commit: "a".repeat(40),
                    }},
                }).unwrap();
                let revision = store.snapshot().unwrap().streams.into_iter().find(|s| s.id == owner.id).unwrap().revision;
                let mut command = store.enqueue(owner.id, EnqueueCommand {
                    request_id: RequestId::new(), expected_revision: revision,
                    kind: CommandKind::RunAgent, prompt: Some("Existing work".into()),
                }).unwrap();
                let spec = command.agent_spec.as_mut().unwrap();
                spec.role = if role == "merger" { MERGER_ROLE } else { "" }.into();
                spec.profile.provider_id = "test".into();
                spec.profile.model_id = "test".into();
                if role == "continuation" {
                    spec.continuation = Some(SessionContinuation {
                        root_command_id: CommandId::new(), previous_command_id: CommandId::new(),
                    });
                }
                spec.manual_turn = role == "manual";
                command.workspace_spec.as_mut().unwrap().setup = Some(ProjectSetup {
                    repository_source: format!("factory:sync:{}", "a".repeat(40)),
                    runner_id: runner, repository_path: String::new(), service_registration: String::new(), harness: None,
                });
                {
                    let mut db = store.0.get().unwrap();
                    let tx = db.transaction().unwrap();
                    if let Some(continuation) = command.agent_spec.as_ref().and_then(|a| a.continuation.as_ref()) {
                        let mut predecessor = command.clone();
                        predecessor.state = CommandState::Succeeded;
                        predecessor.agent_spec.as_mut().unwrap().continuation = None;
                        predecessor.id = continuation.root_command_id;
                        super::super::command_storage::insert(&tx, &predecessor).unwrap();
                        predecessor.id = continuation.previous_command_id;
                        super::super::command_storage::insert(&tx, &predecessor).unwrap();
                    }
                    super::super::work::save_command(&tx, &command, "pending").unwrap();
                    let mut ticket = ticket.clone();
                    ticket.status = TicketState::InProgress;
                    ticket.execution_command = Some(command.id);
                    super::super::scheduler::save_ticket(&tx, &mut ticket).unwrap();
                    tx.execute("INSERT INTO scheduler_runs(ticket_id,stream_id,prepare_id,agent_id,prompt)
                        VALUES($1,$2,$3,$3,$4)", params![ticket.id.to_string(), owner.id.to_string(),
                            command.id.to_string(), "Keep my work"]).unwrap();
                    save(&tx, project.id, &wire::State {
                        head: Some(if runner_changed { "a" } else { "b" }.repeat(40)),
                        ..Default::default()
                    }).unwrap();
                    tx.commit().unwrap();
                }
                store.set_scheduler(project.id, SetScheduler {
                    request_id: RequestId::new(), expected_revision: Revision(0),
                    enabled: true, runner_ids: vec![runner], max_parallel: 1,
                }).unwrap();
                if runner_changed {
                    let other = RunnerId::new();
                    store.observe_automatic_runner_location(other, true, false, false, false).unwrap();
                    store.sync_ack(other, project.id, &"a".repeat(40)).unwrap();
                }
                let ack = || AckCommand { request_id: RequestId::new(), ownership_epoch: command.ownership_epoch };
                if role == "fresh" && runner_changed {
                    let mut sync = state(&store.0.get().unwrap(), project.id).unwrap().unwrap();
                    sync.blocked.insert(runner.to_string(), "Commit local edits; sync retries".into());
                    save_fixture(&store,project.id,&sync);
                    assert!(store.acknowledge(runner, command.id, ack()).is_err(),
                        "A pending first turn must not bypass a newly reported checkout failure");
                    sync.blocked.clear();
                    sync.conflict = vec!["a".repeat(40), "b".repeat(40)];
                    save_fixture(&store,project.id,&sync);
                    assert!(store.acknowledge(runner, command.id, ack()).is_err(),
                        "A pending first turn must not start after main histories conflict");
                    sync.conflict.clear();
                    save_fixture(&store,project.id,&sync);
                }
                if role == "fresh" && !runner_changed {
                    assert!(store.acknowledge(runner, command.id, ack()).is_err(),
                        "A fresh turn must not start on an obsolete base");
                }
                store.scheduler_tick().unwrap();
                let snapshot = store.snapshot().unwrap();
                let actual = snapshot.commands.iter().find(|c| c.id == command.id).unwrap();
                let ticket = snapshot.tickets.iter().find(|t| t.id == ticket.id).unwrap();
                if role == "fresh" {
                    assert_eq!(actual.state, CommandState::Failed);
                    assert!(matches!(&actual.result, Some(CommandOutput::Agent { agent })
                        if agent.phase == AgentPhase::Interrupted && agent.summary.contains("Auftrag vor dem Start ersetzt")));
                    assert!(store.events(0, 500).unwrap().events.iter().any(|event|
                        event.kind == "task.workspace_requeued"
                            && event.payload["previous_command"] == command.id.to_string()
                            && event.payload["reason"].as_str().is_some_and(|reason| reason.contains("Auftrag vor dem Start ersetzt"))),
                        "The replacement reason must survive later routing-status updates");
                } else {
                    assert_eq!(actual.state, CommandState::Pending, "{role}, runner changed: {runner_changed}");
                    assert_eq!(ticket.execution_command, Some(command.id));
                    assert_eq!(ticket.status, TicketState::InProgress);
                    assert!(store.acknowledge(runner, command.id, ack()).is_ok(),
                        "An existing worktree must remain claimable after sync advances: {role}");
                    assert_eq!(snapshot.commands.len(), if role == "continuation" { 4 } else { 2 },
                        "Do not replace an approved or continuing job");
                }
            }
        }
    }
}

pub(super) fn states(db: &Connection) -> Result<BTreeMap<ProjectId, wire::State>> {
    super::project_sync_storage::query(db,"WHERE EXISTS(SELECT 1 FROM active_projects a WHERE a.id=p.project_id)",[])
}

#[derive(Default)]
pub(crate) struct Overview {
    states: BTreeMap<ProjectId, wire::State>,
    confirmed: BTreeMap<(RunnerId, ProjectId), (String, u64)>,
}

impl Overview {
    pub(super) fn load(db: &Connection, states: BTreeMap<ProjectId, wire::State>, now: u64) -> Result<Self> {
        let mut stmt = db.prepare("SELECT r.project_id,r.runner_id,r.oid,r.seen_ms FROM project_sync_ready r
            JOIN active_projects p ON p.id=r.project_id WHERE r.seen_ms>=$1")?;
        let rows = stmt.query_map([now.saturating_sub(30_000).max(1)], |r| Ok((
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
        JOIN live_automatic_runners a ON a.runner_id=r.runner_id
        WHERE r.project_id=$1 AND r.oid=$2 AND r.seen_ms>=$3 AND a.seen_ms>=$3
         AND NOT EXISTS(SELECT 1 FROM project_sync_conflicts c WHERE c.project_id=r.project_id)
         AND NOT EXISTS(SELECT 1 FROM project_sync_runner_state s
             WHERE s.project_id=r.project_id AND s.runner_key=r.runner_id
                 AND (s.blocked_reason IS NOT NULL OR s.repair_request IS NOT NULL))
         AND ($4::text IS NULL OR r.runner_id=$4) ORDER BY r.runner_id NULLS FIRST";

pub(super) fn ready(db: &Connection, id: ProjectId, runner: Option<RunnerId>, oid: &str) -> Result<Vec<RunnerId>> {
    let mut stmt = db.prepare(READY_SQL)?;
    let rows = stmt.query_map(params![id.to_string(), oid, super::super::unix_ms().saturating_sub(30_000), runner.map(|r|r.to_string())], |r| r.get::<_, String>(0))?;
    let runners: Vec<RunnerId> = rows.map(|r| r?.parse().map_err(|_| StoreError::Internal)).collect::<Result<_>>()?;
    Ok(runners)
}

fn save(db: &Transaction<'_>, id: ProjectId, s: &wire::State) -> Result<()> {
    super::project_sync_storage::save(db,id,s)
}

fn git(repo: &Path, args: &[&str]) -> Result<(bool, String)> {
    git_env(repo, args, &[])
}

fn git_env(repo: &Path, args: &[&str], env: &[(&str, &str)]) -> Result<(bool, String)> {
    let mut command = Command::new("git");
    for (key, _) in std::env::vars_os().filter(|(k,_)| k.to_string_lossy().starts_with("GIT_")) {
        command.env_remove(key);
    }
    let output = command.current_dir(repo)
        .env("GIT_CONFIG_NOSYSTEM", "1").env("GIT_CONFIG_GLOBAL", if cfg!(windows) { "NUL" } else { "/dev/null" })
        .env("GIT_AUTHOR_NAME", "YoloForge").env("GIT_AUTHOR_EMAIL", "factory@yoloforge.invalid")
        .env("GIT_COMMITTER_NAME", "YoloForge").env("GIT_COMMITTER_EMAIL", "factory@yoloforge.invalid")
        .envs(env.iter().copied())
        .args(["-c", "core.hooksPath=/dev/null", "-c", "gc.auto=0", "-c", "transfer.fsckObjects=true"])
        .args(args).output().map_err(|_| StoreError::Internal)?;
    Ok((output.status.success(), String::from_utf8_lossy(&output.stdout).trim().into()))
}

fn checked(repo: &Path, args: &[&str]) -> Result<String> {
    let (ok, out) = git(repo, args)?;
    if ok { Ok(out) } else { Err(StoreError::Invalid("Git-Projektstand konnte nicht synchronisiert werden")) }
}

fn keep(repo: &Path, oid: &str) -> Result<()> {
    if !valid_git_oid(oid) || checked(repo, &["cat-file", "-t", oid])? != "commit" {
        return Err(StoreError::Invalid("Ungültiger Basiscommit"));
    }
    checked(repo, &["update-ref", &format!("refs/factory/commits/{oid}"), oid])?;
    Ok(())
}

fn ancestor(repo: &Path, left: &str, right: &str) -> Result<bool> {
    Ok(left == right || git(repo, &["merge-base", "--is-ancestor", left, right])?.0)
}

fn evaluate(repo: &Path, s: &mut wire::State, now: u64) -> Result<()> {
    let mut tips = s.observed.iter().filter(|(key, tip)| s.replace.get(*key) != Some(*tip))
        .map(|(_, oid)| oid.clone()).collect::<Vec<_>>();
    if let Some(head) = &s.head { tips.push(head.clone()); }
    tips.sort();
    tips.dedup();
    let mut independent = Vec::new();
    for tip in &tips {
        let mut superseded = false;
        for other in tips.iter().filter(|other| *other != tip) {
            superseded |= ancestor(repo, tip, other)?;
        }
        if !superseded { independent.push(tip.clone()); }
    }
    if independent.len() == 1 && (s.head.is_some() || now >= s.bootstrap_ms.saturating_add(5_000)) {
        s.head = independent.pop();
    } else if independent.len() > 1 && s.head.is_none() {
        let mut args = vec!["merge-base", "--all", "--octopus"];
        args.extend(independent.iter().map(String::as_str));
        let (_, bases) = git(repo, &args)?;
        if valid_git_oid(&bases) && independent.iter().all(|tip| ancestor(repo, &bases, tip).unwrap_or(false)) {
            keep(repo, &bases)?;
            s.head = Some(bases);
        }
    }
    s.conflict = if independent.len() > 1 { independent } else { Vec::new() };
    // Reconcile committed main histories centrally. Original source commits
    // remain retained; a real content conflict never selects a losing branch.
    if let Some(head) = &s.head {
        if !s.conflict.is_empty() {
            if let Some(merged) = merge_tips(repo, head, &s.conflict)? {
                keep(repo, &merged)?;
                s.head = Some(merged);
                s.conflict.clear();
            }
        }
    }
    Ok(())
}

fn merge_tips(repo: &Path, base: &str, tips: &[String]) -> Result<Option<String>> {
    let mut merged = base.to_owned();
    for tip in tips {
        if ancestor(repo, tip, &merged)? { continue; }
        if ancestor(repo, &merged, tip)? {
            merged = tip.clone();
            continue;
        }
        let (clean, output) = git(repo, &["merge-tree", "--write-tree", &merged, tip])?;
        let tree = output.lines().next().unwrap_or_default();
        if !clean || !valid_git_oid(tree) { return Ok(None); }
        // A later conflicting tip may abort this reconciliation. Make clean
        // intermediate merges reproducible so retries do not leak new objects.
        let timestamp = [&merged, tip].into_iter().map(|parent| {
            checked(repo, &["show", "-s", "--format=%ct", parent])?
                .parse::<i64>().map_err(|_| StoreError::Internal)
        }).collect::<Result<Vec<_>>>()?.into_iter().max().unwrap_or(0).saturating_add(1);
        let date = format!("@{timestamp} +0000");
        let (ok, commit) = git_env(repo, &["commit-tree", tree, "-p", &merged, "-p", tip,
            "-m", "Merge Factory project bases"], &[("GIT_AUTHOR_DATE", &date), ("GIT_COMMITTER_DATE", &date)])?;
        if !ok || !valid_git_oid(&commit) { return Err(StoreError::Internal); }
        merged = commit;
    }
    Ok(Some(merged))
}

fn project(db: &Connection, id: ProjectId) -> Result<Project> {
    super::relational::load_project(db,id)
}

fn sources(p: &Project, runner: RunnerId, state: wire::State) -> wire::Project {
    let mut local = Vec::new();
    if let Some(binding) = p.runner_bindings.get(&runner).filter(|b| super::work::absolute_runner_path(&b.repository_path)) {
        local.push(binding.repository_path.clone());
    }
    if let Some(mirror) = p.mirrors.get(&runner) { local.push(mirror.path.clone()); }
    if super::work::absolute_runner_path(&p.repository) && p.setup.as_ref().is_some_and(|s| s.runner_id == runner) {
        local.push(p.repository.clone());
    }
    local.sort();
    local.dedup();
    wire::Project {
        id: p.id, branch: p.base_branch.clone(), local,
        legacy: p.setup.as_ref().filter(|s| s.runner_id == runner).map(|s| s.repository_source.clone()),
        external: valid_external(&p.repository).then(|| p.repository.clone()),
        initialize: p.repository == "factory:managed" && p.setup.as_ref().is_none_or(|s| s.runner_id == runner),
        state,
    }
}

fn valid_external(url: &str) -> bool {
    url.starts_with("https://") || url.starts_with("ssh://") || url.starts_with("git@")
}

impl Store {
    pub(crate) fn repair_sync(&self, id: ProjectId, input: wire::Repair) -> Result<wire::State> {
        if input.runners.len() > 128 {
            return Err(StoreError::Invalid("Zu viele Runner für einen Sync-Auftrag"));
        }
        let result = self.mutate(input.request_id, &format!("project.sync.repair/{id}"), &input, |db| {
            project(db, id)?;
            let mut s = state(db, id)?.ok_or(StoreError::NotFound)?;
            if s.revision != input.revision { return Err(StoreError::WorkConflict); }
            // The previously confirmed Factory base wins. During first bootstrap,
            // choose one retained source deterministically rather than ask for hashes.
            let head = s.head.clone().or_else(|| s.conflict.first().cloned())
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
    pub(crate) fn project_sync_overview(&self) -> Result<Overview> {
        let db = self.0.read().map_err(|_| StoreError::Internal)?;
        Overview::load(&db, states(&db)?, super::super::unix_ms())
    }
    fn sync_repo(&self, id: ProjectId, oid: &str) -> Result<PathBuf> {
        let repo = self.3.join(id.to_string());
        fs::create_dir_all(&repo).map_err(|_| StoreError::Internal)?;
        if !repo.join("HEAD").is_file() {
            checked(&repo, &["init", "--bare", if oid.len() == 64 { "--object-format=sha256" } else { "--object-format=sha1" }])?;
        }
        Ok(repo)
    }

    pub(crate) fn sync_projects(&self, runner: RunnerId) -> Result<Vec<wire::Project>> {
        let mut connection = self.0.get().map_err(|_| StoreError::Internal)?;
        let db = connection.transaction()?;
        let projects=super::relational::query_projects(&db,"WHERE NOT p.deleted AND (
            EXISTS(SELECT 1 FROM project_setups s WHERE s.project_id=p.id)
            OR p.repository='factory:managed' OR p.repository LIKE 'https://%'
             OR p.repository LIKE 'ssh://%' OR p.repository LIKE 'git@%') ORDER BY p.rowid",[])?;
        let mut current_states=super::project_sync_storage::query(&db,"WHERE p.project_id=ANY($1::text[])",
            [projects.iter().map(|project|project.id.to_string()).collect::<Vec<_>>()])?;
        let now = super::super::unix_ms();
        let mut result = Vec::new();
        for p in projects {
            let existing = current_states.remove(&p.id);
            let mut s = existing.clone().unwrap_or_default();
            if !s.conflict.is_empty()
                || s.head.is_none() && s.bootstrap_ms != 0 && now >= s.bootstrap_ms.saturating_add(5_000) {
                if let Some(oid) = s.observed.values().next() {
                    evaluate(&self.sync_repo(p.id, oid)?, &mut s, now)?;
                    if existing.as_ref() != Some(&s) {
                        s.revision=s.revision.checked_add(1).ok_or(StoreError::Internal)?;
                    }
                }
            }
            if existing.is_none_or(|before| before.revision != s.revision) {
                save(&db, p.id, &s)?;
                append_event(&db, "project.sync", &p.id.to_string(), &s.revision)?;
            }
            let mut spec = sources(&p, runner, s);
            if spec.initialize {
                let preparing: bool = db.query_row("SELECT EXISTS(SELECT 1 FROM commands c JOIN streams s ON s.id=c.stream_id
                    JOIN command_workspaces w ON w.command_id=c.id
                    WHERE s.project_id=$1 AND c.state IN ('pending','accepted')
                    AND w.setup_source='factory:managed')",
                    [p.id.to_string()], |r| r.get(0))?;
                spec.initialize = !preparing;
            }
            result.push(spec);
        }
        db.commit()?;
        Ok(result)
    }

    pub(crate) fn sync_offer(&self, runner: RunnerId, id: ProjectId, input: wire::Input, bundle: Option<&Path>) -> Result<wire::State> {
        let source_key = |spec: &wire::Project| -> Result<String> {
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
            return Err(StoreError::Invalid("Ungültiges Git-Bundle"));
        }
        let db = self.0.read().map_err(|_| StoreError::Internal)?;
        let p = project(&db, id)?;
        let s = state(&db, id)?.ok_or(StoreError::NotFound)?;
        let key = source_key(&sources(&p, runner, s.clone()))?;
        let previous = s.observed.get(&key).cloned();
        let repo = self.sync_repo(id, &input.oid)?;
        drop(db);
        if !git(&repo, &["cat-file", "-e", &format!("{}^{{commit}}", input.oid)])?.0 {
            let path = bundle.and_then(Path::to_str).ok_or(StoreError::Invalid("Git-Bundle fehlt"))?;
            let advertised = checked(&repo, &["bundle", "list-heads", path])?;
            if advertised.lines().count() != 1 || advertised.split_once(' ').map(|(oid,_)| oid) != Some(&input.oid) {
                return Err(StoreError::Invalid("Bundle enthält nicht genau den gemeldeten Basiscommit"));
            }
            checked(&repo, &["bundle", "unbundle", path])?;
        }
        keep(&repo, &input.oid)?;
        let mut connection = self.0.get().map_err(|_| StoreError::Internal)?;
        let db = connection.transaction()?;
        let current = project(&db, id)?;
        let mut s = state(&db, id)?.ok_or(StoreError::NotFound)?;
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
            evaluate(&repo, &mut s, now)?;
            s.revision=s.revision.checked_add(1).ok_or(StoreError::Internal)?;
            save(&db, id, &s)?;
            append_event(&db, "project.sync", &id.to_string(), &s.revision)?;
        }
        db.commit()?;
        drop(connection);
        if changed { self.wake_scheduler(); }
        Ok(s)
    }

    pub(crate) fn sync_download(&self, id: ProjectId, oid: &str, from: Option<&str>) -> Result<(tempfile::TempDir, fs::File, u64)> {
        let db = self.0.read().map_err(|_| StoreError::Internal)?;
        project(&db, id)?;
        let s = state(&db, id)?.ok_or(StoreError::NotFound)?;
        // Conflict tips must be retrievable too: otherwise the prescribed
        // manual merge cannot be performed on a runner that lacks those commits.
        if !valid_git_oid(oid) || s.head.as_deref() != Some(oid) && !s.conflict.iter().any(|tip| tip == oid) {
            return Err(StoreError::WorkConflict);
        }
        let repo = self.sync_repo(id, oid)?;
        drop(db);
        let dir = tempfile::tempdir().map_err(|_| StoreError::Internal)?;
        let bundle = dir.path().join("base.bundle");
        let reference = format!("refs/factory/commits/{oid}");
        let mut args = vec!["bundle", "create", bundle.to_str().ok_or(StoreError::Internal)?, &reference];
        let exclude;
        if let Some(from) = from.filter(|from| *from != oid && valid_git_oid(from)) {
            if ancestor(&repo, from, oid)? {
                exclude = format!("^{from}");
                args.push(&exclude);
            }
        }
        checked(&repo, &args)?;
        let file = fs::File::open(bundle).map_err(|_| StoreError::Internal)?;
        let len = file.metadata().map_err(|_| StoreError::Internal)?.len();
        Ok((dir, file, len))
    }

    #[cfg(test)]
    pub(crate) fn sync_ack(&self, runner: RunnerId, id: ProjectId, oid: &str) -> Result<()> {
        self.sync_report(runner, id, oid, None)
    }

    pub(crate) fn sync_report(&self, runner: RunnerId, id: ProjectId, oid: &str, error: Option<&str>) -> Result<()> {
        if error.is_some_and(|text| text.is_empty() || text.len() > 16_384) {
            return Err(StoreError::Invalid("Ungültiger Projekt-Sync-Blocker"));
        }
        let mut connection = self.0.get().map_err(|_| StoreError::Internal)?;
        let db = connection.transaction()?;
        project(&db, id)?;
        let mut s = state(&db, id)?.ok_or(StoreError::NotFound)?;
        if s.head.as_deref().unwrap_or_default() != oid { return Err(StoreError::WorkConflict); }
        if error.is_none() && !s.conflict.is_empty() { return Err(StoreError::WorkConflict); }
        let before = s.blocked.clone();
        match error {
            Some(error) => { s.blocked.insert(runner.to_string(), error.into()); }
            None => { s.blocked.remove(&runner.to_string()); }
        }
        if s.blocked != before {
            s.revision=s.revision.checked_add(1).ok_or(StoreError::Internal)?;
            save(&db, id, &s)?;
            append_event(&db, "project.sync", &id.to_string(), &s.revision)?;
        }
        if error.is_some() {
            db.execute("DELETE FROM project_sync_ready WHERE project_id=$1 AND runner_id=$2",
                params![id.to_string(), runner.to_string()])?;
            db.commit()?;
            return Ok(());
        }
        if !valid_git_oid(oid) { return Err(StoreError::WorkConflict); }
        let now = super::super::unix_ms();
        let was_ready: bool = db.query_row(
            "SELECT EXISTS(SELECT 1 FROM project_sync_ready
             WHERE project_id=$1 AND runner_id=$2 AND oid=$3 AND seen_ms>=$4)",
            params![id.to_string(), runner.to_string(), oid, now.saturating_sub(30_000)],
            |r| r.get(0),
        )?;
        db.execute("INSERT INTO project_sync_ready VALUES($1,$2,$3,$4) ON CONFLICT(project_id,runner_id) DO UPDATE SET oid=excluded.oid,seen_ms=excluded.seen_ms",
            params![id.to_string(), runner.to_string(), oid, now])?;
        db.commit()?;
        drop(connection);
        if !was_ready { self.wake_scheduler(); }
        Ok(())
    }

    pub(crate) fn resolve_sync(&self, id: ProjectId, input: wire::Resolve) -> Result<wire::State> {
        let mut connection = self.0.get().map_err(|_| StoreError::Internal)?;
        let db = connection.transaction()?;
        project(&db, id)?;
        let mut s = state(&db, id)?.ok_or(StoreError::NotFound)?;
        if s.revision != input.revision || s.conflict.len() < 2 { return Err(StoreError::WorkConflict); }
        let repo = self.sync_repo(id, &s.conflict[0])?;
        let selected = if let Some(oid) = input.commit {
            if !s.conflict.contains(&oid) { return Err(StoreError::Invalid("Commit gehört nicht zu diesem Konflikt")); }
            for (source, tip) in &s.observed {
                if !ancestor(&repo, tip, &oid)? { s.replace.insert(source.clone(), tip.clone()); }
            }
            oid
        } else {
            let mut merged = s.conflict[0].clone();
            for tip in &s.conflict[1..] {
                let (clean, out) = git(&repo, &["merge-tree", "--write-tree", &merged, tip])?;
                let tree = out.lines().next().unwrap_or_default();
                if !clean || !valid_git_oid(tree) {
                    return Err(StoreError::Invalid("Git-Dateikonflikte: Stände im Projektordner manuell zusammenführen und den Merge committen oder einen Stand in der Inbox auswählen"));
                }
                merged = checked(&repo, &["commit-tree", tree, "-p", &merged, "-p", tip, "-m", "Merge Factory project bases"])?;
            }
            merged
        };
        keep(&repo, &selected)?;
        s.head = Some(selected);
        s.conflict.clear();
        s.revision=s.revision.checked_add(1).ok_or(StoreError::Internal)?;
        save(&db, id, &s)?;
        append_event(&db, "project.sync", &id.to_string(), &s.revision)?;
        db.commit()?;
        drop(connection);
        self.wake_scheduler();
        Ok(s)
    }
}
