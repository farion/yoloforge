-- The ONLY interpretation of legacy routing prose. Originals remain intact.
-- Existing commands, questions, events, receipts and ordered inputs are retained.
UPDATE tickets SET state_changed_ms=updated_ms;
WITH classified AS (
 SELECT t.id,CASE
  WHEN t.status='cancelled' THEN 'cancelled'
  WHEN t.draft THEN 'draft'
  WHEN t.status='done' AND t.routing_note='Diskussion abgeschlossen' THEN 'discussion_closed'
  WHEN t.status='done' AND EXISTS (
    SELECT 1 FROM project_integrations i
    JOIN integration_main_deliveries md ON md.integration_sequence=i.sequence
    JOIN project_main_targets mt ON mt.project_id=md.project_id AND mt.revision=md.target_revision
      AND mt.runner_id=md.runner_id AND mt.path=md.path AND mt.branch=md.branch
    JOIN projects p ON p.id=md.project_id AND p.base_branch=md.branch
    WHERE i.project_id=t.project_id AND i.command_id=COALESCE(a.merge_source,
      parent.merge_source,a.approved_publication_source,c.id)
      AND i.status='integrated' AND md.state='confirmed' AND md.required_oid=i.result_oid)
    THEN 'target_main_confirmed'
  WHEN t.status='done' AND t.routing_note='Ergebnis im Factory-Stand bestätigt.'
    THEN 'legacy_factory_confirmed'
  WHEN t.status='done' AND EXISTS(
    SELECT 1 FROM validations v JOIN commands reviewer ON reviewer.id=v.reviewer_id
    JOIN command_results proof ON proof.command_id=reviewer.id
    LEFT JOIN command_results source_proof ON source_proof.command_id=v.source_id
    WHERE v.ticket_id=t.id AND v.source_id=t.execution_command AND v.retired=0
      AND reviewer.state='succeeded'
      AND (proof.reviewer_action='approve_decision'
        OR (proof.reviewer_action='approve'
          AND (source_proof.publication_prepared OR source_proof.publication_confirmed)
          AND split_part(convert_from(source_proof.agent_summary_utf8,'UTF8'),E'\n',2)='[yoloforge:no-git-changes]'))
      AND NOT EXISTS(SELECT 1 FROM events e WHERE e.aggregate_id=t.id
        AND e.kind='discussion.implement')) THEN 'done'
   -- A historical publication receipt is real evidence, but not a receipt for
   -- today's registered destination. Keep it on the explicit recheck path.
   WHEN t.status='done' AND c.state='succeeded' AND result.publication_confirmed
     THEN 'legacy_factory_confirmed'
   WHEN t.status='done' THEN 'state_unresolved'
  WHEN a.discussion OR COALESCE(r.discussion,0)<>0 OR t.routing_note='Diskussion offen' THEN
    CASE WHEN c.id IS NULL THEN 'discussion_queued'
       WHEN EXISTS(SELECT 1 FROM questions q WHERE q.command_id=c.id
         AND q.state IN ('pending','answer_queued','rejected')) THEN 'discussion_needs_reply'
       WHEN c.kind='prepare_workspace' THEN
         CASE WHEN c.state='failed' THEN 'recovery_queued' ELSE 'discussion_preparing' END
      WHEN c.state='pending' THEN 'discussion_preparing'
      WHEN c.state='accepted' AND COALESCE(progress.phase,result.agent_phase) IN ('unknown','interrupted')
        THEN 'discussion_waiting_runner'
      WHEN c.state='accepted' THEN 'discussion_running'
       WHEN c.state='succeeded' THEN 'discussion_needs_decision'
       WHEN c.state='failed' AND (result.unsent_continuation OR result.workspace_identity_failed)
         AND EXISTS(SELECT 1 FROM commands previous WHERE previous.id=a.continuation_previous
           AND previous.state='succeeded') THEN 'discussion_needs_decision'
      WHEN c.state='failed' THEN 'discussion_waiting_runner'
      ELSE 'discussion_preparing' END
  WHEN t.routing_note LIKE 'Übergabe angefordert:%' AND m.review_source IS NOT NULL THEN 'handoff_pending'
  WHEN t.routing_note LIKE 'Übergabe blockiert:%' OR t.routing_note LIKE 'Übergabe nicht bestätigt:%' THEN 'handoff_blocked'
   WHEN m.held=1 AND m.review_source IS NULL THEN
     CASE WHEN EXISTS(SELECT 1 FROM questions q WHERE q.command_id=c.id
       AND q.state IN ('pending','answer_queued','rejected')) THEN 'implementation_needs_reply'
       WHEN c.state='accepted' AND COALESCE(progress.phase,result.agent_phase) IN ('unknown','interrupted')
         THEN 'implementation_waiting_runner'
       WHEN c.state='failed' THEN 'recovery_queued'
       ELSE 'manual_held' END
   WHEN c.state='succeeded' AND result.publication_blocked AND a.defer_publication
     AND r.agent_id=c.id AND NOT EXISTS(SELECT 1 FROM validations v
       WHERE v.source_id=c.id AND v.retired=0) THEN 'snapshot_retry'
   WHEN t.routing_note='Validierung manuell eingereiht.' THEN 'validation_manual_queued'
  WHEN t.routing_note='Reviewer: Validierung blockiert' THEN 'validation_blocked'
  WHEN t.routing_note LIKE 'Reviewer meldet nach drei Nacharbeiten%' THEN 'validation_exhausted'
  WHEN t.routing_note LIKE 'Merge fehlgeschlagen: Zwei Merger-Versuche%' THEN 'merger_exhausted'
  WHEN t.routing_note LIKE 'Review-Snapshot%erneut%' THEN 'snapshot_retry'
  WHEN t.routing_note LIKE 'Merge blockiert:%' THEN 'integration_checkout_blocked'
  WHEN t.routing_note='Merge erneut angefordert.' THEN 'integration_checkout_resume'
  WHEN t.routing_note='Geprüftes Ergebnis wird automatisch erneut integriert.' THEN 'integration_retry'
  WHEN t.routing_note LIKE 'Wartet auf Ziel-main%' OR t.routing_note LIKE 'Factory-Merge gespeichert;%' THEN 'target_main_pending'
  WHEN t.routing_note LIKE 'Integration in Ziel-main%blockiert:%' THEN 'target_main_pending'
  WHEN t.routing_note LIKE 'Wartet auf Integration%' OR t.routing_note LIKE 'Übernahme des geprüften Stands eingereiht.%'
    OR t.routing_note LIKE 'Merger gleicht den geprüften Stand%' THEN 'integration_queued'
  WHEN t.routing_note='Umsetzung aus Diskussion angefordert' THEN 'implementation_queued'
  WHEN t.routing_note='Manuell freigegebener Stand ist beim Merger eingereiht.' THEN 'integration_queued'
  WHEN t.routing_note='Recovery wartet auf Antwort' THEN 'recovery_needs_reply'
  WHEN t.routing_note LIKE 'Recovery: Rückfrage beantwortet%' THEN 'recovery_queued'
  WHEN t.status IN ('validating','rework_queued','review') THEN t.status
  WHEN a.role='merger' OR a.role='approved_publication' THEN 'integration_queued'
  WHEN t.status='in_progress' AND c.id IS NOT NULL THEN
    CASE WHEN EXISTS(SELECT 1 FROM questions q WHERE q.command_id=c.id
      AND q.state IN ('pending','answer_queued','rejected')) THEN 'implementation_needs_reply'
      WHEN c.state='accepted' AND COALESCE(progress.phase,result.agent_phase) IN ('unknown','interrupted')
        THEN 'implementation_waiting_runner'
      WHEN c.state='failed' THEN 'recovery_queued'
      WHEN c.kind='prepare_workspace' THEN 'implementation_preparing'
      WHEN c.state='pending' THEN 'implementation_starting'
      WHEN c.state='accepted' THEN 'in_progress'
      WHEN c.state='succeeded' THEN 'in_progress'
      ELSE 'state_unresolved' END
  WHEN t.status IN ('backlog','ready') AND route.decision_action='discussion' THEN 'discussion_queued'
  WHEN t.status IN ('backlog','ready') AND route.decision_action='defer' THEN 'dispatch_waiting'
  WHEN t.status IN ('backlog','ready') AND route.command_id IS NOT NULL AND NOT route.resolved THEN 'dispatching'
  WHEN t.status IN ('backlog','ready') AND t.routing_note LIKE 'Wartet auf%Runner%' THEN 'waiting_runner'
  WHEN t.status IN ('backlog','ready') AND t.routing_note LIKE 'Auto wartet auf die Projektquelle:%' THEN 'waiting_source'
  WHEN t.status IN ('backlog','ready') AND t.routing_note LIKE 'Orchestrator wartet:%' THEN 'dispatch_blocked'
  WHEN t.status IN ('backlog','ready') AND t.routing_note LIKE 'Orchestrator:%erneut%' THEN 'dispatch_retry'
  WHEN t.status IN ('backlog','ready') AND (t.routing_note='' OR t.routing_note IN (
    'Wartet auf Orchestrator','Neu eingereiht; wartet auf Orchestrator.',
    'Rückfrage beantwortet — wartet auf Orchestrator','Fest an ausgewaehlte Session gebunden'))
    THEN t.status
  WHEN t.status IN ('backlog','ready') AND t.routing_note='Implementierung ohne Orchestrator eingereiht.' THEN 'implementation_queued'
  WHEN t.status IN ('blocked','recovery_queued') THEN
    CASE WHEN t.execution_command IS NULL THEN 'backlog' ELSE 'recovery_queued' END
  ELSE 'state_unresolved' END AS state
 FROM tickets t
 LEFT JOIN commands c ON c.id=t.execution_command
  LEFT JOIN command_agents a ON a.command_id=c.id
  LEFT JOIN command_progress progress ON progress.command_id=c.id
  LEFT JOIN command_results result ON result.command_id=c.id
 LEFT JOIN command_agents parent ON parent.command_id=a.merge_parent
 LEFT JOIN scheduler_runs r ON r.ticket_id=t.id
 LEFT JOIN task_routing route ON route.ticket_id=t.id
 LEFT JOIN manual_sessions m ON m.ticket_id=t.id AND m.root_id=COALESCE(a.continuation_root,c.id)
)
UPDATE tickets t SET status=classified.state,
 routing_note=CASE WHEN classified.state='state_unresolved' THEN t.routing_note ||
   E'\nAltzustand (' || t.status || ') nicht eindeutig rekonstruierbar. Originalverlauf und gespeicherten Arbeitsstand prüfen; anschließend ausdrücklich neu einreihen oder abbrechen. Keine automatische Wiederholung.'
   WHEN classified.state='legacy_factory_confirmed' THEN t.routing_note ||
     E'\nBisher wurde nur der Factory-Stand bestätigt. Gespeicherten Commit in Synchronisation prüfen und Ziel-main mit registriertem Ziel-Runner festlegen. Kein Abschluss ohne Ziel-main-Quittung.'
   ELSE t.routing_note END
