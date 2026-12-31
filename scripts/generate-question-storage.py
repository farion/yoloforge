#!/usr/bin/env python3
"""Generate fixed, typed SQL and Rust mappings for the closed native question contract.

This is build-time source generation, not a persisted schema or an object tree.
Every column/relation below has a specific domain meaning. Unknown keys are
rejected by NativeQuestionPayload before the storage adapter is called.
"""

from pathlib import Path
import argparse
import subprocess

ROOT = Path(__file__).resolve().parents[1]
tables = []


def col(path, name=None, kind="Text"):
    return (path.split(".") if path else [], name or path.replace(".", "_"), kind)


def table(name, parent, path, positions, columns, named=False):
    tables.append((name, parent, path.split(".") if path else [], positions, columns, named))
    return len(tables) - 1


root = table(
    "question_native",
    None,
    "",
    [],
    [
        col("id", "native_id_present", "ExternalId"),
        col("sessionID", "native_session_present", "SessionId"),
        col("title"),
        col("description"),
        col("fields", "fields_present", "Marker"),
        col("questions", "legacy_questions_present", "Marker"),
        col("state", "state_present", "Marker"),
        col("state.status", "state_status"),
        col("state.message", "state_message"),
        col("state.answer", "state_answer_present", "Marker"),
        col("metadata", "metadata_present", "Marker"),
        col("metadata.kind", "metadata_kind"),
        col("metadata.tool", "metadata_tool_present", "Marker"),
        col("metadata.tool.id", "metadata_tool_id"),
        col("metadata.tool.messageID", "metadata_tool_message_id"),
        col("metadata.factory_handoff", "factory_handoff_present", "Marker"),
        col("metadata.factory_handoff.intent_id", "handoff_requested_intent_id"),
        col("metadata.direct_intent", "direct_intent_present", "Marker"),
        col("metadata.direct_intent.title", "direct_intent_title"),
        col("metadata.direct_intent.prompt", "direct_intent_prompt"),
        col("metadata.direct_intent.enqueue", "direct_intent_enqueue", "Bool"),
        col("action", "permission_action"),
        col("resources", "resources_present", "Marker"),
        col("save", "save_present", "Marker"),
        col("source", "source_present", "Marker"),
        col("source.type", "source_type"),
        col("source.id", "source_id"),
        col("source.messageID", "source_message_id"),
        col("message"),
        col("ticket_id", "clarification_ticket_id"),
        col("source_command_id", "clarification_source_command"),
        col("stage", "clarification_stage"),
    ],
)
fields = table(
    "question_form_fields",
    root,
    "fields",
    ["field_position"],
    [
        col("key", "field_key"),
        col("type", "field_type"),
        col("title"),
        col("description"),
        col("required", kind="Bool"),
        col("hidden", kind="Bool"),
        col("when", "conditions_present", "Marker"),
        col("format", "string_format"),
        col("minLength", "min_length", "Unsigned"),
        col("maxLength", "max_length", "Unsigned"),
        col("pattern"),
        col("placeholder"),
        col("default", "default_value", "Value"),
        col("options", "options_present", "Marker"),
        col("custom", kind="Bool"),
        col("minimum", kind="Number"),
        col("maximum", kind="Number"),
        col("minItems", "min_items", "Unsigned"),
        col("maxItems", "max_items", "Unsigned"),
        col("url"),
    ],
)
table(
    "question_form_options",
    fields,
    "options",
    ["field_position", "option_position"],
    [col("value", "option_value"), col("label"), col("description")],
)
table(
    "question_form_conditions",
    fields,
    "when",
    ["field_position", "condition_position"],
    [
        col("key", "dependency_key"),
        col("op", "comparison"),
        col("value", "expected_value", "Value"),
    ],
)
table(
    "question_form_default_selections",
    fields,
    "default",
    ["field_position", "selection_position"],
    [col("", "selection")],
)
legacy = table(
    "question_legacy_items",
    root,
    "questions",
    ["question_position"],
    [
        col("header"),
        col("question", "question_text"),
        col("multiple", kind="Bool"),
        col("custom", kind="Bool"),
        col("options", "options_present", "Marker"),
    ],
)
table(
    "question_legacy_options",
    legacy,
    "options",
    ["question_position", "option_position"],
    [col("label"), col("description")],
)
table(
    "question_permission_resources", root, "resources", ["resource_position"], [col("", "resource")]
)
table("question_permission_save_patterns", root, "save", ["pattern_position"], [col("", "pattern")])
answers = table(
    "question_native_answers", root, "state.answer", [], [col("", "answer_value", "Value")], True
)
table(
    "question_native_answer_selections", answers, "", ["selection_position"], [col("", "selection")]
)


