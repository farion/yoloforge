use super::{command_storage::integer, *};
use factory_protocol::project_agents::{AgentSession, Assignment, CleanupStatus, DeletionReport, DeleteSessions, ProjectAgents, SessionDeletion};

// Current assignments, not recent command history. A question keeps its
// Implementer assigned; a queued Intent or one handed to Review does not.
const ASSIGNMENTS: &str = "SELECT t.id,COALESCE(t.intent_title,t.title),t.key,a.role,
        p.phase IS DISTINCT FROM 'waiting_input' AS working
    FROM tickets t
    JOIN commands c ON c.id=t.execution_command OR c.id=(SELECT v.reviewer_id FROM validations v
        WHERE v.ticket_id=t.id ORDER BY v.rowid DESC LIMIT 1)
    LEFT JOIN command_agents a ON a.command_id=c.id
    LEFT JOIN command_progress p ON p.command_id=c.id
    WHERE t.project_id=$1 AND NOT t.draft
      AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id)
      AND c.state='accepted' AND c.kind='run_agent'
      AND ((COALESCE(a.role,'')='' AND c.id=t.execution_command AND NOT COALESCE(a.discussion,false)
          AND factory_intent_lifecycle(t.status) IN ('in_progress','recovery_queued'))
         OR (a.role='reviewer' AND factory_intent_lifecycle(t.status)='validating'))";

const ROLE: &str = "CASE a.role
        WHEN 'orchestrator-question' THEN 'orchestrator'
        WHEN 'orchestrator-memory' THEN 'memorizer'
        WHEN 'release-agent' THEN 'engineer'
        ELSE a.role END";
// Past Engineer turns still belong to the project when the Direct no longer
// points at their stream. The reserved role distinguishes them from user chats.
const TURNS: &str = "SELECT {role} AS role,
        COALESCE(a.continuation_root,c.id) AS root,c.id,c.state,c.created_ms,c.rowid,p.phase,
        ROW_NUMBER() OVER (PARTITION BY COALESCE(a.continuation_root,c.id) ORDER BY c.rowid DESC) AS turn
    FROM commands c JOIN command_agents a ON a.command_id=c.id JOIN streams s ON s.id=c.stream_id
    LEFT JOIN command_progress p ON p.command_id=c.id
    WHERE s.project_id=$1 AND c.kind='run_agent' AND (
        a.role IN ('orchestrator','orchestrator-question','memorizer','orchestrator-memory','supervisor')
        OR (a.role='merger' AND c.runner_id=$2 AND NOT a.direct_merge_prompt)
        OR a.role='release-agent')";

const SESSION_HEADS: &str = "SELECT * FROM ({turns}) turns
    WHERE turn=1 AND NOT EXISTS(SELECT 1 FROM project_agent_session_deletions d WHERE d.root_id=turns.root AND d.complete)";
const SESSIONS: &str = "WITH roots AS (
    SELECT *, ROW_NUMBER() OVER (PARTITION BY role ORDER BY (state IN ('accepted','pending')) DESC,rowid DESC) AS rank
    FROM ({heads}) heads
)
SELECT role,root,id,CASE WHEN state='accepted' AND phase='waiting_input' THEN 'waiting_input'
    WHEN state='accepted' AND phase='finalizing' THEN 'finalizing'
    ELSE state END,created_ms::text AS created_ms FROM roots
    WHERE role<>'engineer' OR root=(SELECT d.root_command_id FROM release_agents owner
        JOIN directs d ON d.id=owner.direct_id WHERE owner.project_id=$1)
    ORDER BY role,rank";

