"""Runner access boundaries. Decision tables belong to the Rust unit tests."""

from read_boundary_support import BoundaryCase, calls, function

ROUTES = "crates/factoryd/src/"
STORE = ROUTES + "store/"
WORK = STORE + "work.rs"
ACCESS = STORE + "work/access.rs"


class RunnerAccessBoundaries(BoundaryCase):
    def test_registration_and_capability_checks_do_not_open_the_store(self):
        helpers = ROUTES + "work_routes/runner.rs"
        for name in (
            "runner_access",
            "current_runner_registration",
            "require_runner_capability",
            "supports",
        ):
            with self.subTest(helper=name):
                self.dependencies(
                    function(helpers, name),
                    forbidden=(
                        "db_call",
                        "spawn_blocking",
                        "command",
                        "load",
                        "query_row",
                        "read_transaction",
                        "transaction",
                        "transaction_with_behavior",
                    ),
                )
        # runner_registry_tests exercises rejection and lock release at dispatch.
        self.dependencies(
            function(helpers, "runner_db_call"),
            required=("current_runner_registration", "db_call"),
            forbidden=("spawn_blocking", "query_row", "transaction", "read_transaction"),
        )
        # Reject unsupported runners before dispatching a database worker, a
        # long-poll receiver or a potentially large checkpoint upload.
        for module, gate in (
            ("checkpoint_routes", "checkpoint_access"),
            ("termination_routes", "runtime_access"),
        ):
            self.dependencies(
                function(ROUTES + module + ".rs", gate),
                required=("require_runner_capability",),
                forbidden=("db_call", "spawn_blocking"),
            )
        for module, route, gate, dispatch in (
            ("checkpoint_routes", "receipt", "checkpoint_access", "db_call"),
            ("checkpoint_routes", "upload", "checkpoint_access", "collect_bundle"),
            ("checkpoint_routes", "runner_read", "require_runner_capability", "db_call"),
            ("termination_routes", "pending", "runtime_access", "receive"),
            ("termination_routes", "bind", "runtime_access", "db_call"),
            ("termination_routes", "runner_read", "runtime_access", "db_call"),
            ("termination_routes", "report", "runtime_access", "db_call"),
            ("work_routes", "ack_command", "supports_intent_state_capability", "db_call"),
        ):
            with self.subTest(module=module, route=route):
                body = function(ROUTES + module + ".rs", route)
                self.dependencies(body, required=(gate, dispatch))
                dependencies = calls(body)
                before_gate = dependencies[: dependencies.index(gate)]
                self.assertFalse(
                    {"db_call", "spawn_blocking", "receive", "collect_bundle"} & set(before_gate)
                )

    def test_ack_uses_owned_command_and_reuses_it_for_checkpoint_admission(self):
        ack = function(ROUTES + "work_routes.rs", "ack_command")
        self.ordered(
            ack, "runner_access", "db_call", "acknowledge_checked", "require_checkpoint_support_for"
        )
        self.dependencies(ack, forbidden=("require_checkpoint_support", "command", "load"))
        checkpoint = function(STORE + "checkpoints.rs", "require_checkpoint_support_for")
        self.dependencies(checkpoint, forbidden=("command", "read_transaction", "transaction"))
        self.ordered(function(WORK, "command"), "command_access", "load")
        # The compatibility checks may need a command on legacy runners.
        # They must use the same authorization layer, never a raw payload read.
        for module, guards in (
            (
                "work",
                (
                    "direct",
                    "merger",
                    "intent_recovery",
                    "reviewed_publication",
                    "context_planning",
                    "target_git",
                ),
            ),
            ("setup", ("image", "file", "setup")),
            ("skills", ("repo_skill", "factory_skill")),
            ("reviews", ("review",)),
        ):
            for capability in guards:
                with self.subTest(capability=capability):
                    name = f"require_{capability}_support"
                    self.ordered(ack, name, "acknowledge_checked")
                    guard = function(STORE + module + ".rs", name)
                    self.dependencies(
                        guard,
                        forbidden=("load", "for_ids", "transaction", "transaction_with_behavior"),
                    )
                    self.assertTrue({"command_access", "command"} & set(calls(guard)))

    def test_metadata_access_is_shared_by_live_and_historical_reads(self):
        for entry in ("inventory_access", "command_access"):
            self.dependencies(function(ACCESS, entry), required=("authorized",))
        self.dependencies(
            function(ACCESS, "authorized"),
            required=("requested_sql", "ownership_matches"),
            forbidden=("load", "for_ids", "command", "stream"),
        )

    def test_inventory_polls_authorize_before_snapshot_and_recheck_before_payload(self):
        # Rust access_tests.rs exercises stale assignments and purge races.
        # Here guard the wiring from each caller to both authorization layers.
        for module, name in (
            ("controls", "runner_control"),
            ("termination", "runner_termination"),
            ("session_navigation", "navigation_cache"),
            ("session_navigation", "report_navigation"),
            ("questions", "sync_runner_questions"),
            ("session_prompt_queue/interrupts", "poll_session_interrupt"),
            ("session_options", "poll_session_selection"),
        ):
            with self.subTest(poll=name):
                body = function(STORE + module + ".rs", name)
                stages = [
                    call
                    for call in calls(body)
                    if call
                    in {
                        "inventory_access",
                        "read_transaction",
                        "transaction",
                        "transaction_with_behavior",
                        "command_access",
                        "execute",
                        "query_row",
                        "prepare",
                        "load",
                        "command",
                        "for_ids",
                    }
                ]
                self.assertGreaterEqual(len(stages), 3, stages)
                self.assertEqual(stages[0], "inventory_access")
                self.assertIn(
                    stages[1], ("read_transaction", "transaction", "transaction_with_behavior")
                )
                self.assertEqual(stages[2], "command_access")

    def test_prompt_polling_uses_registered_runner_and_shared_ownership_gate(self):
        queue = STORE + "session_prompt_queue.rs"
        self.ordered(function(queue, "check_poll"), "command_access", "load")
        for name in (
            "poll_prompt_delivery",
            "poll_session_prompt_steering",
            "poll_session_prompt_queue",
        ):
            with self.subTest(poll=name):
                self.ordered(function(ROUTES + "work_routes.rs", name), "runner_db_call", name)
                body = function(queue, name)
                self.dependencies(body, required=("check_poll",))
                dependencies = calls(body)
                before_gate = dependencies[: dependencies.index("check_poll")]
                self.assertFalse(
                    {"execute", "query_row", "load", "poll_queued_prompt", "delivery_states"}
                    & set(before_gate)
                )
