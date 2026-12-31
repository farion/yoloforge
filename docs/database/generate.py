#!/usr/bin/env python3
"""Rebuild physical Factory/Runner ER models from checked-in migrations.

No live database or Factory process is accessed. Uses only Python's stdlib.
The SQL reader deliberately supports only DDL used by these migrations and fails
on unknown table/column alterations rather than silently dropping attributes.
"""

import argparse
import copy
import json
import re
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
FACTORY_BOOTSTRAP = ROOT / "crates/factoryd/src/store/bootstrap.rs"


def unquote(name):
    return name.strip().strip('"')


def split_sql(text):
    parts, start, depth, quote, i = [], 0, 0, None, 0
    while i < len(text):
        ch = text[i]
        if quote:
            if ch == quote:
                if i + 1 < len(text) and text[i + 1] == quote:
                    i += 1
                else:
                    quote = None
        elif ch in "'\"":
            quote = ch
        elif ch == "(":
            depth += 1
        elif ch == ")":
            depth -= 1
        elif ch == "," and depth == 0:
            parts.append(text[start:i].strip())
            start = i + 1
        i += 1
    parts.append(text[start:].strip())
    return [p for p in parts if p]


def close_paren(text, start):
    depth, quote, i = 0, None, start
    while i < len(text):
        ch = text[i]
        if quote:
            if ch == quote:
                if i + 1 < len(text) and text[i + 1] == quote:
                    i += 1
                else:
                    quote = None
        elif ch in "'\"":
            quote = ch
        elif ch == "(":
            depth += 1
        elif ch == ")":
            depth -= 1
            if depth == 0:
                return i
        i += 1
    raise ValueError("Unclosed SQL parenthesis")


def columns(text):
    return [unquote(c) for c in split_sql(text)]


def add_fk(table, cols, target, refs):
    table["foreign_keys"].append({"columns": cols, "target": target, "references": refs})


def column(table, definition):
    match = re.fullmatch(
        r'("[^"]+"|\w+)\s+(NUMERIC\s*\([^)]*\)|DOUBLE PRECISION|BIGSERIAL|SERIAL|BIGINT|TEXT|BYTEA|BOOLEAN|JSONB|INTEGER|SMALLINT|REAL|BLOB)(.*)',
        definition,
        re.I | re.S,
    )
    if not match:
        raise ValueError(f"Unknown column definition: {definition}")
    name, typ, rest = match.groups()
    name = unquote(name)
    primary = bool(re.search(r"\bPRIMARY KEY\b", rest, re.I))
    identity = "AS IDENTITY" in rest.upper()
    col = {
        "name": name,
        "type": typ.upper(),
        "not_null": primary or identity or bool(re.search(r"\bNOT NULL\b", rest, re.I)),
        "sql": definition,
        "identity": identity,
        "generated": "GENERATED ALWAYS AS (" in rest.upper(),
        "json": bool(re.search(r"\bIS JSON\b|json_valid", rest, re.I)),
    }
    if not identity and (
        default := re.search(r"\bDEFAULT\s+(.+?)(?=\s+CHECK\b|$)", rest, re.S | re.I)
    ):
        col["default"] = default[1].strip()
    table["columns"].append(col)
    if primary:
        table["primary_key"].append(name)
    if re.search(r"\bUNIQUE\b", rest, re.I):
        table["unique"].append([name])
    if fk := re.search(r"\bREFERENCES\s+(\w+)\s*\(([^)]+)\)", rest, re.I):
        add_fk(table, [name], fk[1], columns(fk[2]))


def statements(sql):
    """Split SQL without reading commands inside strings, comments or DO bodies."""
    token = re.compile(
        r"--[^\n]*|/\*.*?\*/|\$([A-Za-z_]\w*|)\$.*?\$\1\$|'(?:''|[^'])*'|\"(?:\"\"|[^\"])*\"|;",
        re.S,
    )
    start = 0
    for m in token.finditer(sql):
        if m[0] == ";":
            yield sql[start : m.start()].strip()
            start = m.end()
    if sql[start:].strip():
        yield sql[start:].strip()