def quoted(items):
    return "&[" + ",".join(f'"{item}"' for item in items) + "]"


def key_columns(index):
    _, parent, _, positions, _, named = tables[index]
    keyed = named or (parent is not None and tables[parent][5])
    return ["question_id"] + positions + (["field_key_utf8"] if keyed else [])


def field_columns(name, kind):
    if kind in ("Text", "Bool", "Marker", "Unsigned", "ExternalId", "SessionId"):
        ty = {
            "Text": "bytea",
            "Bool": "boolean",
            "Marker": "boolean",
            "Unsigned": "numeric(20,0)",
            "ExternalId": "boolean",
            "SessionId": "boolean",
        }[kind]
        check = f" CHECK({name} BETWEEN 0 AND 18446744073709551615)" if kind == "Unsigned" else ""
        if kind in ("Marker", "ExternalId", "SessionId"):
            check = f" CHECK({name} IS NULL OR {name})"
        return [f"{name} {ty}{check}"]
    fields = [
        f"{name}_kind text CHECK({name}_kind IN ('text','boolean','signed','unsigned','real','selections'))",
        f"{name}_text_utf8 bytea",
        f"{name}_boolean boolean",
        f"{name}_signed bigint",
        f"{name}_unsigned numeric(20,0) CHECK({name}_unsigned BETWEEN 0 AND 18446744073709551615)",
        f"{name}_real double precision",
    ]
    variants = [
        ("text", "text_utf8"),
        ("boolean", "boolean"),
        ("signed", "signed"),
        ("unsigned", "unsigned"),
        ("real", "real"),
        ("selections", None),
        (None, None),
    ]
    alternatives = []
    for tag, active in variants:
        clauses = [f"{name}_kind='{tag}'" if tag else f"{name}_kind IS NULL"]
        for suffix in ["text_utf8", "boolean", "signed", "unsigned", "real"]:
            clauses.append(f"{name}_{suffix} IS {'NOT ' if suffix == active else ''}NULL")
        alternatives.append("(" + " AND ".join(clauses) + ")")
    fields.append("CHECK(" + " OR ".join(alternatives) + ")")
    return fields


required = {
    "question_form_fields": ["field_key", "field_type"],
    "question_form_options": ["option_value"],
    "question_form_conditions": ["dependency_key", "comparison", "expected_value_kind"],
    "question_form_default_selections": ["selection"],
    "question_legacy_options": ["label"],
    "question_permission_resources": ["resource"],
    "question_permission_save_patterns": ["pattern"],
    "question_native_answers": ["answer_value_kind"],
    "question_native_answer_selections": ["selection"],
}


