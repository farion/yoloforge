"""Sync architecture contracts."""

from read_boundary_support import (
    BoundaryCase,
    ROOT,
    block,
    calls,
    source,
    function,
    masked_literals,
)


class SyncBoundaries(BoundaryCase):
    def test_runner_removal_invalidates_checkout_targets_before_commit_without_git_work(self):
        removal = function("crates/factoryd/src/store/runner_identities.rs", "remove_runner")
        self.ordered(removal, "revoke_runner_devices", "runner_removed", "commit")
        targets = "crates/factoryd/src/store/sync_targets.rs"
        invalidate = function(targets, "runner_removed")
        self.dependencies(invalidate, required=("publish_revision",))
        self.dependencies(function(targets, "publish_revision"), required=("append_event",))
        for body in (removal, invalidate):
            self.dependencies(
                body,
                forbidden=(
                    "invalidate_runner_sync",
                    "sync_repo",
                    "git",
                    "wake_sync_on_commit",
                    "signal_sync_event",
                ),
            )
        self.dependencies(
            invalidate, forbidden=("transaction", "transaction_with_behavior", "commit")
        )

    def test_project_sync_uses_native_git_without_export_files_or_export_cache(self):
        path = "crates/factoryd/src/store/project_sync.rs"
        resolve = function(path, "git_transport_repository")
        self.ordered(resolve, "drop", "sync_repo")
        code = masked_literals(source(path))
        for removed in (
            "fn sync_download(",
            "fn download_bundle(",
            "fn build_download_bundle(",
            "mod sync_download_cache",
        ):
            self.assertNotIn(removed, code)
        self.assertFalse((ROOT / "crates/factoryd/src/store/sync_download_cache.rs").exists())
        backend = function("crates/factoryd/src/git_http.rs", "backend")
        self.assertIn('.arg("http-backend")', backend)
        self.assertIn("ReaderStream::with_capacity", backend)
        self.assertNotIn('"bundle"', backend)
        self.assertNotIn("NamedTempFile", backend)
        for operation in ("local_bundle", "download"):
            body = function("crates/factoryd/src/project_sync_routes.rs", operation)
            self.assertIn("git_upgrade_required()", body)
            self.assertNotIn("spawn_blocking", body)

    def test_repaired_proposals_queue_validation_and_scheduler_recovers_missing_runs(self):
        merger = "crates/factoryd/src/store/factory_merger.rs"
        self.dependencies(function(merger, "factory_merger_finished"), required=("finish_merger",))
        finished = function(merger, "finish_merger")
        self.assertIn("project_checks::queue", finished)
        self.ordered(finished, "queue", "commit")
        submit = function("crates/factoryd/src/store/project_integrations.rs", "submit_intent")
        self.assertEqual(submit.count("project_checks::queue"), 2)
        scheduler = function(
            "crates/factoryd/src/store/project_integrations.rs", "finish_proposals"
        )
        self.assertIn("CANDIDATE_NEEDS_VALIDATION", scheduler)
        self.assertIn("OR ({needs_validation})", scheduler)
        self.assertNotIn(
            "project_checks::queue(",
            function("crates/factoryd/src/store/desktop_reads.rs", "intent_context"),
        )

    def test_native_sync_has_no_replacement_polling(self):
        body = function("crates/factory-gui/src/backend.rs", "configure_local_copies")
        periodic = ("interval", "interval_at", "tick")
        self.dependencies(
            body, required=("spawn", "copy_worker"), forbidden=(*periodic, "sleep", "sync_event")
        )
        copy = function("crates/factory-gui/src/backend/local_copies.rs", "copy_worker")
        self.assertIn("FileChanges::new(", copy)
        wait = function("crates/factory-gui/src/backend/local_copies.rs", "wait_for_copy")
        self.dependencies(copy, required=("wait_for_copy", "next_delay"), forbidden=periodic)
        self.dependencies(wait, required=("notified",), forbidden=periodic)
        self.assertIn("immediate", wait)
        report = function("crates/factoryd/src/store/sync_targets.rs", "report_local_target")
        self.dependencies(
            report, required=("publish_revision",), forbidden=("wake_sync_on_commit",)
        )
        self.assertIn('"project.checkout"', report)
        self.assertNotIn('"project.sync"', report)
        backend = source("crates/factory-gui/src/backend.rs")
        connection = function("crates/factory-gui/src/backend.rs", "connect")
        self.dependencies(connection, required=("start_reads",))
        reads = function("crates/factory-gui/src/backend.rs", "start_reads")
        self.ordered(reads, "wait_for", "read_desktop_view")
        self.dependencies(reads, required=("observe",))
        self.ordered(copy, "wait_for", "sync_local_copy")
        common = function("crates/factory-gui/src/backend.rs", "observe")
        self.dependencies(common, required=("wake_local_sync", "notify_one"))
        self.assertEqual(calls(backend).count("desktop_event_stream"), 1)
        self.assertIn('"project.sync"', backend)
        feed = function("crates/factoryd/src/live.rs", "stream_response")
        self.assertIn('"x-factory-client-id"', feed)
        self.dependencies(feed, required=("sync_desktop_connected",))
        runner = source("crates/factory-runner/src/project_sync_workers.rs")
        self.assertIn("FileChanges::new(", runner)
        self.dependencies(runner, required=("wait_sync_event",), forbidden=periodic)
        project = function("crates/factory-runner/src/project_sync_workers.rs", "project_worker")
        self.dependencies(project, forbidden=("sync_projects", "step_external"))
        self.dependencies(
            source("crates/factory-runner/src/connected_sync.rs"), forbidden=(*periodic, "sleep")
        )
        watcher = source("crates/factory-platform/src/file_changes.rs")
        self.assertIn("recommended_watcher(", watcher)
        self.assertNotIn("PollWatcher", watcher)

    def test_client_sync_events_are_commit_scoped_not_checkout_receipt_feedback(self):
        path = "crates/factoryd/src/database/transaction.rs"
        commit = function(path, "commit_inner")
        self.dependencies(commit, required=("after_commit", "commit"))
        self.assertIn("wakeups.sync.signal()", function(path, "publish"))
        self.assertNotIn(
            "wake_sync_on_commit",
            function("crates/factoryd/src/store/sync_targets.rs", "report_local_target"),
        )
        self.assertIn(
            "cursor != after",
            function("crates/factory-protocol/src/client.rs", "changed_sync_cursor"),
        )
        self.assertIn(
            "invalidate_runner_sync",
            function("crates/factoryd/src/runner_registration.rs", "register"),
        )
        self.assertNotIn(
            "saturating_sub(30_000)",
            function("crates/factoryd/src/store/project_sync.rs", "load_receipts"),
        )

    def test_project_sync_worker_is_exclusively_event_driven(self):
        main = source("crates/factoryd/src/main.rs")
        self.assertIn("factoryd::sync_background::run", main)
        worker = source("crates/factoryd/src/sync_background.rs")
        self.dependencies(
            worker,
            required=("initialize_sync_work", "next_sync_work", "notified", "next_delay"),
            forbidden=("interval", "interval_at", "tick"),
        )
        for operation in (
            "Store::refresh_project_sync_step",
            "Store::refresh_read_observations",
            "Store::prepare_project_merger_step",
        ):
            self.assertIn(operation, worker)
        for path, name in [
            ("crates/factoryd/src/store/project_sync.rs", "refresh_project_sync_step"),
            ("crates/factoryd/src/store/read_observations.rs", "refresh_read_observations"),
            ("crates/factoryd/src/store/project_merger.rs", "prepare_project_merger_step"),
        ]:
            body = function(path, name)
            parameters = block(body, r"\bfn\s+\w+", left="(", right=")")
            self.assertIn("ProjectId", parameters)
            self.assertNotIn("after", parameters)
            self.dependencies(body, forbidden=("interval", "interval_at", "tick", "sleep"))
        due = function("crates/factoryd/src/store/read_observations.rs", "due")
        self.assertNotIn(".elapsed(", due)
        evaluate = function("crates/factoryd/src/store/project_sync.rs", "evaluate")
        self.dependencies(evaluate, forbidden=("sleep", "interval", "interval_at", "tick"))

    def test_sync_events_publish_after_commit_not_after_rollback(self):
        path = "crates/factoryd/src/database/transaction.rs"
        text = source(path)
        boundary = function(path, "after_commit")
        self.assertLess(boundary.index("commit.await?"), boundary.index("publish()"))
        commit = function(path, "commit_inner")
        self.dependencies(block(commit, r"\bif\s+publish\b"), required=("publish",))
        self.assertIn("publish_sync_work()", function(path, "publish"))
        rollback = block(text, r"impl\s+Drop\s+for\s+Transaction")
        self.assertIn("sync_before", rollback)
        self.dependencies(rollback, forbidden=("publish_sync_work", "publish", "signal"))
        atomic = function(path, "atomic_journal_write")
        self.ordered(atomic, "transaction", "commit_inner")
        event = function("crates/factoryd/src/store/structured_storage.rs", "insert_event_in")
        self.ordered(event, "insert_structured_event", "sync_project_on_commit")

    def test_both_sync_views_do_not_invent_background_work(self):
        for path in [
            "crates/factory-gui/src/project_sync_view.rs",
            "android/app/src/main/kotlin/dev/yoloforge/mobile/ProjectSync.kt",
        ]:
            text = source(path)
            self.assertNotIn("Hintergrundverarbeitung", text)
            self.assertNotIn("automatische Wiederholung folgt", text)
            self.assertIn("Berechne Git-Abstand", text)
            self.assertIn("Kein Git-Abstand vorhanden", text)

    def test_runner_poll_only_reads(self):
        body = function("crates/factoryd/src/store/project_sync.rs", "sync_projects")
        self.assertNotIn("self.0.get()", body)
        self.dependencies(
            body,
            required=("read",),
            forbidden=(
                "transaction",
                "sync_repo",
                "git",
                "save",
                "append_event",
                "mark_managed",
                "execute",
                "execute_batch",
                "spawn_blocking",
            ),
        )

    def test_integrator_poll_only_reads(self):
        merger = "crates/factoryd/src/store/project_merger.rs"
        body = function(merger, "open_project_merger")
        self.assertNotIn("self.0.get()", body)
        self.dependencies(
            body,
            required=("read_transaction",),
            forbidden=(
                "transaction",
                "prepared",
                "schedule_prepare",
                "wake_scheduler",
                "execute",
                "execute_batch",
                "spawn_blocking",
            ),
        )
        maintenance = function(merger, "prepare_project_merger_step")
        self.assertIn("factory_merger::schedule_prepare(", maintenance)
        self.assertIn("prepared(", function(merger, "enqueue"))
        self.assertIn(
            "Store::prepare_project_merger_step", source("crates/factoryd/src/sync_background.rs")
        )

    def test_chat_sync_uses_existing_background_and_actual_checkout_receipts(self):
        finish = function("crates/factory-runner/src/main_execution.rs", "finish_chat")
        for forbidden in ("git::", "synchronize_checkout", "checkout_turns", "push_git_objects"):
            self.assertNotIn(forbidden, finish)
        worker = source("crates/factory-runner/src/project_sync_workers.rs")
        checkout = block(worker, r"if\s+\w+\s*==\s*Lane::Checkout")
        self.dependencies(checkout, required=("for_project",))
        self.dependencies(
            worker,
            required=(
                "notified",
                "checkout_turns",
                "synchronize_checkout_guarded",
                "settle_checkout_turns",
            ),
            forbidden=("interval",),
        )
        self.assertNotIn("turns_changed.notified()", worker)
        receipts = source("crates/factoryd/src/store/chat_checkout_sync.rs")
        for requirement in (
            "i.status='integrated'",
            "t.phase='current'",
            "t.commit_oid=ps.head",
            "receipt.desktop_id=t.desktop_id",
            "receipt.path=t.path",
        ):
            self.assertIn(requirement, receipts)
        for column in ("oid", "result_oid"):
            self.assertIn(f"i.{column}=cs.oid AND i.status='integrated'", receipts)
        self.assertIn("UNION ALL SELECT 1 FROM project_integrations", receipts)
        self.assertIn("git_journal::integration_failure", receipts)
        self.assertNotIn("i.source='personal/'", receipts)
        migration = source("crates/factoryd/postgres/current/chat_checkout_sync.sql")
        self.assertIn("REFERENCES commands(id)", migration)
        self.assertNotIn("project_id text", migration)
        self.assertIn(
            "/current/chat_checkout_sync.sql",
            source("crates/factoryd/src/store/bootstrap/current.rs"),
        )
