use super::*;
// Follow only the proposed dependency closure. UNION (not UNION ALL) also
// terminates for an already-corrupt cycle without loading historical inputs.
const DEPENDENCY_CHECK_SQL: &str = "WITH RECURSIVE reachable(id) AS (
    SELECT unnest($1::text[]) COLLATE \"C\"
    UNION
    SELECT d.dependency_id FROM reachable r JOIN tickets t ON t.id=r.id
        JOIN ticket_dependencies d ON d.ticket_id=t.id
        WHERE t.project_id=$2 AND t.id<>$3
    )
    SELECT EXISTS(SELECT 1 FROM reachable WHERE id=$3) AS cycle,
        EXISTS(SELECT 1 FROM reachable r LEFT JOIN tickets t ON t.id=r.id
            WHERE t.id IS NULL OR t.project_id<>$2 OR EXISTS
            (SELECT 1 FROM deleted_intents x WHERE x.ticket_id=r.id)) AS foreign_dependency";

use crate::store::{project_integrations, relational, tasks};

// Resolve the reviewed source, not a previous run or an unrelated project merge.
fn integrated() -> String {
    format!("(factory_intent_lifecycle(dependency.status)='done' AND EXISTS (
        SELECT 1 FROM commands c
        LEFT JOIN command_agents a ON a.command_id=c.id
        LEFT JOIN command_agents parent ON parent.command_id=a.merge_parent
        JOIN project_integrations i ON i.project_id=dependency.project_id
          AND i.command_id=COALESCE(a.merge_source,parent.merge_source,a.approved_publication_source,c.id) COLLATE \"default\"
        WHERE c.id=dependency.execution_command AND {}))",project_integrations::FACTORY_INTEGRATED_SQL)
}

pub(in crate::store) fn ready_predicate() -> String {
    format!("NOT EXISTS(SELECT 1 FROM ticket_dependencies d
        LEFT JOIN tickets dependency ON dependency.id=d.dependency_id
        WHERE d.ticket_id=t.id AND (dependency.id IS NULL OR dependency.project_id<>t.project_id OR NOT {}))",integrated())
}

// A successful integration and the project head advance in one transaction.
// Read both in one statement, keeping the head locked through command creation.
// Checkpoints and local checkout paths may predate any or all of these merges.
pub(in crate::store) fn required_base(
    tx: &Transaction<'_>,
    owner: &Workstream,
) -> Result<Option<String>> {
    if owner.ticket_ids.is_empty() {
        return Ok(None);
    }
    let rows = tx
        .prepare(&format!(
            "SELECT dependency.project_id,{},(
        SELECT head FROM project_sync WHERE project_id=$2 FOR SHARE)
        FROM ticket_dependencies d JOIN tickets dependency ON dependency.id=d.dependency_id
        WHERE d.ticket_id=ANY($1::text[])",
            integrated()
        ))?
        .query_map(
            params![
                owner
                    .ticket_ids
                    .iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>(),
                owner.project_id.to_string()
            ],
            |r| {
                Ok((
                    relational::parsed::<ProjectId>(r, 0)?,
                    r.get::<_, bool>(1)?,
                    r.get::<_, Option<String>>(2)?,
                ))
            },
        )?
        .collect::<pg::Result<Vec<_>>>()?;
    preparation_base(owner.project_id, rows)
}

fn preparation_base(
    project: ProjectId,
    rows: impl IntoIterator<Item = (ProjectId, bool, Option<String>)>,
) -> Result<Option<String>> {
    let mut base = None;
    for (source, integrated, head) in rows {
        if source != project || !integrated {
            return Err(StoreError::WorkConflict);
        }
        let head = head
            .filter(|oid| factory_core::valid_git_oid(oid))
            .ok_or(StoreError::WorkConflict)?;
        if base.as_ref().is_some_and(|previous| previous != &head) {
            return Err(StoreError::WorkConflict);
        }
        base = Some(head);
    }
    Ok(base)
}

