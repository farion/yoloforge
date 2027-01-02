#!/usr/bin/env python3
"""Service-free checks for the historical schema's modular source layout."""

import hashlib
from pathlib import Path, PurePosixPath, PureWindowsPath
import re
import runpy
import subprocess
import sys
import unittest
from unittest.mock import patch

from event_replay_rust import schema_files
from event_replay_evolution import existing_columns, migration_files

ROOT = Path(__file__).resolve().parents[1]
SCHEMA = ROOT / "crates/factoryd/src/store/event_replay"


def migration_relative_paths(paths, directory):
    """Match Rust manifest paths independently of the filesystem's separators."""
    return {path.relative_to(directory).as_posix() for path in paths}


class HistoricalSchemaLayoutTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        generator = ROOT / "scripts/generate-event-replay-storage.py"
        with patch.object(sys, "argv", [str(generator), "--check"]):
            cls.generated = runpy.run_path(str(generator))

    def test_domain_split_preserves_every_current_historical_column_and_table_index(self):
        lines = self.generated["rust"]
        additions = [line for line in lines if line.startswith('Column { path:&["checkout_sync"')]
        self.assertEqual(len(additions), 3)
        for field in (
            'name:"checkout_sync"',
            'name:"checkout_sync_state"',
            'name:"checkout_sync_error"',
        ):
            self.assertTrue(any(field in line for line in additions), field)
        log_columns = [line for line in lines if '"cross_project_logs"]' in line]
        self.assertCountEqual(
            log_columns,
            [
                f'Column {{ path:&[{path}"cross_project_logs"],name:"{prefix}cross_project_logs",kind:Kind::Boolean,source:None,scope:false }},'
                for path, prefix in [("", ""), ('"project",', "project_"), ('"result",', "result_")]
            ],
        )
        prior = [line for line in lines if line not in additions + log_columns]
        # Model details/reasoning add twelve relations and shift domain ranges.
        # Release deferral adds one optional command reference to Direct.
        # TaskModels receipts add a closed model record and its reasoning map.
        # Scheduler policies and move receipts each retain ordered Intent IDs.
        # Pin the complete current contract, including all older columns, rather
        # than slicing at obsolete pre-addition table indexes.
        self.assertEqual(
            "78711a2c03cf938ac1a4367c245e0c4df67cb08171d0c4da03c9cc5cef11ef63",
            hashlib.sha256(("\n".join(prior) + "\n").encode()).hexdigest(),
        )
        self.assertEqual(239, sum(line.startswith("Table {") for line in lines))

    def test_checked_in_layout_is_exactly_the_generator_layout_and_under_limit(self):
        outputs = {
            path: text for path, text in self.generated["outputs"].items() if path.suffix == ".rs"
        }
        self.assertEqual(
            set((SCHEMA / "schema").rglob("*.rs")), {p for p in outputs if p.parent != SCHEMA}
        )
        for path, contents in outputs.items():
            with self.subTest(path=path):
                self.assertEqual(contents, path.read_text())
                code = sum(
                    bool(line.strip()) and not line.lstrip().startswith("//")
                    for line in contents.splitlines()
                )
                self.assertLessEqual(code, 800)
        subprocess.run(
            [
                "rustfmt",
                "--edition",
                "2021",
                "--check",
                *(p for p in outputs if p.parent == SCHEMA),
            ],
            check=True,
            stdout=subprocess.DEVNULL,
        )

    def test_only_identical_ordered_mappings_share_a_wire_type(self):
        lines = self.generated["rust"]
        types = [table["wire_type"] for table in self.generated["tables"]]
        files = schema_files(lines, types)
        bindings = "schema/project.rs"
        self.assertIn("columns: shared::PROJECT_LOCATION", files[bindings])
        self.assertIn("columns: shared::PROJECT_LOCATION", files["schema/project_setup_result.rs"])
        self.assertIn("columns: shared::PROMPT_FILE", files["schema/ticket.rs"])
        self.assertIn("columns: shared::PROMPT_IMAGE", files["schema/ticket.rs"])
        # A table-specific scope must survive even if the Rust field types still match.
        changed = lines.copy()
        start = next(
            i for i, line in enumerate(lines) if 'name:"history_project_runner_bindings"' in line
        )
        changed[start + 1] = changed[start + 1].replace("scope:false", "scope:true")
        scoped = schema_files(changed, types)
        self.assertNotIn("columns: shared::PROJECT_LOCATION", scoped[bindings])
        self.assertIn(changed[start + 1], scoped[bindings])

    def test_domain_ranges_must_cover_all_tables_without_gaps_or_overlap(self):
        lines = self.generated["rust"]
        index = next(i for i, line in enumerate(lines) if line.startswith('Schema {name:"Ticket"'))
        for changed in (
            lines[index].replace("start:4", "start:5"),
            lines[index].replace("start:4", "start:3"),
        ):
            with self.subTest(changed=changed):
                invalid = lines.copy()
                invalid[index] = changed
                with self.assertRaises(AssertionError):
                    schema_files(
                        invalid, [table["wire_type"] for table in self.generated["tables"]]
                    )

    def test_additive_migration_recognizes_existing_optional_table_additions(self):
        columns = existing_columns(ROOT / "crates/factoryd/postgres", 187)
        self.assertIn("state_changed_unix_ms_value", columns["history_ticket"])
        self.assertIn("ticket_state_changed_unix_ms_present", columns["history_task_edit"])
        # Do not recreate deployed relations or their state-time columns.
        ddl = [
            "version_id bigserial PRIMARY KEY",
            "state_changed_unix_ms_value numeric(20,0)",
            "new_fact_value text",
            "CHECK(new_fact_value IS NULL OR length(new_fact_value)>0)",
        ]
        outputs, manifest = migration_files(
            ROOT / "crates/factoryd/postgres",
            {"history_ticket": ddl},
            {},
            "CREATE FUNCTION factory_guard_event_sources() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN RETURN NEW; END; $$;",
        )
        sql = "".join(outputs.values())
        self.assertNotIn("CREATE TABLE", sql)
        self.assertNotIn("ADD COLUMN state_changed", sql)
        self.assertIn("ADD COLUMN IF NOT EXISTS new_fact_value text", sql)
        self.assertIn("CHECK(new_fact_value", sql)
        self.assertIn("FROM pg_constraint", sql)
        self.assertIn("CREATE OR REPLACE FUNCTION", sql)
        self.assertIn("187_history_ticket.sql", manifest)

    def test_chat_message_history_upgrades_existing_event_and_receipt_tables(self):
        postgres = ROOT / "crates/factoryd/postgres"
        repair = (postgres / "204_chat_admin_history.sql").read_text()
        self.assertNotRegex(repair, r"\b(?:UPDATE|DELETE|DROP|INSERT|DEFAULT)\b")
        # A queued message still writes the complete union of operation and
        # result columns. Every extension to an embedded contract must also
        # reach tables already created by the original 187 bridge.
        embedded = {
            "mutation_event": [("factory_model_settings", "operation_body_settings_")],
            "mutation_event_operation_b_0213ddcd748c": [("factory_model_settings_accesses", "")],
            "mutation_receipt": [("project", "result_"), ("factory_model_settings", "result_")],
            "mutation_receipt_result_accesses": [("factory_model_settings_accesses", "")],
        }
        for suffix, sources in embedded.items():
            table = "history_chat_admin_" + suffix
            fresh = (postgres / f"current/history/{table}.sql").read_text()
            upgrade = repair.split(f"ALTER TABLE {table}\n", 1)[1].split(";", 1)[0]
            for source, prefix in sources:
                ddl = (postgres / f"event_replay_history/187_history_{source}.sql").read_text()
                columns = re.findall(r"ADD COLUMN IF NOT EXISTS (\w+ \w+);", ddl)
                self.assertTrue(columns)
                for definition in columns:
                    self.assertIn(prefix + definition, fresh)
                    self.assertIn("ADD COLUMN IF NOT EXISTS " + prefix + definition, upgrade)
            for field in re.findall(r"ADD COLUMN IF NOT EXISTS (\w+)_value ", upgrade):
                checks = re.findall(rf"CHECK\({field}_present [^)]+\)", fresh)
                self.assertEqual(len(checks), 2)
                for check in checks:
                    self.assertIn(check, upgrade)

    def test_migration_paths_match_manifest_on_posix_and_windows(self):
        expected = {
            "event_replay_history/187_history_release.sql",
            "event_replay_history/187_history_question.sql",
        }
        for path_type, root in (
            (PurePosixPath, "/source/crates/factoryd/postgres"),
            (PureWindowsPath, r"C:\source\crates\factoryd\postgres"),
        ):
            with self.subTest(platform=path_type.__name__):
                directory = path_type(root)
                paths = [directory / name for name in expected]
                self.assertEqual(expected, migration_relative_paths(paths, directory))
                # Normalization must preserve the exact file inventory.
                self.assertNotEqual(expected, migration_relative_paths(paths[:1], directory))
                paths.append(directory / "event_replay_history/187_unregistered.sql")
                self.assertNotEqual(expected, migration_relative_paths(paths, directory))

    def test_embedded_scheduler_collection_extension_reaches_existing_admin_receipts(self):
        # Schema compatibility is the requirement here, so compare actual DDL,
        # not Rust source spelling or a second implementation of business logic.
        postgres = ROOT / "crates/factoryd/postgres"
        policy = (postgres / "current/history/history_scheduler_policy.sql").read_text()
        receipt = (postgres / "current/history/history_chat_admin_mutation_receipt.sql").read_text()
        repair = (postgres / "211_chat_admin_intent_order_history.sql").read_text()
        self.assertIn("intent_order_present boolean", policy)
        self.assertIn("result_intent_order_present boolean", receipt)
        self.assertIn(
            "ALTER TABLE history_chat_admin_mutation_receipt\n"
            "    ADD COLUMN IF NOT EXISTS result_intent_order_present boolean;",
            repair,
        )
        self.assertNotRegex(
            re.sub(r"--[^\n]*", "", repair), r"\b(?:UPDATE|DELETE|DROP|INSERT|DEFAULT)\b"
        )

    def test_generated_history_migration_is_registered_and_uses_no_json_columns(self):
        manifest = (SCHEMA / "history_migration.rs").read_text()
        files = re.findall(r'"/postgres/([^"]+)"', manifest)
        self.assertTrue(files)
        directory = ROOT / "crates/factoryd/postgres"
        actual = migration_relative_paths(
            (directory / "event_replay_history").glob("187_*.sql"),
            directory,
        )
        self.assertCountEqual(files, actual)
        self.assertEqual(files[-1], "event_replay_history/187_event_source_guard.sql")
        sql = "".join((ROOT / "crates/factoryd/postgres" / p).read_text() for p in files)
        self.assertNotRegex(sql, r"\b(?:json|jsonb)\b")
        self.assertNotIn("DROP TABLE", sql)
        self.assertIn("history_chat_admin_grant", sql)
        self.assertIn("history_chat_admin_mutation_receipt", sql)


if __name__ == "__main__":
    unittest.main()