def table_entry(table, entry, tables):
    entry = re.sub(r"^CONSTRAINT\s+\w+\s+", "", entry, flags=re.I)
    if key := re.match(r"PRIMARY KEY\s*\(([^)]+)\)", entry, re.I):
        table["primary_key"] = columns(key[1])
    elif key := re.match(r"UNIQUE\s*\(([^)]+)\)", entry, re.I):
        table["unique"].append(columns(key[1]))
    elif fk := re.match(
        r"FOREIGN KEY\s*\(([^)]+)\)\s+REFERENCES\s+(\w+)\s*\(([^)]+)\)", entry, re.I
    ):
        add_fk(table, columns(fk[1]), fk[2], columns(fk[3]))
    elif like := re.fullmatch(r"LIKE\s+(\w+)\s+INCLUDING CONSTRAINTS", entry, re.I):
        # PostgreSQL LIKE copies columns, NOT NULL and CHECK, but no PK/UQ/FKs.
        table["columns"] = copy.deepcopy(tables[like[1]]["columns"])
    elif re.match(r"CHECK\s*\(", entry, re.I):
        pass
    else:
        column(table, entry)


def apply_sql(tables, sql, source):
    sql = re.sub(r"--[^\n]*", "", sql)
    for statement in statements(sql):
        if m := re.match(
            r"CREATE\s+(UNLOGGED\s+)?TABLE\s+(?:IF NOT EXISTS\s+)?(\w+)\s*\(", statement, re.I
        ):
            name = m[2]
            if name in tables and re.match(
                r"CREATE\s+(?:UNLOGGED\s+)?TABLE\s+IF NOT EXISTS\b", statement, re.I
            ):
                continue
            assert name not in tables, name
            table = {
                "name": name,
                "source": source,
                "runtime": bool(m[1]),
                "columns": [],
                "primary_key": [],
                "unique": [],
                "foreign_keys": [],
            }
            end = close_paren(statement, m.end() - 1)
            for entry in split_sql(statement[m.end() : end]):
                table_entry(table, entry, tables)
            tables[name] = table
        elif m := re.match(r"DROP TABLE\s+(?:IF EXISTS\s+)?(.+)", statement, re.I):
            names = re.sub(r"\s+(CASCADE|RESTRICT)\s*$", "", m[1], flags=re.I)
            for name in split_sql(names):
                tables.pop(unquote(name.strip()), None)
        elif m := re.match(r"ALTER TABLE\s+(\w+)\s+(.+)", statement, re.I | re.S):
            table = tables[m[1]]
            for change in split_sql(m[2]):
                if rename := re.fullmatch(r"RENAME TO\s+(\w+)", change, re.I):
                    old, new = table["name"], rename[1]
                    assert new not in tables, new
                    tables[new] = tables.pop(old)
                    table["name"] = new
                    for owner in tables.values():
                        for fk in owner["foreign_keys"]:
                            if fk["target"] == old:
                                fk["target"] = new
                elif add := re.match(
                    r"ADD COLUMN\s+(?:IF NOT EXISTS\s+)?(.+)", change, re.I | re.S
                ):
                    exists = any(c["name"] == unquote(add[1].split()[0]) for c in table["columns"])
                    if not (exists and re.match(r"ADD COLUMN\s+IF NOT EXISTS\b", change, re.I)):
                        column(table, add[1])
                elif drop := re.match(r"DROP COLUMN\s+(?:IF EXISTS\s+)?(\w+)", change, re.I):
                    table["columns"] = [c for c in table["columns"] if c["name"] != drop[1]]
                    table["unique"] = [key for key in table["unique"] if drop[1] not in key]
                elif alt := re.match(r"ALTER COLUMN\s+(\w+)\s+(.+)", change, re.I | re.S):
                    col = next(c for c in table["columns"] if c["name"] == alt[1])
                    action = alt[2].strip()
                    if action.upper() in ("SET NOT NULL", "DROP NOT NULL"):
                        col["not_null"] = action.upper() == "SET NOT NULL"
                    elif default := re.match(r"SET DEFAULT\s+(.+)", action, re.I | re.S):
                        col["default"] = default[1]
                    elif typ := re.match(r"TYPE\s+(\w+)\s+USING\b", action, re.I | re.S):
                        col["type"] = typ[1].upper()
                    else:
                        raise ValueError(f"Unknown ALTER COLUMN: {change}")
                elif re.match(
                    r"ADD\s+(?:CONSTRAINT|PRIMARY KEY|FOREIGN KEY|UNIQUE|CHECK)\b", change, re.I
                ):
                    table_entry(table, re.sub(r"^ADD\s+", "", change, flags=re.I), tables)
                elif re.match(r"DROP CONSTRAINT\b", change, re.I):
                    pass  # Only legacy JSON CHECK constraints are dropped here.
                else:
                    raise ValueError(f"Unknown ALTER TABLE: {m[1]} {change}")