// Every turn on the candidate root must be terminal, of the same role and
// project, and have no pending input. An idle Engineer Direct may be reset;
// other roles keep their current session.
const DELETE_SCOPE: &str = "WITH turns AS ({turns})
    INSERT INTO project_agent_session_deletions(root_id,execution_id)
    SELECT t.root,t.id FROM turns t WHERE t.turn=1 AND t.role=$3
      AND ($3 IN ('engineer','merger') OR EXISTS(SELECT 1 FROM turns newer WHERE newer.turn=1 AND newer.role=t.role AND newer.rowid>t.rowid
          AND NOT EXISTS(SELECT 1 FROM project_agent_session_deletions j WHERE j.root_id=newer.root)))
      AND NOT EXISTS(SELECT 1 FROM directs d WHERE d.root_command_id=t.root AND (
          ($3<>'engineer' AND d.state='open')
          OR EXISTS(SELECT 1 FROM commands c WHERE c.stream_id=d.stream_id AND c.state IN ('pending','accepted'))
          OR EXISTS(SELECT 1 FROM direct_pending_turns p WHERE p.direct_id=d.id)))
      AND NOT EXISTS(SELECT 1 FROM project_mergers m JOIN commands current ON current.id=m.command_id
          JOIN command_agents a ON a.command_id=m.command_id
          WHERE current.state IN ('pending','accepted') AND COALESCE(a.continuation_root,m.command_id)=t.root)
      AND NOT EXISTS(SELECT 1 FROM project_integrations i JOIN command_agents a ON a.command_id=i.merger_command
          WHERE i.status<>'integrated' AND COALESCE(a.continuation_root,i.merger_command)=t.root)
      AND NOT EXISTS(SELECT 1 FROM project_mergers m JOIN command_agents a ON a.command_id=m.command_id
          WHERE $3<>'merger' AND COALESCE(a.continuation_root,m.command_id)=t.root)
      AND NOT EXISTS(SELECT 1 FROM commands c JOIN command_agents a ON a.command_id=c.id
          JOIN streams s ON s.id=c.stream_id
          WHERE COALESCE(a.continuation_root,c.id)=t.root AND (
              c.state NOT IN ('succeeded','failed') OR s.project_id<>$1 OR ({role})<>$3 OR a.direct_merge_prompt
              OR a.provider_id=$4 OR c.runner_id<>(SELECT runner_id FROM commands WHERE id=t.id)
              OR EXISTS(SELECT 1 FROM questions q WHERE q.command_id=c.id AND q.state IN ('pending','answer_queued','rejected'))
              OR EXISTS(SELECT 1 FROM session_prompt_queue q WHERE q.command_id=c.id)))
      AND NOT EXISTS(SELECT 1 FROM commands c JOIN command_agents a ON a.command_id=c.id
           WHERE $3='engineer' AND COALESCE(a.continuation_root,c.id)=t.root AND (
               c.id=ANY($5::text[])
               OR EXISTS(SELECT 1 FROM project_releases r WHERE r.id=c.id AND r.status='running')
              OR EXISTS(SELECT 1 FROM project_engineer_release_requests q WHERE q.command_id=c.id
                  AND NOT q.configuration_blocked AND NOT EXISTS(SELECT 1 FROM project_releases r WHERE r.id=c.id))))
      AND NOT EXISTS(SELECT 1 FROM tickets ticket WHERE ticket.project_id=$1 AND ticket.requested_session=t.root
          AND NOT ticket.draft AND factory_intent_lifecycle(ticket.status) NOT IN ('done','cancelled'))
    ON CONFLICT(root_id) DO NOTHING";

// For Engineer sessions the latest continuation can be the failed attempt at
// a new checkout that triggered reopening. Use the original execution's
// identity, including for previously queued jobs, without changing their owner.
const NEXT_DELETION: &str = "SELECT j.root_id,c.id,c.ownership_epoch::text AS ownership_epoch,
        EXISTS(SELECT 1 FROM commands k LEFT JOIN command_agents ka ON ka.command_id=k.id
            WHERE COALESCE(ka.continuation_root,k.id)=j.root_id AND
                (EXISTS(SELECT 1 FROM archive_status ar WHERE ar.command_id=k.id)
                 OR EXISTS(SELECT 1 FROM events e WHERE e.aggregate_id=k.id AND e.entity_state='accepted')))
    FROM project_agent_session_deletions j JOIN commands queued ON queued.id=j.execution_id
    JOIN command_agents root_agent ON root_agent.command_id=j.root_id
    JOIN commands c ON c.id=CASE WHEN root_agent.role='release-agent' THEN j.root_id ELSE j.execution_id END
        AND c.runner_id=queued.runner_id
    WHERE queued.runner_id=$1 AND NOT j.complete AND j.retry_after_ms<=$2
    ORDER BY j.retry_after_ms,queued.rowid LIMIT 1";

pub(super) fn deleting(tx: &Connection, root: CommandId) -> Result<bool> {
    Ok(tx.query_row("SELECT EXISTS(SELECT 1 FROM project_agent_session_deletions WHERE root_id=$1)",
        [root.to_string()], |row| row.get(0))?)
}

