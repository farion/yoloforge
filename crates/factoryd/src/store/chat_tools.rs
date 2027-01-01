use super::*;
use crate::chat_tools::Tool;
use serde_json::{json, Value};

const SESSION_LIST_SQL: &str = "SELECT c.rowid,c.id,COALESCE(a.role,''),c.state,
    c.created_ms::text AS created_ms
    FROM commands c JOIN streams s ON s.id=c.stream_id
    LEFT JOIN command_agents a ON a.command_id=c.id
    WHERE s.project_id=$1 AND c.kind='run_agent'
      AND (a.continuation_root IS NULL OR a.continuation_root=c.id) AND c.rowid<$2
    ORDER BY c.rowid DESC LIMIT 26";

fn output(value: impl serde::Serialize) -> Result<Value> {
    let value = serde_json::to_value(value).map_err(|_| StoreError::Internal)?;
    if serde_json::to_vec(&value)
        .map_err(|_| StoreError::Internal)?
        .len()
        > 1024 * 1024
    {
        return Err(StoreError::Invalid(
            "Chat analysis response exceeds 1 MiB; select a smaller history window",
        ));
    }
    Ok(value)
}

fn same_project(expected: ProjectId, actual: ProjectId) -> Result<()> {
    if expected != actual {
        return Err(StoreError::NotFound);
    }
    Ok(())
}

fn chat_access(role: &str, stopped: bool) -> bool {
    role == factory_protocol::directs::ROLE && !stopped
}

#[derive(Clone, Copy)]
enum LogTarget {
    Project(Option<ProjectId>),
    Factory,
    Runner,
}

impl LogTarget {
    fn authorize(self, source: ProjectId, enabled: bool) -> Result<ProjectId> {
        match self {
            Self::Project(target) if enabled || target.unwrap_or(source) == source => {
                Ok(target.unwrap_or(source))
            }
            Self::Factory | Self::Runner if enabled => Ok(source),
            _ => Err(StoreError::NotFound),
        }
    }
}

fn page(mut rows: Vec<(u64, Value)>, size: usize, key: &str) -> Value {
    let more = rows.len() > size;
    rows.truncate(size);
    let next = more.then(|| rows.last().unwrap().0);
    json!({key:rows.into_iter().map(|(_,v)|v).collect::<Vec<_>>(),"next_before":next})
}

fn authorize_log(
    db: &Connection,
    runner: RunnerId,
    registration: Option<RegistrationId>,
    command: CommandId,
    token: &str,
    target: LogTarget,
) -> Result<ProjectId> {
    let (source, _) =
        super::settings_values::authenticated_context(db, runner, registration, command, token)?;
    if stopped(db, command)? {
        return Err(StoreError::NotFound);
    }
    // The run grant authenticates the source, never the mutable permission.
    let enabled = db.query_row(
        "SELECT cross_project_logs FROM projects WHERE id=$1 AND NOT deleted",
        [source.to_string()],
        |row| row.get(0),
    )?;
    target.authorize(source, enabled)
}

impl Store {
    pub(crate) fn authorize_runner_log(
        &self,
        runner: RunnerId,
        registration: Option<RegistrationId>,
        command: CommandId,
        token: &str,
    ) -> Result<()> {
        let mut lease = self.0.read().map_err(|_| StoreError::Internal)?;
        let db = lease.read_transaction()?;
        authorize_log(&db, runner, registration, command, token, LogTarget::Runner)?;
        Ok(())
    }

    pub(crate) fn chat_tool_project(
        &self,
        runner: RunnerId,
        registration: RegistrationId,
        command: CommandId,
        token: &str,
    ) -> Result<ProjectId> {
        let mut db_lease = self.0.read().map_err(|_| StoreError::Internal)?;
        let db = db_lease
            .read_transaction()
            .map_err(|_| StoreError::Internal)?;
        chat_context(&db, runner, registration, command, token).map(|(project, _)| project)
    }

    fn chat_command_scope(&self, project: ProjectId, command: CommandId) -> Result<RunnerCommand> {
        let mut db_lease = self.0.read().map_err(|_| StoreError::Internal)?;
        let db = db_lease
            .read_transaction()
            .map_err(|_| StoreError::Internal)?;
        let command = command_storage::load(&db, command)?;
        let owner: String = db.query_row(
            "SELECT project_id FROM streams WHERE id=$1",
            [command.stream_id.to_string()],
            |r| r.get(0),
        )?;
        same_project(project, owner.parse().map_err(|_| StoreError::Internal)?)?;
        Ok(command)
    }

    fn chat_intent_scope(&self, project: ProjectId, intent: TicketId) -> Result<()> {
        same_project(project, self.task_payload(intent)?.project_id)
    }