RUST_STRING = r'"(?:\\.|[^"\\])*"'


def rust_function(path, name):
    text = path.read_text()
    masked = re.sub(
        r'r(#+)".*?"\1|' + RUST_STRING + r"|'(?:\\.|[^'\\])'|//[^\n]*|/\*.*?\*/",
        lambda m: " " * len(m[0]),
        text,
        flags=re.S,
    )
    match = re.search(r"\bfn " + name + r"\s*\(", masked)
    if not match:
        raise ValueError(f"Missing function {path}:{name}")
    start = masked.index("{", match.end())
    depth = 1
    for end in range(start + 1, len(masked)):
        depth += (masked[end] == "{") - (masked[end] == "}")
        if depth == 0:
            return text[start + 1 : end]
    raise ValueError(f"Unclosed function {path}:{name}")


def rust_sql(value):
    # Rust's regular string escapes used by the migration SQL.
    return re.sub(
        r'\\(["\\nrt])',
        lambda m: {'"': '"', "\\": "\\", "n": "\n", "r": "\r", "t": "\t"}[m[1]],
        value[1:-1],
    )


def migration_batches(path, function, sources):
    text = rust_function(path, function)
    pattern = (
        r'tx\.execute_batch\(\s*(include_str!\("([^"]+)"\)|'
        + RUST_STRING
        + r")\s*[,)]|(\w+)::(migrate\w*)\(\s*&?tx\s*\)"
    )
    for match in re.finditer(pattern, text):
        if match[3]:
            child = ROOT / "crates/factoryd/src/store" / (match[3] + ".rs")
            yield from migration_batches(child, match[4], sources)
        elif match[2]:
            sql_path = (path.parent / match[2]).resolve()
            relative = str(sql_path.relative_to(ROOT))
            if relative not in sources:
                sources.append(relative)
            yield sql_path.read_text(), relative
        else:
            relative = str(path.relative_to(ROOT))
            if relative not in sources:
                sources.append(relative)
            yield rust_sql(match[1]), relative


def validate(tables):
    for table in tables.values():
        names = [c["name"] for c in table["columns"]]
        assert len(names) == len(set(names)), table["name"]
        assert set(table["primary_key"]) <= set(names), table["name"]
        for fk in table["foreign_keys"]:
            assert fk["target"] in tables, fk
            assert set(fk["columns"]) <= set(names), fk
            assert set(fk["references"]) <= {c["name"] for c in tables[fk["target"]]["columns"]}, fk


def factory():
    path = ROOT / "crates/factoryd/src/store.rs"
    tables, sources = {}, []
    for sql, source in migration_batches(FACTORY_BOOTSTRAP, "initialize", sources):
        apply_sql(tables, sql, source)
    if not tables:
        raise ValueError(
            "No Factory tables found in initialize; current::install uses bootstrap/current.rs"
        )
    runtime = ROOT / "crates/factoryd/postgres/runtime.sql"
    sources.append(str(runtime.relative_to(ROOT)))
    apply_sql(tables, runtime.read_text(), sources[-1])
    for table in tables.values():
        for col in table["columns"]:
            if col["name"] in table["primary_key"]:
                col["not_null"] = True
    validate(tables)
    version = int(re.search(r"SCHEMA_VERSION: u32 = (\d+)", path.read_text())[1])
    return {
        "component": "factoryd",
        "engine": "PostgreSQL 16+",
        "version": version,
        "sources": sources,
        "tables": tables,
    }


