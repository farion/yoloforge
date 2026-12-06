-- Only the persisted Factory integration determines Intent completion.
-- Personal copies and Runner cache acknowledgements are independent.
UPDATE tickets t
SET status='target_main_confirmed',
    revision=t.revision+1,
    updated_ms=(extract(epoch FROM clock_timestamp())*1000)::bigint,
    state_changed_ms=(extract(epoch FROM clock_timestamp())*1000)::bigint,
    routing_note='Ergebnis im Factory-Stand bestätigt.'
FROM commands c
LEFT JOIN command_agents a ON a.command_id=c.id
LEFT JOIN command_agents parent ON parent.command_id=a.merge_parent
JOIN project_integrations i
    ON i.command_id=COALESCE(a.merge_source,parent.merge_source,a.approved_publication_source,c.id)
WHERE t.execution_command=c.id AND t.project_id=i.project_id
    AND i.status='integrated' AND i.result_oid IS NOT NULL AND NOT t.draft
    AND t.status IN ('target_main_blocked','target_main_pending',
        'integration_queued','integration_retry','integration_checkout_blocked',
        'integration_checkout_resume','legacy_factory_confirmed');

-- Retire the obsolete status without treating other rows as completed.
UPDATE tickets
SET status='target_main_pending',
    revision=revision+1,
    updated_ms=(extract(epoch FROM clock_timestamp())*1000)::bigint,
    state_changed_ms=(extract(epoch FROM clock_timestamp())*1000)::bigint,
    routing_note='Factory-Integration wird fortgesetzt. Lokale Kopien werden unabhängig abgeglichen.'
WHERE status='target_main_blocked';

-- Retain historical delivery diagnostics, but release obsolete Runner leases.
-- No local commits are implicitly imported and no checkout receipt is invented.
UPDATE integration_main_deliveries
SET lease_until_ms=0,lease_token=NULL
WHERE state<>'confirmed';
