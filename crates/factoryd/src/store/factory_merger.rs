//! Shared direct Factory execution for Integrator and Project Engineer.
//! The compatibility actor ID is never registered as
//! a device or Runner; native sessions and archives remain ordinary commands.
use super::*;
use std::{path::PathBuf,collections::BTreeMap};

pub fn actor() -> RunnerId {
    FACTORY_EXECUTOR_ID.parse().expect("Factory actor ID")
}

fn retry_after_ms(blocker: Option<&str>, now: u64) -> u64 {
    let delay=match blocker {
        Some("claude_agent_unconfigured")=>60_000,
        Some("execution_idle")=>30_000,
        Some(_)=>5_000,
        None=>return 0,
    };
    now.saturating_add(delay)
}

#[test]
fn stateless_native_result_grace_is_durable_and_automatic() {
    assert_eq!(retry_after_ms(Some("execution_idle"),100),30_100);
    assert_eq!(retry_after_ms(Some("opencode_unavailable"),100),5_100);
    assert_eq!(retry_after_ms(Some("claude_agent_unconfigured"),100),60_100);
    assert_eq!(retry_after_ms(None,100),0);
    assert_eq!(retry_after_ms(Some("execution_idle"),u64::MAX),u64::MAX);
    assert!(!blocker_requires_input("execution_idle"));
}

pub(super) fn blocker_requires_input(code: &str) -> bool {
    !matches!(code, "opencode_unavailable" | "prompt_unconfirmed" | "workspace_failed" | "archive_failed" | "busy" | "execution_idle" | "agent_failed" | "internal_failure")
}

#[test]
fn automatic_merger_retries_are_distinct_from_user_blockers() {
    for code in ["opencode_unavailable", "prompt_unconfirmed", "workspace_failed", "archive_failed", "busy", "execution_idle", "agent_failed", "internal_failure"] {
        assert!(!blocker_requires_input(code), "{code}");
    }
    for code in ["git_failed", "model_missing", "claude_agent_unconfigured", "unknown"] {
        assert!(blocker_requires_input(code), "{code}");
    }
}

pub(super) fn blocker_reason(code: &str) -> &'static str {
    match code {
        "opencode_unavailable" => "Die Factory kann ihren OpenCode-Dienst nicht erreichen. Der Zugriff auf dieselbe Session wird automatisch erneut versucht; bei anhaltendem Ausfall den Factory-Dienst und dessen Ressourcenbudget prüfen.",
        "prompt_unconfirmed" => "OpenCode hat die Merger-Nachricht noch nicht bestätigt. Verlauf, Inbox und aktive Ausführung werden automatisch abgeglichen; eine fehlende Nachricht wird nur bei inaktiver Session mit derselben Nachrichten-ID zugestellt.",
        "execution_idle" => "Die Factory gleicht das Ergebnis der inaktiven OpenCode-Session nach einer Wartefrist automatisch erneut ab. Session und Arbeitsstand bleiben erhalten.",
        "workspace_failed" => "Der Merger-Arbeitsbereich konnte nicht vorbereitet werden. Die Vorbereitung wird automatisch erneut versucht; bei anhaltendem Fehler im Merger-Tab Pfad und Git-Basis prüfen.",
        "archive_failed" => "Der native Merger-Verlauf konnte nicht gelesen werden. Die Archivierung wird automatisch erneut versucht; bei anhaltendem Fehler die OpenCode-Verbindung prüfen.",
        "git_failed" => "Die Git-Prüfung des Merger-Arbeitsstands ist fehlgeschlagen. Im Merger-Tab den erhaltenen Arbeitsstand prüfen und den Git-Fehler beheben.",
        "claude_agent_unconfigured" => "Der Merger ist auf Claude Agent eingestellt, aber das Factory-OpenCode meldet das Modell nicht. Läuft factoryd ohne --claude-agent-config-dir, mit dieser Option neu starten; sonst den Benutzer von factoryd dort selbst in Claude Code anmelden (claude auth login). Der Merger versucht es danach jede Minute erneut; alternativ ein anderes Merger-Modell wählen.",
        "agent_failed" => "Der Integrator-Versuch ist beendet. Die Factory setzt die Konfliktlösung nach einer kurzen Wartezeit automatisch fort; Arbeitsstand und Verlauf bleiben erhalten.",
        "internal_failure" => "Ein interner Factory-Fehler verhindert die Integration. Die konkrete Ursache steht im Merger-Verlauf und Serverlog. Dieselbe Ausführung wird automatisch erneut versucht; Session und Arbeitsstand bleiben erhalten.",
        _ => "Der Merger meldet eine nicht unterstützte Blocker-Kennung. Factory aktualisieren und die Diagnose im Merger-Tab prüfen.",
    }
}