def runner_batches():
    path = ROOT / "crates/factory-runner/src/journal/storage.rs"
    source = path.read_text()
    ddl = re.search(r"const SCHEMA_DDL: &str = (" + RUST_STRING + ")", source)[1]
    yield rust_sql(ddl), str(path.relative_to(ROOT))
    for filename in [
        "checkpoints.sql",
        "repositories.sql",
        "operations.sql",
        "observations.sql",
        "harnesses.sql",
        "../hosting.sql",
    ]:
        schema_path = (path.parent / filename).resolve()
        yield schema_path.read_text(), str(schema_path.relative_to(ROOT))
    journal19 = [
        "records.sql",
        "outcomes.rs",
        "command_inputs.sql",
        "executions.rs",
        "execution_legacy_presence.sql",
        "review_evidence.rs",
        "question_receipts.sql",
        "archive_outbox.sql",
        "archive_native.sql",
        "archive_native_children.sql",
        "plan_bindings.sql",
        "plan_bindings_finalize.sql",
        "records_finalize.sql",
        "records_finalize20.sql",
    ]
    for filename in journal19:
        schema_path = path.parent / filename
        sql = schema_path.read_text()
        if schema_path.suffix == ".rs":
            sql = rust_sql(re.search(r"const DDL\s*:\s*&str\s*=\s*(" + RUST_STRING + ")", sql)[1])
        yield sql, str(schema_path.relative_to(ROOT))


def runner():
    tables, sources = {}, []
    for sql, source in runner_batches():
        sources.append(source)
        apply_sql(tables, sql, source)
    for table in tables.values():
        alias = len(table["primary_key"]) == 1 and any(
            c["name"] == table["primary_key"][0] and c["type"] == "INTEGER"
            for c in table["columns"]
        )
        for col in table["columns"]:
            col["not_null"] = "NOT NULL" in col["sql"].upper() or (
                alias and col["name"] in table["primary_key"]
            )
        if not alias:
            table["columns"].insert(
                0,
                {
                    "name": "rowid",
                    "type": "INTEGER",
                    "not_null": True,
                    "implicit": True,
                    "sql": "SQLite implicit rowid",
                },
            )
    validate(tables)
    journal = ROOT / "crates/factory-runner/src/journal.rs"
    version = int(
        re.search(
            r"PRAGMA user_version=(\d+)",
            (journal.parent / "journal/records_finalize20.sql").read_text(),
        )[1]
    )
    return {
        "component": "factory-runner",
        "engine": "SQLite",
        "version": version,
        "sources": sources + [str(journal.relative_to(ROOT))],
        "tables": tables,
    }


def label(table):
    lines = [table["name"] + (" [UNLOGGED / runtime]" if table["runtime"] else "")]
    for col in table["columns"]:
        flags = []
        if col["name"] in table["primary_key"]:
            flags.append("PK")
        if any(col["name"] in fk["columns"] for fk in table["foreign_keys"]):
            flags.append("FK")
        if [col["name"]] in table["unique"]:
            flags.append("UQ")
        flags.append("NN" if col["not_null"] else "NULL")
        for name, flag in (
            ("identity", "IDENTITY"),
            ("generated", "GENERATED"),
            ("json", "JSON"),
            ("implicit", "IMPLICIT"),
        ):
            if col.get(name):
                flags.append(flag)
        lines.append(f"{col['name']}: {col['type']} [{', '.join(flags)}]")
        if "default" in col:
            lines.append("  DEFAULT " + col["default"])
    if len(table["primary_key"]) > 1:
        lines.append("PK(" + ", ".join(table["primary_key"]) + ")")
    for key in table["unique"]:
        if len(key) > 1:
            lines.append("UQ(" + ", ".join(key) + ")")
    for fk in table["foreign_keys"]:
        lines.append("FK(" + ", ".join(fk["columns"]) + ")")
        lines.append("  -> " + fk["target"] + "(" + ", ".join(fk["references"]) + ")")
    return "\\n".join(lines)


def uml_type(col):
    typ = re.sub(r"\W+", "_", col["type"]).strip("_")
    if not col["not_null"]:
        typ += "_NULL"
    if col.get("implicit"):
        typ += "_IMPLICIT"
    return typ


