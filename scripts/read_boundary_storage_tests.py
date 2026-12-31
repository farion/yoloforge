"""Storage architecture contracts."""

import json
import re
from read_boundary_support import (
    BoundaryCase,
    ROOT,
    block,
    calls,
    constant,
    source,
    function,
    masked_literals,
)


STORE = "crates/factoryd/src/store/"
INPUTS = STORE + "intent_inputs.rs"
ENQUEUE = STORE + "work/enqueue.rs"
MANUAL = STORE + "manual_sessions.rs"


class StorageBoundaries(BoundaryCase):
    def test_intent_input_submission_uses_the_writer_and_never_resaves_dispatched_commands(self):
        submit = function(INPUTS, "submit_intent_input")
        # Only receipt lookup may run outside the store mutation. Inspect the
        # callback scope, not the position of a later read-only connection.
        mutation = block(submit, r"\bmutate\b", left="(", right=")")
        self.dependencies(mutation, required=("submit_intent_input_in",))
        admin = STORE + "chat_admin.rs"
        guarded = block(
            function(admin, "chat_admin_manage"), r"\bmutate_guarded\b", left="(", right=")"
        )
        self.dependencies(guarded, required=("apply",))
        self.dependencies(
            function(admin, "apply"),
            required=("submit_intent_input_in",),
            forbidden=("submit_intent_input",),
        )
        inbox = function(INPUTS, "submit_intent_input_in")
        self.ordered(inbox, "input_inbox", "insert_prompt", "wake_command_on_commit", "event")
        for operation in (submit, inbox):
            self.dependencies(
                operation,
                forbidden=(
                    "bind_initial",
                    "append_requirement",
                    "save_command",
                    "save",
                    "queue_command",
                    "enqueue_in",
                    "enqueue_role",
                ),
            )
        for operation in (
            inbox,
            function(INPUTS, "bind_initial"),
            function(INPUTS, "observe"),
            function(ENQUEUE, "queue_command"),
        ):
            self.dependencies(
                operation,
                forbidden=(
                    "transaction",
                    "transaction_with_behavior",
                    "read_transaction",
                    "commit",
                    "mutate",
                    "mutate_guarded",
                ),
            )

    def test_immediate_and_deferred_commands_share_one_prepublication_binding_boundary(self):
        configured = function(ENQUEUE, "enqueue_configured")
        deferred = function(MANUAL, "advance_deferred")
        self.ordered(deferred, "capacity_available", "queue_command", "assign_turn")
        for entry in (configured, deferred):
            self.assertEqual(calls(entry).count("queue_command"), 1)
            self.dependencies(entry, forbidden=("bind_initial", "append_requirement"))
        admission = function(ENQUEUE, "queue_command")
        # An earlier publication must fail even if another event follows the save.
        boundary = {"insert", "bind_initial", "save", "event"}
        self.assertEqual(
            [name for name in calls(admission, functions_only=True) if name in boundary],
            ["insert", "bind_initial", "save", "event"],
        )
        # Read-only and discussion eligibility must be decided at shared admission,
        # not just by the immediate caller. The truth table is a behavioral concern.
        eligibility = block(admission, r"\bif\b[^{};]*\.\s*read_only\b")
        self.dependencies(eligibility, required=("is_implementer", "bind_initial"))
        self.assertRegex(masked_literals(eligibility), r"\.\s*discussion\b")
        self.ordered(function(INPUTS, "bind_initial"), "load_queued_prompt", "append_requirement")

    def test_input_receipts_precede_result_validation_and_progress_publication(self):
        complete = masked_literals(function(STORE + "work.rs", "complete"))
        # controls::completed and directs::completed are distinct lifecycle edges.
        validation = re.search(r"\bvalidation\s*::\s*completed\s*\(", complete)
        self.assertIsNotNone(validation, "Command completion must reach validation")
        self.ordered(complete[: validation.start()], "save_result", "observe", "event")
        progress = function(STORE + "work/observations.rs", "observe_agent_report")
        self.ordered(progress, "progress", "observe", "event", "commit")
        self.dependencies(function(INPUTS, "observe"), required=("receipt_updates",))

    def test_review_entry_points_consult_pending_intent_inputs(self):
        for module, name, downstream in (
            ("agent_handoff", "advance", "can_review_report"),
            ("validation", "completed", "transition"),
            ("manual_sessions", "advance_recovered_implementations", "automatic_review_ready"),
        ):
            with self.subTest(module=module, entry=name):
                dependencies = calls(function(STORE + module + ".rs", name))
                self.assertIn(downstream, dependencies)
                self.assertIn("review_ready", dependencies[: dependencies.index(downstream)])
        self.dependencies(
            function(STORE + "validation/decision.rs", "can_review_report"),
            required=("review_ready", "has_deferred"),
        )

    def test_statement_executes_bound_handle(self):
        database = source("crates/factoryd/src/database.rs")
        statement = block(database, r"struct\s+Statement\b")
        self.assertIn("tokio_postgres::Statement", statement)
        self.assertNotRegex(statement, r"\bsql\s*:")
        body = block(database, r"impl\s+Statement\b")
        for operation in ("query", "query_raw"):
            self.assertRegex(body, rf"\.{operation}\s*\(\s*&self\.handle\s*,")
        self.dependencies(body, forbidden=("prepare", "prepare_cached"))

    def test_warm_statement_handles_are_connection_local_and_queries_use_them(self):
        text = source("crates/factoryd/src/database.rs")
        self.assertIn("Client(deadpool_postgres::Object)", text)
        self.assertIn("Transaction(deadpool_postgres::Transaction<'a>)", text)
        prepare = function("crates/factoryd/src/database.rs", "prepare")
        self.assertEqual(calls(prepare).count("prepare_cached"), 2)
        self.dependencies(prepare, forbidden=("prepare",))
        self.ordered(
            function("crates/factoryd/src/database.rs", "query_row"), "prepare", "query_row"
        )
        self.ordered(function("crates/factoryd/src/database.rs", "execute_batch"), "cache", "clear")
        self.assertFalse((ROOT / "crates/factoryd/src/database/statement_cache.rs").exists())

    def test_native_database_access_has_no_sql_worker_or_message_channel(self):
        for path in [
            "database.rs",
            "database/driver.rs",
            "database/rows.rs",
            "database/background_notifications.rs",
            "database/transaction.rs",
        ]:
            text = source("crates/factoryd/src/" + path)
            for forbidden in (
                "mpsc::",
                "type Job =",
                "sender.send(",
                "receive.recv(",
                "row_channel(",
            ):
                self.assertNotIn(forbidden, text)
        pool = source("crates/factoryd/src/database/pool.rs")
        self.assertNotIn("ROLLBACK;", pool)
        self.assertNotIn("pg_advisory_unlock_all()", pool)
        self.assertIn("Object::take(client)", source("crates/factoryd/src/database.rs"))
        self.assertNotIn("r2d2", pool)

    def test_current_schema_has_current_background_projections_without_old_upgrade_steps(self):
        store = source("crates/factoryd/src/store.rs")
        version = int(constant(store, "SCHEMA_VERSION"))
        bootstrap = source("crates/factoryd/src/store/bootstrap.rs")
        self.assertEqual(version, int(constant(bootstrap, "CURRENT_SCHEMA")))
        core = source("crates/factoryd/postgres/current/core.sql")
        self.assertRegex(core, rf"INSERT\s+INTO\s+factory_schema\s+VALUES\s*\(\s*{version}\s*\)")
        fresh = source("crates/factoryd/src/store/bootstrap/current.rs")
        for declaration in (
            "statistics",
            "token_projection",
            "background",
            "capacity",
            "integration_reads",
            "model_reasoning",
        ):
            self.assertIn(f"/current/{declaration}.sql", fresh)
        self.assertNotIn("bridge::upgrade", fresh)
        self.assertNotIn("if version == 151", store)
        for module in ("usage_totals", "statistics", "statistics_native"):
            self.assertIn(f"mod {module};", store)

    def test_schema_189_converges_both_188_variants_and_installs_navigation_fresh(self):
        reconciliation = self.bridge_step(188)
        self.assertIn("/postgres/188_history_attachments.sql", reconciliation)
        self.assertIn("/postgres/189_session_navigation.sql", reconciliation)
        migration = source("crates/factoryd/postgres/189_session_navigation.sql")
        core = source("crates/factoryd/postgres/current/core.sql")
        subagents = block(core, r"CREATE\s+TABLE\s+archive_subagents\b", left="(", right=")")
        for column in ("native_status", "started_ms", "ended_ms", "observed_ms"):
            self.assertIn(f"ADD COLUMN IF NOT EXISTS {column}", migration)
            self.assertIn(column, subagents)
        fresh = source("crates/factoryd/postgres/current/session_navigation.sql")
        self.assertEqual(
            migration.split("CREATE TABLE IF NOT EXISTS native_shells", 1)[1].replace(
                "CREATE INDEX IF NOT EXISTS", "CREATE INDEX"
            ),
            fresh.split("CREATE TABLE native_shells", 1)[1],
        )
        self.assertIn(
            "/current/session_navigation.sql",
            source("crates/factoryd/src/store/bootstrap/current.rs"),
        )

    def test_reasoning_schema_probe_is_scoped_to_the_current_schema(self):
        # The actual plan for both shipped variants is executed in bootstrap_bridge.rs.
        upgrade = function("crates/factoryd/src/store/bootstrap/bridge.rs", "upgrade")
        self.assertIn("to_regclass(format('%I.factory_reasoning',current_schema()))", upgrade)
        self.ordered(upgrade, "query_row", "batches", "execute_batch")

    def test_schema_195_keeps_release_deferral_scoped_to_a_command(self):
        step = self.bridge_step(194)
        self.assertIn("/current/deferred_releases.sql", step)
        self.assertIn("HISTORY", step)
        self.assertIn(
            "/current/deferred_releases.sql",
            source("crates/factoryd/src/store/bootstrap/current.rs"),
        )
        ddl = source("crates/factoryd/postgres/current/deferred_releases.sql")
        self.assertIn("REFERENCES commands(id)", ddl)

    def test_integration_timelines_are_observed_in_existing_background_not_view_requests(self):
        path = "crates/factoryd/src/store/desktop_reads.rs"
        head = function(path, "intent_head")
        self.assertIn("observed_intent_integration(", head)
        self.assertIn("offline_restart_available(", head)
        for name in ("intent_context", "intent_document"):
            read = function(path, name)
            self.assertIn("self.intent_head(", read)
            self.assertNotIn("integration_detail(", read)
        document = function(path, "intent_document")
        self.ordered(document, "intent_head", "same_snapshot")
        self.assertNotIn("integration_detail(", head + function(path, "intent_context_read"))
        observe = function(
            "crates/factoryd/src/store/integration_observations.rs", "observed_intent_integration"
        )
        self.assertNotIn("integration_projection(", observe)
        self.assertNotIn("factory_background_enqueue", observe)
        refresh = function(
            "crates/factoryd/src/store/desktop_observations.rs", "refresh_desktop_observations"
        )
        self.assertIn("refresh_integration_observations(", refresh)
        feed = source("crates/factoryd/postgres/current/integration_reads.sql")
        self.assertIn(
            "integration bigint PRIMARY KEY REFERENCES project_integrations(sequence)", feed
        )
        self.assertIn("/current/integration_reads.sql", self.bridge_step(189))

    def bridge_step(self, version):
        bridge = source("crates/factoryd/src/store/bootstrap/bridge.rs")
        return block(bridge, rf"\(\s*{version}\s*,", left="(", right=")")

    def test_schema_169_reconciles_both_version_168_branches(self):
        reconciliation = self.bridge_step(168)
        self.assertIn("/postgres/current/chat_admin.sql", reconciliation)
        self.assertIn("/postgres/168_statistics_activity_lookup.sql", reconciliation)
        self.assertIn("/postgres/169_token_assignment_event_lookup.sql", reconciliation)
        admin = source("crates/factoryd/postgres/current/chat_admin.sql")
        for table in ("chat_admin_grants", "chat_admin_permissions"):
            self.assertIn(f"CREATE TABLE IF NOT EXISTS {table} (", admin)
        self.assertIn(
            "CREATE INDEX IF NOT EXISTS statistics_sources_source",
            source("crates/factoryd/postgres/168_statistics_activity_lookup.sql"),
        )

    def test_schema_170_reconciles_both_version_169_branches(self):
        reconciliation = self.bridge_step(169)
        for migration in (
            "current/chat_admin",
            "168_statistics_activity_lookup",
            "169_token_assignment_event_lookup",
        ):
            self.assertIn(f"/postgres/{migration}.sql", reconciliation)
        self.assertIn("/postgres/170_purge_history_lookup.sql", reconciliation)
        token = source("crates/factoryd/postgres/169_token_assignment_event_lookup.sql")
        self.assertIn("CREATE INDEX IF NOT EXISTS events_token_assignments", token)

    def test_schema_171_reconciles_both_version_170_branches(self):
        reconciliation = self.bridge_step(170)
        for migration in (
            "current/chat_admin",
            "168_statistics_activity_lookup",
            "169_token_assignment_event_lookup",
            "170_purge_history_lookup",
        ):
            self.assertIn(f"/postgres/{migration}.sql", reconciliation)
            self.assertIn("IF NOT EXISTS", source(f"crates/factoryd/postgres/{migration}.sql"))

    def test_schema_172_installs_measurements_after_all_branch_migrations(self):
        reconciliation = self.bridge_step(171)
        self.assertIn("/postgres/168_statistics_measurements.sql", reconciliation)
        migration = source("crates/factoryd/postgres/168_statistics_measurements.sql")
        self.assertEqual(migration.count("ADD COLUMN IF NOT EXISTS"), 7)
        self.assertIn("DROP CONSTRAINT IF EXISTS", migration)
        self.assertIn("CREATE UNIQUE INDEX IF NOT EXISTS", migration)
        self.assertEqual(migration.count("CREATE TABLE IF NOT EXISTS"), 2)

    def test_google_quota_configuration_is_optional_relational_and_reads_no_secrets(self):
        migration = source("crates/factoryd/postgres/current/google_usage.sql")
        self.assertIn(
            "PRIMARY KEY REFERENCES model_access_bindings(access_id) ON DELETE CASCADE", migration
        )
        self.assertIn("ciphertext BYTEA NOT NULL", migration)
        self.assertNotIn(" JSON", migration)
        store = "crates/factoryd/src/store/google_usage.rs"
        read = function(store, "google_usage_settings")
        self.assertIn("SELECT project_id,client_email", read)
        self.assertNotIn("decrypt(", read)
        save = function("crates/factoryd/src/model_gateway/google_usage.rs", "save")
        self.assertIn("login_context(", save)
        self.assertNotIn(".send()", save)
        read = function("crates/factoryd/src/model_gateway/usage.rs", "provider_usage")
        self.assertIn("overlay_google_usage", read)
        self.assertNotIn("sample(", read)
        overlay = function(
            "crates/factoryd/src/model_gateway/google_usage.rs", "overlay_google_usage"
        )
        for forbidden in (".send()", "series(", "decrypt(", "google_usage_sources("):
            self.assertNotIn(forbidden, overlay)
        self.assertIn(
            "/postgres/current/google_usage.sql",
            source("crates/factoryd/src/store/bootstrap/current.rs"),
        )

    def test_statistics_wire_schema_contains_only_measurements_and_shared_byte_limits(self):
        schemas = json.loads(source("docs/api/factoryd.openapi.json"))["components"]["schemas"]
        report = schemas["protocol.statistics.ReportNativeStatistics"]["properties"]
        self.assertEqual(
            report["events"]["items"]["$ref"],
            "#/components/schemas/protocol.statistics.MeasuredEvent",
        )
        event = schemas["protocol.statistics.MeasuredEvent"]["properties"]
        self.assertEqual(
            event["files"]["items"]["$ref"],
            "#/components/schemas/core.statistics_measurements.FileMeasurement",
        )
        fields = schemas["core.statistics_measurements.FileMeasurement"]["properties"]
        self.assertEqual(
            set(fields),
            {
                "path",
                "before_hash",
                "after_hash",
                "before_exists",
                "after_exists",
                "complete",
                "binary",
                "added",
                "removed",
            },
        )
        self.assertTrue(
            all(field["type"] in ("string", "boolean", "integer") for field in fields.values())
        )
        self.assertNotIn("core.statistics_native.NativeStatisticFile", schemas)
        limit = constant(source("crates/factory-protocol/src/statistics.rs"), "IMPORT_BYTES")
        self.assertRegex(limit, r"^\s*1024\s*\*\s*1024\s*$")
        self.assertRegex(
            source("crates/factoryd/src/http_router.rs"),
            r"DefaultBodyLimit::max\(\s*factory_protocol::statistics::IMPORT_BYTES\s*,?\s*\)",
        )

    def test_statistics_reduction_does_not_hold_the_command_journal_writer(self):
        path = "crates/factory-runner/src/journal/statistics_reduction.rs"
        preparation = function(path, "prepare")
        self.assertIn("before.delta(&after)", preparation)
        self.assertIn(".summary(&path)", preparation)
        self.assertNotIn(".write(", preparation)
        commit = function(path, "apply")
        self.assertIn("journal.write(", commit)
        for expensive in (".delta(", ".summary(", "FileState::from_bytes(", "packed("):
            self.assertNotIn(expensive, commit)
        self.assertRegex(commit, r"\brevision\s*==\s*\w+\.expected\b")

    def test_ack_replay_uses_current_state_without_loading_historic_commands(self):
        ack = function("crates/factoryd/src/store/work.rs", "acknowledge")
        self.assertIn("self.acknowledge_checked(", ack)
        ack = function("crates/factoryd/src/store/work.rs", "acknowledge_checked")
        self.assertIn("self.mutate_current(", ack)
        self.assertNotIn("self.mutate(", ack)
        self.ordered(ack, "command", "check", "acknowledgement_needs_admission")
        self.assertIn("ownership_epoch", ack)
        current = function("crates/factoryd/src/store.rs", "mutate_current")
        self.assertIn("request_receipt_applied(", current)
        self.assertNotIn("load_request_receipt(", current)
        replay = block(current, r"if\s+applied\b")
        self.ordered(replay, "commit", "read_transaction", "current")
        self.assertEqual(calls(current).count("current"), 2)
        self.assertIn("mutation::fingerprint", current)
        receipt = function(
            "crates/factoryd/src/store/structured_storage.rs", "request_receipt_applied"
        )
        self.assertIn("mutation::receipt_matches(", receipt)
        self.assertIn("return Ok(false)", receipt)
        self.assertIn("Ok(true)", receipt)
        self.assertNotIn("event_replay::request_value(", receipt)
        guarded = function("crates/factoryd/src/store.rs", "mutate_guarded")
        self.assertIn("mutation::apply(", guarded)
        self.ordered(guarded, "authorize", "load_request_receipt")
