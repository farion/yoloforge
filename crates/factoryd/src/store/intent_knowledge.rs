use super::*;
use factory_protocol::project_knowledge::{Grant, Lookup, Reference};

const MAX_RESULTS: usize = 6;
const MAX_BYTES: usize = 8192;

pub(super) fn submission_setting(new: bool, setting: Option<bool>) -> Option<bool> {
    setting.or(new.then_some(true))
}

pub(super) fn enabled(tx: &Connection, ticket: TicketId) -> Result<bool> {
    Ok(tx.query_row("SELECT project_knowledge_enabled FROM tickets WHERE id=$1",
        [ticket.to_string()], |row| row.get(0))?)
}

pub(super) fn configure(tx: &Transaction<'_>, ticket: TicketId, enabled: bool) -> Result<()> {
    tx.execute("UPDATE tickets SET project_knowledge_enabled=$2 WHERE id=$1", params![ticket.to_string(), enabled])?;
    Ok(())
}

#[derive(Debug, PartialEq, Eq, serde::Serialize)]
struct Scope {
    project: String,
    ticket: Option<String>,
    branch: Option<String>,
}

impl Scope {
    fn hash(&self) -> Result<Vec<u8>> {
        Ok(Sha256::digest(serde_json::to_vec(self)?).to_vec())
    }
}

// Dedicated controller streams do not authorize any knowledge about their own
// checkout when the job is about a different stream. Resolve the persisted
// workflow link instead; neither the model nor the Runner supplies scope IDs.
fn scope(db: &Connection, command: CommandId, require_knowledge: bool) -> Result<Option<Scope>> {
    let rows = db.prepare("WITH job AS (
        SELECT c.stream_id, a.role, a.review_of, a.review_source,
            sv.target_command_id AS supervised, q.command_id AS questioned,
            wr.command_id AS recovered, wr.ticket_id AS recovery_ticket,
            me.source_command_id AS integrated, pi.command_id AS merger_source,
            tr.ticket_id AS routed, tt.ticket_id AS titled
        FROM commands c JOIN command_agents a ON a.command_id=c.id
        LEFT JOIN supervisor_evaluations sv ON sv.command_id=c.id
        LEFT JOIN question_evaluations qe ON qe.command_id=c.id
        LEFT JOIN questions q ON q.id=qe.question_id
        LEFT JOIN workspace_recoveries wr ON wr.controller_id=c.id
        LEFT JOIN memory_evaluations me ON me.command_id=c.id
        LEFT JOIN project_integrations pi ON pi.merger_command=c.id
        LEFT JOIN task_routing tr ON tr.command_id=c.id
        LEFT JOIN task_title_runs tt ON tt.command_id=c.id
        WHERE c.id=$1
    ), target AS (
        SELECT job.*, COALESCE(review_of,recovery_ticket,routed,titled) AS ticket,
            COALESCE(review_source,supervised,questioned,recovered,integrated,merger_source) AS source
        FROM job
    )
    SELECT home.project_id, COALESCE(target.ticket,st.ticket_id) AS ticket,
        COALESCE(t.project_knowledge_enabled AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id),false) AS enabled,
        CASE WHEN target.source IS NOT NULL OR target.ticket IS NULL
             THEN COALESCE(w.branch, owner.branch) END AS branch,
        (owner.project_id=home.project_id AND (w.project_id IS NULL OR w.project_id=home.project_id)) AS same_project,
        (t.id IS NULL OR t.project_id=home.project_id) AS same_ticket_project
    FROM target JOIN streams home ON home.id=target.stream_id
    JOIN streams owner ON owner.id=CASE WHEN target.source IS NULL THEN home.id
        ELSE (SELECT stream_id FROM commands WHERE id=target.source) END
    LEFT JOIN command_workspaces w ON w.command_id=COALESCE(target.source,$1)
    LEFT JOIN stream_tickets st ON st.stream_id=owner.id AND target.ticket IS NULL
    LEFT JOIN tickets t ON t.id=COALESCE(target.ticket,st.ticket_id)
    WHERE (target.role NOT IN ('reviewer','orchestrator-question','memorizer') OR target.source IS NOT NULL)
      AND (target.role <> 'orchestrator' OR target.ticket IS NOT NULL OR st.ticket_id IS NOT NULL)
      AND ($2::boolean OR NOT EXISTS (SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id))
    LIMIT 2")?.query_map(params![command.to_string(), require_knowledge], |r| Ok((
        Scope { project: r.get(0)?, ticket: r.get(1)?, branch: r.get(3)? },
        !require_knowledge || r.get::<_, bool>(2)?, r.get::<_, bool>(4)?, r.get::<_, bool>(5)?,
    )))?.collect::<pg::Result<Vec<_>>>()?;
    Ok(authorized_scope(rows))
}