fn integration_observed(db: &Transaction<'_>, project: &str, command: CommandId) -> Result<()> {
    let rows=db.prepare("SELECT sequence FROM project_integrations
        WHERE project_id=$1 AND status<>'integrated'
          AND (merger_command=$2 OR merger_prepare=$2) ORDER BY sequence")?
        .query_map(params![project,command.to_string()],|r|r.get::<_,u64>(0))?
        .collect::<pg::Result<Vec<_>>>()?;
    let project=project.parse().map_err(|_|StoreError::Internal)?;
    for sequence in rows {
        super::intent_state::integration_transition(db,project,sequence)?;
    }
    Ok(())
}

fn personal_result_needs_publication(status: &str, owner: Option<&str>, command: &str) -> Result<bool> {
    // Another submission may already have integrated this source while its
    // native Merger turn was running. Retire that turn, not the integration:
    // never turn an integrated row back into a proposal or validate it again.
    if status == "integrated" { return Ok(false); }
    if matches!(status, "conflict" | "proposed") && owner == Some(command) {
        return Ok(true);
    }
    Err(StoreError::WorkConflict)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stateless_merger_restart_updates_intent_after_clearing_blocker_before_commit() {
        let source=include_str!("factory_merger.rs").split_once("\nimpl Store {").unwrap().1;
        let started=source.split_once("pub fn factory_merger_started(").unwrap().1
            .split_once("pub fn factory_merger_receipt(").unwrap().0;
        let clear=started.find("SET workspace_path=$1,blocker=NULL").unwrap();
        let observe=started.find("integration_observed(&db,&owner.project_id.to_string(),id)?").unwrap();
        let commit=started.find("db.commit()?").unwrap();
        assert!(clear<observe && observe<commit);
        assert!(!started.contains("DELETE"));
        assert!(!started.contains("result_oid="));
    }

    #[test]
    fn stateless_completed_integration_releases_its_old_merger_without_republication() {
        let command = "old-merger";
        for owner in [Some(command), Some("new-merger"), None] {
            assert!(!personal_result_needs_publication("integrated", owner, command).unwrap());
        }
        for status in ["conflict", "proposed"] {
            assert!(personal_result_needs_publication(status, Some(command), command).unwrap());
            assert!(matches!(personal_result_needs_publication(status, Some("new-merger"), command),
                Err(StoreError::WorkConflict)));
            assert!(matches!(personal_result_needs_publication(status, None, command),
                Err(StoreError::WorkConflict)));
        }
        assert!(matches!(personal_result_needs_publication("queued", Some(command), command),
            Err(StoreError::WorkConflict)));
    }

    #[test]
    fn stateless_every_explained_blocker_fits_the_database_rule() {
        // Check the actual migration and explanation match arms, not a second
        // hand-maintained allowlist. No Store, connection or test database.
        let source = include_str!("factory_merger.rs");
        let reasons = source.split_once("pub(super) fn blocker_reason(").unwrap().1
            .split_once("\nfn integration_observed(").unwrap().0;
        let explained = reasons.lines().filter_map(|line| {
            let arm = line.trim().strip_prefix('"')?;
            Some(arm.split_once('"').unwrap().0)
        }).collect::<std::collections::BTreeSet<_>>();
        assert!(!explained.is_empty());
        for code in &explained {
            assert_ne!(blocker_reason(code), blocker_reason("unsupported"), "{code}");
        }
        let migration = include_str!("../../postgres/157_factory_merger_internal_failure.sql");
        let rule = migration.split_once("CHECK(blocker IN (").unwrap().1
            .split_once("))").unwrap().0;
        let allowed = rule.split('\'').skip(1).step_by(2)
            .collect::<std::collections::BTreeSet<_>>();
        assert_eq!(explained, allowed, "Merger explanations and SQL constraint must agree");
        assert!(migration.contains("DROP CONSTRAINT factory_merger_executions_blocker_check"));
        assert!(migration.contains("ADD CONSTRAINT factory_merger_executions_blocker_check"));
        assert!(include_str!("../store.rs").contains(
            "include_str!(\"../postgres/157_factory_merger_internal_failure.sql\")"));
    }

    #[test]
    fn takeover_requires_a_fresh_absolute_exact_commit_observation() {
        let mut receipt=factory_protocol::project_sync::AdoptEmptyMerger {
            request_id:RequestId::new(),command:CommandId::new(),
            directory:if cfg!(windows) {r"C:\retired\merger"} else {"/retired/merger"}.into(),
            head:"a".repeat(40),session:"ses_factory_example".into(),observed_ms:1_000_000,
        };
        assert!(valid_takeover_observation(&receipt,1_600_000));
        assert!(!valid_takeover_observation(&receipt,1_600_001));
        assert!(!valid_takeover_observation(&receipt,999_999));
        receipt.directory="relative/path".into();
        assert!(!valid_takeover_observation(&receipt,1_000_000));
        receipt.directory=if cfg!(windows) {r"C:\retired\merger"} else {"/retired/merger"}.into();
        receipt.head="main".into();
        assert!(!valid_takeover_observation(&receipt,1_000_000));
    }

    #[test]
    fn takeover_cannot_retire_a_factory_command_or_an_unrelated_legacy_stream() {
        let command=RunnerCommand {
            id:CommandId::new(),intent_key:None,stream_id:StreamId::new(),runner_id:RunnerId::new(),
            ownership_epoch:1,kind:CommandKind::RunAgent,state:CommandState::Accepted,
            result:None,workspace_spec:None,agent_progress:None,created_unix_ms:1,
            agent_spec:Some(serde_json::from_value(serde_json::json!({
                "role":MERGER_ROLE,"prompt":"merge","profile":{
                    "toolchain":"","start_command":"","test_command":"","provider_id":"opencode","model_id":"model"
                }
            })).unwrap()),
        };
        let mut prepare=command.clone();
        prepare.id=CommandId::new();
        prepare.kind=CommandKind::PrepareWorkspace;
        prepare.state=CommandState::Succeeded;
        prepare.agent_spec=None;
        assert!(legacy_identity_matches(&command,&prepare,&command.session_id()));
        for field in 0..4 {
            let mut other=prepare.clone();
            match field {
                0=>other.stream_id=StreamId::new(),
                1=>other.runner_id=RunnerId::new(),
                2=>other.ownership_epoch+=1,
                _=>other.state=CommandState::Failed,
            }
            assert!(!legacy_identity_matches(&command,&other,&command.session_id()));
        }
        assert!(!legacy_identity_matches(&command,&prepare,"different-session"));
        let mut factory=command.clone();
        factory.runner_id=actor();
        prepare.runner_id=actor();
        assert!(!legacy_identity_matches(&factory,&prepare,&factory.session_id()));
    }
}

fn valid_takeover_observation(receipt: &factory_protocol::project_sync::AdoptEmptyMerger, now: u64) -> bool {
    receipt.observed_ms<=now && now.saturating_sub(receipt.observed_ms)<=600_000
        && valid_git_oid(&receipt.head) && PathBuf::from(&receipt.directory).is_absolute()
}

fn legacy_identity_matches(command: &RunnerCommand, prepare: &RunnerCommand, session: &str) -> bool {
    command.runner_id!=actor() && command.kind==CommandKind::RunAgent
        && command.state==CommandState::Accepted && command.session_root()==command.id
        && command.agent_spec.as_ref().is_some_and(|agent|agent.role==MERGER_ROLE)
        && command.session_id()==session && prepare.kind==CommandKind::PrepareWorkspace
        && prepare.state==CommandState::Succeeded && prepare.runner_id==command.runner_id
        && prepare.stream_id==command.stream_id && prepare.ownership_epoch==command.ownership_epoch
}

pub struct Execution {
    pub command: RunnerCommand,
    pub directory: PathBuf,
    pub repository: PathBuf,
    pub archive_cursor: Option<String>,
    pub archive_revision: u64,
    pub prompt_admitted: bool,
    pub prompt_attempted: bool,
    pub archive_complete: bool,
    pub settlement_ready: bool,
    pub rowid: u64,
}

pub(super) fn schedule_prepare(db: &Transaction<'_>, project: ProjectId) -> Result<()> {
    let head=super::project_sync::confirmed_checkout_base(db,project)?;
    let project_record=super::relational::load_project(db,project)?;
    let mut owner=Store::create_stream_in(db,&CreateStream {
        request_id:RequestId::new(),project_id:project,runner_id:actor(),
        goal:"Project Merger".into(),ticket_ids:vec![],
    })?;
    let command=RunnerCommand {
        id:CommandId::new(),intent_key:None,stream_id:owner.id,runner_id:actor(),
        ownership_epoch:owner.ownership_epoch,kind:CommandKind::PrepareWorkspace,
        state:CommandState::Pending,result:None,agent_spec:None,agent_progress:None,
        created_unix_ms:crate::unix_ms(),
        workspace_spec:Some(WorkspaceSpec {
            project_id:project,branch:owner.branch.clone(),base_branch:project_record.base_branch,
            checkpoint:None,target_git:None,setup:Some(ProjectSetup {
                repository_source:format!("{SYNC_REPOSITORY_PREFIX}{head}"),runner_id:actor(),
                repository_path:String::new(),service_registration:String::new(),harness:None,
            }),
        }),
    };
    super::command_storage::insert(db,&command)?;
    event(db,"command.created",command.id.to_string(),&command)?;
    super::work::save_stream(db,&mut owner,StreamState::Queued)?;
    db.execute("INSERT INTO project_mergers(project_id,stream_id,prepare_id) VALUES($1,$2,$3)
        ON CONFLICT(project_id) DO UPDATE SET stream_id=excluded.stream_id,
        prepare_id=excluded.prepare_id,command_id=NULL",
        params![project.to_string(),owner.id.to_string(),command.id.to_string()])?;
    db.execute("INSERT INTO factory_merger_executions(command_id,project_id,workspace_path)
        VALUES($1,$2,'')",params![command.id.to_string(),project.to_string()])?;
    Ok(())
}

pub(super) fn track(db: &Transaction<'_>, project: ProjectId, command: CommandId) -> Result<()> {
    db.execute("INSERT INTO factory_merger_executions(command_id,project_id,workspace_path)
        SELECT $1,$2,workspace_path FROM project_mergers m JOIN factory_merger_executions e
        ON e.command_id=m.prepare_id WHERE m.project_id=$2",
        params![command.to_string(),project.to_string()])?;
    Ok(())
}

impl Store {
    pub(crate) fn adopt_empty_merger(&self, project: ProjectId,
        receipt: factory_protocol::project_sync::AdoptEmptyMerger) -> Result<()> {
        self.mutate(receipt.request_id,&format!("project.merger.adopt/{project}"),&receipt,|db| {
            let now=crate::unix_ms();
            if !valid_takeover_observation(&receipt,now) {
                return Err(StoreError::Invalid("Frische Prüfung des leeren, sauberen Merger-Arbeitsstands erforderlich"));
            }
            let (prepare,id)=db.query_row("SELECT prepare_id,command_id FROM project_mergers WHERE project_id=$1",
                [project.to_string()],|r|Ok((r.get::<_,String>(0)?,r.get::<_,Option<String>>(1)?)))?;
            if id.as_deref()!=Some(receipt.command.to_string().as_str()) {return Err(StoreError::WorkConflict);}
            let mut command=super::command_storage::load(db,receipt.command)?;
            let prepare=super::command_storage::load(db,prepare.parse().map_err(|_|StoreError::Internal)?)?;
            let stopped:bool=db.query_row("SELECT NOT EXISTS(SELECT 1 FROM factory_merger_workers
                WHERE runner_id=$1 AND seen_ms>=$2)",params![command.runner_id.to_string(),now.saturating_sub(30_000)],|r|r.get(0))?;
            let empty:bool=db.query_row("SELECT NOT EXISTS(SELECT 1 FROM archive_messages WHERE command_id=$1)",
                [command.id.to_string()],|r|r.get(0))?;
            let exclusive:bool=db.query_row("SELECT NOT EXISTS(SELECT 1 FROM commands
                WHERE stream_id=$1 AND id<>$2 AND state IN ('pending','accepted'))",
                params![command.stream_id.to_string(),command.id.to_string()],|r|r.get(0))?;
            let base_matches=matches!(&prepare.result,Some(CommandOutput::Workspace {workspace})
                if workspace.path==receipt.directory && workspace.base_commit==receipt.head);
            if !legacy_identity_matches(&command,&prepare,&receipt.session) || !stopped || !empty || !exclusive || !base_matches {
                return Err(StoreError::Invalid("Merger-Übernahme gesperrt: Ausführung, Verlauf oder Arbeitsstand stimmen nicht mit der Prüfung überein"));
            }
            db.execute("INSERT INTO factory_merger_takeovers(old_command_id,project_id,old_directory,head_oid,session_id,observed_ms)
                VALUES($1,$2,$3,$4,$5,$6)",
                params![command.id.to_string(),project.to_string(),receipt.directory,receipt.head,receipt.session,receipt.observed_ms])?;
            command.state=CommandState::Failed;
            command.result=Some(CommandOutput::Agent {agent:AgentProgress {
                session_id:command.session_id(),message_id:agent_message_id(command.id),phase:AgentPhase::Interrupted,
                summary:"Leere, nicht zugestellte Merger-Session nach geprüfter Übernahme stillgelegt. Alter Arbeitsbereich bleibt erhalten.".into(),
            }});
            if let Some(CommandOutput::Agent {agent})=&command.result {command.agent_progress=Some(agent.clone());}
            super::work::save_command(db,&command,"failed")?;
            let mut owner=super::work::stream(db,command.stream_id)?;
            // This verified empty stream has been retired, not left waiting for
            // a Runner that must now be removed. The failed command and audited
            // takeover retain the exact reason; no successful merge is claimed.
            super::work::save_stream(db,&mut owner,StreamState::Completed)?;
            db.execute("UPDATE project_integrations SET status='queued',merger_prepare=NULL,merger_command=NULL,
                retry_after_ms=0 WHERE project_id=$1 AND merger_command=$2 AND status='conflict'",
                params![project.to_string(),command.id.to_string()])?;
            // Only the active pointer is retired. Old streams, archives, native
            // state, credentials and filesystem contents are not deleted here.
            db.execute("DELETE FROM project_mergers WHERE project_id=$1",[project.to_string()])?;
            Ok(())
        })?;
        self.wake_scheduler();
        Ok(())
    }

    /// One bounded batch. No global command history or native messages are read.
    /// Only actual retry/cleanup deadlines can wake an empty native executor.
    /// New jobs and changed inputs use the existing committed event channel.
    pub fn factory_session_deadline(&self,orchestrator:bool)->Result<Option<u64>> {
        let db=self.0.read().map_err(|_|StoreError::Internal)?;
        Ok(db.query_row("SELECT min(due) FROM (
            SELECT greatest(e.retry_after_ms,COALESCE(retry.retry_after_ms,0)) AS due
            FROM factory_merger_executions e JOIN commands c ON c.id=e.command_id
            LEFT JOIN command_workspaces w ON w.command_id=c.id
            LEFT JOIN command_agents agent ON agent.command_id=c.id
            LEFT JOIN archive_status a ON a.command_id=c.id
            LEFT JOIN direct_queue_retries retry ON retry.command_id=c.id
            JOIN active_projects p ON p.id=e.project_id
            WHERE c.runner_id=$1 AND (c.state IN ('pending','accepted')
                OR (c.kind='run_agent' AND c.state IN ('succeeded','failed') AND e.prompt_admitted
                    AND NOT COALESCE(a.final_scan_complete,false)))
                AND (($2 AND agent.role IN ('orchestrator','orchestrator-question','orchestrator-memory'))
                    OR (NOT $2 AND COALESCE(agent.role,'') NOT IN ('orchestrator','orchestrator-question','orchestrator-memory')))
                AND (w.branch IS NULL OR w.branch<>$3 OR (c.state='accepted' AND EXISTS(
                    SELECT 1 FROM agent_policy_stops stopped WHERE stopped.command_id=c.id)))
                AND (c.state='accepted' OR NOT p.paused)
                AND greatest(e.retry_after_ms,COALESCE(retry.retry_after_ms,0))>$4
            UNION ALL SELECT j.retry_after_ms FROM project_agent_session_deletions j
                JOIN commands c ON c.id=j.execution_id
                WHERE NOT $2 AND c.runner_id=$1 AND NOT j.complete AND j.retry_after_ms>$4
            ) deadlines",params![actor().to_string(),orchestrator,
                factory_protocol::releases::AGENT_WORKSPACE,crate::unix_ms()],|r|r.get(0))?)
    }

    pub fn factory_session_executions(&self, after: Option<(u64,String)>, orchestrator: bool) -> Result<Vec<Execution>> {
        let db=self.0.read().map_err(|_|StoreError::Internal)?;
        let (after_row,after_id)=after.unwrap_or_default();
        let records=db.prepare("SELECT e.command_id,e.workspace_path,e.archive_cursor,
            COALESCE(a.revision,0)::text,e.prompt_admitted,e.project_id,c.stream_id,COALESCE(a.final_scan_complete,false),e.prompt_attempted,c.rowid,
              COALESCE(e.blocker='execution_idle',false)
            FROM factory_merger_executions e JOIN commands c ON c.id=e.command_id
            LEFT JOIN command_workspaces w ON w.command_id=c.id
            LEFT JOIN command_agents agent ON agent.command_id=c.id
            LEFT JOIN archive_status a ON a.command_id=c.id
            JOIN active_projects p ON p.id=e.project_id
            WHERE c.runner_id=$4 AND (c.state IN ('pending','accepted')
                OR (c.kind='run_agent' AND c.state IN ('succeeded','failed') AND e.prompt_admitted
                    AND NOT COALESCE(a.final_scan_complete,false)))
                AND (($6 AND agent.role IN ('orchestrator','orchestrator-question','orchestrator-memory'))
                    OR (NOT $6 AND COALESCE(agent.role,'') NOT IN ('orchestrator','orchestrator-question','orchestrator-memory')))
                AND (w.branch IS NULL OR w.branch<>$5 OR (c.state='accepted' AND EXISTS(
                    SELECT 1 FROM agent_policy_stops stopped WHERE stopped.command_id=c.id)))
              AND (c.state='accepted' OR NOT p.paused)
              AND e.retry_after_ms<=$1
              AND NOT EXISTS(SELECT 1 FROM direct_queue_retries retry WHERE retry.command_id=c.id AND retry.retry_after_ms>$1)
              AND (c.rowid,c.id)>($2,$3)
            ORDER BY c.rowid,c.id LIMIT 4")?
            .query_map(params![crate::unix_ms(),after_row,after_id,actor().to_string(),factory_protocol::releases::AGENT_WORKSPACE,orchestrator],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,
                r.get::<_,Option<String>>(2)?,r.get::<_,String>(3)?.parse::<u64>().map_err(|_|pg::Error::Conversion)?,r.get::<_,bool>(4)?,
                r.get::<_,String>(5)?,r.get::<_,String>(6)?,r.get::<_,bool>(7)?,r.get::<_,bool>(8)?,r.get::<_,u64>(9)?,r.get::<_,bool>(10)?)))?
            .collect::<pg::Result<Vec<_>>>()?;
        let ids=records.iter().map(|r|r.0.parse().map_err(|_|StoreError::Internal))
            .collect::<Result<Vec<CommandId>>>()?;
        let commands=super::command_storage::for_ids(&db,&ids)?.into_iter()
            .map(|c|(c.id.to_string(),c)).collect::<BTreeMap<_,_>>();
        records.into_iter().map(|(id,path,cursor,revision,admitted,project,stream,complete,attempted,rowid,settlement_ready)| {
            let command=commands.get(&id).cloned().ok_or(StoreError::Internal)?;
            let directory=if super::factory_orchestrator::is_command(&command) {
                // OpenCode's location is a technical configuration namespace,
                // not a project workspace. No repository is copied or prepared.
                let profile=&command.agent_spec.as_ref().ok_or(StoreError::Internal)?.profile;
                let key=format!("{:x}",Sha256::digest(serde_json::to_vec(profile)?));
                self.2.join("factory-control").join(key)
            } else if path.is_empty() {
                self.2.join("factory-merger-workspaces").join(project.clone()).join(stream)
            } else {PathBuf::from(path)};
            Ok(Execution {command,directory,repository:self.2.join(project),
                archive_cursor:cursor,archive_revision:revision,prompt_admitted:admitted,
                prompt_attempted:attempted,archive_complete:complete,settlement_ready,rowid})
        }).collect()
    }

    pub fn factory_merger_started(&self, id: CommandId, path: &str) -> Result<()> {
        let mut connection=self.0.get().map_err(|_|StoreError::Internal)?;
        let db=connection.transaction()?;
        let mut command=super::command_storage::load(&db,id)?;
        if command.runner_id!=actor() || !matches!(command.state,CommandState::Pending|CommandState::Accepted) {
            return Err(StoreError::WorkConflict);
        }
        command.state=CommandState::Accepted;
        super::work::save_command(&db,&command,"accepted")?;
        let mut owner=super::work::stream(&db,command.stream_id)?;
        super::work::save_stream(&db,&mut owner,StreamState::Running)?;
        db.execute("UPDATE factory_merger_executions SET workspace_path=$1,blocker=NULL WHERE command_id=$2",
            params![path,id.to_string()])?;
        // Clearing the previous blocker starts recovery, not a successful
        // integration. Publish that transition atomically with the new owner.
        integration_observed(&db,&owner.project_id.to_string(),id)?;
        db.commit()?;
        Ok(())
    }

    pub fn factory_merger_receipt(&self, id: CommandId, admitted: bool,
        cursor: Option<&str>, blocker: Option<&str>) -> Result<()> {
        let mut connection=self.0.get().map_err(|_|StoreError::Internal)?;
        let db=connection.transaction()?;
        let project=db.query_row("SELECT project_id FROM factory_merger_executions
            WHERE command_id=$1 FOR UPDATE",[id.to_string()],
            |r|r.get::<_,String>(0))?;
        db.execute("UPDATE factory_merger_executions SET prompt_admitted=prompt_admitted OR $1,
            archive_cursor=$2,blocker=$3,retry_after_ms=$4 WHERE command_id=$5",
            params![admitted,cursor,blocker,retry_after_ms(blocker,crate::unix_ms()),id.to_string()])?;
        // Also repairs pre-update commands with an already-recorded blocker,
        // within the retry's write transaction, never in the UI read path.
        integration_observed(&db,&project,id)?;
        db.commit()?;
        Ok(())
    }

    pub fn factory_merger_prompt_attempt(&self, id: CommandId) -> Result<()> {
        let db=self.0.get().map_err(|_|StoreError::Internal)?;
        db.execute("UPDATE factory_merger_executions SET prompt_attempted=true WHERE command_id=$1",
            [id.to_string()])?;
        Ok(())
    }

    pub fn factory_merger_progress(&self, id: CommandId, phase: AgentPhase, summary: &str) -> Result<()> {
        let mut connection=self.0.get().map_err(|_|StoreError::Internal)?;
        let db=connection.transaction()?;
        let mut command=super::command_storage::load(&db,id)?;
        if command.runner_id!=actor() || command.state!=CommandState::Accepted {return Err(StoreError::WorkConflict);}
        let next=AgentProgress {session_id:command.session_id(),message_id:agent_message_id(id),phase,summary:summary.into()};
        if command.agent_progress.as_ref()!=Some(&next) {
            command.agent_progress=Some(next);
            super::work::save_command(&db,&command,"accepted")?;
            let mut owner=super::work::stream(&db,command.stream_id)?;
            let status=match phase {
                AgentPhase::WaitingInput=>StreamState::WaitingInput,
                AgentPhase::Unknown=>StreamState::Blocked,
                _=>StreamState::Running,
            };
            if owner.status!=status {super::work::save_stream(&db,&mut owner,status)?;}
        }
        db.commit()?;
        Ok(())
    }

    pub fn factory_merger_finished(&self, id: CommandId, output: CommandOutput,
        result_oid: Option<&str>) -> Result<()> {
        let mut connection=self.0.get().map_err(|_|StoreError::Internal)?;
        let db=connection.transaction()?;
        let mut command=super::command_storage::load(&db,id)?;
        if command.runner_id!=actor() || command.state!=CommandState::Accepted {return Err(StoreError::WorkConflict);}
        if db.query_row("SELECT EXISTS(SELECT 1 FROM session_interrupts WHERE command_id=$1 AND NOT settled)",
            [id.to_string()], |r|r.get::<_,bool>(0))? { return Err(StoreError::WorkConflict); }
        if let Some(oid)=result_oid {
            if !valid_git_oid(oid) {return Err(StoreError::Invalid("Invalid Merger result"));}
            let project=super::work::stream(&db,command.stream_id)?.project_id;
            let sequence=if let Some((sequence,base,source))=personal_merger(&command) {
                let (status,owner)=db.query_row("SELECT status,merger_command FROM project_integrations
                    WHERE project_id=$1 AND sequence=$2 FOR UPDATE",
                    params![project.to_string(),sequence],
                    |r|Ok((r.get::<_,String>(0)?,r.get::<_,Option<String>>(1)?)))?;
                if !personal_result_needs_publication(&status,owner.as_deref(),&id.to_string())? {
                    0
                } else {
                    if db.execute("UPDATE project_integrations i SET status='proposed',resolution_oid=$1
                        WHERE i.project_id=$2 AND i.sequence=$3 AND i.base_oid=$4 AND COALESCE(i.resolution_oid,i.oid)=$5
                          AND (i.status='conflict' OR (i.status='proposed' AND EXISTS(
                              SELECT 1 FROM project_validation_runs v
                              JOIN project_integrations checked ON checked.sequence=v.integration
                              WHERE checked.project_id=i.project_id AND v.commit_oid=i.resolution_oid
                                  AND v.repair_command=$6 AND v.state IN ('failed','script_error'))))
                          AND i.merger_command=$6",
                        params![oid,project.to_string(),sequence,base,source,id.to_string()])?!=1 {
                        return Err(StoreError::WorkConflict);
                    }
                    if oid==source {
                        // A tooling/cache repair may intentionally leave Git unchanged.
                        // Run the exact candidate again rather than stranding the proposal.
                        super::project_checks::retry_failed_candidate(&db,sequence,oid)?;
                    }
                    super::project_checks::queue(&db,sequence,oid)?;
                    sequence
                }
            } else if project_merger_base(&command)==Some(oid) {
                // A diagnosis without changes must not add a redundant integration.
                0
            } else {
                let source=format!("merger/{id}");
                db.execute("INSERT INTO project_integrations(project_id,source,command_id,oid)
                    VALUES($1,$2,$3,$4) ON CONFLICT(project_id,source,oid) DO NOTHING",
                    params![project.to_string(),source,id.to_string(),oid])?;
                db.query_row("SELECT sequence FROM project_integrations WHERE command_id=$1",
                    [id.to_string()],|r|r.get(0))?
            };
            if sequence!=0 {
                super::git_journal::milestone(&db,project,sequence,
                    factory_protocol::project_sync::MergerIntegrationStep::Handoff,oid,None,None)?;
                super::sync_targets::changed(&db,project)?;
            }
        }
        let succeeded=matches!(&output,CommandOutput::Workspace {..})
            || matches!(&output,CommandOutput::Agent {agent} if agent.phase==AgentPhase::Succeeded);
        command.state=if succeeded {CommandState::Succeeded} else {CommandState::Failed};
        command.agent_progress=match &output {CommandOutput::Agent {agent}=>Some(agent.clone()),_=>None};
        command.result=Some(output);
        super::work::save_command(&db,&command,if succeeded {"succeeded"} else {"failed"})?;
        let mut owner=super::work::stream(&db,command.stream_id)?;
        super::work::save_stream(&db,&mut owner,if succeeded {StreamState::Completed} else {StreamState::Blocked})?;
        // Final archival traverses every message again, including revisions of
        // assistant steps that were first observed while still streaming.
        db.execute("UPDATE factory_merger_executions SET blocker=NULL,retry_after_ms=0,archive_cursor=NULL WHERE command_id=$1",
            [id.to_string()])?;
        let project=owner.project_id.to_string();
        integration_observed(&db,&project,id)?;
        if super::factory_engineer::is_factory(&command) {
            super::directs::completed(&db,&command)?;
        }
        db.commit()?;
        self.wake_scheduler();
        Ok(())
    }

    pub fn factory_merger_pending_prompt(&self, project: ProjectId) -> Result<Option<(RequestId,String,bool,bool)>> {
        let db=self.0.read().map_err(|_|StoreError::Internal)?;
        db.query_row("SELECT q.request_id,convert_from(q.prompt_utf8,'UTF8'),q.delivery_attempted,q.delivery_retry FROM project_merger_prompts q
            JOIN active_projects p ON p.id=q.project_id
            WHERE q.project_id=$1 AND NOT p.paused AND q.command_id IS NULL ORDER BY q.sequence LIMIT 1",
            [project.to_string()],|r|Ok((r.get::<_,String>(0)?.parse().map_err(|_|pg::Error::Conversion)?,r.get(1)?,r.get(2)?,r.get(3)?)))
            .optional().map_err(Into::into)
    }

    pub fn factory_merger_latest_prompt(&self, command: CommandId) -> Result<Option<RequestId>> {
        let db=self.0.read().map_err(|_|StoreError::Internal)?;
        db.query_row("SELECT request_id FROM project_merger_prompts
            WHERE command_id=$1 AND native_queued ORDER BY sequence DESC LIMIT 1",
            [command.to_string()],|r|r.get::<_,String>(0)?.parse().map_err(|_|pg::Error::Conversion))
            .optional().map_err(Into::into)
    }

    pub fn factory_merger_assign_prompt(&self, project: ProjectId, request: RequestId, command: CommandId) -> Result<()> {
        let db=self.0.get().map_err(|_|StoreError::Internal)?;
        db.execute("UPDATE project_merger_prompts SET command_id=$1,native_queued=true,blocker=NULL
            WHERE project_id=$2 AND request_id=$3 AND command_id IS NULL",
            params![command.to_string(),project.to_string(),request.to_string()])?;
        Ok(())
    }

    pub fn factory_merger_queued_attempt(&self, request: RequestId) -> Result<()> {
        let db=self.0.get().map_err(|_|StoreError::Internal)?;
        db.execute("UPDATE project_merger_prompts SET delivery_attempted=true,delivery_retry=false
            WHERE request_id=$1 AND command_id IS NULL",[request.to_string()])?;
        Ok(())
    }
}
