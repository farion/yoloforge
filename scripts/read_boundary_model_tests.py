"""Model selection delivery and queue ownership architecture contracts."""
import unittest
from read_boundary_support import source, function


class ModelSelectionBoundaries(unittest.TestCase):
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
        self.assertIn("pin_queued_selection(tx,current,input.request_id)", queue)
        self.assertIn("queued_selection(tx,request)", server)
        self.assertIn("agent.profile.reasoning_variant=variant", server)
        schema = source("crates/factoryd/postgres/current/model_reasoning.sql")
        pin = schema.split("CREATE TABLE session_prompt_selections", 1)[1].split(");", 1)[0]
        self.assertIn("REFERENCES session_prompt_queue(sequence) ON DELETE CASCADE", pin)
        for column in ("access_id", "model_id", "reasoning_variant"):
            self.assertIn(column, pin)