fn authorized_scope(rows: Vec<(Scope, bool, bool, bool)>) -> Option<Scope> {
    // A shared native history cannot safely carry notes for any one Intent.
    let [(scope, enabled, true, true)] = rows.as_slice() else { return None; };
    if scope.ticket.is_some() && !enabled { return None; }
    Some(Scope { project: scope.project.clone(), ticket: scope.ticket.clone(), branch: scope.branch.clone() })
}

pub(super) fn active_root(db: &Connection, runner: RunnerId, command: CommandId) -> Result<Option<CommandId>> {
    let root: Option<String> = db.query_row("SELECT COALESCE(a.continuation_root,c.id)
        FROM commands c JOIN command_agents a ON a.command_id=c.id JOIN streams s ON s.id=c.stream_id
        JOIN active_projects p ON p.id=s.project_id
        WHERE c.id=$1 AND c.runner_id=$2 AND c.state='accepted' AND c.kind='run_agent'
          AND s.runner_id=c.runner_id AND s.ownership_epoch=c.ownership_epoch",
        params![command.to_string(),runner.to_string()], |r| r.get(0)).optional()?;
    root.map(|id| id.parse().map_err(|_| StoreError::Internal)).transpose()
}

fn active_scope_with_policy(db: &Connection, runner: RunnerId, command: CommandId, require_knowledge: bool) -> Result<Option<(CommandId, Scope)>> {
    let Some(root) = active_root(db, runner, command)? else { return Ok(None); };
    let Some(current) = scope(db, command, require_knowledge)? else { return Ok(None); };
    if root != command && scope(db, root, require_knowledge)?.as_ref() != Some(&current) { return Ok(None); }
    Ok(Some((root, current)))
}

fn active_scope(db: &Connection, runner: RunnerId, command: CommandId) -> Result<Option<(CommandId, Scope)>> {
    active_scope_with_policy(db, runner, command, true)
}

pub(super) fn value_scope(db: &Connection, runner: RunnerId, command: CommandId) -> Result<Option<(CommandId, ProjectId)>> {
    active_scope_with_policy(db, runner, command, false)?.map(|(root, scope)|
        Ok((root, scope.project.parse().map_err(|_| StoreError::Internal)?))).transpose()
}

impl Store {
    pub fn factory_merger_knowledge_grant(&self, command: CommandId) -> Result<Option<Grant>> {
        self.issue_knowledge_grant(super::factory_merger::actor(), None, command)
    }

    pub(crate) fn issue_knowledge_grant(&self, runner: RunnerId, registration: Option<RegistrationId>, command: CommandId) -> Result<Option<Grant>> {
        let mut db = self.0.get().map_err(|_| StoreError::Internal)?;
        let tx = db.transaction()?;
        let Some((session_root, scope)) = active_scope(&tx, runner, command)? else { return Ok(None); };
        let token = format!("{}{}", RequestId::new().0.simple(), RequestId::new().0.simple());
        tx.execute("INSERT INTO project_knowledge_grants(command_id,registration_id,token_hash,scope_hash) VALUES($1,$2,$3,$4)
            ON CONFLICT(command_id) DO UPDATE SET registration_id=excluded.registration_id,token_hash=excluded.token_hash,scope_hash=excluded.scope_hash",
            params![command.to_string(), registration.map(|id| id.to_string()), Sha256::digest(token.as_bytes()).to_vec(), scope.hash()?])?;
        tx.commit()?;
        Ok(Some(Grant { token, session_root }))
    }

