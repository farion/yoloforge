"""Verify completeness and database-specific details without starting services."""

import importlib.util
import json
import re
import sqlite3
import unittest
import xml.etree.ElementTree as ET
from pathlib import Path

HERE = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location("database_generate", HERE / "generate.py")
gen = importlib.util.module_from_spec(spec)
spec.loader.exec_module(gen)
render_spec = importlib.util.spec_from_file_location("database_render", HERE / "render.py")
render = importlib.util.module_from_spec(render_spec)
render_spec.loader.exec_module(render)


class SchemaTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.factory = gen.factory()
        cls.runner = gen.runner()

    def test_artifacts_are_current(self):
        for name, model in (("factory", self.factory), ("runner", self.runner)):
            self.assertEqual(json.loads((HERE / f"{name}.schema.json").read_text()), model)
            self.assertEqual((HERE / f"{name}.laml").read_text(), gen.laml(model))

    def test_laml_global_ids_do_not_collide_with_child_table_names(self):
        for model in (self.factory, self.runner):
            source = gen.laml(model)
            identifiers = re.findall(r"^\s*(?:class |@)(\w+)", source, re.M)
            self.assertEqual(len(identifiers), len(set(identifiers)))

    def test_all_tables_and_columns_are_in_diagram(self):
        for model in (self.factory, self.runner):
            source = gen.laml(model)
            self.assertIn("type: class", source)
            self.assertNotIn("package ", source)
            self.assertNotIn("[REFERENZ]", source)
            tables, relations = render.parse(source)
            self.assertEqual(set(tables), set(model["tables"]))
            for name, table in model["tables"].items():
                self.assertEqual(source.count(f"class {name}("), 1)
                self.assertEqual(len(tables[name]["columns"]), len(table["columns"]))
                for col in table["columns"]:
                    self.assertIn(f"{col['name']}: {gen.uml_type(col)}", source)
            self.assertEqual(
                source.count("@fk_"), sum(len(t["foreign_keys"]) for t in model["tables"].values())
            )
            self.assertEqual(
                len(relations),
                sum(len(t["foreign_keys"]) for t in model["tables"].values())
                + len(gen.logical_relations(model)),
            )
            for _, source, _, _, target, _ in relations:
                self.assertIn(source, tables)
                self.assertIn(target, tables)

    def test_factory_table_inventory_matches_all_sql_sources(self):
        expected = set()
        batches = list(gen.migration_batches(gen.FACTORY_BOOTSTRAP, "initialize", []))
        batches.append(((gen.ROOT / "crates/factoryd/postgres/runtime.sql").read_text(), "runtime"))
        for sql, _ in batches:
            for operation, name in re.findall(
                r"\b(CREATE\s+(?:UNLOGGED\s+)?TABLE|DROP TABLE)\s+(?:IF (?:NOT )?EXISTS\s+)?(\w+)",
                sql,
                re.I,
            ):
                if operation.upper().startswith("CREATE"):
                    expected.add(name)
                else:
                    expected.discard(name)
        self.assertEqual(expected, set(self.factory["tables"]))
        self.assertEqual(len(expected), 408)
        self.assertEqual(sum(t["runtime"] for t in self.factory["tables"].values()), 5)

    def test_later_migrations_and_identity(self):
        tables = self.factory["tables"]
        self.assertEqual(self.factory["version"], 78)
        self.assertFalse(any(name.endswith("_nodes") for name in tables))
        self.assertTrue(
            all(
                c["type"] != "JSONB" and not c.get("json")
                for table in tables.values()
                for c in table["columns"]
            )
        )
        for table in ("projects", "tickets", "commands", "events", "requests", "runtime_bindings"):
            self.assertFalse(
                {"data", "payload", "response"} & {c["name"] for c in tables[table]["columns"]}
            )
        self.assertIn("request_id", {c["name"] for c in tables["session_closures"]["columns"]})
        self.assertTrue(
            next(c for c in tables["session_closures"]["columns"] if c["name"] == "request_id")[
                "not_null"
            ]
        )
        self.assertEqual(
            {c["name"]: c for c in tables["command_results"]["columns"]},
            {c["name"]: c for c in tables["runtime_termination_results"]["columns"]},
        )
        rowid = tables["projects"]["columns"][0]
        self.assertTrue(rowid["identity"])
        self.assertTrue(rowid["not_null"])
        self.assertNotIn("default", rowid)  # BY DEFAULT AS IDENTITY is not a DEFAULT expression
        self.assertEqual(
            tables["archive_blob_chunks"]["primary_key"], ["command_id", "sha256", "offset"]
        )
        self.assertIn(
            {
                "columns": ["command_id", "sha256"],
                "target": "archive_blobs",
                "references": ["command_id", "sha256"],
            },
            tables["archive_blob_chunks"]["foreign_keys"],
        )

    def test_runner_relational_ddl(self):
        tables = self.runner["tables"]
        self.assertEqual(self.runner["version"], 20)
        self.assertEqual(len(tables), 106)
        self.assertNotIn("command_nodes", tables)
        self.assertNotIn("workspace_harness_instructions", tables)
        self.assertNotIn("git_harness_instructions", tables)
        self.assertEqual(sum(len(t["foreign_keys"]) for t in tables.values()), 104)
        self.assertEqual(len(tables["identity"]["columns"]), 3)
        pk = next(c for c in tables["publications"]["columns"] if c["name"] == "command_id")
        self.assertTrue(pk["not_null"])
        self.assertEqual(
            sum(c.get("implicit", False) for t in tables.values() for c in t["columns"]), 104
        )
        for owner in ("workspaces", "target_git_executions"):
            self.assertIn(
                {"columns": ["spec_id"], "target": "workspace_specs", "references": ["spec_id"]},
                tables[owner]["foreign_keys"],
            )

    def test_runner_inventory_matches_executed_sqlite_schema(self):
        # A second parser (SQLite itself), without starting a service or Runner.
        with sqlite3.connect(":memory:") as db:
            db.create_function("runner_publication_blocked", 1, lambda _: 0, deterministic=True)
            db.create_function(
                "runner_merger_publication_eligible", 2, lambda *_: 0, deterministic=True
            )
            db.execute("PRAGMA foreign_keys=ON")
            for sql, _ in gen.runner_batches():
                db.executescript(sql)
            actual = {
                row[0]
                for row in db.execute(
                    "SELECT name FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%'"
                )
            }
            self.assertEqual(actual, set(self.runner["tables"]))
            self.assertEqual(db.execute("PRAGMA user_version").fetchone()[0], 20)
            for name, table in self.runner["tables"].items():
                columns = list(db.execute(f'PRAGMA table_info("{name}")'))
                expected = [c for c in table["columns"] if not c.get("implicit")]
                self.assertEqual(
                    [(c[1], c[2].upper()) for c in columns],
                    [(c["name"], c["type"]) for c in expected],
                    name,
                )
                groups = {}
                for row in db.execute(f'PRAGMA foreign_key_list("{name}")'):
                    groups.setdefault(row[0], {"columns": [], "target": row[2], "references": []})
                    groups[row[0]]["columns"].append(row[3])
                    groups[row[0]]["references"].append(row[4])
                self.assertCountEqual(list(groups.values()), table["foreign_keys"], name)

    def test_sql_reader_handles_nested_and_quoted_commas(self):
        self.assertEqual(
            gen.split_sql("id TEXT, CHECK(x IN ('a,b','c')), PRIMARY KEY(a,b)"),
            ["id TEXT", "CHECK(x IN ('a,b','c'))", "PRIMARY KEY(a,b)"],
        )

    def test_table_renames_update_foreign_keys_and_multi_drop(self):
        tables = {}
        gen.apply_sql(
            tables,
            """CREATE TABLE p(id TEXT PRIMARY KEY);
            CREATE TABLE c(id TEXT PRIMARY KEY,pid TEXT REFERENCES p(id));
            ALTER TABLE p RENAME TO parent;
            CREATE TABLE obsolete(id TEXT); CREATE TABLE old(id TEXT);
            DROP TABLE obsolete,old;""",
            "test",
        )
        self.assertEqual(set(tables), {"parent", "c"})
        self.assertEqual(tables["c"]["foreign_keys"][0]["target"], "parent")

    def test_static_ddl_updates_and_dollar_quoted_bodies(self):
        tables = {}
        gen.apply_sql(
            tables,
            """CREATE TABLE example(id TEXT PRIMARY KEY, old TEXT);
            DO $$ BEGIN RAISE NOTICE 'ALTER TABLE example DROP COLUMN id;'; END $$;
            ALTER TABLE example ADD COLUMN n numeric(20,0), DROP COLUMN old,
                ALTER COLUMN n SET NOT NULL;
            ALTER TABLE example ADD COLUMN IF NOT EXISTS n numeric(20,0);
            CREATE TABLE IF NOT EXISTS example(id TEXT PRIMARY KEY);
            """,
            "test",
        )
        self.assertEqual([c["name"] for c in tables["example"]["columns"]], ["id", "n"])
        self.assertTrue(tables["example"]["columns"][1]["not_null"])
        self.assertEqual(tables["example"]["columns"][1]["type"], "NUMERIC(20,0)")

    def test_migration_call_inventory(self):
        # Every registered relational migration must have actually been visited.
        calls = re.findall(
            r"(\w+)::(migrate\w*)\(&tx\)",
            gen.rust_function(gen.FACTORY_BOOTSTRAP, "initialize"),
        )
        self.assertTrue(calls, "No registered migration calls found in initialize")
        for module, name in calls:
            path = gen.ROOT / "crates/factoryd/src/store" / f"{module}.rs"
            body = gen.rust_function(path, name)
            for included in re.findall(r'include_str!\("([^"]+)"\)', body):
                self.assertIn(
                    str((path.parent / included).resolve().relative_to(gen.ROOT)),
                    self.factory["sources"],
                )

    def test_rendered_svg_keeps_all_attributes_visible(self):
        for name, model in (("factory", self.factory), ("runner", self.runner)):
            svg = ET.parse(HERE / f"{name}.svg")
            ns = "{http://www.w3.org/2000/svg}"
            groups = {g.attrib["id"]: g for g in svg.iter(ns + "g") if "id" in g.attrib}
            for table_name, table in model["tables"].items():
                rendered = {
                    e.text for e in groups["table_" + table_name].iter(ns + "text") if e.text
                }
                self.assertFalse(any("…" in text for text in rendered), (name, table_name))
                for col in table["columns"]:
                    self.assertIn(col["name"], rendered, (name, table_name))
            _, relations = render.parse(gen.laml(model))
            self.assertEqual(
                {key for key, g in groups.items() if g.attrib.get("class") == "edge"},
                {r[0] for r in relations},
            )

    def test_logical_relations_are_distinct_and_evidenced(self):
        for model in (self.factory, self.runner):
            links = gen.logical_relations(model)
            self.assertTrue(
                all(link["evidence"] and link["target_multiplicity"] == "0..1" for link in links)
            )
            self.assertEqual(len(links), 15 if model["component"] == "factoryd" else 8)
        computed = gen.logical_relations(self.runner)[-1]
        self.assertIn("stream/{stream_id}/{ownership_epoch}", computed["label"])
        self.assertIn("not id equality", computed["evidence"])

    def test_svg_adapter_preserves_sql_types(self):
        for model in (self.factory, self.runner):
            for table in model["tables"].values():
                for col in table["columns"]:
                    typ, flags = render.sql_type(gen.uml_type(col))
                    self.assertEqual(typ, col["type"])
                    self.assertIn("NN" if col["not_null"] else "NULL", flags)
                    self.assertEqual("IMPLICIT" in flags, bool(col.get("implicit")))


if __name__ == "__main__":
    unittest.main()