pub(in crate::store) fn validate(tx: &Transaction<'_>, t: &Ticket, ids: &[TicketId]) -> Result<()> {
    if ids.is_empty() {
        return Ok(());
    }
    if ids.iter().collect::<BTreeSet<_>>().len() != ids.len() {
        return Err(StoreError::Invalid(
            "Eine Abhängigkeit wurde mehrfach ausgewählt",
        ));
    }
    // Serialize graph writers, including opposing edits of different tickets.
    tx.query_row(
        "SELECT id FROM projects WHERE id=$1 FOR NO KEY UPDATE",
        [t.project_id.to_string()],
        |_| Ok(()),
    )?;
    let (cycle, foreign): (bool, bool) = tx.query_row(
        DEPENDENCY_CHECK_SQL,
        params![
            ids.iter().map(ToString::to_string).collect::<Vec<_>>(),
            t.project_id.to_string(),
            t.id.to_string()
        ],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    check_closure(cycle, foreign)
}

fn check_closure(cycle: bool, foreign: bool) -> Result<()> {
    if cycle {
        return Err(StoreError::Invalid(
            "Der Intent würde direkt oder indirekt von sich selbst abhängen",
        ));
    }
    if foreign {
        return Err(StoreError::Invalid(
            "Nur vorhandene Intents desselben Projekts sind zulässig",
        ));
    }
    Ok(())
}

pub(in crate::store) fn set_in(
    tx: &Transaction<'_>,
    id: TicketId,
    b: &SetDependencies,
) -> Result<Ticket> {
    tx.query_row(
        "SELECT id FROM tickets WHERE id=$1 FOR NO KEY UPDATE",
        [id.to_string()],
        |_| Ok(()),
    )?;
    let mut t = relational::load_visible_ticket(tx, id)?;
    if t.revision != b.expected_revision {
        return Err(StoreError::RevisionConflict(t.revision));
    }
    if !tasks::editable(tx, &t)?
        || tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM task_edits WHERE ticket_id=$1 AND expires_ms>$2)",
            params![id.to_string(), crate::unix_ms()],
            |r| r.get::<_, bool>(0),
        )?
    {
        return Err(StoreError::WorkState("Abhängigkeiten können nur vor Implementierungsbeginn und ohne laufende Bearbeitung geändert werden"));
    }
    validate(tx, &t, &b.depends_on)?;
    tasks::invalidate_assignment_for_edit(tx, &mut t)?;
    t.depends_on.clone_from(&b.depends_on);
    relational::replace_ticket_dependencies(tx, &t)?;
    if !t.draft {
        t.status = TicketState::Backlog;
        t.routing_note.clear();
        apply_wait(tx, &mut t)?;
    }
    save_refined_ticket(tx, &mut t)?;
    Ok(t)
}

pub(in crate::store) fn apply_wait(tx: &Transaction<'_>, ticket: &mut Ticket) -> Result<()> {
    if ticket.draft || ticket.depends_on.is_empty() {
        return Ok(());
    }
    let missing = tx
        .prepare(&format!(
            "SELECT dependency.key FROM unnest($1::text[]) WITH ORDINALITY AS d(id,ordinal)
        JOIN tickets dependency ON dependency.id=d.id WHERE NOT {} ORDER BY d.ordinal",
            integrated()
        ))?
        .query_map(
            [ticket
                .depends_on
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()],
            |r| r.get::<_, String>(0),
        )?
        .collect::<pg::Result<Vec<_>>>()?;
    if !missing.is_empty() {
        ticket.status = TicketState::WaitingSource;
        ticket.routing_note = format!("Wartet auf Integration von {}", missing.join(", "));
    }
    Ok(())
}