def laml(model):
    tables = model["tables"]
    lines = [
        f"// {model['component']} | {model['engine']} | schema {model['version']}",
        "// One UML class per table; direct associations, no packages or aliases.",
        "settings {",
        "    type: class",
        "    direction: left-to-right",
        "    allow-diagonal: true",
        "    relation-label: near",
        "}",
        "semantics {",
    ]
    for name, table in tables.items():
        heading = [name]
        if table["primary_key"]:
            heading.append("PK: " + ", ".join(table["primary_key"]))
        for key in table["unique"]:
            heading.append("UQ: " + ", ".join(key))
        title = "\\n".join(heading).replace('"', '\\"')
        style = "runtime" if table["runtime"] else "table"
        lines.append(f'    class {name}(label="{title}"; style-classes={style}) <<table>> {{')
        for col in table["columns"]:
            primary = col["name"] in table["primary_key"]
            foreign = any(col["name"] in fk["columns"] for fk in table["foreign_keys"])
            key = (
                "pk_fk"
                if primary and foreign
                else "pk"
                if primary
                else "fk"
                if foreign
                else "column"
            )
            lines.append(
                f"        @attribute_{len(name)}_{name}_{col['name']}(style-classes={key}) {col['name']}: {uml_type(col)}"
            )
        lines.append("    }")
    associations = [
        (name, table, i, fk)
        for name, table in tables.items()
        for i, fk in enumerate(table["foreign_keys"])
    ]
    for name, table, i, fk in associations:
        required = all(
            next(c for c in table["columns"] if c["name"] == col)["not_null"]
            for col in fk["columns"]
        )
        unique = any(
            key and set(key) <= set(fk["columns"])
            for key in [table["primary_key"], *table["unique"]]
        )
        source = "0..1" if unique else "0..*"
        target = "1" if required else "0..1"
        description = ", ".join(fk["columns"]) + " = " + ", ".join(fk["references"])
        lines.append(
            f'    @fk_{name}_{i} {name} "{source}" -- "{target}" {fk["target"]} : {description}'
        )
    for i, rel in enumerate(logical_relations(model)):
        lines.append(f"    // Application relation, no SQL FK: {rel['evidence']}")
        lines.append(
            f'    @logical_{i} {rel["source"]} "{rel["source_multiplicity"]}" -- "{rel["target_multiplicity"]}" {rel["target"]} : LOGICAL {rel["label"]}'
        )
    lines += ["}", "layout {", "}", "styling {"]
    for style, fill, border in (("table", "#172331", "#68a7da"), ("runtime", "#29243a", "#b49ae8")):
        lines += [
            f"    node.{style} {{",
            f'        fill: "{fill}"',
            f'        border-color: "{border}"',
            '        color: "#e5edf5"',
            "        font-size: 13",
            "        padding: 18",
            "    }",
        ]
    for style, color in (("pk", "#76c6ff"), ("fk", "#ffcb77"), ("pk_fk", "#d5b3ff")):
        lines += [f"    member.{style} {{", f'        color: "{color}"', "    }"]
    for i, _ in enumerate(logical_relations(model)):
        lines += [f"    relation[logical_{i}] {{", '        color: "#b49ae8"', "    }"]
    lines += ["    relation {", '        color: "#7295b5"', "        font-size: 11", "    }", "}"]
    return "\n".join(lines) + "\n"