pub(super) fn engineer_deletion(tx: &Connection, project: ProjectId) -> Result<Option<CommandId>> {
    tx.query_row("SELECT deletion.root_id FROM project_agent_session_deletions deletion
        JOIN command_agents a ON a.command_id=deletion.root_id
        JOIN commands c ON c.id=a.command_id JOIN streams s ON s.id=c.stream_id
        WHERE s.project_id=$1 AND a.role='release-agent' AND NOT deletion.complete
        ORDER BY c.rowid LIMIT 1", [project.to_string()],
        |r|r.get::<_,String>(0)).optional()?
        .map(|id|id.parse().map_err(|_|StoreError::Internal)).transpose()
}

fn engineer_clear_blocker(clearing: bool, active_input: bool, protected_history: bool) -> Option<&'static str> {
    if clearing {
        Some("Der Engineer-Verlauf wird gerade geleert. Neue Nachrichten werden danach verarbeitet.")
    } else if active_input {
        Some("Leeren ist erst möglich, wenn die laufende Engineer-Arbeit und alle wartenden Nachrichten verarbeitet sind.")
    } else if protected_history {
        Some("Leeren ist durch laufende Engineer-Arbeit, wartende Nachrichten oder eine ausstehende Veröffentlichung gesperrt.")
    } else {None}
}

fn session_heads_sql() -> String {
    SESSION_HEADS.replace("{turns}", &TURNS.replace("{role}", ROLE))
}