    pub(crate) fn chat_tool(&self, project: ProjectId, tool: Tool) -> Result<Value> {
        match tool {
            Tool::IntentWrite { .. } | Tool::AdminManage { .. } | Tool::AdminContext { .. } => Err(
                StoreError::Invalid("Administration requires live Chat authentication"),
            ),
            Tool::Project {} => {
                let p = self.desktop_project_detail(project)?;
                output(
                    json!({"id":p.id,"name":p.name,"repository":p.repository,"paused":p.paused,"revision":p.revision}),
                )
            }
            Tool::ListIntents { query } => output(self.intent_list(project, query)?),
            Tool::ListSessions { before } => {
                let mut db_lease = self.0.read().map_err(|_| StoreError::Internal)?;
                let db = db_lease
                    .read_transaction()
                    .map_err(|_| StoreError::Internal)?;
                let rows = db
                    .prepare(SESSION_LIST_SQL)?
                    .query_map(
                        params![
                            project.to_string(),
                            before.unwrap_or(i64::MAX as u64).min(i64::MAX as u64)
                        ],
                        |r| {
                            Ok((
                                r.get::<_, u64>(0)?,
                                json!({"root":r.get::<_,String>(1)?,
                            "role":r.get::<_,String>(2)?,"initial_state":r.get::<_,String>(3)?,
                            "created_ms":command_storage::integer(r,"created_ms")?}),
                            ))
                        },
                    )?
                    .collect::<pg::Result<Vec<_>>>()?;
                output(page(rows, 25, "sessions"))
            }
            Tool::ReadIntent { intent, before } => {
                self.chat_intent_scope(project, intent)?;
                output(self.intent_context(intent, before)?)
            }
            Tool::IntentHistory { intent, before } => {
                self.chat_intent_scope(project, intent)?;
                output(self.task_history(intent, before)?)
            }
            Tool::ReadSession { root, before } => {
                self.chat_command_scope(project, root)?;
                output(self.session_context(root, before)?)
            }
            Tool::SessionLog {
                command,
                after,
                before,
            } => {
                self.chat_command_scope(project, command)?;
                output(self.conversation_window(command, after, before)?)
            }
            Tool::ProjectLog { .. } | Tool::ServerLogs { .. } => Err(StoreError::NotFound),
            Tool::ValidationRuns { run, before } => {
                output(self.project_check_runs(project, run, before)?)
            }
            Tool::ReleaseDetail { release } => output(self.release_detail(project, release)?),
            Tool::Releases { .. } => Err(StoreError::Invalid(
                "Release history requires the release worker",
            )),
        }
    }

    pub(crate) fn agent_log(
        &self,
        runner: RunnerId,
        registration: Option<RegistrationId>,
        command: CommandId,
        token: &str,
        tool: Tool,
    ) -> Result<Value> {
        let mut lease = self.0.read().map_err(|_| StoreError::Internal)?;
        let db = lease.read_transaction()?;
        let authorize = |target| authorize_log(&db, runner, registration, command, token, target);
        match tool {
            Tool::ServerLogs {
                cursor,
                since_ms,
                until_ms,
                lines,
            } => {
                authorize(LogTarget::Factory)?;
                output(factory_protocol::process_logs::page(
                    &factory_protocol::runner_diagnostics::Query {
                        runner: None,
                        cursor,
                        since_ms,
                        until_ms,
                        lines,
                    },
                ))
            }
            Tool::ProjectLog { project, before } => {
                let project = authorize(LogTarget::Project(project))?;
                let rows=db.prepare("SELECT e.sequence,e.kind,e.aggregate_id,e.created_unix_ms,
                        e.entity_state,e.command_kind,e.agent_phase,e.runner_id
                    FROM events e WHERE e.sequence<$2 AND (
                        e.aggregate_id=$1
                        OR EXISTS(SELECT 1 FROM streams s WHERE s.project_id=$1 AND s.id=e.aggregate_id)
                        OR EXISTS(SELECT 1 FROM tickets t WHERE t.project_id=$1 AND t.id=e.aggregate_id)
                        OR EXISTS(SELECT 1 FROM commands c JOIN streams s ON s.id=c.stream_id
                            WHERE s.project_id=$1 AND c.id=e.aggregate_id))
                    ORDER BY e.sequence DESC LIMIT 101")?
                    .query_map(params![project.to_string(),before.unwrap_or(i64::MAX as u64).min(i64::MAX as u64)],|r|
                        Ok((r.get::<_,u64>(0)?,json!({"sequence":r.get::<_,u64>(0)?,
                            "kind":r.get::<_,String>(1)?,"aggregate_id":r.get::<_,String>(2)?,
                            "created_unix_ms":r.get::<_,u64>(3)?,"state":r.get::<_,Option<String>>(4)?,
                            "command_kind":r.get::<_,Option<String>>(5)?,"agent_phase":r.get::<_,Option<String>>(6)?,
                            "runner_id":r.get::<_,Option<String>>(7)?}))))?
                    .collect::<pg::Result<Vec<_>>>()?;
                output(page(rows, 100, "events"))
            }
            _ => Err(StoreError::NotFound),
        }
    }
}

pub(super) fn chat_context(
    db: &Connection,
    runner: RunnerId,
    registration: RegistrationId,
    command: CommandId,
    token: &str,
) -> Result<(ProjectId, CommandId)> {
    let (project, role) = super::settings_values::authenticated_context(
        db,
        runner,
        Some(registration),
        command,
        token,
    )?;
    if !chat_access(&role, stopped(db, command)?) {
        return Err(StoreError::NotFound);
    }
    Ok((project, command_storage::load(db, command)?.session_root()))
}

fn stopped(db: &Connection, command: CommandId) -> Result<bool> {
    let stopped:bool=db.query_row("SELECT
            EXISTS(SELECT 1 FROM agent_policy_stops WHERE command_id=$1)
            OR EXISTS(SELECT 1 FROM commands c JOIN command_agents a ON a.command_id=c.id
                JOIN session_closures closed ON closed.root_command_id=COALESCE(a.continuation_root,c.id)
                WHERE c.id=$1)",[command.to_string()],|r|r.get(0))?;
    Ok(stopped)
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/store/chat_tools/support/stateless_chat_session_list_reads_numeric_timestamps_through_the_unsigned_text_decoder.rs"));

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/store/chat_tools/support/stateless_chat_analysis_cannot_cross_project_boundaries_or_mutate.rs"));

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/store/chat_tools/support/stateless_chat_analysis_rejects_other_roles_and_retired_contexts.rs"));

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/store/chat_tools/support/stateless_chat_analysis_pagination_keeps_the_last_returned_cursor.rs"));
