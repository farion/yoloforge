"""Model selection delivery and queue ownership architecture contracts."""

from read_boundary_support import BoundaryCase, block, calls, source, function


class ModelSelectionBoundaries(BoundaryCase):
    def test_native_authorization_reads_only_the_requested_grant(self):
        body = function("crates/factoryd/src/model_gateway.rs", "native_access")
        self.ordered(body, "allows_runner", "native_model_grant")
        self.dependencies(body, forbidden=("factory_models", "load_models"))
        self.assertNotIn("FROM model_access", body)
        grant = function("crates/factoryd/src/store/models.rs", "native_model_grant")
        self.assertEqual(calls(grant).count("query_row"), 1)
        self.assertIn("LEFT JOIN model_access_bindings b USING(access_id)", grant)
        self.assertIn("m.access_id=a.access_id ORDER BY m.position", grant)
        self.assertIn("WHERE a.access_id=$1", grant)

    def test_live_selection_uses_command_scoped_delivery_and_native_session_api(self):
        schema = source("crates/factoryd/postgres/current/model_reasoning.sql")
        delivery = schema.split("CREATE TABLE session_selection_delivery", 1)[1].split(");", 1)[0]
        self.assertIn("command_id text", delivery)
        self.assertIn("REFERENCES commands(id) ON DELETE CASCADE", delivery)
        self.assertIn("settled boolean NOT NULL DEFAULT false", delivery)
        server = function("crates/factoryd/src/store/session_options.rs", "poll_session_selection")
        self.ordered(server, "inventory_access", "command_access", "execute", "query_row", "load")
        self.assertIn("Inventory::Selection", server)
        self.assertIn("ownership_epoch", server)
        self.assertIn("UPDATE session_selection_delivery", server)
        delivery_path = block(server, r"if\s+let\s+Some\s*\(\w+\)\s*=\s*\w+\s*\{")
        self.assertIn("command_storage::load", delivery_path)
        self.assertIn("request_id=$2 AND command_id=$3", server)
        self.assertIn("command_id=$2 AND NOT settled", server)
        runner = function("crates/factory-runner/src/agent/followups.rs", "deliver_selection")
        self.dependencies(runner, required=("set_session_model_variant",), forbidden=("interrupt",))
        self.assertIn("settled", runner)
        self.dependencies(
            source("crates/factory-runner/src/agent/observed_turn.rs"),
            required=("deliver_selection",),
        )
        self.assertIn("poll_session_selection(", source("crates/factoryd/src/factory_sessions.rs"))

    def test_deferred_chat_prompts_pin_model_and_reasoning_at_enqueue_not_dispatch(self):
        server = source("crates/factoryd/src/store/directs.rs")
        queue = function("crates/factoryd/src/store/directs.rs", "queue_followup")
        self.dependencies(queue, required=("pin_queued_selection",))
        pinning = function("crates/factoryd/src/store/session_options.rs", "pin_queued_selection")
        self.assertNotIn("command_storage::load", pinning)
        self.assertIn("INSERT INTO session_prompt_selections", pinning)
        self.dependencies(server, required=("queued_selection",))
        self.assertIn("reasoning_variant", server)
        schema = source("crates/factoryd/postgres/current/model_reasoning.sql")
        pin = schema.split("CREATE TABLE session_prompt_selections", 1)[1].split(");", 1)[0]
        self.assertIn("REFERENCES session_prompt_queue(sequence) ON DELETE CASCADE", pin)
        for column in ("access_id", "model_id", "reasoning_variant"):
            self.assertIn(column, pin)