pub(super) fn working_count(db: &Connection, project: ProjectId) -> Result<usize> {
    // Count the same live assignments and session heads as the Agents page,
    // without loading its history or cleanup details into the navigation response.
    let heads = session_heads_sql();
    Ok(db.query_row(&format!("SELECT
        (SELECT count(*) FROM (SELECT DISTINCT id,role FROM ({ASSIGNMENTS}) assignments
            WHERE working) active_assignments) +
        (SELECT count(*) FROM ({heads}) sessions WHERE state='accepted' AND phase IS DISTINCT FROM 'waiting_input')"),
        params![project.to_string(), FACTORY_EXECUTOR_ID], |row| row.get(0))?)
}

impl Store {
    pub fn project_agents(&self, project: ProjectId, online: &[String]) -> Result<ProjectAgents> {
        let mut db = self.0.read().map_err(|_| StoreError::Internal)?;
        let tx = db.read_transaction()?;
        super::relational::load_project(&tx, project)?;
        let mut result = ProjectAgents::default();
        for row in tx.prepare(&format!("{ASSIGNMENTS} ORDER BY t.rowid DESC"))?.query_map([project.to_string()], |row| {
            Ok((Assignment { id: row.get::<_, String>(0)?.parse().map_err(|_|pg::Error::Conversion)?,
                title: row.get(1)?, key: row.get(2)?, working: row.get(4)? }, row.get::<_,Option<String>>(3)?))
        })? {
            let (assignment, role) = row?;
            let list = if role.as_deref()==Some("reviewer") {&mut result.reviewer} else {&mut result.implementer};
            if !list.iter().any(|a| a.id==assignment.id) { list.push(assignment); }
        }
        result.sessions = tx.prepare(&SESSIONS.replace("{heads}", &session_heads_sql()))?.query_map(params![project.to_string(), FACTORY_EXECUTOR_ID], |row| {
            Ok(AgentSession {role: row.get(0)?,
                root: row.get::<_,String>(1)?.parse().map_err(|_|pg::Error::Conversion)?,
                latest: row.get::<_,String>(2)?.parse().map_err(|_|pg::Error::Conversion)?,
                state: row.get(3)?,created_unix_ms: integer(row, "created_ms")?})
        })?.collect::<pg::Result<Vec<_>>>()?;
        result.cleanup = tx.prepare(&format!("SELECT {ROLE},count(*),string_agg(j.error,chr(10) ORDER BY j.root_id)
            FROM project_agent_session_deletions j JOIN commands c ON c.id=j.root_id
            JOIN command_agents a ON a.command_id=c.id JOIN streams s ON s.id=c.stream_id
            WHERE s.project_id=$1 AND NOT j.complete GROUP BY 1"))?.query_map([project.to_string()], |row|
                Ok((row.get::<_,String>(0)?,CleanupStatus{pending:row.get(1)?,error:row.get(2)?})))?
            .collect::<pg::Result<_>>()?;
        let turns = super::desktop_reads::direct_turns(&tx, project, online)?;
        let mut directs: Vec<_> = super::desktop_reads::working_directs(&turns).cloned().collect();
        let ids: Vec<_> = directs.iter().map(|direct| direct.id.to_string()).collect();
        let mut titles = super::directs::session_titles(&tx, Some(&ids))?;
        for direct in &mut directs {
            direct.title = direct.root.and_then(|root| titles.remove(&agent_session_id(root)));
        }
        directs.sort_by(|a, b| (&a.reference, a.id).cmp(&(&b.reference, b.id)));
        result.working_directs = Some(directs);
        tx.commit()?;
        Ok(result)
    }

    pub fn delete_project_agent_sessions(&self, project: ProjectId, role: &str, body: DeleteSessions) -> Result<()> {
        if !matches!(role, "orchestrator" | "merger" | "memorizer" | "supervisor" | "engineer") { return Err(StoreError::NotFound); }
        self.mutate(body.request_id, &format!("project.agent.cleanup/{project}/{role}"), &body, |tx| {
            super::relational::load_project(tx, project)?;
            if role == "merger" {
                super::project_merger::require_idle_cleanup(tx, project)?;
            }
            if role == "engineer" {
                if let Some(message)=engineer_clear_blocker(engineer_deletion(tx,project)?.is_some(),false,false) {
                    return Err(StoreError::Invalid(message));
                }
                let active:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM directs d WHERE d.project_id=$1
                    AND d.release_agent AND (
                        EXISTS(SELECT 1 FROM commands c WHERE c.stream_id=d.stream_id AND c.state IN ('pending','accepted'))
                        OR EXISTS(SELECT 1 FROM direct_pending_turns p WHERE p.direct_id=d.id)
                        OR EXISTS(SELECT 1 FROM session_prompt_queue q WHERE q.deferred_direct_id=d.id)))",
                    [project.to_string()],|r|r.get(0))?;
                if let Some(message)=engineer_clear_blocker(false,active,false) {
                    return Err(StoreError::Invalid(message));
                }
            }
            let publications = if role == "engineer" {
                super::project_checks::pending_engineer_publications(tx, project, None)?
                    .into_iter().map(|command| command.to_string()).collect::<Vec<_>>()
            } else { Vec::new() };
            let queued = tx.execute(&DELETE_SCOPE.replace("{turns}", TURNS).replace("{role}", ROLE),
                params![project.to_string(), FACTORY_EXECUTOR_ID, role, factory_protocol::models::CLAUDE_AGENT_ACCESS, publications])?;
            if role == "merger" {
                let remaining: bool = tx.query_row(&format!("SELECT EXISTS(SELECT 1 FROM ({}) heads
                    WHERE role='merger' AND NOT EXISTS(
                        SELECT 1 FROM project_agent_session_deletions j WHERE j.root_id=heads.root))",
                    session_heads_sql()), params![project.to_string(), FACTORY_EXECUTOR_ID], |r|r.get(0))?;
                if remaining {
                    return Err(StoreError::Invalid("Integrator-Verlauf kann wegen offener Eingaben, laufender Arbeit oder eines nicht unterstützten Session-Providers nicht geleert werden."));
                }
                super::project_merger::clear_timeline(tx, project)?;
                // Future work starts a fresh native session, never a deleted root.
                tx.execute("UPDATE project_mergers SET command_id=NULL WHERE project_id=$1", [project.to_string()])?;
            }
            if role == "engineer" {
                // All-or-nothing: never clear only the idle part of a history
                // while another native turn, input or publication still waits.
                let remaining:bool=tx.query_row(&format!("SELECT EXISTS(SELECT 1 FROM ({}) heads
                    WHERE role='engineer' AND NOT EXISTS(
                        SELECT 1 FROM project_agent_session_deletions j WHERE j.root_id=heads.root))",
                    session_heads_sql()),params![project.to_string(),FACTORY_EXECUTOR_ID],|r|r.get(0))?;
                if remaining && tx.query_row("SELECT EXISTS(SELECT 1 FROM command_agents a
                    JOIN commands c ON c.id=a.command_id JOIN streams s ON s.id=c.stream_id
                    WHERE s.project_id=$1 AND a.role='release-agent' AND a.provider_id=$2
                        AND NOT EXISTS(SELECT 1 FROM project_agent_session_deletions j
                            WHERE j.root_id=COALESCE(a.continuation_root,a.command_id) AND j.complete))",
                    params![project.to_string(),factory_protocol::models::CLAUDE_AGENT_ACCESS],
                    |r|r.get::<_,bool>(0))? {
                    return Err(StoreError::Invalid("Der native Claude-Provider unterstützt das Löschen dieser Session nicht. Der Engineer-Verlauf bleibt erhalten."));
                }
                if let Some(message)=engineer_clear_blocker(false,false,remaining) {
                    return Err(StoreError::Invalid(message));
                }
                super::directs::reset_deleted_engineer(tx, project)?;
            }
            let cleared_timeline = role == "engineer" && super::releases::clear_engineer_timeline(tx, project)?;
            if queued == 0 && !cleared_timeline && !matches!(role, "engineer" | "merger") {
                return Err(StoreError::Invalid("Keine älteren Sessions zum Löschen verfügbar."));
            }
            Ok(())
        })
    }

    pub fn next_project_agent_session_deletion(&self, runner: RunnerId) -> Result<Option<SessionDeletion>> {
        let db = self.0.read().map_err(|_| StoreError::Internal)?;
        let mut job = db.query_row(NEXT_DELETION, params![runner.to_string(), crate::unix_ms()], |row|
            Ok(SessionDeletion {root: row.get::<_,String>(0)?.parse().map_err(|_|pg::Error::Conversion)?,
                execution: row.get::<_,String>(1)?.parse().map_err(|_|pg::Error::Conversion)?, ownership_epoch: integer(row, "ownership_epoch")?,
                may_have_native_session: row.get(3)?, session_command: None})).optional()?;
        if let Some(job) = &mut job {
            job.session_command = command_storage::list_for_ids(&db, &[job.root])?.pop();
        }
        Ok(job)
    }

    pub fn report_project_agent_session_deletion(&self, runner: RunnerId, root: CommandId, report: DeletionReport) -> Result<()> {
        let mut db = self.0.get().map_err(|_| StoreError::Internal)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let complete: bool = tx.query_row("SELECT j.complete FROM project_agent_session_deletions j
            JOIN commands c ON c.id=j.execution_id WHERE j.root_id=$1 AND c.runner_id=$2 FOR UPDATE OF j",
            params![root.to_string(), runner.to_string()], |row| row.get(0)).optional()?.ok_or(StoreError::NotFound)?;
        if complete { return Ok(()); }
        if let Some(error) = report.error {
            let error: String = error.chars().filter(|c| !c.is_control()).take(400).collect();
            tx.execute("UPDATE project_agent_session_deletions SET error=$2,retry_after_ms=$3 WHERE root_id=$1",
                params![root.to_string(), error, crate::unix_ms().saturating_add(60_000)])?;
        } else {
            // Integrator archives also supply Intent phase logs. Delete native
            // sessions, not these shared receipts.
            let ids = "SELECT command_id FROM command_agents WHERE COALESCE(continuation_root,command_id)=$1 AND role<>'merger'";
            for table in ["archive_messages", "archive_subagents", "archive_blob_chunks", "archive_blobs", "excerpts"] {
                tx.execute(&format!("DELETE FROM {table} WHERE command_id IN ({ids})"), [root.to_string()])?;
            }
            // Keep final scan receipts and all workflow events for Intent history.
            tx.execute("UPDATE project_agent_session_deletions SET complete=true,error=NULL WHERE root_id=$1", [root.to_string()])?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn factory_agent_session_directory(&self, command: CommandId) -> Result<String> {
        let db = self.0.read().map_err(|_| StoreError::Internal)?;
        Ok(db.query_row("SELECT e.workspace_path FROM factory_merger_executions e
            JOIN commands c ON c.id=e.command_id WHERE e.command_id=$1 AND c.runner_id=$2 AND e.workspace_path<>''",
            params![command.to_string(), FACTORY_EXECUTOR_ID], |row| row.get(0)).optional()?.ok_or(StoreError::NotFound)?)
    }
}

#[test]
fn stateless_engineer_cleanup_does_not_wait_for_abandoned_publication_pointers() {
    use super::project_checks::engineer_publication_needed;
    // Both old Directs still point at succeeded, unpublished commands, but
    // only "current" is owned by release_agents. No worker will ever publish
    // those abandoned pointers, so they cannot be cleanup prerequisites.
    for historical in ["first-engineer", "second-engineer"] {
        assert!(!engineer_publication_needed(historical, Some("current"), false, false));
        assert!(!engineer_publication_needed(historical, None, false, false));
    }
    assert!(!engineer_publication_needed("current", Some("current"), false, true));
    assert_eq!(engineer_clear_blocker(false, false,
        engineer_publication_needed("first-engineer", Some("current"), false, false)), None);

    // Real capture work remains protected, including an explicit migration
    // origin whose native root no longer belongs to the current Direct.
    for (command, current, origin) in [
        ("current", Some("current"), false),
        ("legacy-origin", Some("current"), true),
        ("legacy-origin", None, true),
    ] {
        assert!(engineer_publication_needed(command, current, origin, false));
        assert!(engineer_clear_blocker(false, false,
            engineer_publication_needed(command, current, origin, false)).is_some());
        assert!(!engineer_publication_needed(command, current, origin, true));
    }
    assert!(!DELETE_SCOPE.contains("EXISTS(SELECT 1 FROM directs d WHERE d.current_command_id=c.id)"),
        "historical pointers must not reintroduce a publication fence that has no worker");
}

#[test]
fn stateless_engineer_clear_requires_the_entire_conversation_to_be_idle() {
    assert!(engineer_clear_blocker(false,false,false).is_none());
    for clearing in [false,true] {
        for input in [false,true] {
            for publication in [false,true] {
                assert_eq!(engineer_clear_blocker(clearing,input,publication).is_some(),
                    clearing || input || publication);
            }
        }
    }
    assert!(engineer_clear_blocker(false,true,false).unwrap().contains("wartenden Nachrichten"));
    assert!(engineer_clear_blocker(false,false,true).unwrap().contains("Veröffentlichung"));
    assert!(engineer_clear_blocker(true,false,false).unwrap().contains("danach verarbeitet"));
}

#[test]
fn stateless_agent_session_queries_project_unsigned_command_values_as_text() {
    // Command timestamps and ownership epochs are NUMERIC(20,0), not BIGINT.
    // Returning text lets the shared command decoder retain the full u64 range.
    assert!(SESSIONS.contains("created_ms::text AS created_ms"));
    assert!(NEXT_DELETION.contains("c.ownership_epoch::text AS ownership_epoch"));
}

#[test]
fn stateless_integrator_cleanup_retires_idle_current_sessions_and_protects_work() {
    assert!(DELETE_SCOPE.contains("$3 IN ('engineer','merger')"));
    for guard in ["current.state IN ('pending','accepted')", "i.status<>'integrated'",
        "c.state NOT IN ('succeeded','failed')", "session_prompt_queue", "questions",
        "ticket.requested_session=t.root", "a.direct_merge_prompt", "a.provider_id=$4"] {
        assert!(DELETE_SCOPE.contains(guard), "missing protection: {guard}");
    }
    assert!(NEXT_DELETION.contains("NOT j.complete AND j.retry_after_ms<=$2"));
    assert!(SESSION_HEADS.contains("d.complete"));
}

#[test]
fn stateless_engineer_cleanup_uses_original_checkout_receipt_for_existing_jobs() {
    assert!(NEXT_DELETION.contains("queued.id=j.execution_id"));
    assert!(NEXT_DELETION.contains("root_agent.command_id=j.root_id"));
    assert!(NEXT_DELETION.contains("c.id=CASE WHEN root_agent.role='release-agent' THEN j.root_id ELSE j.execution_id END"));
    assert!(NEXT_DELETION.contains("c.runner_id=queued.runner_id"));
    assert!(NEXT_DELETION.starts_with("SELECT j.root_id,c.id,c.ownership_epoch::text"));
}

#[test]
fn stateless_engineer_cleanup_does_not_depend_on_the_current_stream_or_hide_pending_jobs() {
    assert!(TURNS.contains("OR a.role='release-agent'"));
    assert!(!TURNS.contains("d.stream_id=s.id"));
    assert!(DELETE_SCOPE.contains("$3<>'engineer' AND d.state='open'"));
    assert!(DELETE_SCOPE.contains("direct_pending_turns p WHERE p.direct_id=d.id"));
    assert!(DELETE_SCOPE.contains("c.id=ANY($5::text[])"));
    assert!(DELETE_SCOPE.contains("project_engineer_release_requests q WHERE q.command_id=c.id"));
    assert!(DELETE_SCOPE.contains("r.id=c.id AND r.status='running'"));
    assert!(DELETE_SCOPE.contains("$3 IN ('engineer','merger') OR EXISTS"));
    assert!(DELETE_SCOPE.contains("session_prompt_queue q WHERE q.command_id=c.id"));
    assert!(SESSION_HEADS.contains("d.root_id=turns.root AND d.complete"));
}
