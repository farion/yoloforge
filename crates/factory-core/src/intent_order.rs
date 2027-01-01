//! Ordering is scheduler configuration; it never changes lifecycle or dependencies.
use crate::{IntentOverviewColumn, Ticket, TicketId, TicketState};

pub fn movable(ticket: &Ticket) -> bool {
    !ticket.draft
        && ticket.execution_command.is_none()
        && !matches!(
            ticket.status,
            TicketState::DispatchPreparing | TicketState::Dispatching
        )
        && ticket.status.overview() == IntentOverviewColumn::Orchestrator
        && matches!(
            ticket.status.lifecycle(),
            TicketState::Backlog | TicketState::Ready
        )
}

pub fn position(order: &[TicketId], id: TicketId) -> usize {
    order
        .iter()
        .position(|entry| *entry == id)
        .unwrap_or(usize::MAX)
}

/// Rebase a single move on the current waiting set. Missing/started endpoints
/// reject the move rather than moving running work or guessing another target.
pub fn moved(
    current: &[TicketId],
    intent: TicketId,
    before: Option<TicketId>,
) -> Option<Vec<TicketId>> {
    if !current.contains(&intent)
        || before.is_some_and(|target| target == intent || !current.contains(&target))
    {
        return None;
    }
    let mut result: Vec<_> = current.iter().copied().filter(|id| *id != intent).collect();
    let index = before.map_or(result.len(), |target| position(&result, target));
    result.insert(index, intent);
    Some(result)
}
