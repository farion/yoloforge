#!/usr/bin/env python3
"""Database/service-free architecture contracts for Factory UI read paths."""
from pathlib import Path
import json
import re
import subprocess
import sys
import tempfile
import unittest
from read_boundary_support import source, function
from read_boundary_model_tests import ModelSelectionBoundaries
from read_boundary_background_tests import BackgroundBoundaries

ROOT = Path(__file__).resolve().parents[1]


class ReadBoundaries(unittest.TestCase):
    def test_retired_store_and_notification_client_entry_points_are_removed(self):
        retired = {
            "crates/factoryd/src/store/factory_merger.rs": (
                "factory_merger_pending_prompt", "factory_merger_assign_prompt",
                "factory_merger_queued_attempt",
            ),
            "crates/factoryd/src/store/desktop.rs": (
                "mark_notifications", "mark_all_notifications",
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
        connection = source("android/app/src/main/kotlin/dev/yoloforge/mobile/ActivityConnection.kt")
        connection = connection.split("internal fun MainActivity.showReleaseFailures", 1)[0]
        self.assertNotIn("releasesPath(", connection)
        self.assertNotIn("overviewPath", connection)
        navigation = source("android/app/src/main/kotlin/dev/yoloforge/mobile/ActivityReleases.kt")
        self.assertIn("fun MainActivity.releases()", navigation)
        self.assertIn("releasesPath(projectId!!)", navigation)

    def test_rust_test_cases_and_modules_live_outside_src(self):
        test_attribute = re.compile(
            r"^\s*#\[\s*(?:\w+\s*::\s*)?test\s*(?:\(|\])", re.M)
        inline_test_module = re.compile(
            r"^\s*(?:pub(?:\([^)]*\))?\s+)?mod\s+\w*tests\w*\s*\{"
            r"|#\[\s*cfg\s*\(\s*test\s*\)\s*\]\s*"
            r"(?:#\[[^\n]*\]\s*)*(?:pub(?:\([^)]*\))?\s+)?mod\s+\w+\s*\{", re.M)
        for base in ("crates", "spikes"):
            for crate in (ROOT / base).iterdir():
                if not (crate / "Cargo.toml").is_file():
                    continue
                for path in (crate / "src").rglob("*.rs"):
                    with self.subTest(path=path.relative_to(ROOT)):
                        self.assertNotRegex(path.read_text(), test_attribute)
                        self.assertNotRegex(path.read_text(), inline_test_module)
                        self.assertFalse(
                            "tests" in path.relative_to(crate / "src").parts
                            or path.stem == "tests" or path.stem.endswith("_tests"),
                            "Rust test files belong in the crate's tests/ directory")

    def test_no_automatic_historical_format_rewrite_job(self):
        for path in ("crates/factoryd/src/main.rs",
                     "crates/factoryd/src/store/structured_storage.rs",
                     "crates/factoryd/src/store/event_replay.rs"):
            text = source(path)
            self.assertNotIn("advance_history_attachment_normalization", text)
            self.assertNotIn("fn normalize_attachment_step(", text)
        self.assertIn("COALESCE(h.data_value,attachment.content)",
                      source("crates/factoryd/src/store/event_replay.rs"))

    def test_runner_historical_imports_are_not_awaited_by_critical_maintenance(self):
        owner = function("crates/factory-runner/src/main.rs", "maintain")
        self.assertIn("tokio::select!", owner)
        self.assertIn("maintenance_queues::run(", owner)
        self.assertIn("maintain_local(", owner)
        maintenance = function("crates/factory-runner/src/main.rs", "maintain_local")
        self.assertIn("background_imports::start(", maintenance)
        self.assertIn("journal.maintenance_lane()", maintenance)
        self.assertNotIn("statistics_source::step(", maintenance)
        self.assertNotIn("archive::backfill(", maintenance)
        self.assertIn("command_maintenance(", maintenance)
        self.assertIn("presence::sync(", maintenance)
        self.assertNotIn("sleep(Duration::from_secs(1))", maintenance)
        self.assertIn("journal.changed()", maintenance)
        self.assertIn("input_cleanup_deadline()", maintenance)
        critical = function("crates/factory-runner/src/main.rs", "command_maintenance")
        self.assertNotIn("input_purges::step(", critical)
        cleanup = function("crates/factory-runner/src/input_purges.rs", "compact")
        self.assertNotIn("VACUUM", cleanup)
        self.assertNotIn("write_guard", cleanup)
        self.assertIn("Duration::ZERO", cleanup)
        self.assertIn("wal_checkpoint(TRUNCATE)", cleanup)

    def test_token_projection_skips_global_work_for_status_only_updates(self):
        body = function("crates/factoryd/src/store/usage_totals.rs", "refresh_token_totals")
        skip = body.split("if !initial && dirty.is_empty() {", 1)[1].split("let assignments=if reload", 1)[0]
        self.assertIn("return Ok(())", skip)
        self.assertNotIn("samples.clone()", skip)
        self.assertLess(body.index("if !initial && dirty.is_empty()"),
                        body.index("tx.prepare(ASSIGNMENTS)"))
        self.assertIn("WHERE s.project_id=$1 ORDER BY w.revision LIMIT 64", body)
        self.assertNotIn("MAX(sequence) FROM events", body)

    def test_project_sync_uses_native_git_without_export_files_or_export_cache(self):
        path = "crates/factoryd/src/store/project_sync.rs"
        resolve = function(path, "git_transport_repository")
        self.assertLess(resolve.index("drop(db)"), resolve.index("self.sync_repo("))
        source = (ROOT / path).read_text()
        for removed in ("fn sync_download(", "fn download_bundle(", "fn build_download_bundle(", "mod sync_download_cache"):
            self.assertNotIn(removed, source)
        self.assertFalse((ROOT / "crates/factoryd/src/store/sync_download_cache.rs").exists())
        backend = function("crates/factoryd/src/git_http.rs", "backend")
        self.assertIn('.arg("http-backend")', backend)
        self.assertIn('ReaderStream::with_capacity', backend)
        self.assertNotIn('"bundle"', backend)
        self.assertNotIn('NamedTempFile', backend)
        for operation in ("local_bundle", "download"):
            body = function("crates/factoryd/src/project_sync_routes.rs", operation)
            self.assertIn("git_upgrade_required()", body)
            self.assertNotIn("spawn_blocking", body)

    def test_native_inventory_matches_open_message_metadata_without_opening_the_envelope(self):
        scratch = "/tmp/opencode" if Path("/tmp/opencode").is_dir() else None
        with tempfile.TemporaryDirectory(dir=scratch) as directory:
            inventory = Path(directory) / "inventory.txt"
            command = [sys.executable, str(ROOT / "scripts/check-native-archive-inventory.py"), str(inventory)]
            inventory.write_text("metadata|-|object|1\nmetadata.agent|-|text|1\n"
                                 "metadata.plugin|-|object|1\nmetadata.plugin.values|-|array|1\n"
                                 "metadata.plugin.values.[]|-|float|1\n")
            result = subprocess.run(command, capture_output=True, text=True)
            self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
            for invalid in ("metadata|-|text|1\n", "unknown_envelope|-|object|1\n",
                            "metadata.agent|-|unsupported-kind|1\n"):
                inventory.write_text(invalid)
                result = subprocess.run(command, capture_output=True, text=True)
                self.assertNotEqual(result.returncode, 0)
                self.assertIn("UNSUPPORTED", result.stdout)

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
        self.assertEqual(context.count("read_transaction()"), 1)
        for section in ("intent_context_read", "complete_intent_conversations", "task_payload_in",
                        "intent_inputs_read", "history_in", "intent_settings_in"):
            self.assertIn(f"{section}(&tx,", context)
        self.assertIn("complete_intent_conversations(&tx,&ids,document)", context)
        self.assertNotIn("self.command_payload(", context)
        read = function("crates/factoryd/src/store/desktop_reads.rs", "intent_context_read")
        self.assertIn("command_storage::for_ids(&tx,ids)", read)
        self.assertNotIn("conversation_window(", context)
        body = function("crates/factoryd/src/store/desktop.rs", "complete_intent_conversations")
        self.assertEqual(body.count("conversation_order::headers("), 1)
        self.assertEqual(body.count("cache.load(&tx,"), 1)
        headers = function("crates/factoryd/src/store/conversation_order.rs", "headers")
        self.assertIn('if complete {",a.command_id,a.fingerprint,a.message_id"}', headers)
        self.assertIn("physical.insert(sequence,", headers)
        self.assertLess(body.index("answer_provenance::authors"),body.index("documents.resolve(document,hash"))
        self.assertLess(body.index("documents.resolve(document,hash"),body.index("cache.load(&tx,"))
        self.assertLess(body.index("cache.load(&tx,"), body.index("answer_provenance::project"))
        loader = function("crates/factoryd/src/store/archive_observations.rs", "load")
        self.assertEqual(loader.count("archive_messages_by_sequences("), 1)
        self.assertIn("headers(&tx,&sources,None,None,None,latest,true)", body)
        self.assertNotIn("FROM archive_messages WHERE sequence=ANY", body)
        self.assertIn("window.positions.insert(sequence,position)", body)
        self.assertNotIn("INSERT ", body)
        self.assertNotIn("UPDATE ", body)

    def test_wait_retries_keep_canonical_time_and_views_use_only_local_deadlines(self):
        relational = source("crates/factoryd/src/store/relational.rs")
        # Both unconditional scheduler saves and revision-fenced user edits derive
        # the timestamp atomically from a real status change, never from retries,
        # note/title changes or the latest updated_ms.
        self.assertIn("state_changed_ms=CASE WHEN tickets.status IS DISTINCT FROM EXCLUDED.status\n"
                      "                THEN EXCLUDED.updated_ms ELSE tickets.state_changed_ms END", relational)
        self.assertIn("state_changed_ms=CASE WHEN status IS DISTINCT FROM $6\n"
                      "            THEN $19 ELSE state_changed_ms END", relational)
        self.assertIn("values.pop(); // state time is derived atomically, never client-supplied", relational)
        tabs = function("crates/factoryd/src/store/desktop.rs", "tab_status")
        self.assertIn("intent.state_changed_ms", tabs)
        self.assertIn("intent_state_changed_unix_ms: since.unwrap_or_default()", tabs)
        local = source("android/app/src/main/kotlin/dev/yoloforge/mobile/IntentWaitColor.kt")
        self.assertIn("delay(remaining)", local)
        for forbidden in ("Api(", ".get(", "request(", "refresh(", "updated_unix_ms"):
            self.assertNotIn(forbidden, local)
        desktop = function("crates/factory-gui/src/views.rs", "intent_wait_color")
        for forbidden in ("backend", "request(", "updated_unix_ms"):
            self.assertNotIn(forbidden, desktop)
        android_icons = source("android/app/src/main/kotlin/dev/yoloforge/mobile/InfoTooltipContent.kt")
        self.assertIn("icon == R.drawable.ic_gear_six && color == FactoryStyle.BLUE", android_icons)
        desktop_icons = function("crates/factory-gui/src/design.rs", "paint_status_contents")
        self.assertIn("glyph == egui_phosphor::regular::GEAR_SIX", desktop_icons)

    def test_intent_integrator_reuses_scoped_project_model_and_task_renderer(self):
        body = function("crates/factoryd/src/store/desktop_reads.rs", "integration_detail")
        self.assertIn("project_merger::integration_view(", body)
        context = function("crates/factoryd/src/store/desktop_reads.rs", "intent_context_read")
        self.assertIn("timeline.tasks.iter().flat_map(|task|&task.commands)", context)
        model = function("crates/factoryd/src/store/project_merger.rs", "view")
        self.assertIn('Some(id)=>("i.sequence=$2",id)', model)
        self.assertIn("WHERE i.project_id=$1 AND {scope}", model)
        self.assertIn("own.integration=i.sequence AND s.project_id=i.project_id", model)
        self.assertIn("FROM integration_merger_commands own", model)
        self.assertIn("integration_runs_metadata(db,project,id)", model)
        desktop = function("crates/factory-gui/src/views.rs", "session_tab")
        self.assertIn("project_merger_view::prepare_intent(", desktop)
        self.assertNotIn("refresh_intent_log(", desktop)
        desktop = function("crates/factory-gui/src/views.rs", "session_content")
        self.assertIn("if merger_tab || integrator.is_some()", desktop)
        self.assertNotIn("TimelineStep::IntentLog", desktop)
        android = source("android/app/src/main/kotlin/dev/yoloforge/mobile/ActivityConversationTranscript.kt")
        self.assertIn("intentMerger!!.renderIntent(", android)
        history = source("android/app/src/main/kotlin/dev/yoloforge/mobile/ActivityConversationHistory.kt")
        self.assertNotIn('readIntentLog(client, ticketId, "integrator"', history)
        self.assertNotIn("ProjectAutomation.intentTimeline(integration", android)

    def test_repaired_proposals_queue_validation_and_scheduler_recovers_missing_runs(self):
        merger = "crates/factoryd/src/store/factory_merger.rs"
        self.assertIn("self.finish_merger(id,output,result_oid,false)", function(merger, "factory_merger_finished"))
        finished = function(merger, "finish_merger")
        self.assertIn("project_checks::queue(&db,sequence,oid)?", finished)
        self.assertLess(finished.index("project_checks::queue("), finished.index("db.commit()?"))
        submit = function("crates/factoryd/src/store/project_integrations.rs", "submit_intent")
        self.assertIn("project_checks::queue(&db,sequence,&input.oid)?", submit)
        self.assertIn("project_checks::queue(&db,row.sequence,&input.oid)?", submit)
        scheduler = function("crates/factoryd/src/store/project_integrations.rs", "finish_proposals")
        self.assertIn("CANDIDATE_NEEDS_VALIDATION", scheduler)
        self.assertIn("OR ({needs_validation})", scheduler)
        self.assertNotIn("project_checks::queue(", function(
            "crates/factoryd/src/store/desktop_reads.rs", "intent_context"))

    def test_native_sync_has_no_replacement_polling(self):
        body = function("crates/factory-gui/src/backend.rs", "configure_local_copies")
        for timer in ("sleep(", "interval(", ".tick()"):
            self.assertNotIn(timer, body)
        self.assertIn("workers.spawn(copy_worker(", body)
        copy = function("crates/factory-gui/src/backend/local_copies.rs", "copy_worker")
        self.assertIn("FileChanges::new(", copy)
        wait = function("crates/factory-gui/src/backend/local_copies.rs", "wait_for_copy")
        self.assertIn("sync.wait_for_copy(", copy)
        self.assertIn("changed.notified()", wait)
        self.assertIn("self.immediate.lock()", wait)
        self.assertNotIn("interval(", wait)
        report = function("crates/factoryd/src/store/sync_targets.rs", "report_local_target")
        self.assertIn('publish_revision(&db,project,"project.checkout")', report)
        self.assertNotIn('"project.sync"', report)
        self.assertNotIn("interval(", copy)
        self.assertIn("retry.next_delay()", copy)
        self.assertNotIn("sync_event(", body)
        backend = source("crates/factory-gui/src/backend.rs")
        connection = function("crates/factory-gui/src/backend.rs", "connect")
        self.assertIn("self.start_reads(client)", connection)
        reads = function("crates/factory-gui/src/backend.rs", "start_reads")
        self.assertIn("common.observe(snapshot, &client)", reads)
        self.assertLess(reads.index("connected.wait_for("), reads.index("read_desktop_view("))
        self.assertLess(copy.index("online.wait_for("), copy.index("sync_local_copy("))
        common = function("crates/factory-gui/src/backend.rs", "observe")
        self.assertIn("let sync = self.sync.clone()", common)
        self.assertIn("wake_local_sync(&sync, &event)", common)
        self.assertIn("sync.notify_one()", common)
        self.assertEqual(backend.count("client.desktop_event_stream("), 1)
        self.assertIn('event.kind == "project.sync"', backend)
        feed = function("crates/factoryd/src/live.rs", "stream_response")
        self.assertIn('headers.get("x-factory-client-id")', feed)
        self.assertIn("feed.app.store.sync_desktop_connected(desktop)", feed)
        runner = source("crates/factory-runner/src/project_sync_workers.rs")
        self.assertIn("FileChanges::new(", runner)
        self.assertIn("wait_sync_event(", runner)
        for timer in ("interval(", ".tick()"):
            self.assertNotIn(timer, runner)
        project = function("crates/factory-runner/src/project_sync_workers.rs", "project_worker")
        self.assertNotIn("sync_projects(", project)
        self.assertNotIn("step_external(", project)
        self.assertNotIn("tokio::time::sleep", source("crates/factory-runner/src/connected_sync.rs"))
        watcher = source("crates/factory-platform/src/file_changes.rs")
        self.assertIn("recommended_watcher(", watcher)
        self.assertNotIn("PollWatcher", watcher)

    def test_client_sync_events_are_commit_scoped_not_checkout_receipt_feedback(self):
        path = "crates/factoryd/src/database/transaction.rs"
        commit = function(path, "commit_inner")
        self.assertIn("after_commit(tx.commit(),", commit)
        boundary = function(path, "after_commit")
        self.assertLess(boundary.index("commit.await?"), boundary.index("publish()"))
        self.assertIn("wakeups.sync.signal()", function(path, "publish"))
        self.assertNotIn("wake_sync_on_commit",function("crates/factoryd/src/store/sync_targets.rs", "report_local_target"))
        self.assertIn("cursor != after",function("crates/factory-protocol/src/client.rs", "changed_sync_cursor"))
        self.assertIn("invalidate_runner_sync",function("crates/factoryd/src/lib.rs", "register"))
        self.assertNotIn("saturating_sub(30_000)",function("crates/factoryd/src/store/project_sync.rs", "load_receipts"))

    def test_project_sync_worker_is_exclusively_event_driven(self):
        main = source("crates/factoryd/src/main.rs")
        worker = main.split("let observation_worker = {", 1)[1].split("let decision_worker", 1)[0]
        self.assertIn("factoryd::sync_background::run(store, stopping)", worker)
        worker = source("crates/factoryd/src/sync_background.rs")
        self.assertIn("initialize_sync_work()", worker)
        self.assertIn("store.next_sync_work().await", worker)
        self.assertIn("wakeup.notified()", worker)
        self.assertIn("retry.next_delay()", worker)
        self.assertIn("completed[index]", worker)
        for periodic in ("interval(", ".tick()"):
            self.assertNotIn(periodic, worker)
        for operation in ("Store::refresh_project_sync_step", "Store::refresh_read_observations",
                          "Store::prepare_project_merger_step"):
            self.assertIn(operation, worker)
        for path, name in [
            ("crates/factoryd/src/store/project_sync.rs", "refresh_project_sync_step"),
            ("crates/factoryd/src/store/read_observations.rs", "refresh_read_observations"),
            ("crates/factoryd/src/store/project_merger.rs", "prepare_project_merger_step"),
        ]:
            body = function(path, name)
            self.assertIn("ProjectId", body)
            self.assertNotIn("after", body)
        observations = function("crates/factoryd/src/store/read_observations.rs", "refresh_read_observations")
        self.assertNotIn("work == 8", observations)
        due = function("crates/factoryd/src/store/read_observations.rs", "due")
        self.assertNotIn(".elapsed(", due)
        evaluate = function("crates/factoryd/src/store/project_sync.rs", "evaluate")
        self.assertNotIn("5_000", evaluate)

    def test_sync_events_publish_after_commit_not_after_rollback(self):
        path = "crates/factoryd/src/database/transaction.rs"
        text = source(path)
        boundary = function(path, "after_commit")
        self.assertLess(boundary.index("commit.await?"), boundary.index("publish()"))
        commit = function(path, "commit_inner")
        self.assertIn("if publish { self.publish(); }", commit)
        self.assertIn("publish_sync_work()", function(path, "publish"))
        rollback = text.split("impl Drop for Transaction", 1)[1].split("async fn after_commit", 1)[0]
        self.assertIn("if !self.finished", rollback)
        self.assertIn("std::mem::take(&mut self.sync_before)", rollback)
        self.assertNotIn("publish_sync_work()", rollback)
        atomic = function(path, "atomic_journal_write")
        self.assertIn("wait(tx.transaction())", atomic)
        self.assertIn("tx.commit_inner(!nested)?", atomic)
        event = function("crates/factoryd/src/store/structured_storage.rs", "insert_event_in")
        self.assertLess(event.index("save_event("), event.index("sync_project_on_commit("))

    def test_both_sync_views_do_not_invent_background_work(self):
        for path in ["crates/factory-gui/src/project_sync_view.rs",
                     "android/app/src/main/kotlin/dev/yoloforge/mobile/ProjectSync.kt"]:
            text = source(path)
            self.assertNotIn("Hintergrundverarbeitung", text)
            self.assertNotIn("automatische Wiederholung folgt", text)
            self.assertIn("Berechne Git-Abstand", text)
            self.assertIn("Kein Git-Abstand vorhanden", text)

    def test_runner_poll_only_reads(self):
        body = function("crates/factoryd/src/store/project_sync.rs", "sync_projects")
        self.assertIn("self.0.read()", body)
        for forbidden in ("self.0.get()", ".transaction(", "sync_repo(", "git(", "save(", "append_event(", "mark_managed("):
            self.assertNotIn(forbidden, body)

    def test_integrator_poll_only_reads(self):
        merger = "crates/factoryd/src/store/project_merger.rs"
        body = function(merger, "open_project_merger")
        self.assertIn("read_transaction()", body)
        for forbidden in ("self.0.get()", ".transaction(", "prepared(", "schedule_prepare(", "wake_scheduler(", ".execute"):
            self.assertNotIn(forbidden, body)
        maintenance = function(merger, "prepare_project_merger_step")
        self.assertIn("factory_merger::schedule_prepare(", maintenance)
        self.assertIn("prepared(", function(merger, "enqueue"))
        self.assertIn("Store::prepare_project_merger_step", source("crates/factoryd/src/sync_background.rs"))

    def test_release_gets_do_not_expire(self):
        for name in ("overview", "detail"):
            self.assertNotIn("expire_releases", function("crates/factoryd/src/releases.rs", name))
        worker = source("crates/factoryd/src/background.rs")
        self.assertIn("Stage::Releases=>self.expire_project_releases(item.project)", worker)
        self.assertIn('background::run(store.clone(),"orchestration"', source("crates/factoryd/src/main.rs"))

    def test_idle_event_stream_renews_only_transport_presence_without_sql_polling(self):
        body = function("crates/factoryd/src/live.rs", "stream_response")
        idle = body.split("if feed.pending.is_empty()", 1)[1].split("let store =", 1)[0]
        self.assertLess(body.index("changed.as_mut().enable()"), body.index("store.desktop_stream_events("))
        self.assertIn("feed.caught_up=(page.events.len()<limit as usize).then_some(changed)", body)
        self.assertIn("feed.caught_up.take()", idle)
        self.assertIn("_=&mut changed=>break", idle)
        self.assertIn("sync_desktop_connected(desktop)", idle)
        for forbidden in ("principal.active(", "event_headers(", "store.events(", "spawn_blocking", "timeout("):
            self.assertNotIn(forbidden, idle)
        notifications = source("crates/factoryd/src/database/background_notifications.rs")
        self.assertIn("LISTEN factory_events", notifications)
        self.assertIn("connection.poll_message(cx)", notifications)
        self.assertIn("AsyncMessage::Notification", notifications)
        self.assertIn('channel == "factory_events"', function(
            "crates/factoryd/src/database/background_notifications.rs", "dispatch"))
        self.assertNotIn("timeout_iter(", notifications)
        migration = source("crates/factoryd/postgres/176_event_notifications.sql")
        self.assertIn("AFTER INSERT ON events", migration)
        self.assertIn("pg_notify('factory_events',TG_TABLE_SCHEMA)", migration)
        self.assertNotIn("NEW.kind", migration, "Standalone and projection events must also wake subscribers")

    def test_navigation_does_not_load_native_layouts_per_chat(self):
        body = function("crates/factoryd/src/store/directs.rs", "completed_decisions")
        self.assertEqual(body.count(".prepare("), 1)
        for forbidden in ("archive_messages_by_sequences", "load_layout", "pending_turn_decision"):
            self.assertNotIn(forbidden, body)
        self.assertIn("FROM direct_decision_cache", body)
        self.assertNotIn("DECISION_FACTS_SQL", body)
        worker = source("crates/factoryd/src/store/direct_decisions.rs")
        self.assertIn("evaluate_decisions(&tx,&current)", worker)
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
        self.assertIn("Error::Busy) => error(StatusCode::SERVICE_UNAVAILABLE", body)
        self.assertIn("Error::Worker) => error(StatusCode::INTERNAL_SERVER_ERROR", body)
        self.assertIn("shrink_intent_page(", body)

    def test_statement_executes_bound_handle(self):
        body = source("crates/factoryd/src/database.rs").split("impl Statement<'_, '_>", 1)[1]
        self.assertIn("client.query(&self.handle, &refs)", body)
        self.assertIn("client.query_raw(&self.handle, refs)", body)
        self.assertNotIn(".rows(&self.sql", body)
        self.assertNotIn("sql: String", body.split("pub struct Rows", 1)[0])

    def test_overview_has_no_continuations_or_byte_shrinking_in_either_client(self):
        desktop = function("crates/factory-gui/src/backend.rs", "read_desktop_view")
        self.assertEqual(desktop.count("read(query.clone())"), 1)
        for forbidden in ("while", "merge_metadata", "before_key", "PAGE_CONTEXT_CAPABILITY"):
            self.assertNotIn(forbidden, desktop)
        api = source("android/app/src/main/kotlin/dev/yoloforge/mobile/Api.kt")
        self.assertIn('this.request("POST", VIEW_PATH, request)', api)
        self.assertFalse((ROOT / "android/app/src/main/kotlin/dev/yoloforge/mobile/ApiViewPages.kt").exists())
        protocol = source("crates/factory-protocol/src/desktop_reads.rs")
        self.assertNotIn("overview_page_only", protocol)
        self.assertNotIn("PAGE_CONTEXT_CAPABILITY", protocol)
        server = function("crates/factoryd/src/lib.rs", "indexed_desktop_response")
        self.assertIn('!matches!(query.view.as_str(),""|"tasks")', server)
        selection = function("crates/factoryd/src/store/desktop_reads.rs", "intent_selection_sql")
        complete = selection.split("if overview {", 1)[1].split("use crate::database::ToValue;", 1)[0]
        self.assertIn("return sql;", complete)
        self.assertNotIn("LIMIT", complete)
        self.assertNotIn("before_time", complete)

    def test_overview_membership_is_independent_of_optional_counts(self):
        body = function("crates/factoryd/src/store/desktop_reads.rs", "intent_list_selected")
        self.assertIn("intent_list_membership(project,&query,overview)", body)
        self.assertLess(body.index("intent_list_membership("), body.index("if let Some(counts)"))
        self.assertNotIn("visible_overview_column().is_none()", body)
        view = function("crates/factoryd/src/store/desktop_reads.rs", "desktop_view")
        self.assertIn('query.view=="overview",overview_counts.as_mut()', view)
        membership = function("crates/factoryd/src/store/desktop_reads.rs", "intent_list_membership")
        self.assertIn("if overview", membership)
        self.assertNotIn("overview_counts", membership)

    def test_warm_statement_handles_are_connection_local_and_queries_use_them(self):
        text = source("crates/factoryd/src/database.rs")
        self.assertIn("Client(deadpool_postgres::Object)", text)
        self.assertIn("Transaction(deadpool_postgres::Transaction<'a>)", text)
        prepare = function("crates/factoryd/src/database.rs", "prepare")
        self.assertIn("client.prepare_cached(sql)", prepare)
        self.assertIn("tx.prepare_cached(sql)", prepare)
        self.assertNotIn("client.prepare(", prepare)
        self.assertIn("self.prepare(sql)?.query_row(params, map)",
                      function("crates/factoryd/src/database.rs", "query_row"))
        self.assertIn("self.cache()?.clear()",
                       function("crates/factoryd/src/database.rs", "execute_batch"))
        self.assertFalse((ROOT / "crates/factoryd/src/database/statement_cache.rs").exists())

    def test_native_database_access_has_no_sql_worker_or_message_channel(self):
        for path in ["database.rs", "database/driver.rs", "database/rows.rs",
                     "database/background_notifications.rs", "database/transaction.rs"]:
            text = source("crates/factoryd/src/" + path)
            for forbidden in ("mpsc::", "type Job =", "sender.send(", "receive.recv(", "row_channel("):
                self.assertNotIn(forbidden, text)
        pool = source("crates/factoryd/src/database/pool.rs")
        self.assertNotIn("ROLLBACK;", pool)
        self.assertNotIn("pg_advisory_unlock_all()", pool)
        self.assertIn("Object::take(client)", source("crates/factoryd/src/database.rs"))
        self.assertNotIn("r2d2", pool)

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
        self.assertIn("gateway.start_usage_refresh(",
                      function("crates/factoryd/src/lib.rs", "router_with_model_gateway"))
        body = function("crates/factoryd/src/model_gateway/authentication.rs", "status")
        self.assertIn("observed_access_status", body)
        self.assertNotIn("gateway.access_status(", body)
        observation = function("crates/factoryd/src/model_gateway.rs", "observed_access_status")
        for request_work in (".binding(", "tokio::spawn", ".access_status(", "factory_models("):
            self.assertNotIn(request_work, observation)
        self.assertIn("refresh_access_statuses", refresh)

    def test_integrator_history_is_bounded_and_ownership_is_relational(self):
        body = function("crates/factoryd/src/store/project_merger.rs", "view")
        self.assertIn("LIMIT 33", body)
        self.assertIn("i.sequence>$2", body)
        self.assertIn("integration_merger_commands", body)
        self.assertIn("progress_for_integrations", body)
        self.assertNotIn("prompt_utf8", body)
        self.assertNotIn("integration_progress(db", body)
        self.assertIn("runs_metadata", body)
        migration = source("crates/factoryd/postgres/current/integration_ownership.sql")
        self.assertIn("UNIQUE(command_id)", migration)
        self.assertEqual(migration.count("REFERENCES "), 2)

    def test_current_schema_has_current_background_projections_without_old_upgrade_steps(self):
        store = source("crates/factoryd/src/store.rs")
        version = int(re.search(r"pub const SCHEMA_VERSION: u32 = (\d+);", store)[1])
        self.assertEqual(version, 204)
        fresh = source("crates/factoryd/src/store/bootstrap/current.rs")
        for declaration in ("statistics", "token_projection", "background", "capacity", "integration_reads", "model_reasoning"):
            self.assertIn(f"/current/{declaration}.sql", fresh)
        self.assertNotIn("bridge::upgrade", fresh)
        self.assertNotIn("if version == 151", store)
        for module in ("usage_totals", "statistics", "statistics_native"):
            self.assertIn(f"mod {module};", store)

    def test_schema_189_converges_both_188_variants_and_installs_navigation_fresh(self):
        bridge = source("crates/factoryd/src/store/bootstrap/bridge.rs")
        reconciliation = bridge.split("if version == 188 {", 1)[1].split(
            "version = 189", 1)[0]
        self.assertIn("/postgres/188_history_attachments.sql", reconciliation)
        self.assertIn("/postgres/189_session_navigation.sql", reconciliation)
        migration = source("crates/factoryd/postgres/189_session_navigation.sql")
        core = source("crates/factoryd/postgres/current/core.sql")
        self.assertIn("INSERT INTO factory_schema VALUES(204)", core)
        for column in ("native_status", "started_ms", "ended_ms", "observed_ms"):
            self.assertIn(f"ADD COLUMN IF NOT EXISTS {column}", migration)
            self.assertIn(column, core.split("CREATE TABLE archive_subagents(", 1)[1]
                          .split("CREATE TABLE archive_messages(", 1)[0])
        fresh = source("crates/factoryd/postgres/current/session_navigation.sql")
        self.assertEqual(migration.split("CREATE TABLE IF NOT EXISTS native_shells", 1)[1]
                         .replace("CREATE INDEX IF NOT EXISTS", "CREATE INDEX"),
                         fresh.split("CREATE TABLE native_shells", 1)[1])
        self.assertIn("/current/session_navigation.sql",
                      source("crates/factoryd/src/store/bootstrap/current.rs"))

    def test_schema_194_converges_purge_and_reasoning_193_variants(self):
        bridge = source("crates/factoryd/src/store/bootstrap/bridge.rs")
        reconciliation = bridge.split("if version == 193 {", 1)[1].split(
            "version = 194", 1)[0]
        self.assertIn("to_regclass(format('%I.factory_reasoning',current_schema()))", reconciliation)
        self.assertRegex(reconciliation, r"if !reasoning_installed \{\s*"
                         r'tx.execute_batch\(include_str!\("[^"]+/current/model_reasoning.sql"\)\)\?;\s*\}')
        self.assertIn("structured_storage::migrate_event_replay_contracts(tx)?;", reconciliation)
        self.assertIn("/current/purge_events.sql", reconciliation)
        self.assertLess(reconciliation.index("/current/model_reasoning.sql"),
                        reconciliation.index("migrate_event_replay_contracts"))
        self.assertIn("pub(super) const CURRENT_SCHEMA: u32 = 204;",
                      source("crates/factoryd/src/store/bootstrap.rs"))

    def test_schema_195_keeps_release_deferral_scoped_to_a_command(self):
        bridge = source("crates/factoryd/src/store/bootstrap/bridge.rs")
        step = bridge.split("if version == 194 {", 1)[1].split("version = 195", 1)[0]
        self.assertIn("/current/deferred_releases.sql", step)
        self.assertIn("migrate_event_replay_contracts(tx)", step)
        self.assertIn("/current/deferred_releases.sql",
                      source("crates/factoryd/src/store/bootstrap/current.rs"))
        ddl = source("crates/factoryd/postgres/current/deferred_releases.sql")
        self.assertIn("REFERENCES commands(id)", ddl)

    def test_chat_sync_uses_existing_background_and_actual_checkout_receipts(self):
        finish = function("crates/factory-runner/src/main_execution.rs", "finish_chat")
        for forbidden in ("git::", "synchronize_checkout", "checkout_turns", "push_git_objects"):
            self.assertNotIn(forbidden, finish)
        worker = source("crates/factory-runner/src/project_sync_workers.rs")
        self.assertIn("target==Lane::Checkout {turns_changed.for_project(input.project.id)}", worker)
        self.assertIn("changed.notified()", worker)
        self.assertNotIn("turns_changed.notified()", worker)
        self.assertIn("synchronize_checkout_guarded", worker)
        self.assertIn("checkout_turns(journal,path,lock,request.is_some())", worker)
        self.assertIn("(!active).then_some(force)", worker)
        self.assertIn("settle_checkout_turns", worker)
        receipts = source("crates/factoryd/src/store/chat_checkout_sync.rs")
        for requirement in ("i.status='integrated'", "t.phase='current'", "t.commit_oid=ps.head",
                            "receipt.desktop_id=t.desktop_id", "receipt.path=t.path"):
            self.assertIn(requirement, receipts)
        for column in ("oid", "result_oid"):
            self.assertIn(f"i.{column}=cs.oid AND i.status='integrated'", receipts)
        self.assertIn("UNION ALL SELECT 1 FROM project_integrations", receipts)
        self.assertIn("git_journal::integration_failure", receipts)
        self.assertNotIn("i.source='personal/'", receipts)
        migration = source("crates/factoryd/postgres/current/chat_checkout_sync.sql")
        self.assertIn("REFERENCES commands(id)", migration)
        self.assertNotIn("project_id text", migration)
        bridge = source("crates/factoryd/src/store/bootstrap/bridge.rs")
        step = bridge.split("if version == 196 {", 1)[1].split("version = 197", 1)[0]
        self.assertIn("chat_checkout_sync.sql", step)
        self.assertIn("migrate_event_replay_contracts", step)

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
        self.assertLess(document.index("self.intent_head("), document.index("cache.same_snapshot("))
        self.assertNotIn("integration_detail(", head + function(path, "intent_context_read"))
        observe = function("crates/factoryd/src/store/integration_observations.rs", "observed_intent_integration")
        self.assertNotIn("integration_projection(", observe)
        self.assertNotIn("factory_background_enqueue", observe)
        refresh = function("crates/factoryd/src/store/desktop_observations.rs", "refresh_desktop_observations")
        self.assertIn("refresh_integration_observations(", refresh)
        feed = source("crates/factoryd/postgres/current/integration_reads.sql")
        self.assertIn("integration bigint PRIMARY KEY REFERENCES project_integrations(sequence)", feed)
        bridge = source("crates/factoryd/src/store/bootstrap/bridge.rs")
        self.assertIn("if version == 189", bridge)
        self.assertIn("/current/integration_reads.sql", bridge)

    def bridge_step(self, version):
        bridge = source("crates/factoryd/src/store/bootstrap/bridge.rs")
        match = re.search(rf"(?ms)^\s*\({version},.*?(?=^\s*\(\d+,|\n\];)", bridge)
        self.assertIsNotNone(match, f"Missing supported bridge input {version}")
        return match[0]

    def test_schema_169_reconciles_both_version_168_branches(self):
        reconciliation = self.bridge_step(168)
        self.assertIn("/postgres/current/chat_admin.sql", reconciliation)
        self.assertIn("/postgres/168_statistics_activity_lookup.sql", reconciliation)
        self.assertIn("/postgres/169_token_assignment_event_lookup.sql", reconciliation)
        admin = source("crates/factoryd/postgres/current/chat_admin.sql")
        for table in ("chat_admin_grants", "chat_admin_permissions"):
            self.assertIn(f"CREATE TABLE IF NOT EXISTS {table} (", admin)
        self.assertIn("CREATE INDEX IF NOT EXISTS statistics_sources_source",
                      source("crates/factoryd/postgres/168_statistics_activity_lookup.sql"))

    def test_schema_170_reconciles_both_version_169_branches(self):
        reconciliation = self.bridge_step(169)
        for migration in ("current/chat_admin", "168_statistics_activity_lookup",
                           "169_token_assignment_event_lookup"):
            self.assertIn(f"/postgres/{migration}.sql", reconciliation)
        self.assertIn("/postgres/170_purge_history_lookup.sql", reconciliation)
        token = source("crates/factoryd/postgres/169_token_assignment_event_lookup.sql")
        self.assertIn("CREATE INDEX IF NOT EXISTS events_token_assignments", token)

    def test_schema_171_reconciles_both_version_170_branches(self):
        reconciliation = self.bridge_step(170)
        for migration in ("current/chat_admin", "168_statistics_activity_lookup",
                           "169_token_assignment_event_lookup", "170_purge_history_lookup"):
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
        self.assertIn("PRIMARY KEY REFERENCES model_access_bindings(access_id) ON DELETE CASCADE", migration)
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
        overlay = function("crates/factoryd/src/model_gateway/google_usage.rs", "overlay_google_usage")
        for forbidden in (".send()", "series(", "decrypt(", "google_usage_sources("):
            self.assertNotIn(forbidden, overlay)
        self.assertIn("/postgres/current/google_usage.sql",
                      source("crates/factoryd/src/store/bootstrap/current.rs"))

    def test_statistics_wire_schema_contains_only_measurements_and_shared_byte_limits(self):
        schemas = json.loads(source("docs/api/factoryd.openapi.json"))["components"]["schemas"]
        report = schemas["protocol.statistics.ReportNativeStatistics"]["properties"]
        self.assertEqual(report["events"]["items"]["$ref"], "#/components/schemas/protocol.statistics.MeasuredEvent")
        event = schemas["protocol.statistics.MeasuredEvent"]["properties"]
        self.assertEqual(event["files"]["items"]["$ref"], "#/components/schemas/core.statistics_measurements.FileMeasurement")
        fields = schemas["core.statistics_measurements.FileMeasurement"]["properties"]
        self.assertEqual(set(fields), {"path", "before_hash", "after_hash", "before_exists", "after_exists",
                                     "complete", "binary", "added", "removed"})
        self.assertTrue(all(field["type"] in ("string", "boolean", "integer") for field in fields.values()))
        self.assertNotIn("core.statistics_native.NativeStatisticFile", schemas)
        self.assertIn("pub const IMPORT_BYTES:usize=1024*1024", source("crates/factory-protocol/src/statistics.rs"))
        self.assertIn("DefaultBodyLimit::max(factory_protocol::statistics::IMPORT_BYTES)",
                      source("crates/factoryd/src/lib.rs"))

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
        self.assertIn("revision==file.expected", commit)

    def test_ack_replay_uses_current_state_without_loading_historic_commands(self):
        ack = function("crates/factoryd/src/store/work.rs", "acknowledge")
        self.assertIn("self.acknowledge_checked(", ack)
        ack = function("crates/factoryd/src/store/work.rs", "acknowledge_checked")
        self.assertIn("self.mutate_current(", ack)
        self.assertNotIn("self.mutate(", ack)
        self.assertLess(ack.index("command(tx, id, runner, body.ownership_epoch)"), ack.index("check(tx,&value)?"))
        self.assertLess(ack.index("check(tx,&value)?"), ack.index("acknowledgement_needs_admission"))
        current = function("crates/factoryd/src/store.rs", "mutate_current")
        self.assertIn("request_receipt_applied(", current)
        self.assertNotIn("load_request_receipt(", current)
        replay = current.split("if applied {", 1)[1].split("}", 1)[0]
        self.assertLess(replay.index("tx.commit()?"), replay.index("db.read_transaction()?"))
        self.assertIn("return current(&snapshot,true)", replay)
        self.assertIn("current(&tx,false)", current)
        self.assertIn("mutation::fingerprint(operation,body)", current)
        receipt = function("crates/factoryd/src/store/structured_storage.rs", "request_receipt_applied")
        self.assertIn("mutation::receipt_matches(", receipt)
        self.assertIn("return Ok(false)", receipt)
        self.assertIn("Ok(true)", receipt)
        self.assertNotIn("event_replay::request_value(", receipt)
        guarded = function("crates/factoryd/src/store.rs", "mutate_guarded")
        self.assertIn("mutation::apply(", guarded)
        self.assertLess(guarded.index("authorize(&tx)"), guarded.index("load_request_receipt("))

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
        for path in ("crates/factoryd/src/store/conversation_order.rs",
                     "crates/factoryd/src/store/desktop.rs"):
            self.assertNotIn("archive_order_repairs", source(path))
        self.assertNotIn("conversation_order::step", source("crates/factory-runner/src/main.rs"))
        client = source("crates/factory-protocol/src/client.rs")
        for path in (ROOT / "crates/factory-protocol/src/client").glob("requests_*.rs"):
            client += path.read_text()
        self.assertNotIn("pending_archive_order", client)
        self.assertNotIn("fn pending_order", source("crates/factoryd/src/archive_routes.rs"))
        self.assertNotIn('"/v1/runners/{runner}/archive-order"', source("crates/factoryd/src/http_router.rs"))
        adapter = function("crates/factory-opencode/src/lib.rs", "archive_page_in_order")
        self.assertIn('("factory_archive", "1")', adapter)
        self.assertIn("self.attach_positions(&value,&mut messages)?", adapter)
        self.assertNotIn("message_positions(", source("crates/factory-opencode/src/conversation_order.rs"))

    def test_integration_preview_index_matches_job_scoped_query(self):
        migration = source("crates/factoryd/postgres/current/integration_lookup.sql")
        self.assertIn("ON project_merger_git_operations(project_id,integration_sequence,sequence DESC);",
                      migration)
        self.assertIn("/current/integration_lookup.sql", source("crates/factoryd/src/store/bootstrap/bridge.rs"))
        reads = source("crates/factoryd/src/store/desktop_reads.rs")
        self.assertIn(
            "WHERE project_id=i.project_id AND integration_sequence=i.sequence AND integration_step IS NULL",
            reads)

    def test_integration_tile_reads_only_bounded_stored_activity_of_its_own_job(self):
        body = function("crates/factoryd/src/store/desktop_reads.rs", "overview_integration_activity")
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
        self.assertIn("project_merger_git_operations(project_id,integration_sequence,sequence DESC);", migration)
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
        self.assertEqual(reads.count("self.list_token_totals("), 2)
        for forbidden in ["observed_token_totals(", "execution_totals(", "refresh_token_totals("]:
            self.assertNotIn(forbidden, reads)
        worker = source("crates/factoryd/src/main.rs")
        self.assertIn('background::run(store,"tokens",stopping)', worker)
        consumer = source("crates/factoryd/src/background.rs")
        self.assertIn('"tokens"=>for item in work {self.refresh_token_totals(item.project)?;}', consumer)
        self.assertIn("tokio::task::spawn_blocking(move ||", consumer)
        projection = function("crates/factoryd/src/store/usage_totals.rs", "refresh_token_totals")
        self.assertIn("!initial && dirty.is_empty()", projection)
        self.assertIn("SELECT DISTINCT ON (m.command_id,m.message_id)", projection)
        self.assertNotIn("prompt_utf8", projection)

    def test_list_inputs_are_bounded_before_transfer(self):
        body = function("crates/factoryd/src/store/session_prompt_queue.rs", "delivery_projection")
        self.assertIn("DISTINCT ON (q.command_id)", body)
        self.assertIn("CASE WHEN $2 THEN q.prompt_utf8 ELSE ''::bytea END", body)
        self.assertIn("sequence=ANY($1::text[]::bigint[])", body)
        self.assertNotIn("WHERE sequence=$1", body)
        text = source("crates/factoryd/src/store/desktop_reads.rs")
        columns = text.split('const QUESTION_META_COLS: &str = "', 1)[1].split('";', 1)[0]
        self.assertIn("left(q.orchestration_note,161)", columns)
        self.assertIn("321) AS first_question", columns)


if __name__ == "__main__":
    unittest.main()
