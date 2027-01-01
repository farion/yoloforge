use super::*;

// The scheduler and configuration changes acquire the same existing policy row
// before reading their inputs. Ticket locks fence other lifecycle writers.
pub(super) fn lock(tx: &Transaction<'_>, project: ProjectId) -> Result<()> {
    tx.query_row(
        "SELECT project_id FROM scheduler_policies WHERE project_id=$1 FOR UPDATE",
        [project.to_string()],
        |_| Ok(()),
    )
    .optional()?;
    Ok(())
}

impl Store {
    pub fn move_queued_intent(
        &self,
        project: ProjectId,
        body: MoveQueuedIntent,
    ) -> Result<SchedulerPolicy> {
        self.mutate(
            body.request_id,
            &format!("scheduler.order/{project}"),
            &body,
            |tx| {
                lock(tx, project)?;
                let policy = policy(tx, project)?.ok_or(StoreError::NotFound)?;
                let mut tickets = super::super::relational::select_tickets_without_blobs(
                    tx,
                    "SELECT t.id FROM tickets t WHERE t.project_id=$1
                     AND NOT t.draft AND t.execution_command IS NULL
                     AND factory_intent_lifecycle(t.status) IN ('backlog','ready')
                     AND NOT EXISTS(SELECT 1 FROM stream_tickets s WHERE s.ticket_id=t.id)
                     AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id)
                     ORDER BY t.id FOR NO KEY UPDATE OF t",
                    [project.to_string()],
                )?;
                tickets.retain(factory_core::intent_order::movable);
                tickets.sort_by_key(|ticket| {
                    (
                        factory_core::intent_order::position(&policy.intent_order, ticket.id),
                        std::cmp::Reverse(ticket.priority),
                        ticket.created_unix_ms,
                        ticket.id,
                    )
                });
                let policy = apply_move(
                    policy,
                    &body,
                    &tickets.iter().map(|ticket| ticket.id).collect::<Vec<_>>(),
                )?;
                super::super::scheduler_policy::save_order(tx, &policy)?;
                save_policy(tx, &policy)?;
                Ok(policy)
            },
        )
    }
}

fn apply_move(
    mut policy: SchedulerPolicy,
    body: &MoveQueuedIntent,
    current: &[TicketId],
) -> Result<SchedulerPolicy> {
    if policy.revision != body.expected_revision {
        return Err(StoreError::RevisionConflict(policy.revision));
    }
    policy.intent_order = factory_core::intent_order::moved(current, body.intent, body.before)
        .ok_or(StoreError::WorkConflict)?;
    policy.revision.0 += 1;
    Ok(policy)
}

#[cfg(test)]
#[path = "../../../tests/unit/store/scheduler/order.rs"]
mod tests;
