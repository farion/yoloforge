-- Intent and native observation are separate facts. The queue row remains the
-- sole owner of prompt identity and attachments, including after withdrawal.
CREATE TABLE session_prompt_deliveries (
    sequence bigint PRIMARY KEY REFERENCES session_prompt_queue(sequence) ON DELETE CASCADE,
    operation_id text NOT NULL,
    requested text NOT NULL CHECK(requested IN ('queue','steer','interrupt','cancel')),
    actual text NOT NULL DEFAULT 'preparing'
        CHECK(actual IN ('preparing','queue','steer','interrupting','delivered','cancelled')),
    pending boolean NOT NULL DEFAULT true,
    interrupt_dispatched boolean NOT NULL DEFAULT false,
    error text
);
INSERT INTO session_prompt_deliveries(sequence,operation_id,requested)
SELECT q.sequence,q.request_id,CASE WHEN q.steering IS NULL THEN 'queue' ELSE 'steer' END
FROM session_prompt_queue q JOIN commands c ON c.id=q.command_id
WHERE q.deferred_direct_id IS NULL AND c.state='accepted';