pub(in crate::store) fn choices(
    db: &Connection,
    project: Option<ProjectId>,
    id: Option<TicketId>,
) -> Result<Vec<IntentDependency>> {
    let filter = if project.is_some() {
        "dependency.project_id=$1 AND (selected.ticket_id IS NOT NULL OR NOT EXISTS(
            SELECT 1 FROM deleted_intents x WHERE x.ticket_id=dependency.id))"
    } else {
        "selected.ticket_id IS NOT NULL"
    };
    let sql=format!("WITH RECURSIVE blocked(id) AS (
        SELECT id FROM tickets WHERE id=$2 AND project_id=$1
        UNION SELECT d.ticket_id FROM blocked b JOIN ticket_dependencies d ON d.dependency_id=b.id)
        SELECT dependency.id,dependency.key,COALESCE(dependency.intent_title,dependency.title),
            dependency.status,{},b.id IS NOT NULL,dependency.revision,dependency.project_id
        FROM tickets dependency LEFT JOIN blocked b ON b.id=dependency.id
        LEFT JOIN ticket_dependencies selected ON selected.dependency_id=dependency.id AND selected.ticket_id=$2
        WHERE {filter}
        ORDER BY selected.position,dependency.created_ms DESC,dependency.id",integrated());
    Ok(db
        .prepare(&sql)?
        .query_map(
            params![project.map(|v| v.to_string()), id.map(|v| v.to_string())],
            |r| {
                Ok(IntentDependency {
                    id: relational::parsed(r, 0)?,
                    key: r.get(1)?,
                    title: r.get(2)?,
                    status: TicketState::parse(&r.get::<_, String>(3)?)
                        .ok_or(pg::Error::Conversion)?,
                    integrated: r.get(4)?,
                    cycle: r.get(5)?,
                    revision: Revision(r.get(6)?),
                    project_id: relational::parsed(r, 7)?,
                })
            },
        )?
        .collect::<pg::Result<Vec<_>>>()?)
}

impl Store {
    pub(crate) fn dependency_choices(
        &self,
        project: ProjectId,
        id: Option<TicketId>,
    ) -> Result<Vec<IntentDependency>> {
        let mut lease = self.0.read().map_err(|_| StoreError::Internal)?;
        let db = lease.read_transaction()?;
        choices(&db, Some(project), id)
    }
}

pub(super) fn refresh(tx: &Transaction<'_>, project: ProjectId) -> Result<()> {
    let sql=format!("SELECT t.id,string_agg(dependency.key, ', ' ORDER BY d.position)
        FROM tickets t JOIN ticket_dependencies d ON d.ticket_id=t.id
        JOIN tickets dependency ON dependency.id=d.dependency_id
        WHERE t.project_id=$1 AND NOT t.draft AND NOT EXISTS(SELECT 1 FROM deleted_intents x WHERE x.ticket_id=t.id)
        AND ((t.execution_command IS NULL AND factory_intent_lifecycle(t.status) IN ('backlog','ready'))
            OR t.status IN ('implementation_preparing','discussion_preparing'))
        AND NOT {} GROUP BY t.id,t.routing_note,t.status
        HAVING t.status<>'waiting_source' OR t.routing_note<>('Wartet auf Integration von ' || string_agg(dependency.key, ', ' ORDER BY d.position))",integrated());
    let rows = tx
        .prepare(&sql)?
        .query_map([project.to_string()], |r| {
            Ok((
                relational::parsed::<TicketId>(r, 0)?,
                r.get::<_, String>(1)?,
            ))
        })?
        .collect::<pg::Result<Vec<_>>>()?;
    let ids = rows.iter().map(|(id, _)| *id).collect::<Vec<_>>();
    for (mut t, (_, keys)) in relational::tickets_for_ids(tx, &ids)?.into_iter().zip(rows) {
        // A prerequisite can be reopened while the runner prepares the worktree.
        // Retire that assignment so the next start uses the new integration.
        if t.execution_command.is_some() {
            if !tasks::editable(tx, &t)? {
                continue;
            }
            tasks::invalidate_assignment_for_edit(tx, &mut t)?;
        }
        t.status = TicketState::WaitingSource;
        t.routing_note = format!("Wartet auf Integration von {keys}");
        save_refined_ticket(tx, &mut t)?;
    }
    Ok(())
}

#[cfg(test)]
#[path = "../../../tests/unit/store/scheduler/dependencies.rs"]
mod tests;