rust = [
    "// Generated by scripts/generate-question-storage.py. Fixed domain mappings.",
    "use super::{Column,Kind,Table};",
    "pub(super) const TABLES: &[Table] = &[",
]
sql = ["-- Generated fixed native question relations; no generic object/array storage."]
for index, (name, parent, path, positions, columns, named) in enumerate(tables):
    parent_rust = "None" if parent is None else f"Some({parent})"
    rust.append(
        f'Table {{name:"{name}",parent:{parent_rust},path:{quoted(path)},'
        f"positions:{quoted(positions)},named:{str(named).lower()},columns:&["
    )
    for path, cname, kind in columns:
        rust.append(f'Column {{path:{quoted(path)},name:"{cname}",kind:Kind::{kind}}},')
    rust.append("]},")
    ddl = ['question_id text COLLATE "C" NOT NULL']
    ddl.extend(f"{p} bigint NOT NULL CHECK({p}>=0)" for p in positions)
    keys = key_columns(index)
    if "field_key_utf8" in keys:
        ddl.append("field_key_utf8 bytea NOT NULL")
    for _, cname, kind in columns:
        ddl.extend(field_columns(cname, kind))
    for column in required.get(name, []):
        for i, declaration in enumerate(ddl):
            if declaration.startswith(column + " "):
                ddl[i] = (
                    declaration.replace(" CHECK", " NOT NULL CHECK", 1)
                    if " CHECK" in declaration
                    else declaration + " NOT NULL"
                )
                break
        else:
            raise AssertionError((name, column))
    if name == "question_form_fields":
        choices = ",".join(
            f"convert_to('{v}','UTF8')"
            for v in ["string", "number", "integer", "boolean", "multiselect", "external"]
        )
        ddl.append(f"CHECK(field_type IN ({choices}))")
    if name == "question_form_conditions":
        ddl.append("CHECK(comparison IN (convert_to('eq','UTF8'),convert_to('neq','UTF8')))")
        ddl.append("CHECK(expected_value_kind<>'selections')")
    if name == "question_native":
        ddl.extend(
            [
                "CHECK((source_present IS NOT NULL)=(source_type IS NOT NULL))",
                "CHECK((source_present IS NOT NULL)=(source_id IS NOT NULL))",
                "CHECK((source_present IS NOT NULL)=(source_message_id IS NOT NULL))",
                "CHECK(source_type=convert_to('tool','UTF8'))",
                "CHECK((direct_intent_present IS NOT NULL)=(direct_intent_title IS NOT NULL))",
                "CHECK((direct_intent_present IS NOT NULL)=(direct_intent_prompt IS NOT NULL))",
                "CHECK((direct_intent_present IS NOT NULL)=(direct_intent_enqueue IS NOT NULL))",
                "CHECK(metadata_present IS NOT NULL OR (direct_intent_present IS NULL AND factory_handoff_present IS NULL AND metadata_kind IS NULL AND metadata_tool_present IS NULL))",
                "CHECK((metadata_tool_present IS NOT NULL)=(metadata_tool_id IS NOT NULL))",
                "CHECK((metadata_tool_present IS NOT NULL)=(metadata_tool_message_id IS NOT NULL))",
                "CHECK((state_present IS NOT NULL)=(state_status IS NOT NULL))",
                "CHECK(state_status IN (convert_to('pending','UTF8'),convert_to('answered','UTF8'),convert_to('cancelled','UTF8')))",
                "CHECK((state_answer_present IS NOT NULL)=COALESCE(state_status=convert_to('answered','UTF8'),false))",
                "CHECK(state_message IS NULL OR COALESCE(state_status=convert_to('cancelled','UTF8'),false))",
                "CHECK(handoff_requested_intent_id IS NULL OR factory_handoff_present IS NOT NULL)",
            ]
        )
    ddl.append(f"PRIMARY KEY({','.join(keys)})")
    parent_keys = ["question_id"] if parent is None else key_columns(parent)
    target = "questions" if parent is None else tables[parent][0]
    target_keys = ["id"] if parent is None else parent_keys
    ddl.append(
        f"FOREIGN KEY({','.join(parent_keys)}) REFERENCES {target}({','.join(target_keys)}) ON DELETE CASCADE"
    )
    sql.append(f"CREATE TABLE IF NOT EXISTS {name} (\n    " + ",\n    ".join(ddl) + "\n);")
rust.append("];")
sql.append(r"""
-- SQL text is a display/search value only. The original UTF-8 bytes stay in
-- their authoritative columns. Match whole hex pairs, so a literal "\000"
-- and byte boundaries cannot be mistaken for a NUL byte.
CREATE OR REPLACE FUNCTION factory_native_text(value bytea) RETURNS text
LANGUAGE sql IMMUTABLE STRICT PARALLEL SAFE AS $$
    SELECT convert_from(decode(regexp_replace(encode(value,'hex'),'00|(..)','\1','g'),'hex'),'UTF8')
$$;
CREATE INDEX IF NOT EXISTS question_native_clarification
    ON question_native(clarification_ticket_id,clarification_source_command,clarification_stage,question_id);
CREATE INDEX IF NOT EXISTS question_native_permission
    ON question_native(permission_action,question_id);
""")
parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("--check", action="store_true")
args = parser.parse_args()
outputs = {
    ROOT / "crates/factoryd/src/store/question_payloads/schema.rs": subprocess.run(
        ["rustfmt", "--edition", "2021"],
        input="\n".join(rust) + "\n",
        text=True,
        stdout=subprocess.PIPE,
        check=True,
        cwd=ROOT,
    ).stdout,
    ROOT / "crates/factoryd/postgres/076_question_payloads.sql": "\n".join(sql).rstrip() + "\n",
}
for path, content in outputs.items():
    if args.check:
        if path.read_text() != content:
            raise SystemExit(
                f"{path.relative_to(ROOT)} stale; run scripts/generate-question-storage.py"
            )
    else:
        path.parent.mkdir(exist_ok=True)
        path.write_text(content)
