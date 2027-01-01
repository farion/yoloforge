#!/usr/bin/env python3
"""Database/service-free architecture contracts for Factory UI read paths."""

from contextlib import redirect_stdout
from io import StringIO
from pathlib import Path
import re
import runpy
import tempfile
import unittest
from read_boundary_support import (
    BoundaryCase,
    ROOT,
    block,
    calls,
    constant,
    source,
    function,
    rust,
    masked_literals,
)
from read_boundary_storage_tests import StorageBoundaries
from read_boundary_sync_tests import SyncBoundaries
from read_boundary_model_tests import ModelSelectionBoundaries
from read_boundary_background_tests import BackgroundBoundaries
from read_boundary_access_tests import RunnerAccessBoundaries

__all__ = [
    "BackgroundBoundaries",
    "RunnerAccessBoundaries",
    "ModelSelectionBoundaries",
    "StorageBoundaries",
    "SyncBoundaries",
    "ReadBoundaries",
    "ProjectionTests",
]


class ProjectionTests(unittest.TestCase):
    def test_only_real_dependencies_in_the_selected_scope_count(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "projection.rs"
            path.write_text("""
                // fn view() { fake(); }
                fn view() {
                    let sql = r#"SELECT '}', 'fake()'"#;
                    /* fake() } */
                    cache
                        .intent_counts(project);
                    counts::intent_counts(
                        db, project,
                    );
                }
                fn other() { fake(); }
            """)
            view = block(rust(path), r"\bfn\s+view\b")
            self.assertEqual(calls(view), ["intent_counts", "intent_counts"])
            self.assertEqual(calls(view, functions_only=True), ["intent_counts"])

    def test_only_declared_production_modules_contribute_dependencies(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / "worker.rs").write_text('mod job;\n#[path = "tests/helper.rs"] mod tests;')
            (root / "worker").mkdir()
            (root / "worker/job.rs").write_text('include!("dispatch.rs");')
            (root / "worker/dispatch.rs").write_text("fn run() { publish(); }")
            (root / "worker/unrelated.rs").write_text("fn other() { unrelated(); }")
            (root / "tests").mkdir()
            (root / "tests/helper.rs").write_text("fn test() { mock(); }")
            self.assertEqual(calls(source(root / "worker.rs")), ["publish"])


class ReadBoundaries(BoundaryCase):
    def test_retired_store_and_notification_client_entry_points_are_removed(self):
        retired = {
            "crates/factoryd/src/store/factory_merger.rs": (
                "factory_merger_pending_prompt",
                "factory_merger_assign_prompt",
                "factory_merger_queued_attempt",
            ),
            "crates/factoryd/src/store/desktop.rs": (
                "mark_notifications",
                "mark_all_notifications",
            ),
            "crates/factoryd/src/store/desktop/activity.rs": ("notification_states",),
            "crates/factory-protocol/src/client/requests_desktop.rs": ("mark_notifications",),
        }
        for path, names in retired.items():
            text = source(path)
            for name in names:
                with self.subTest(path=path, name=name):
                    self.assertNotRegex(text, rf"\bfn\s+{name}\s*\(")
        protocol = source("crates/factory-protocol/src/desktop.rs")
        for name in ("MarkAllNotifications", "NotificationReadQuery", "NotificationReadState"):
            with self.subTest(name=name):
                self.assertNotRegex(protocol, rf"\bstruct\s+{name}\b")

    def test_android_release_lists_are_read_by_navigation_never_connection_probes(self):
        connection = source(
            "android/app/src/main/kotlin/dev/yoloforge/mobile/ActivityConnection.kt"
        )
        connection = connection.split("internal fun MainActivity.showReleaseFailures", 1)[0]
        self.assertNotIn("releasesPath(", connection)
        self.assertNotIn("overviewPath", connection)
        navigation = source("android/app/src/main/kotlin/dev/yoloforge/mobile/ActivityReleases.kt")
        self.assertIn("fun MainActivity.releases()", navigation)
        self.assertIn("releasesPath(projectId!!)", navigation)

    def test_rust_test_cases_and_modules_live_outside_src(self):
        test_attribute = re.compile(r"^\s*#\[\s*(?:\w+\s*::\s*)?test\s*(?:\(|\])", re.M)
        inline_test_module = re.compile(
            r"^\s*(?:pub(?:\([^)]*\))?\s+)?mod\s+\w*tests\w*\s*\{"
            r"|#\[\s*cfg\s*\(\s*test\s*\)\s*\]\s*"
            r"(?:#\[[^\n]*\]\s*)*(?:pub(?:\([^)]*\))?\s+)?mod\s+\w+\s*\{",
            re.M,
        )
        for base in ("crates", "spikes"):
            for crate in (ROOT / base).iterdir():
                if not (crate / "Cargo.toml").is_file():
                    continue
                for path in (crate / "src").rglob("*.rs"):
                    with self.subTest(path=path.relative_to(ROOT)):
                        code = masked_literals(rust(path))
                        self.assertNotRegex(code, test_attribute)
                        self.assertNotRegex(code, inline_test_module)
                        self.assertFalse(
                            "tests" in path.relative_to(crate / "src").parts
                            or path.stem == "tests"
                            or path.stem.endswith("_tests"),
                            "Rust test files belong in the crate's tests/ directory",
                        )

    def test_no_automatic_historical_format_rewrite_job(self):
        for path in (
            "crates/factoryd/src/main.rs",
            "crates/factoryd/src/store/structured_storage.rs",
            "crates/factoryd/src/store/event_replay.rs",
        ):
            text = source(path)
            self.assertNotIn("advance_history_attachment_normalization", text)
            self.assertNotIn("fn normalize_attachment_step(", text)
        self.assertIn(
            "COALESCE(h.data_value,attachment.content)",
            source("crates/factoryd/src/store/event_replay.rs"),
        )

    def test_runner_historical_imports_are_not_awaited_by_critical_maintenance(self):
        owner = function("crates/factory-runner/src/main_maintenance.rs", "maintain")
        self.assertIn("tokio::select!", owner)
        self.assertIn("maintenance_queues::run(", owner)
        self.assertIn("maintain_local(", owner)
        maintenance = function("crates/factory-runner/src/main_maintenance.rs", "maintain_local")
        self.assertIn("background_imports::start(", maintenance)
        self.assertIn("journal.maintenance_lane()", maintenance)
        self.assertNotIn("statistics_source::step(", maintenance)
        self.assertNotIn("archive::backfill(", maintenance)
        self.assertIn("command_maintenance(", maintenance)
        self.assertIn("presence::sync(", maintenance)
        self.assertNotIn("sleep(Duration::from_secs(1))", maintenance)
        self.assertIn("journal.changed()", maintenance)
        self.assertIn("input_cleanup_deadline()", maintenance)
        critical = function("crates/factory-runner/src/main_execution.rs", "command_maintenance")
        self.assertNotIn("input_purges::step(", critical)
        cleanup = function("crates/factory-runner/src/input_purges.rs", "compact")
        self.assertNotIn("VACUUM", cleanup)
        self.assertNotIn("write_guard", cleanup)
        self.assertIn("Duration::ZERO", cleanup)
        self.assertIn("wal_checkpoint(TRUNCATE)", cleanup)

    def test_token_projection_uses_scoped_work_and_incremental_refresh_policy(self):
        path = "crates/factoryd/src/store/usage_totals.rs"
        body = function(path, "refresh_token_totals")
        # Rust tests exercise the batch SQL, assignment decisions and sample filters.
        # Keep the worker connected to those contracts, without a global event cursor.
        self.dependencies(body, required=("assignment_refresh_required", "sample_filter"))
        code = masked_literals(body)
        self.assertRegex(code, r"\bDIRTY_COMMANDS\b")
        self.assertRegex(code, r"\bASSIGNMENTS\b")
        self.assertLess(code.index("DIRTY_COMMANDS"), code.index("assignment_refresh_required"))
        self.assertLess(code.index("assignment_refresh_required"), code.index("ASSIGNMENTS"))
        self.assertNotRegex(body, r"(?i)\bMAX\s*\(\s*(?:\w+\.)?sequence\s*\)\s+FROM\s+events\b")

    def test_native_inventory_matches_open_message_metadata_without_opening_the_envelope(self):
        scratch = "/tmp/opencode" if Path("/tmp/opencode").is_dir() else None
        valid = (
            "metadata|-|object|1\nmetadata.agent|-|text|1\n"
            "metadata.plugin|-|object|1\nmetadata.plugin.values|-|array|1\n"
            "metadata.plugin.values.[]|-|float|1\n"
        )
        invalid = [
            "metadata|-|text|1",
            "unknown_envelope|-|object|1",
            "metadata.agent|-|unsupported-kind|1",
        ]
        contract = runpy.run_path(str(ROOT / "scripts/generate-native-archive.py"))
        checker = runpy.run_path(str(ROOT / "scripts/check-native-archive-inventory.py"))
        check = checker["check_inventory"]
        with tempfile.TemporaryDirectory(dir=scratch) as directory:
            inventory = Path(directory) / "inventory.txt"
            inventory.write_text(valid, encoding="utf-8")
            with redirect_stdout(StringIO()) as output:
                check(inventory, contract)
            self.assertIn("Observed nodes: 5;", output.getvalue())
            self.assertNotIn("UNSUPPORTED", output.getvalue())
            for content in invalid:
                with self.subTest(inventory=content):
                    inventory.write_text(content + "\n", encoding="utf-8")
                    with (
                        redirect_stdout(StringIO()) as output,
                        self.assertRaises(SystemExit) as failure,
                    ):
                        check(inventory, contract)
                    self.assertEqual("1 unsupported path/type combinations", failure.exception.code)
                    self.assertIn("UNSUPPORTED " + content, output.getvalue().splitlines())

    def test_archive_cursors_never_scan_the_global_sequence_index(self):
        path = "crates/factoryd/src/store/desktop.rs"
        for name in ("conversation_read", "archive_window"):
            body = function(path, name)
            self.assertIn("latest_archive_sequence(", body)
            self.assertNotIn("SELECT COALESCE(MAX(sequence),0) FROM archive_messages", body)
        helper = function(path, "latest_archive_sequence")
        self.assertIn("ROOT_ARCHIVE_LATEST", helper)
        self.assertIn("CHILD_ARCHIVE_LATEST", helper)

    def test_complete_intent_reuses_one_current_message_query_across_all_runs(self):
        context = function("crates/factoryd/src/store/desktop_reads.rs", "intent_document")
        self.assertEqual(calls(context).count("read_transaction"), 1)
        self.dependencies(
            context,
            required=(
                "intent_context_read",
                "complete_intent_conversations",
                "task_payload_in",
                "intent_inputs_read",
                "history_in",
                "intent_settings_in",
            ),
            forbidden=("command_payload", "conversation_window", "archive_page", "transaction"),
        )
        read = function("crates/factoryd/src/store/desktop_reads.rs", "intent_context_read")
        self.dependencies(read, required=("for_ids",), forbidden=("read_transaction",))
        self.assertNotIn("command_storage::load", read)
        body = function("crates/factoryd/src/store/desktop.rs", "complete_intent_conversations")
        self.assertEqual(calls(body).count("headers"), 1)
        self.assertEqual(calls(body).count("load"), 1)
        self.dependencies(
            body, forbidden=("read_transaction", "archive_page", "conversation_window")
        )
        headers = function("crates/factoryd/src/store/conversation_order.rs", "headers")
        # The Rust header_query test exercises the complete and paged projections.
        self.dependencies(
            headers, required=("header_query",), forbidden=("archive_messages_by_sequences",)
        )
        self.ordered(body, "authors", "resolve", "load", "project")
        loader = function("crates/factoryd/src/store/archive_observations.rs", "load")
        self.assertEqual(loader.count("archive_messages_by_sequences("), 1)
        self.assertIn("conversation_order::headers", body)
        self.assertNotIn("FROM archive_messages WHERE sequence=ANY", body)
        self.assertIn("positions", body)
        self.assertNotIn("INSERT ", body)
        self.assertNotIn("UPDATE ", body)

    def test_wait_retries_keep_canonical_time_and_views_use_only_local_deadlines(self):
        relational = source("crates/factoryd/src/store/relational.rs")
        # Both unconditional scheduler saves and revision-fenced user edits derive
        # the timestamp atomically from a real status change, never from retries,
        # note/title changes or the latest updated_ms.
        for prefix, status, updated in (
            ("tickets.", "EXCLUDED.status", "EXCLUDED.updated_ms"),
            ("", r"\$\d+", r"\$\d+"),
        ):
            owner = re.escape(prefix)
            self.assertRegex(
                relational,
                rf"state_changed_ms\s*=\s*CASE\s+WHEN\s+{owner}status\s+"
                rf"IS\s+DISTINCT\s+FROM\s+{status}\s+THEN\s+{updated}\s+ELSE\s+"
                rf"{owner}state_changed_ms\s+END",
            )
        self.assertNotRegex(
            relational, r"state_changed_ms\s*=\s*(?:\$\d+|EXCLUDED\.state_changed_ms)"
        )
        tabs = function("crates/factoryd/src/store/desktop.rs", "tab_status")
        self.assertIn(
            "intent.state_changed_ms",
            function("crates/factoryd/src/store/desktop.rs", "tab_status_sql"),
        )
        self.assertIn("intent_state_changed_unix_ms: since.unwrap_or_default()", tabs)
        local = source(
            "android/shared/src/commonMain/kotlin/dev/yoloforge/mobile/IntentWaitColor.kt"
        )
        self.assertIn("delay(remaining)", local)
        for forbidden in ("Api(", ".get(", "request(", "refresh(", "updated_unix_ms"):
            self.assertNotIn(forbidden, local)
        desktop = function("crates/factory-gui/src/views.rs", "intent_wait_color")
        for forbidden in ("backend", "request(", "updated_unix_ms"):
            self.assertNotIn(forbidden, desktop)
        desktop_icons = function("crates/factory-gui/src/design.rs", "paint_status_contents")
        self.assertIn("glyph == egui_phosphor::regular::GEAR_SIX", desktop_icons)

    def test_intent_integrator_reuses_scoped_project_model_and_task_renderer(self):
        body = function("crates/factoryd/src/store/desktop_reads.rs", "integration_detail")
        self.assertIn("project_merger::integration_views", body)
        self.dependencies(body, forbidden=("open_project_merger", "integration_progress"))
        context = function("crates/factoryd/src/store/desktop_reads.rs", "intent_context_read")
        self.assertIn("commands", context)
        self.dependencies(context, required=("for_ids",), forbidden=("integration_detail",))
        model = function("crates/factoryd/src/store/project_merger.rs", "timeline_tasks")
        self.assertIn("i.sequence=ANY($2::text[]::bigint[])", model)
        pages = function("crates/factoryd/src/store/git_journal.rs", "pages")
        self.assertIn("CROSS JOIN LATERAL ({sql}) page ORDER BY batch.id,page.sequence DESC", pages)
        self.assertIn("integration_sequence=batch.id::bigint", pages)
        self.assertIn("bytes<=160000 ORDER BY sequence DESC LIMIT 8", pages)
        self.assertIn("WHERE i.project_id=$1 AND {scope}", model)
        self.assertIn("own.integration=i.sequence AND s.project_id=i.project_id", model)
        self.assertIn("FROM integration_merger_commands own", model)
        desktop = function("crates/factory-gui/src/views.rs", "session_tab")
        self.assertIn("project_merger_view::prepare_intent(", desktop)
        self.assertNotIn("refresh_intent_log(", desktop)
        desktop = function("crates/factory-gui/src/views.rs", "session_content")
        self.assertIn("if merger_tab || integrator.is_some()", desktop)
        self.assertNotIn("TimelineStep::IntentLog", desktop)
        android = source(
            "android/app/src/main/kotlin/dev/yoloforge/mobile/ActivityConversationTranscript.kt"
        )
        self.assertIn("intentMerger!!.renderIntent(", android)
        history = source(
            "android/app/src/main/kotlin/dev/yoloforge/mobile/ActivityConversationHistory.kt"
        )
        self.assertNotIn('readIntentLog(client, ticketId, "integrator"', history)
        self.assertNotIn("ProjectAutomation.intentTimeline(integration", android)

    def test_release_gets_do_not_expire(self):
        for name in ("overview", "detail"):
            self.assertNotIn("expire_releases", function("crates/factoryd/src/releases.rs", name))
        worker = source("crates/factoryd/src/background.rs")
        self.dependencies(worker, required=("expire_project_releases",))
        self.assertIn("Stage::Releases", worker)
        self.assertIn('"orchestration"', source("crates/factoryd/src/main.rs"))

    def test_idle_event_stream_renews_only_transport_presence_without_sql_polling(self):
        body = function("crates/factoryd/src/live.rs", "stream_response")
        idle = block(body, r"if\s+\w+\.pending\.is_empty\(\)")
        self.ordered(body, "enable", "desktop_stream_events", "shared")
        self.assertIn("tokio::select!", idle)
        self.dependencies(
            idle,
            required=("take", "sync_desktop_connected"),
            forbidden=(
                "active",
                "event_headers",
                "events",
                "desktop_stream_events",
                "spawn_blocking",
                "timeout",
                "query",
                "prepare",
            ),
        )
        notifications = source("crates/factoryd/src/database/background_notifications.rs")
        self.assertIn("LISTEN factory_events", notifications)
        self.assertIn("connection.poll_message(cx)", notifications)
        self.assertIn("AsyncMessage::Notification", notifications)
        self.assertIn(
            'channel == "factory_events"',
            function("crates/factoryd/src/database/background_notifications.rs", "dispatch"),
        )
        self.assertNotIn("timeout_iter(", notifications)
        migration = source("crates/factoryd/postgres/176_event_notifications.sql")
        self.assertIn("AFTER INSERT ON events", migration)
        self.assertIn("pg_notify('factory_events',TG_TABLE_SCHEMA)", migration)
        self.assertNotIn(
            "NEW.kind", migration, "Standalone and projection events must also wake subscribers"
        )

    def test_navigation_does_not_load_native_layouts_per_chat(self):
        body = function("crates/factoryd/src/store/directs.rs", "completed_decisions")
        self.assertEqual(body.count(".prepare("), 1)
        for forbidden in ("archive_messages_by_sequences", "load_layout", "pending_turn_decision"):
            self.assertNotIn(forbidden, body)
        self.assertIn("FROM direct_decision_cache", body)
        self.assertNotIn("DECISION_FACTS_SQL", body)
        worker = source("crates/factoryd/src/store/direct_decisions.rs")
        self.dependencies(worker, required=("evaluate_decisions",))
        self.dependencies(body, forbidden=("evaluate_decisions",))
        self.assertIn("WHERE w.command_id=batch.id AND w.revision=batch.rev::bigint", worker)
        self.assertIn("FROM accepted WHERE command_id=ANY($3::text[])", worker)

    def test_overview_and_comparison_use_observations(self):
        body = function("crates/factoryd/src/store/desktop_reads.rs", "desktop_view")
        self.assertNotIn("validation_script(", body)
        self.assertIn("observed_script(", body)
        self.assertIn("delivery_metadata(", body)
        body = function("crates/factoryd/src/store/project_sync.rs", "sync_comparison")
        self.assertNotIn("commit_distance(", body)
        self.assertIn("observed_distance(", body)

    def test_byte_retry_does_not_repeat_database_work(self):
        body = function("crates/factoryd/src/lib.rs", "indexed_desktop_response")
        self.assertEqual(body.count(".desktop_view("), 1)
        self.assertLess(body.index(".desktop_view("), body.index("loop {"))
        self.assertNotIn("registry.blocking_read()", body)

    def test_desktop_view_workers_follow_reader_pool_capacity(self):
        router = function("crates/factoryd/src/http_router.rs", "router_with_shutdown")
        self.assertIn("snapshot_work::Gate::new(store.0.reader_capacity())", router)
        body = function("crates/factoryd/src/lib.rs", "indexed_desktop_response")
        for failure, status in (
            ("Busy", "SERVICE_UNAVAILABLE"),
            ("Worker", "INTERNAL_SERVER_ERROR"),
        ):
            self.assertRegex(body, rf"Error::{failure}\s*\)\s*=>[^=]*?StatusCode::{status}\b")
        self.assertIn("shrink_intent_page(", body)

    def test_overview_has_no_continuations_or_byte_shrinking_in_either_client(self):
        desktop = function("crates/factory-gui/src/backend.rs", "read_desktop_view")
        self.assertEqual(desktop.count("read(query.clone())"), 1)
        for forbidden in ("while", "merge_metadata", "before_key", "PAGE_CONTEXT_CAPABILITY"):
            self.assertNotIn(forbidden, desktop)
        api = source("android/app/src/main/kotlin/dev/yoloforge/mobile/Api.kt")
        self.assertIn('this.request("POST", VIEW_PATH, request)', api)
        self.assertFalse(
            (ROOT / "android/app/src/main/kotlin/dev/yoloforge/mobile/ApiViewPages.kt").exists()
        )
        protocol = source("crates/factory-protocol/src/desktop_reads.rs")
        self.assertNotIn("overview_page_only", protocol)
        self.assertNotIn("PAGE_CONTEXT_CAPABILITY", protocol)
        server = function("crates/factoryd/src/lib.rs", "indexed_desktop_response")
        self.assertRegex(
            server, r'!matches!\s*\(\s*\w+\.view\.as_str\(\)\s*,\s*""\s*\|\s*"tasks"\s*,?\s*\)'
        )
        selection = function("crates/factoryd/src/store/desktop_reads.rs", "intent_selection_sql")
        complete = block(selection, r"if\s+overview\b")
        self.assertIn("return", complete)
        self.assertNotIn("LIMIT", complete)
        self.assertNotIn("before_time", complete)

    def test_overview_membership_is_independent_of_optional_counts(self):
        body = function("crates/factoryd/src/store/desktop_reads.rs", "intent_list_selected")
        self.ordered(body, "intent_list_membership", "intent_rows")
        self.assertEqual(calls(body).count("intent_list_membership"), 1)
        self.assertNotIn("visible_overview_column().is_none()", body)
        view = function("crates/factoryd/src/store/desktop_reads.rs", "desktop_view")
        self.assertIn('"overview"', view)
        self.dependencies(view, required=("intent_list_selected",))
        membership = function(
            "crates/factoryd/src/store/desktop_reads.rs", "intent_list_membership"
        )
        self.assertIn("if overview", membership)
        self.assertNotIn("overview_counts", membership)

    def test_provider_inventory_is_not_in_status_request(self):
        body = function("crates/factoryd/src/model_gateway/usage.rs", "provider_usage")
        self.assertNotIn("self.entries()", body)
        self.assertNotIn("tokio::spawn", body)
        self.assertNotIn("load_provider_usage(", body)
        self.assertNotIn("refresh_usage", body)
        self.assertIn("usage_rows(", body)
        refresh = function("crates/factoryd/src/model_gateway/usage.rs", "start_usage_refresh")
        self.assertIn("runtime.spawn", refresh)
        self.assertIn("refresh_usage_inventory", refresh)
        self.assertIn("refresh_usage_sample", refresh)
        self.assertIn(
            "gateway.start_usage_refresh(",
            function("crates/factoryd/src/http_router.rs", "router_with_model_gateway"),
        )
        body = function("crates/factoryd/src/model_gateway/authentication.rs", "status")
        self.assertIn("observed_access_status", body)
        self.assertNotIn("gateway.access_status(", body)
        observation = function("crates/factoryd/src/model_gateway.rs", "observed_access_status")
        for request_work in (".binding(", "tokio::spawn", ".access_status(", "factory_models("):
            self.assertNotIn(request_work, observation)
        self.assertIn("refresh_access_statuses", refresh)

    def test_native_conversation_order_is_captured_without_repair_work(self):
        order = source("crates/factoryd/src/store/conversation_order.rs")
        self.assertIn("FROM unnest($1::text[]) source(command_id)", order)
        self.assertIn("ORDER BY changed_sequence DESC LIMIT 1", order)
        self.assertIn("anchor.sequence=$3", order)
        self.assertIn("(position,message_id)<", order)
        self.assertIn("convert_to('idle','UTF8')", order)
        headers = function("crates/factoryd/src/store/conversation_order.rs", "headers")
        for forbidden in ("OpenCodeClient", ".await", "time_created", "captured_ms"):
            self.assertNotIn(forbidden, headers)
        migration = source("crates/factoryd/postgres/current/conversation_order.sql")
        self.assertIn("PRIMARY KEY(root_id,child_id,message_id)", migration)
        self.assertNotIn("archive_order_repairs", migration)
        for path in (
            "crates/factoryd/src/store/conversation_order.rs",
            "crates/factoryd/src/store/desktop.rs",
        ):
            self.assertNotIn("archive_order_repairs", source(path))
        self.assertNotIn("conversation_order::step", source("crates/factory-runner/src/main.rs"))
        client = source("crates/factory-protocol/src/client.rs")
        for path in (ROOT / "crates/factory-protocol/src/client").glob("requests_*.rs"):
            client += path.read_text()
        self.assertNotIn("pending_archive_order", client)
        self.assertNotIn("fn pending_order", source("crates/factoryd/src/archive_routes.rs"))
        self.assertNotIn(
            '"/v1/runners/{runner}/archive-order"', source("crates/factoryd/src/http_router.rs")
        )
        adapter = function("crates/factory-opencode/src/lib.rs", "archive_page_in_order")
        self.assertIn('("factory_archive", "1")', adapter)
        self.dependencies(adapter, required=("attach_positions",), forbidden=("message_positions",))
        self.assertNotIn(
            "message_positions(", source("crates/factory-opencode/src/conversation_order.rs")
        )

    def test_integration_preview_index_matches_job_scoped_query(self):
        migration = source("crates/factoryd/postgres/current/integration_lookup.sql")
        self.assertIn(
            "ON project_merger_git_operations(project_id,integration_sequence,sequence DESC);",
            migration,
        )
        self.assertIn(
            "/current/integration_lookup.sql",
            source("crates/factoryd/src/store/bootstrap/bridge.rs"),
        )
        reads = source("crates/factoryd/src/store/desktop_reads.rs")
        self.assertIn(
            "WHERE project_id=i.project_id AND integration_sequence=i.sequence AND integration_step IS NULL",
            reads,
        )

    def test_integration_tile_reads_only_bounded_stored_activity_of_its_own_job(self):
        body = function(
            "crates/factoryd/src/store/desktop_reads.rs", "overview_integration_activity"
        )
        for expected in (
            "i.project_id=t.project_id",
            "i.command_id=COALESCE(owner.merge_source,parent.merge_source,owner.approved_publication_source,c.id)",
            "project_id=i.project_id AND integration_sequence=i.sequence",
            "integration_step IS NULL",
            "ORDER BY sequence DESC LIMIT 3",
            "FROM 1 FOR 321",
        ):
            self.assertIn(expected, body)
        for forbidden in ("git::", "sync_repo(", "integration_progress(", "opencode"):
            self.assertNotIn(forbidden, body)
        migration = source("crates/factoryd/postgres/current/integration_lookup.sql")
        self.assertIn(
            "project_merger_git_operations(project_id,integration_sequence,sequence DESC);",
            migration,
        )
        self.assertIn("ON project_validation_runs(integration,sequence DESC)", migration)

    def test_release_history_is_bounded_and_does_not_transfer_logs(self):
        body = function("crates/factoryd/src/store/releases.rs", "release_overview_page")
        self.assertIn("release_metadata", body)
        self.assertIn("LIMIT 33", body)
        self.assertNotIn("reported_tag", body)
        self.assertIn("runs_metadata", body)

    def test_observed_tokens_are_projected_in_background_not_on_view_requests(self):
        body = function("crates/factoryd/src/store/usage_totals.rs", "list_token_totals")
        for forbidden in ["self.0", "prepare(", "query_", "refresh_token_totals", "aggregate("]:
            self.assertNotIn(forbidden, body)
        self.assertIn("cache.totals.by_intent", body)
        self.assertIn("cache.totals.by_session", body)
        reads = source("crates/factoryd/src/store/desktop_reads.rs")
        self.assertEqual(calls(reads).count("list_token_totals"), 2)
        for forbidden in ["observed_token_totals(", "execution_totals(", "refresh_token_totals("]:
            self.assertNotIn(forbidden, reads)
        worker = source("crates/factoryd/src/main.rs")
        self.assertRegex(worker, r'background::run\([^;]*?"tokens"')
        consumer = source("crates/factoryd/src/background.rs")
        self.assertRegex(consumer, r'"tokens"\s*=>[^=]*?\brefresh_token_totals\b')
        self.assertIn("tokio::task::spawn_blocking", consumer)
        projection = function("crates/factoryd/src/store/usage_totals.rs", "refresh_token_totals")
        self.assertIn("SELECT DISTINCT ON (m.command_id,m.message_id)", projection)
        self.assertNotIn("prompt_utf8", projection)

    def test_list_inputs_are_bounded_before_transfer(self):
        body = function("crates/factoryd/src/store/session_prompt_queue.rs", "delivery_projection")
        self.assertIn("DISTINCT ON (q.command_id)", body)
        self.assertIn("CASE WHEN $2 THEN q.prompt_utf8 ELSE ''::bytea END", body)
        self.assertIn("sequence=ANY($1::text[]::bigint[])", body)
        self.assertNotIn("WHERE sequence=$1", body)
        text = source("crates/factoryd/src/store/desktop_reads.rs")
        columns = constant(text, "QUESTION_META_COLS")
        self.assertIn("left(q.orchestration_note,161)", columns)
        self.assertIn("321) AS first_question", columns)


if __name__ == "__main__":
    unittest.main()