def logical_relations(model):
    """Curated code-backed associations, never presented as SQL constraints."""
    factory_links = [
        ("input_purges", "ticket_id", "tickets", "id", "input_purges.rs", "ticket_id"),
        (
            "intent_input_commands",
            "ticket_id",
            "tickets",
            "id",
            "input_purges.rs",
            "intent_input_commands",
        ),
        (
            "intent_input_commands",
            "command_id",
            "commands",
            "id",
            "input_purges/preparation.rs",
            "known.command_id=c.id",
        ),
        (
            "orchestrators",
            "project_id",
            "projects",
            "id",
            "question_orchestrator.rs",
            "project_id=$1",
        ),
        (
            "orchestrators",
            "stream_id",
            "streams",
            "id",
            "scheduler/capacity.rs",
            "o.stream_id=s.id",
        ),
        (
            "local_project_recovery",
            "command_id",
            "commands",
            "id",
            "scheduler/runner_recovery.rs",
            "c.id=r.command_id",
        ),
        (
            "local_project_recovery",
            "replacement_id",
            "commands",
            "id",
            "scheduler/runner_recovery.rs",
            "new.id.to_string()",
        ),
        (
            "publication_recovery_holds",
            "project_id",
            "projects",
            "id",
            "validation.rs",
            "h.project_id=t.project_id",
        ),
        (
            "publication_recovery_holds",
            "command_id",
            "commands",
            "id",
            "tasks.rs",
            "WHERE command_id=$1",
        ),
        ("task_routing", "ticket_id", "tickets", "id", "routing.rs", "t.id=r.ticket_id"),
        (
            "task_routing",
            "command_id",
            "commands",
            "id",
            "task_history.rs",
            "SELECT command_id FROM task_routing",
        ),
        ("task_title_runs", "ticket_id", "tickets", "id", "routing.rs", "r.ticket_id=t.id"),
        (
            "events",
            "project_id",
            "projects",
            "id",
            "structured_storage/events.rs",
            'value.get("project_id")',
        ),
        (
            "events",
            "ticket_id",
            "tickets",
            "id",
            "structured_storage/events.rs",
            'value.get("ticket_id")',
        ),
        (
            "events",
            "command_id",
            "commands",
            "id",
            "structured_storage/events.rs",
            'value.get("command_id")',
        ),
    ]
    runner_links = [
        ("commands", "stream_id", "workspaces", "stream_id", "journal.rs", "load_workspace"),
        ("publications", "command_id", "commands", "id", "journal.rs", "save_publication"),
        (
            "input_purge_receipt_commands",
            "command_id",
            "commands",
            "id",
            "input_purges.rs",
            "journal.record(item.id)",
        ),
        (
            "input_purge_receipt_commands",
            "root_id",
            "commands",
            "id",
            "input_purges.rs",
            "record.command.session_root() == item.root",
        ),
        (
            "input_purge_receipt_verified",
            "root_id",
            "commands",
            "id",
            "input_purges.rs",
            "receipt.verified_roots.insert(item.root)",
        ),
        (
            "commands",
            "runner_id",
            "identity",
            "runner",
            "journal/schema.rs",
            "saved_runner == runner.to_string()",
        ),
        (
            "input_purge_receipts",
            "runner_id",
            "identity",
            "runner",
            "input_purges.rs",
            "job.runner_id == args.id",
        ),
    ]
    rows = factory_links if model["component"] == "factoryd" else runner_links
    result = []
    base = ROOT / (
        "crates/factoryd/src/store"
        if model["component"] == "factoryd"
        else "crates/factory-runner/src"
    )
    tables = model["tables"]
    for source, cols, target, refs, file, evidence in rows:
        cols, refs = cols.split(","), refs.split(",")
        assert set(cols) <= {c["name"] for c in tables[source]["columns"]}
        assert set(refs) <= {c["name"] for c in tables[target]["columns"]}
        # Rustfmt may wrap a method chain before the dot.
        code = re.sub(r"\n[ \t]+\.", ".", (base / file).read_text())
        assert evidence in code, (file, evidence)
        assert not any(
            fk["columns"] == cols and fk["target"] == target
            for fk in tables[source]["foreign_keys"]
        ), (source, cols)
        table = tables[source]
        unique = any(
            key and set(key) <= set(cols) for key in [table["primary_key"], *table["unique"]]
        )
        result.append(
            {
                "source": source,
                "target": target,
                "source_multiplicity": "0..1" if unique else "0..*",
                "target_multiplicity": "0..1",
                "label": ", ".join(cols) + " = " + ", ".join(refs),
                "evidence": str((base / file).relative_to(ROOT)) + " :: " + evidence,
            }
        )
    if model["component"] == "factory-runner":
        target_git = (ROOT / "crates/factory-runner/src/target_git.rs").read_text()
        assert (
            '"stream/{}/{}"' in target_git
            and 'format!("command/{}", record.command.id)' in target_git
        )
        result.append(
            {
                "source": "commands",
                "target": "target_git_executions",
                "source_multiplicity": "0..*",
                "target_multiplicity": "0..1",
                "label": "id = command/{id} OR stream/{stream_id}/{ownership_epoch}",
                "evidence": "crates/factory-runner/src/target_git.rs :: computed key (not id equality)",
            }
        )
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args()
    for name, model in (("factory", factory()), ("runner", runner())):
        outputs = {
            HERE / f"{name}.schema.json": json.dumps(model, ensure_ascii=False, indent=2) + "\n",
            HERE / f"{name}.laml": laml(model),
        }
        for path, content in outputs.items():
            if args.check:
                if path.read_text() != content:
                    raise SystemExit(
                        f"{path.relative_to(ROOT)} stale; run python3 docs/database/generate.py"
                    )
            else:
                path.write_text(content)
        tables = model["tables"].values()
        print(
            f"{name}: schema {model['version']}, {len(model['tables'])} tables, "
            f"{sum(len(t['columns']) for t in tables)} columns, "
            f"{sum(len(t['foreign_keys']) for t in tables)} foreign keys"
        )


if __name__ == "__main__":
    main()
