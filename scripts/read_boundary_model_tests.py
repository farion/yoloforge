"""Model selection delivery and queue ownership architecture contracts."""
import unittest
from read_boundary_support import source, function


class ModelSelectionBoundaries(unittest.TestCase):
    def test_native_authorization_reads_only_the_requested_grant(self):
        body = function("crates/factoryd/src/model_gateway.rs", "native_access")
        self.assertLess(body.index("allows_runner("), body.index("native_model_grant("))
        self.assertNotIn(".factory_models(", body)
        self.assertIn("models.iter().any(|allowed|allowed==id)", body)
        grant = function("crates/factoryd/src/store/models.rs", "native_model_grant")
        self.assertEqual(grant.count("query_row("), 1)
        self.assertIn("LEFT JOIN model_access_bindings b USING(access_id)", grant)
        self.assertIn("m.access_id=a.access_id ORDER BY m.position", grant)
        self.assertIn("WHERE a.access_id=$1", grant)

    def test_live_model_selection_is_durable_and_acknowledged_after_native_receipt(self):
        schema = source("crates/factoryd/postgres/current/model_reasoning.sql")
        delivery = schema.split("CREATE TABLE session_selection_delivery", 1)[1].split(");", 1)[0]
        self.assertIn("command_id text", delivery)
        self.assertIn("REFERENCES commands(id) ON DELETE CASCADE", delivery)
        self.assertIn("settled boolean NOT NULL DEFAULT false", delivery)
        server = function("crates/factoryd/src/store/session_options.rs", "poll_session_selection")
        self.assertLess(server.index("inventory_access(&db,id,runner,body.ownership_epoch,super::work::Inventory::Selection)"),
                        server.index("if !pending"))
        self.assertLess(server.index("super::work::command_access(&tx,id,runner,body.ownership_epoch,true)"),
                        server.index("UPDATE session_selection_delivery"))
        self.assertLess(server.index("if let Some(request) = pending"), server.index("command_storage::load("))
        self.assertIn("request_id=$2 AND command_id=$3", server)
        self.assertIn("command_id=$2 AND NOT settled", server)
        runner = function("crates/factory-runner/src/agent/followups.rs", "deliver_selection")
        self.assertLess(runner.index("set_session_model_variant("), runner.index("poll.settled = Some("))
        self.assertNotIn(".interrupt(", runner)
        self.assertIn("deliver_selection(factory,registration,", source("crates/factory-runner/src/agent/execution.rs"))
        self.assertIn("poll_session_selection(", source("crates/factoryd/src/factory_sessions.rs"))

    def test_deferred_chat_prompts_pin_model_and_reasoning_at_enqueue_not_dispatch(self):
        server = source("crates/factoryd/src/store/directs.rs")
        queue = function("crates/factoryd/src/store/directs.rs", "queue_followup")
        self.assertIn("pin_queued_selection(tx,command,direct.project_id,input.request_id)", queue)
        self.assertNotIn("command_storage::load", function("crates/factoryd/src/store/session_options.rs", "pin_queued_selection"))
        self.assertIn("queued_selection(tx,request)", server)
        self.assertIn("agent.profile.reasoning_variant=variant", server)
        schema = source("crates/factoryd/postgres/current/model_reasoning.sql")
        pin = schema.split("CREATE TABLE session_prompt_selections", 1)[1].split(");", 1)[0]
        self.assertIn("REFERENCES session_prompt_queue(sequence) ON DELETE CASCADE", pin)
        for column in ("access_id", "model_id", "reasoning_variant"):
            self.assertIn(column, pin)