    pub(crate) fn lookup_agent_knowledge(&self, runner: RunnerId, registration: Option<RegistrationId>,
        command: CommandId, token: &str, body: Lookup) -> Result<Vec<Reference>> {
        let query = match (body.query.as_deref().map(str::trim), body.id) {
            (Some(q), None) if !q.is_empty() && q.len() <= 512 && !q.chars().any(char::is_control) => Some(q),
            (None, Some(_)) => None,
            _ => return Err(StoreError::Invalid("Supply either a query (1–512 UTF-8 bytes) or a note ID")),
        };
        let mut db = self.0.read().map_err(|_| StoreError::Internal)?;
        let tx = db.read_transaction()?;
        let pinned_scope: Option<Vec<u8>> = tx.query_row("SELECT scope_hash FROM project_knowledge_grants
            WHERE command_id=$1 AND registration_id IS NOT DISTINCT FROM $2 AND token_hash=$3",
            params![command.to_string(), registration.map(|id| id.to_string()), Sha256::digest(token.as_bytes()).to_vec()], |r| r.get(0)).optional()?;
        let Some(pinned_scope) = pinned_scope else { return Err(StoreError::NotFound); };
        let Some((_, scope)) = active_scope(&tx, runner, command)? else { return Err(StoreError::NotFound); };
        if scope.hash()? != pinned_scope { return Err(StoreError::NotFound); }
        let notes = super::catalog_storage::query_knowledge(&tx,
            "WHERE k.project_id=$1 AND k.retired=0 AND k.superseded_by IS NULL
             AND (k.ticket_id IS NULL OR k.ticket_id=$2) AND (k.branch IS NULL OR k.branch=$3)
             AND ($4::text IS NULL OR k.id=$4) AND ($5::text IS NULL
                 OR strpos(lower(k.title),lower($5))>0 OR strpos(lower(k.content),lower($5))>0)
             ORDER BY (strpos(lower(k.title),lower($5))>0) DESC NULLS LAST,
                 k.priority DESC,k.rowid DESC,k.id LIMIT $6",
            params![scope.project, scope.ticket, scope.branch, body.id.map(|id| id.to_string()), query, MAX_RESULTS as i64])?;
        Ok(budget(notes))
    }
}

fn budget(notes: Vec<KnowledgeNote>) -> Vec<Reference> {
    let mut result = Vec::new();
    for (i, note) in notes.into_iter().take(MAX_RESULTS).enumerate() {
        let mut item = Reference { id: note.id, title: note.title, content: note.content,
            source: note.source, source_command: note.source_command, truncated: false };
        // Budget the actual JSON, including escaping, punctuation and provenance.
        let remaining = MAX_BYTES - serde_json::to_vec(&result).expect("reference JSON").len() - usize::from(i != 0);
        if serde_json::to_vec(&item).expect("reference JSON").len() > remaining {
            item.truncated = true;
            while !item.content.is_empty() && serde_json::to_vec(&item).expect("reference JSON").len() > remaining {
                let mut end = item.content.len().saturating_sub(128);
                while !item.content.is_char_boundary(end) { end -= 1; }
                item.content.truncate(end);
            }
        }
        if serde_json::to_vec(&item).expect("reference JSON").len() > remaining { break; }
        result.push(item);
        if result.last().is_some_and(|item| item.truncated) || serde_json::to_vec(&result).expect("reference JSON").len() >= MAX_BYTES - 1 { break; }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stateless_knowledge_default_only_applies_to_new_submissions() {
        assert_eq!(submission_setting(true, None), Some(true));
        assert_eq!(submission_setting(true, Some(false)), Some(false));
        assert_eq!(submission_setting(false, None), None);
        assert_eq!(submission_setting(false, Some(false)), Some(false));
    }

    #[test]
    fn stateless_knowledge_scope_rejects_disabled_foreign_and_shared_intents() {
        let scope = || Scope { project: "p".into(), ticket: Some("i".into()), branch: Some("exact".into()) };
        assert_eq!(authorized_scope(vec![(scope(), true, true, true)]), Some(scope()));
        assert_eq!(authorized_scope(vec![(scope(), false, true, true)]), None);
        assert_eq!(authorized_scope(vec![(scope(), true, false, true)]), None);
        assert_eq!(authorized_scope(vec![(scope(), true, true, false)]), None);
        assert_eq!(authorized_scope(vec![(scope(), true, true, true), (scope(), true, true, true)]), None);
        let direct = Scope { ticket: None, ..scope() };
        assert_eq!(authorized_scope(vec![(direct, false, true, true)]), Some(Scope { ticket: None, ..scope() }));
    }

    #[test]
    fn stateless_knowledge_budget_counts_escaped_and_multibyte_json() {
        let notes = |content: String| (0..20).map(|_| KnowledgeNote {
            id: KnowledgeId::new(), project_id: ProjectId::new(), ticket_id: None, branch: None,
            title: "title".into(), content: content.clone(), source: "source".into(), source_command: None,
            revision: Revision(1), priority: 1, retired: false, supersedes: None, superseded_by: None, created_unix_ms: 0,
        }).collect();
        assert_eq!(budget(notes("short".into())).len(), MAX_RESULTS);
        let result = budget(notes("🌿\n\"\\".repeat(2000)));
        assert!(serde_json::to_vec(&result).unwrap().len() <= MAX_BYTES);
        assert!(result[0].truncated);
        assert_eq!(result[0].source, "source");
    }
}
