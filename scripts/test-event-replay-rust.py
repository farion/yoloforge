#!/usr/bin/env python3
"""Service-free checks for the historical schema's modular source layout."""
import hashlib
from pathlib import Path, PurePosixPath, PureWindowsPath
import re
import unittest

from event_replay_rust import schema_files
from event_replay_evolution import existing_columns, migration_files

ROOT = Path(__file__).resolve().parents[1]
SCHEMA = ROOT / "crates/factoryd/src/store/event_replay"


def migration_relative_paths(paths, directory):
    """Match Rust manifest paths independently of the filesystem's separators."""
    return {path.relative_to(directory).as_posix() for path in paths}


def original_lines():
    """Reassemble the generator input using the declared table order."""
    main = (SCHEMA / "schema.rs").read_text().splitlines()
    start = main.index("pub(super) const TABLES: &[Table] = &[")
    end = main.index("];", start)
    lines = main[:start + 1]
    for reference in main[start + 1:end]:
        module, constant = reference.removesuffix(",").split("::")
        domain = (SCHEMA / "schema" / f"{module}.rs").read_text().splitlines()
        prefix = f"pub(super) const {constant}: Table = "
        first = next(i for i, line in enumerate(domain) if line.startswith(prefix))
        last = domain.index("]};", first)
        lines += [domain[first].removeprefix(prefix), *domain[first + 1:last], "]},"]
    schemas = main.index("pub(super) const SCHEMAS: &[Schema] = &[")
    lines += ["];", *main[schemas:main.index("];", schemas) + 1]]
    return lines


class HistoricalSchemaLayoutTests(unittest.TestCase):
    def test_domain_split_preserves_every_current_historical_column_and_table_index(self):
        lines = original_lines()
        additions = [line for line in lines if line.startswith('Column { path:&["checkout_sync"')]
        self.assertEqual(len(additions), 3)
        for field in ('name:"checkout_sync"', 'name:"checkout_sync_state"', 'name:"checkout_sync_error"'):
            self.assertTrue(any(field in line for line in additions), field)
        log_columns = [line for line in lines if '"cross_project_logs"]' in line]
        self.assertCountEqual(log_columns, [
            f'Column {{ path:&[{path}"cross_project_logs"],name:"{prefix}cross_project_logs",kind:Kind::Boolean,source:None,scope:false }},'
            for path, prefix in [("", ""), ('"project",', "project_"), ('"result",', "result_")]
        ])
        prior = [line for line in lines if line not in additions + log_columns]
        # Model details/reasoning add twelve relations and shift domain ranges.
        # Release deferral adds one optional command reference to Direct.
        # Pin the complete current contract, including all older columns, rather
        # than slicing at obsolete pre-addition table indexes.
        self.assertEqual(
            "b3f3728231252cc6ea8904ff5612ed62756b228b343d56344c2749ad54af39d5",
            hashlib.sha256(("\n".join(prior) + "\n").encode()).hexdigest(),
        )
        self.assertEqual(235, sum(line.startswith("Table {") for line in lines))

    def test_checked_in_layout_is_exactly_the_generator_layout_and_under_limit(self):
        outputs = schema_files(original_lines())
        self.assertEqual(80, len(outputs))
        for filename, contents in outputs.items():
            with self.subTest(filename=filename):
                self.assertEqual(contents, (SCHEMA / filename).read_text())
                code = sum(bool(line.strip()) and not line.lstrip().startswith("//")
                           for line in contents.splitlines())
                self.assertLessEqual(code, 800)
        actual = {f"schema/{path.name}" for path in (SCHEMA / "schema").glob("*.rs")}
        self.assertEqual(set(outputs) - {"schema.rs"}, actual)

    def test_domain_ranges_must_cover_all_tables_without_gaps_or_overlap(self):
        lines = original_lines()
        index = next(i for i, line in enumerate(lines) if line.startswith('Schema {name:"Ticket"'))
        for changed in (
            lines[index].replace("start:4", "start:5"),
            lines[index].replace("start:4", "start:3"),
        ):
            with self.subTest(changed=changed):
                invalid = lines.copy()
                invalid[index] = changed
                with self.assertRaises(AssertionError):
                    schema_files(invalid)

    def test_additive_migration_recognizes_existing_optional_table_additions(self):
        columns = existing_columns(ROOT / "crates/factoryd/postgres", 187)
        self.assertIn("state_changed_unix_ms_value", columns["history_ticket"])
        self.assertIn("ticket_state_changed_unix_ms_present", columns["history_task_edit"])
        # Do not recreate deployed relations or their state-time columns.
        ddl = ["version_id bigserial PRIMARY KEY", "state_changed_unix_ms_value numeric(20,0)",
               "new_fact_value text", "CHECK(new_fact_value IS NULL OR length(new_fact_value)>0)"]
        outputs, manifest = migration_files(
            ROOT / "crates/factoryd/postgres", {"history_ticket": ddl}, {},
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
        bridge = (ROOT / "crates/factoryd/src/store/bootstrap/bridge.rs").read_text()
        step = bridge.split("if version == 203 {", 1)[1].split("version = 204", 1)[0]
        self.assertIn("/postgres/204_chat_admin_history.sql", step)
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

    def test_generated_history_migration_is_registered_and_uses_no_json_columns(self):
        manifest = (SCHEMA / "history_migration.rs").read_text()
        files = re.findall(r'"/postgres/([^"]+)"', manifest)
        self.assertTrue(files)
        directory = ROOT / "crates/factoryd/postgres"
        actual = migration_relative_paths(
            (directory / "event_replay_history").glob("187_*.sql"), directory,
        )
        self.assertEqual(set(files), actual)
        sql = "".join((ROOT / "crates/factoryd/postgres" / p).read_text() for p in files)
        self.assertNotRegex(sql, r"\b(?:json|jsonb)\b")
        self.assertNotIn("DROP TABLE", sql)
        self.assertIn("history_chat_admin_grant", sql)
        self.assertIn("history_chat_admin_mutation_receipt", sql)
        bridge = (ROOT / "crates/factoryd/src/store/bootstrap/bridge.rs").read_text()
        self.assertIn("migrate_event_replay_contracts(tx)?", bridge)
        self.assertLess(bridge.index("migrate_event_replay_contracts(tx)?"),
                        bridge.index("188_history_attachments.sql"))


if __name__ == "__main__":
    unittest.main()
