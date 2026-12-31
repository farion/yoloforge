"""Database-free contracts for workflow and projection isolation."""

import re
from read_boundary_support import BoundaryCase, block, calls, constant, source, function


class BackgroundBoundaries(BoundaryCase):
    def test_integrator_history_is_bounded_and_ownership_is_relational(self):
        body = function("crates/factoryd/src/store/project_merger.rs", "view")
        self.dependencies(body, required=("timeline_tasks",), forbidden=("integration_views",))
        body += function("crates/factoryd/src/store/project_merger.rs", "timeline_tasks")
        self.assertIn("LIMIT 33", body)
        self.assertIn("i.sequence>$2", body)
        self.assertIn("integration_merger_commands", body)
        self.assertIn("progress_for_integrations", body)
        self.assertNotIn("prompt_utf8", body)
        self.dependencies(body, forbidden=("integration_progress",))
        self.assertIn("runs_metadata", body)
        migration = source("crates/factoryd/postgres/current/integration_ownership.sql")
        self.assertIn("UNIQUE(command_id)", migration)
        self.assertEqual(migration.count("REFERENCES "), 2)

    def test_command_transitions_reuse_the_saved_assignment_and_refine_once(self):
        state = "crates/factoryd/src/store/intent_state.rs"
        storage = "crates/factoryd/src/store/command_storage.rs"
        for writer in ["insert", "save", "save_observation", "save_result"]:
            self.dependencies(
                function(storage, writer), required=("observe_saved",), forbidden=("observe",)
            )
        observe = function(state, "observe_in")
        self.assertIn("v.source_id=t.execution_command", observe)
        self.dependencies(function(state, "observe_saved"), required=("observe_in",))
        self.dependencies(observe, required=("refine_in",), forbidden=("load",))
        self.assertIn("scheduler::save_refined_ticket(", observe)
        publish = function("crates/factoryd/src/store/scheduler.rs", "save_refined_ticket")
        self.assertNotIn("refine(", publish)
        self.assertIn('"ticket.updated"', publish)

    def test_chat_completion_uses_persisted_turn_without_replaying_admission(self):
        body = function("crates/factoryd/src/store/directs/completion.rs", "completed")
        self.dependencies(
            body,
            required=("advance_reconciled", "refresh_queue_waits", "event"),
            forbidden=("load", "advance", "admit"),
        )
        self.assertIn('"direct.state"', body)

    def test_intent_settings_select_only_granted_ids_without_executable_mcp_profiles(self):
        body = function("crates/factoryd/src/store/tasks.rs", "intent_settings_in")
        self.assertIn("TASK_OPTIONAL_IDS", body)
        self.assertIn("deleted_intents", body)
        self.assertNotIn("load_task_mcps", body)
        selection = function("crates/factoryd/src/store/mcp.rs", "task_optional")
        self.assertIn("TASK_OPTIONAL_IDS", selection)
        self.assertNotIn("load_task_mcps", selection)

    def test_command_graph_reads_independent_facts_after_locking_headers(self):
        project = "crates/factoryd/src/store/command_storage"
        graph = function(project + ".rs", "for_ids")
        self.assertLess(graph.index("FOR NO KEY UPDATE"), graph.index("agents::read("))
        self.assertNotIn("FROM command_progress", graph)
        facts = function(project + "/agents.rs", "read")
        self.assertIn("FROM unnest($1::text[])", facts)
        for table in ("command_agents", "command_results", "command_progress"):
            self.assertIn("LEFT JOIN " + table, facts)
        self.assertIn("outputs::output(row)", facts)

    def test_agent_view_checks_project_visibility_without_loading_project_configuration(self):
        body = function("crates/factoryd/src/store/project_agents.rs", "project_agents")
        self.assertNotIn("load_project(", body)
        self.assertIn("FROM active_projects project", body)
        self.assertIn("LEFT JOIN ({ASSIGNMENTS})", body)
        self.assertIn("StoreError::NotFound", body)
        self.dependencies(body, forbidden=("load_project", "project_settings", "load_task_mcps"))

    def test_integration_locks_tickets_before_revision_triggers_in_both_transactions(self):
        project = "crates/factoryd/src/store/project_integrations.rs"
        process = function(project, "process_integration")
        self.ordered(
            process, "lock_integration_tickets", "commit", "lock_integration_tickets", "save"
        )
        self.assertLess(process.index("lock_integration_tickets"), process.index("FOR UPDATE"))
        approve = function(project, "approve_resolution")
        self.ordered(approve, "lock_integration_tickets", "advance")
        lock = function(
            "crates/factoryd/src/store/project_integrations/reads.rs", "lock_integration_tickets"
        )
        for field in ("merge_source", "approved_publication_source", "merge_parent"):
            self.assertIn(field, lock)
        self.assertIn("ORDER BY t.id FOR NO KEY UPDATE OF t", lock)

    def test_revision_event_writes_complete_header_and_value_before_sync_wake(self):
        path = "crates/factoryd/src/store/structured_storage/events.rs"
        wrapper = function(path, "insert_event")
        self.assertLess(wrapper.index("event_variant("), wrapper.index("atomic_journal_write("))
        body = function(path, "insert_event_in")
        self.assertEqual(calls(body).count("query_row"), 1)
        revision = block(body, r"\bquery_row\s*\(", left="(", right=")")
        self.assertIn("INSERT INTO events(", revision)
        self.assertIn(
            "INSERT INTO history_revision(event_sequence,record_root_present,record_root_value)",
            revision,
        )
        self.assertIn("SELECT sequence,true,$4::text::numeric FROM header", revision)
        self.assertLess(
            body.index("RETURNING event_sequence"), body.index("sync_project_on_commit(")
        )
        self.assertIn("save_event(", function(path, "insert_structured_event"))

    def test_integration_backfill_limits_each_timeline_inside_the_project_batch(self):
        body = function("crates/factoryd/src/store/desktop_reads/pages.rs", "integration_detail")
        for read in ("integration_runs_metadata", "integration_handoffs"):
            self.assertEqual(calls(body).count(read), 1)
            self.assertNotIn(
                f"{read}(", function("crates/factoryd/src/store/project_merger.rs", "view")
            )
        self.assertIn("CROSS JOIN LATERAL", body)
        self.assertIn("LIMIT 64) steps", body)
        for read, limit in (("runs_matching", 32), ("handoffs_matching", 64)):
            query = function("crates/factoryd/src/store/project_checks.rs", read)
            self.assertIn("CROSS JOIN LATERAL", query)
            self.assertIn(f"LIMIT {limit} {{order}}", query)

    def test_desktop_skips_empty_command_context_and_batches_root_metadata(self):
        body = function("crates/factoryd/src/store/desktop_reads.rs", "desktop_view")
        guard = r"if\s+!\s*\w+\.is_empty\(\)"
        scopes = [block(body[m.start() :], guard) for m in re.finditer(guard, body)]
        self.assertEqual(calls(body).count("session_metadata"), 1)
        self.assertTrue(any("contexts::session_metadata" in scope for scope in scopes))
        self.assertNotIn("command_storage::load", body)
        query = function("crates/factoryd/src/store/desktop_reads/contexts.rs", "session_metadata")
        for relation in ("session_closures", "session_model_overrides", "manual_sessions"):
            self.assertIn(f"LEFT JOIN {relation}", query)

    def test_question_delivery_preserves_original_native_request(self):
        path = "crates/factoryd/src/store/structured_storage/questions.rs"
        self.assertIn("question_payloads::save(", function(path, "save_question"))
        update = function(path, "update_question")
        self.assertIn("command_id=$2 AND kind=$3 AND external_id=$4 AND session_id=$5", update)
        self.assertIn("question_answers::save(", update)
        self.assertIn("intent_state::observe(", update)
        self.assertNotIn("question_payloads::", update)
        self.assertIn(
            "structured_storage::update_question(",
            function("crates/factoryd/src/store/questions.rs", "save"),
        )

    def test_desktop_cursor_and_commands_use_one_snapshot(self):
        body = function("crates/factoryd/src/store/desktop_reads.rs", "desktop_view")
        self.assertEqual(calls(body).count("read_transaction"), 1)
        self.ordered(body, "read_transaction", "intent_list_selected")
        selection = function(
            "crates/factoryd/src/store/desktop_reads/contexts.rs", "intent_list_selected"
        )
        self.assertNotIn(".read_transaction()", selection)
        self.dependencies(
            selection, required=("intent_rows",), forbidden=("transaction", "read_transaction")
        )

    def test_release_renewals_keep_the_expiry_wakeup_without_restarting_project_work(self):
        ddl = source("crates/factoryd/postgres/current/release_tag.sql")
        changes = ddl.split("CREATE TRIGGER background_release_change", 1)[1]
        self.assertIn("NEW.lease_until < OLD.lease_until", changes)
        self.assertIn("NEW.active,NEW.status,NEW.cancelled", changes)
        self.assertNotIn("NEW.log", changes)
        self.assertNotIn("NEW.last_report_id", changes)
        self.assertIn(
            "SELECT lease_until::bigint AS due FROM project_releases",
            source("crates/factoryd/src/background.rs"),
        )
        update = function("crates/factoryd/src/store/releases.rs", "update_release")
        lease = block(update, r"if\s+\w+\.log\.is_empty\(\)")
        self.dependencies(lease, forbidden=("write_release_attributes", "update_release_row"))
        self.assertIn("registration=$2 AND active=1 AND lease_until>$3", lease)
        self.assertIn("RETURNING runner_id,cancelled<>0", lease)
        self.assertNotIn(
            "write_release_attributes",
            function("crates/factoryd/src/store/catalog_storage/releases.rs", "update_release_row"),
        )

    def test_release_pages_read_stored_announcements_without_parsing_logs(self):
        ddl = source("crates/factoryd/postgres/current/release_tag.sql")
        self.assertIn("reported_tag text GENERATED ALWAYS AS", ddl)
        self.assertIn(r"RESUME_TAG=\1 wiederholen\.\r?$", ddl)
        self.assertIn(") STORED", ddl)
        for module in ("current", "bridge"):
            self.assertIn(
                "/current/release_tag.sql",
                source(f"crates/factoryd/src/store/bootstrap/{module}.rs"),
            )
        body = function(
            "crates/factoryd/src/store/catalog_storage/releases.rs", "release_projection"
        )
        self.assertNotIn("substring(log", body)
        self.assertIn('"reported_tag"', body)
        self.assertIn("''::text AS log", body)

    def test_sync_base_uses_one_snapshot_without_multiplying_independent_receipts(self):
        body = function("crates/factoryd/src/store/project_sync_storage.rs", "query_base")
        self.assertEqual(body.count("db.prepare("), 1)
        self.assertIn("LEFT JOIN LATERAL", body)
        self.assertIn("ORDER BY p.project_id,child.position", body)
        branches = (
            body.split("LEFT JOIN LATERAL", 1)[1].split(") child ON true", 1)[0].split("UNION ALL")
        )
        self.assertEqual(len(branches), 3)
        for table in ("active_sync_sources", "active_sync_runner_state", "project_sync_conflicts"):
            self.assertEqual(
                sum(f"FROM {table} WHERE project_id=p.project_id" in branch for branch in branches),
                1,
            )

    def test_agent_policy_does_not_lock_a_project_to_inspect_one_question(self):
        body = function("crates/factoryd/src/store/agent_policy.rs", "retire_untriggered")
        scan, write = body.split("drop(tx);")
        self.assertIn("db.read_transaction()?", scan)
        self.assertNotIn("db.transaction()", scan)
        self.dependencies(scan, required=("permitted_role",), forbidden=("stop", "load"))
        self.assertIn("NOT EXISTS(SELECT 1 FROM agent_policy_stops", scan)
        self.assertNotIn("command_storage::", scan)
        role = function("crates/factoryd/src/store/agent_policy.rs", "permitted_role")
        self.assertIn("command_storage::load", role.split("MERGER_ROLE", 1)[1])
        self.ordered(write, "load", "permitted", "stop")
        for state in ("Pending", "Accepted"):
            self.assertIn(f"CommandState::{state}", write)

    def test_background_events_preserve_history_and_shared_metadata_invalidation(self):
        events = function("crates/factoryd/src/store/event_replay/variants.rs", "event_schema")
        assignments = constant(source("crates/factoryd/src/store/usage_totals.rs"), "ASSIGNMENTS")
        stable = constant(
            source("crates/factoryd/src/store/desktop_reads.rs"), "SHARED_STABLE_EVENTS"
        )
        for kind in ("desktop.aggregates", "direct.attention"):
            self.assertRegex(
                events, rf'"{re.escape(kind)}"[^=>]*=>\s*\{{?\s*&\[\s*"Revision"\s*,?\s*\]'
            )
            self.assertNotIn(f"'{kind}'", assignments)
        self.assertNotIn(
            '"desktop.aggregates"',
            stable,
            "Changed picker observations must invalidate reused shared metadata",
        )
        self.assertIn(
            '"direct.attention"',
            stable,
            "Chat attention is read from fresh navigation, not shared picker metadata",
        )

    def test_presence_and_navigation_only_consume_independent_background_observations(self):
        presence = function("crates/factoryd/src/desktop.rs", "presence")
        for forbidden in (
            "spawn_blocking",
            "project_sync_overview(",
            "runner_activity(",
            "active_release_runners(",
        ):
            self.assertNotIn(forbidden, presence)
        self.assertIn("observed_desktop()", presence)
        path = "crates/factoryd/src/store/desktop_reads.rs"
        view = function(path, "desktop_view")
        self.assertNotIn(
            "ReadProjectionPending",
            view,
            "Cold aggregate caches must not block chat/Intent content",
        )
        # Cached aggregate methods and live SQL functions share a name.
        self.dependencies(view, required=("navigation",))
        self.dependencies(
            view,
            forbidden=("intent_counts", "navigation_counts", "project_picker_sql"),
            functions_only=True,
        )
        worker = function(path, "aggregate_observations")
        self.dependencies(
            worker, required=("navigation_counts", "intent_counts"), functions_only=True
        )
        publication = function(
            "crates/factoryd/src/store/desktop_observations.rs", "publish_desktop_observations"
        )
        self.assertIn('"desktop.aggregates"', publication)
        self.assertIn('background("desktop")', publication)
        observation = function("crates/factoryd/src/database/pool.rs", "try_desktop_observation")
        self.assertIn("desktop_observations.timeout_get(", observation)
        self.assertIn("wait: Some(Duration::ZERO)", observation)
        self.assertNotIn(".general", observation)

    def test_scheduler_uses_live_candidates_and_releases_writer_between_projects(self):
        path = "crates/factoryd/src/store/scheduler.rs"
        capacity = constant(source(path), "CAPACITY_SQL")
        self.assertIn("live_commands AS MATERIALIZED", capacity)
        self.assertIn("c.state IN ('pending','accepted')", capacity)
        self.assertIn("FROM candidates candidate JOIN streams", capacity)
        self.assertIn("UNION SELECT stream_id FROM reservations", capacity)
        self.assertIn("scheduler_tick_in(None)", function(path, "scheduler_tick"))
        worker = function(path, "scheduler_tick_in")
        before = function(path, "dispatch_policies")
        self.ordered(before, "transaction_with_behavior", "commit")
        self.ordered(worker, "dispatch_policies", "background", "transaction_with_behavior")
        projects = block(worker, r"\bfor\s+\w+\s+in\s+\w+\s*\{")
        self.ordered(projects, "background", "transaction_with_behavior", "load", "commit")
        self.assertIn("SELECT p.project_id FROM scheduler_policies p", before)
        self.assertNotIn("scheduler_policy::query(", before)
        self.assertIn("scheduler_policy::load", projects)
        self.assertIn("project_sync_storage::query_base(", projects)
        self.assertNotIn("project_sync::state(", projects)
        self.assertNotIn("cache.capacity", projects)
        capacity = function(
            "crates/factoryd/src/store/scheduler/capacity.rs", "refresh_capacity_projects"
        )
        self.assertIn("read_transaction()", capacity)
        self.assertIn("WHERE p.id=ANY($1::text[])", capacity)
        self.assertIn("db.read_transaction()", capacity)

    def test_purge_plan_invalidation_is_scoped_and_digest_matching_is_bounded(self):
        boundary = source("crates/factoryd/postgres/current/scoped_owners.sql")
        for install in ("bridge", "current"):
            self.assertIn(
                "current/scoped_owners.sql",
                source(f"crates/factoryd/src/store/bootstrap/{install}.rs"),
            )
        self.assertIn("p.ticket_id IN (SELECT ticket_id FROM affected)", boundary)
        self.assertIn("input_version=input_version+1", boundary)
        for edge in (
            "continuation_root",
            "target_command_id",
            "requested_session_id",
            "intent_input_commands",
            "event_input_hashes",
            "command_attachments",
        ):
            self.assertIn(edge, boundary)
        self.assertNotIn("FROM background_work", boundary)
        prepare = function("crates/factoryd/src/store/input_purges.rs", "prepare")
        self.assertIn("hashes AS MATERIALIZED", prepare)
        self.assertIn("WHERE encoded_sha256=h.digest", prepare)
        self.assertIn("NOT(c.id=ANY($3::text[]))", prepare)
        self.assertIn("LIMIT 1", prepare)
        indexes = source("crates/factoryd/postgres/173_scoped_scheduler_purge_lookup.sql")
        for key in (
            "events(aggregate_id,sequence DESC)",
            "events(command_id,sequence DESC)",
            "events(requested_session_id,sequence DESC)",
            "scheduler_runs(stream_id)",
        ):
            self.assertIn(key, indexes)

    def test_historical_archive_access_keeps_execution_ownership_and_the_purge_fence(self):
        body = function("crates/factoryd/src/store/archive.rs", "archive_page")
        self.assertEqual(body.count("read_transaction()"), 1)
        self.ordered(body, "command_access", "load")
        fence = function("crates/factoryd/src/store/input_purges.rs", "requested_sql")
        for condition in (
            "id={root}",
            "continuation_root={root}",
            "p.command_id=family.id",
            "i.prepared=1",
        ):
            self.assertIn(condition, fence)
        self.assertNotIn("stream(", body)
        route = function("crates/factoryd/src/archive_routes.rs", "runner_read")
        self.dependencies(route, required=("archive_page",), forbidden=("stream",))
        for field in ("ownership_epoch", "through_revision", "supplement_only"):
            self.assertIn(field, route)
        self.assertIn(
            "AND (NOT $5 OR body_sequence IS NULL)",
            function("crates/factoryd/src/store/archive.rs", "archive_page"),
        )
        retirement = function("crates/factory-runner/src/archive.rs", "deferred_backfill")
        self.assertIn("ClientError::session_purging", retirement)
        self.assertIn("statistics_retire_command(id)", retirement)
        self.assertNotIn("inputs_purged =", retirement)

    def test_deletion_discovery_and_payload_work_never_own_the_workflow_writer(self):
        path = "crates/factoryd/src/store/input_purges.rs"
        self.assertIn("advance_input_purges_in(None)", function(path, "advance_input_purges_step"))
        worker = function(path, "advance_input_purges_in")
        planned, apply = worker.rsplit('self.0.background("purges")', 1)
        self.assertIn('self.0.background("purges")?', planned)
        self.assertIn("db.read_transaction()", planned)
        self.dependencies(planned, required=("prepare", "finish"), forbidden=("execute",))
        self.assertIn("tx.commit()", planned)
        self.assertIn("WHERE ticket_id=$1 FOR UPDATE", apply)
        self.assertIn("revision", apply)
        # Connection.prepare is a statement, not the free purge planning function.
        self.dependencies(apply, forbidden=("prepare", "finish"), functions_only=True)
        self.assertNotIn("background_work", worker)
        for forbidden in (
            "archive_messages_by_sequences",
            "redact_input_attachments",
            "Sha256",
            "self.0.read()",
        ):
            self.assertNotIn(forbidden, apply)
        for name in ("prepare", "finish"):
            discovery = function(path, name)
            for forbidden in (
                ".execute(",
                "update_archive_message(",
                "update_event_payload(",
                "update_request_receipt(",
                "write_closure(",
            ):
                self.assertNotIn(forbidden, discovery)
        self.assertNotIn(
            "archive_header_query",
            function(path, "prepare"),
            "Preparation must not scan complete native conversations",
        )
        preparation_write = function(path, "apply_preparation")
        self.assertIn("FROM unnest($2::text[])", preparation_write)
        self.assertIn("WITH ORDINALITY", preparation_write)
        self.assertNotIn("link(tx,", preparation_write)
        acknowledgement = function(path, "report_input_purge")
        self.assertNotIn("finish(", acknowledgement)
        self.assertNotIn("advance_input_purges", acknowledgement)