FROM classified WHERE classified.id=t.id;

-- Retain the old wire flag as an enforced compatibility projection only.
-- It cannot contradict or independently steer the canonical state.
UPDATE tickets SET draft=(status='draft');
SET CONSTRAINTS ALL IMMEDIATE;
ALTER TABLE tickets DROP CONSTRAINT IF EXISTS tickets_canonical_draft;
ALTER TABLE tickets ADD CONSTRAINT tickets_canonical_draft CHECK(draft=(status='draft'));
SET CONSTRAINTS ALL DEFERRED;

-- A destination receipt is exact, typed transition evidence. Other legacy
-- phases may have changed through prose-only updates, so retain updated_ms as
-- their conservative timestamp instead of inventing an earlier transition.
UPDATE tickets t SET state_changed_ms=md.observed_ms
FROM commands c
LEFT JOIN command_agents a ON a.command_id=c.id
LEFT JOIN command_agents parent ON parent.command_id=a.merge_parent
JOIN project_integrations i ON i.command_id=COALESCE(a.merge_source,
    parent.merge_source,a.approved_publication_source,c.id) AND i.status='integrated'
JOIN integration_main_deliveries md ON md.integration_sequence=i.sequence
  AND md.project_id=i.project_id AND md.state='confirmed' AND md.required_oid=i.result_oid
JOIN project_main_targets mt ON mt.project_id=md.project_id AND mt.revision=md.target_revision
  AND mt.runner_id=md.runner_id AND mt.path=md.path AND mt.branch=md.branch
JOIN projects p ON p.id=md.project_id AND p.base_branch=md.branch
WHERE t.execution_command=c.id AND t.status='target_main_confirmed'
  AND t.project_id=i.project_id AND md.observed_ms IS NOT NULL;

-- Replace the EXISTING membership rule; no new view/projection is introduced.
CREATE OR REPLACE VIEW archived_intents AS
SELECT t.id,t.project_id,t.revision,
  (t.execution_command IS NOT NULL OR t.requested_session IS NOT NULL
   OR EXISTS(SELECT 1 FROM stream_tickets link WHERE link.ticket_id=t.id)) AS has_context
FROM tickets t
WHERE NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id)
  AND t.status IN ('cancelled','done','target_main_confirmed','discussion_closed');

SET CONSTRAINTS ALL IMMEDIATE;
DROP INDEX IF EXISTS tickets_legacy_factory_completion;
CREATE INDEX tickets_legacy_factory_completion ON tickets(created_ms,id)
  WHERE status='legacy_factory_confirmed';
SET CONSTRAINTS ALL DEFERRED;
