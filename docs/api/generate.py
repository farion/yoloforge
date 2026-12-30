#!/usr/bin/env python3
"""Generate the Factory HTTP inventory and wire schemas from Rust (stdlib only).

Deliberately preserves unconstrained JSON where handlers return dynamic values.
Run --check in CI to detect route, DTO and documentation drift.
"""
import argparse
import copy
import json
import re
from functools import lru_cache
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
DEFS = {}
SOURCES = {}
SCHEMAS = {}
ALIASES = {}
STORE_RETURNS = {}
INCLUDED_BY = {}


def split(text, delimiter=","):
    """Split Rust lists at top level, respecting attributes and generic types."""
    parts, start, stack, quoted, escape = [], 0, [], False, False
    for i, char in enumerate(text):
        if quoted:
            if char == '"' and not escape:
                quoted = False
            escape = char == "\\" and not escape
            continue
        if char == '"':
            quoted = True
        elif char in "({[<":
            stack.append(char)
        elif char in ")}]>":
            if stack:
                stack.pop()
        elif char == delimiter and not stack:
            parts.append(text[start:i].strip())
            start = i + 1
    parts.append(text[start:].strip())
    return [p for p in parts if p]


@lru_cache(maxsize=32)
def masked_literals(text):
    # Mask Rust raw strings before counting delimiters; examples contain JSON/braces.
    # A file is scanned for many signatures/definitions. Mask it once, not once
    # per delimiter pair; bound retention independently of repository size.
    return re.sub(r'''r(#+)".*?"\1|"(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])' '''.strip(), lambda m: " " * len(m[0]), text, flags=re.S)


def closing(text, start, left="{", right="}"):
    text = masked_literals(text)
    depth, quoted, escape = 0, False, False
    for i in range(start, len(text)):
        char = text[i]
        if quoted:
            if char == '"' and not escape:
                quoted = False
            escape = char == "\\" and not escape
            continue
        if char == '"':
            quoted = True
        elif char == left:
            depth += 1
        elif char == right:
            depth -= 1
            if depth == 0:
                return i
    raise ValueError(f"Unclosed {left}: {text[start:start+100]}")


def clean(text):
    text = re.sub(r'''r(#+)".*?"\1|"(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])'|//[^\n]*''', lambda m: "" if m[0].startswith("//") else m[0], text, flags=re.S)
    while m := re.search(r"#\[cfg\(test\)\]\s*mod \w+\s*\{", text):
        end = closing(text, m.end() - 1)
        text = text[:m.start()] + text[end + 1:]
    return text


def module(path):
    if path in INCLUDED_BY:
        return module(INCLUDED_BY[path])
    if "factory-core" in str(path):
        return "core." + ("" if path.stem == "lib" else path.stem + ".")
    if "factory-protocol" in str(path):
        return "protocol." + ("" if path.stem == "lib" else path.stem + ".")
    rel = path.relative_to(ROOT / "crates/factoryd/src").with_suffix("")
    return "http." + ("" if rel.parts == ("lib",) else ".".join(rel.parts) + ".")


def load():
    masked_literals.cache_clear()
    wire_module.cache_clear()
    INCLUDED_BY.clear()
    for crate in ("factory-core", "factory-protocol", "factoryd"):
        source_root = ROOT / "crates" / crate / "src"
        for path in source_root.rglob("*.rs"):
            for name in re.findall(r'include!\("([^"]+\.rs)"\)', path.read_text(encoding="utf-8")):
                included = (path.parent / name).resolve()
                if included.is_relative_to(source_root) and included.is_file():
                    INCLUDED_BY[included] = path
    for path in sorted((ROOT / "crates/factoryd/src").rglob("*.rs")):
        if path.name != "store.rs" and "store" not in path.parts:
            continue
        text = clean(path.read_text(encoding="utf-8"))
        for m in re.finditer(r"pub(?:\([^)]*\))?\s+fn (\w+)\s*\(", text):
            end = closing(text, m.end() - 1, "(", ")")
            signature = text[m.end():end]
            if "&self" not in signature:
                continue
            ret = re.match(r"\s*->\s*Result\s*<", text[end + 1:])
            if ret:
                start = end + 1 + ret.end() - 1
                finish = closing(text, start, "<", ">")
                STORE_RETURNS[m[1]] = (split(text[start + 1:finish])[0], path)
    for crate in ("factory-core", "factory-protocol", "factoryd"):
        for path in sorted((ROOT / "crates" / crate / "src").rglob("*.rs")):
            if crate == "factoryd" and ("store" in path.parts or "database" in path.parts):
                continue
            text = clean(path.read_text(encoding="utf-8"))
            SOURCES[path] = text
            for alias in re.finditer(r"pub type (\w+)\s*=\s*([^;]+);", text):
                ALIASES[module(path) + alias[1]] = (alias[2], path)
            for m in re.finditer(r"((?:#\[[^\n]*\]\s*)*)(?:pub(?:\([^)]*\))?\s+)?(struct|enum)\s+(\w+)\s*([({])", text):
                attrs, kind, name, opening = m.groups()
                if name == "macro_rules":
                    continue
                start = m.end() - 1
                end = closing(text, start, opening, "}" if opening == "{" else ")")
                key = module(path) + name
                DEFS[key] = (kind, attrs, text[start + 1:end], opening, path)
    for name in re.findall(r"id!\((\w+)\)", (ROOT / "crates/factory-core/src/lib.rs").read_text(encoding="utf-8")):
        SCHEMAS["core." + name] = {"type": "string", "format": "uuid"}
    SCHEMAS["core.Revision"] = {"type": "integer", "minimum": 0}
    # TicketState is generated at build time, not independently declared in
    # Rust source. The HTTP schema must consume the very same state contract.
    states = [line.split("\t") for line in (ROOT / "shared/intent-states.tsv").read_text(encoding="utf-8").splitlines()
              if line and not line.startswith("#")]
    SCHEMAS["core.TicketState"] = {
        "type": "string",
        "description": "Canonical Intent business state. routing_note is explanatory only.",
        "enum": [row[0] for row in states],
        "x-intent-state-contract": [
            {"code": row[0], "overview": row[3], "labels": {"de": row[4], "en": row[5]},
             "actions": row[6].split(",")} for row in states
        ],
    }


@lru_cache(maxsize=128)
def wire_module(path):
    text = path.read_text(encoding="utf-8")
    alias = re.search(r"\b(\w+)\s+as\s+wire\b", text)
    name = alias[1] if alias else "project_sync"
    if name == "self":
        parent = re.search(r"factory_protocol::(\w+)::\{\s*self\s+as\s+wire\b", text)
        name = parent[1] if parent else "project_sync"
    return name


def resolve(name, path):
    if name.startswith(("self::", "super::")):
        scope = module(path).rstrip(".").split(".")
        # lib.rs/mod.rs represent the containing module, not a child module.
        if path.stem == "mod":
            scope.pop()
        while name.startswith("super::"):
            scope.pop()
            name = name[7:]
        name = name.removeprefix("self::")
        name = ".".join(scope) + "." + name.replace("::", ".")
    if name.startswith("crate::"):
        prefix = "core." if "factory-core" in str(path) else "protocol." if "factory-protocol" in str(path) else "http."
        name = prefix + name[7:].replace("::", ".")
    name = name.replace("factory_core::", "core.").replace("factory_protocol::", "protocol.")
    # `wire` is a local Rust alias, not a global alias for project_sync.
    # Project Engineer validation has its own protocol and must retain it.
    if "wire::" in name:
        name = name.replace("wire::", f"protocol.{wire_module(path)}.")
    name = name.replace("::", ".")
    if name in DEFS or name in SCHEMAS or name in ALIASES:
        return name
    local = module(path) + name
    if local in DEFS or local in SCHEMAS or local in ALIASES:
        return local
    # crate::Type can refer to a public re-export from a child module. Keep
    # qualified child-module paths strict so a misspelled module cannot match.
    if name.count(".") == 1 and name.split(".")[0] in ("protocol", "core", "http"):
        root, short = name.split(".")
        exported = [key for key in (*DEFS, *SCHEMAS, *ALIASES)
                    if key.startswith(root + ".") and key.endswith("." + short)]
        exported = list(dict.fromkeys(exported))
        if len(exported) == 1:
            return exported[0]
    # Common public re-exports from the protocol/core crate.
    candidates = [k for k in (*DEFS, *SCHEMAS, *ALIASES) if k.endswith("." + name)]
    candidates = list(dict.fromkeys(candidates))
    for prefix in ("protocol.", "core."):
        preferred = [k for k in candidates if k.startswith(prefix)]
        if len(preferred) == 1:
            return preferred[0]
    if len(candidates) == 1:
        return candidates[0]
    return None


def schema(typ, path):
    typ = typ.strip()
    if typ.startswith("Option<"):
        return {"anyOf": [schema(typ[7:-1], path), {"type": "null"}]}
    if typ.startswith(("Vec<", "BTreeSet<", "HashSet<")):
        return {"type": "array", "items": schema(typ[typ.index("<") + 1:-1], path)}
    if re.match(r"(?:\w+::)*(BTreeMap|HashMap)<", typ):
        args = split(typ[typ.index("<") + 1:-1])
        return {"type": "object", "additionalProperties": schema(args[-1], path)}
    if typ.startswith("["):
        return {"type": "array", "items": schema(typ[1:].split(";")[0], path)}
    if typ.startswith("("):
        if typ == "()":
            return {"type": "null"}
        items = [schema(t, path) for t in split(typ[1:-1])]
        return {"type": "array", "prefixItems": items, "minItems": len(items), "maxItems": len(items)}
    if typ in ("String", "str", "PathBuf", "IpAddr", "std::net::IpAddr", "SocketAddr", "Uuid"):
        return {"type": "string"}
    if typ in ("Value", "serde_json::Value"):
        return {}
    if typ == "bool":
        return {"type": "boolean"}
    if re.fullmatch(r"[ui](8|16|32|64|128|size)", typ):
        return {"type": "integer", **({"minimum": 0} if typ.startswith("u") else {})}
    if typ in ("f32", "f64"):
        return {"type": "number"}
    key = resolve(typ, path)
    if key:
        build_schema(key)
        return {"$ref": "#/components/schemas/" + key}
    raise ValueError(f"Unknown wire type {typ!r} in {path}; add an explicit schema mapping")


def fields(body, attrs, path):
    props, required, flattened = {}, [], []
    for field in split(body):
        m = re.search(r"(?:pub(?:\([^)]*\))?\s+)?(\w+)\s*:\s*(.+)$", re.sub(r"#\[[^]]*\]", "", field), re.S)
        if not m:
            raise ValueError(f"Unsupported field in {path}: {field}")
        name, typ = m.groups()
        rename = re.search(r'\brename\s*=\s*"([^"]+)"', field)
        if rename:
            name = rename[1]
        value = schema(typ, path)
        if "serde(flatten" in field:
            flattened.append(value)
            continue
        props[name] = value
        if not typ.startswith("Option<") and "default" not in field and "default" not in attrs:
            required.append(name)
    result = {"type": "object", "properties": props}
    if required:
        result["required"] = required
    if "deny_unknown_fields" in attrs:
        result["additionalProperties"] = False
    if flattened:
        result = {"allOf": [result, *flattened]}
    return result


def build_schema(key):
    if key in SCHEMAS:
        return
    SCHEMAS[key] = {}  # recursive types
    if key in ALIASES:
        typ, path = ALIASES[key]
        SCHEMAS[key] = schema(typ, path)
        return
    kind, attrs, body, opening, path = DEFS[key]
    if kind == "struct":
        result = schema(re.sub(r"^pub\s+", "", body), path) if opening == "(" else fields(body, attrs, path)
    else:
        variants = []
        tag = re.search(r'\btag\s*=\s*"([^"]+)"', attrs)
        content = re.search(r'\bcontent\s*=\s*"([^"]+)"', attrs)
        for variant in split(body):
            bare = re.sub(r"#\[[^]]*\]", "", variant).strip()
            m = re.match(r"(\w+)\s*(.*)", bare, re.S)
            name, payload = m.groups()
            rename = re.search(r'\brename\s*=\s*"([^"]+)"', variant)
            if rename:
                name = rename[1]
            elif 'rename_all = "snake_case"' in attrs:
                name = re.sub(r"(?<!^)(?=[A-Z])", "_", name).lower()
            if payload.startswith("{"):
                value = fields(payload[1:-1], "", path)
            elif payload.startswith("("):
                value = schema(payload[1:-1], path)
            else:
                value = None
            if "untagged" in attrs:
                variants.append(value or {"type": "null"})
            elif tag:
                obj = {"type": "object", "properties": {tag[1]: {"const": name}}, "required": [tag[1]]}
                if value:
                    if content:
                        obj["properties"][content[1]] = value
                        obj["required"].append(content[1])
                    else:
                        obj["properties"].update(value.get("properties", {}))
                        obj["required"].extend(value.get("required", []))
                variants.append(obj)
            elif value:
                variants.append({"type": "object", "properties": {name: value}, "required": [name], "additionalProperties": False})
            else:
                variants.append({"type": "string", "const": name})
        result = {"oneOf": variants}
        if all(v.get("type") == "string" for v in variants):
            result = {"type": "string", "enum": [v["const"] for v in variants]}
    result["x-rust-source"] = path.relative_to(ROOT).as_posix()
    SCHEMAS[key] = result


def routes(path):
    text = SOURCES[path]
    for m in re.finditer(r'\.route\(\s*"([^"]+)"\s*,', text):
        end = closing(text, m.start() + len(".route"), "(", ")")
        for method, handler in re.findall(r"\b(get|post|put|patch|delete)\(\s*([\w:]+)\s*\)", text[m.end():end]):
            # Axum's catch-all marker is routing syntax, not part of an
            # OpenAPI parameter name.
            yield re.sub(r"\{\*(\w+)\}", r"{\1}", m[1]), method, handler


def handler_source(handler, route_file):
    parts = handler.split("::")
    name = parts[-1]
    if len(parts) > 1:
        base = ROOT / "crates/factoryd/src"
        path = base.joinpath(*parts[:-1]).with_suffix(".rs")
    else:
        path = route_file
    choices = [path, path.with_suffix("") / "mod.rs", route_file.with_suffix("").joinpath(*parts[:-1]).with_suffix(".rs"),
               *(ROOT / "crates/factoryd/src" / name for name in
                  ("lib.rs", "runner_registration.rs", "access.rs", "work_routes.rs", "work_routes/receive.rs", "live.rs"))]
    scopes = {module(choice) for choice in choices}
    choices.extend(included for included in INCLUDED_BY if module(included) in scopes)
    visited = set()
    for path in choices:
        if path in visited:
            continue
        visited.add(path)
        text = SOURCES.get(path, "")
        m = re.search(r"\basync fn " + name + r"\s*\(", text)
        if m:
            end = closing(text, m.end() - 1, "(", ")")
            start = text.index("{", end)
            return path, text[m.end():end], text[start:closing(text, start) + 1]
        for reexport in re.finditer(r"\buse\s+(\w+)::" + re.escape(name) + r"\s*;", text):
            child = reexport[1]
            explicit = re.search(r'#\[path\s*=\s*"([^"]+)"\]\s*mod\s+' + re.escape(child) + r"\s*;", text)
            choices.append(path.parent / explicit[1] if explicit
                           else path.with_suffix("") / f"{child}.rs")
    raise ValueError(f"Missing handler: {handler}")


def response(value, description="Success", media="application/json"):
    return {"description": description, "content": {media: {"schema": value}}}


def document(gateway=False):
    protocol = re.search(r"pub const PROTOCOL_VERSION: u16 = (\d+);",
                         (ROOT / "crates/factory-protocol/src/lib.rs").read_text())[1]
    route_file = ROOT / "crates/factoryd/src" / ("model_gateway.rs" if gateway else "http_router.rs")
    doc = {
        "openapi": "3.1.0",
        "info": {
            "title": "YoloForge " + ("Model Gateway" if gateway else "Factory API"),
            "version": re.search(r'version = "([^"]+)"', (ROOT / "Cargo.toml").read_text())[1],
            "description": (
                "Provider-compatible model proxy hosted by factoryd. Requires a model key or authorized runner credential, not an operator token. No x-factory-protocol header."
                if gateway else
                f"Factory control API, runner protocol, SSE and MCP relay. All non-public control requests require Bearer credentials and x-factory-protocol: {protocol}. Admin has full access; operators cannot access /v1/devices or /v1/runners; runner devices are limited to registration and their own runner prefix. Mutations use request_id and expected revisions where specified by their DTO. Dynamic responses are intentionally unconstrained; see x-rust-handler and linked source."
            ),
        },
        "servers": [{"url": "http://127.0.0.1:8080", "description": "Local server / SSH tunnel; adjust to your deployment"}],
        "security": [{"ModelKey" if gateway else "FactoryToken": []}],
        "paths": {},
        "components": {"securitySchemes": {
            "ModelKey" if gateway else "FactoryToken": {"type": "http", "scheme": "bearer", "description": "Model key or runner device token" if gateway else "Factory admin token or issued device token"}
        }, "schemas": {}},
    }
    for path, method, handler in routes(route_file):
        file, signature, body = handler_source(handler, route_file)
        public = path in ("/healthz", "/mcp-oauth/callback", "/mcp-oauth/client.json")
        relay = path.startswith("/mcp-runtime/")
        knowledge_runtime = path.startswith("/project-knowledge-runtime/")
        values_runtime = path.startswith(("/values-runtime/", "/runner-diagnostics-runtime/"))
        if knowledge_runtime:
            doc["components"]["securitySchemes"]["ProjectKnowledgeGrant"] = {
                "type": "http", "scheme": "bearer", "description": "Read-only grant bound to the current Factory command and Runner registration"}
        if values_runtime:
            doc["components"]["securitySchemes"]["SettingsValuesRunGrant"] = {
                "type": "http", "scheme": "bearer", "description": "Grant bound to the active Factory command, role, project and Runner registration"}
        parameters = []
        path_names = re.findall(r"{(\w+)}", path)
        path_types = []
        if extractor := re.search(r"Path<", signature):
            end = closing(signature, extractor.end() - 1, "<", ">")
            typ = signature[extractor.end():end].strip()
            path_types = split(typ[1:-1]) if typ.startswith("(") else [typ]
        for i, name in enumerate(path_names):
            value = schema(path_types[i], file) if i < len(path_types) else {"type": "string"}
            parameters.append({"name": name, "in": "path", "required": True, "schema": value})
        if not gateway and not public and not relay and not knowledge_runtime and not values_runtime:
            parameters.append({"name": "x-factory-protocol", "in": "header", "required": True, "schema": {"type": "string", "enum": [protocol], "default": protocol}})
        if any(marker in body for marker in (
            "runner_access(", "current_runner_registration(", "runner_queue::receive(", "receive_commands(",
            "receive_catalog(", "receive_session_interrupts(",
        )):
            parameters.append({"name": "x-factory-runner-registration", "in": "header", "required": True, "schema": {"type": "string", "format": "uuid"}, "description": "Current registration ID from runner registration; invalidated by re-registration."})
        for query in re.findall(r"Query<([^>]+)>", signature):
            key = resolve(query, file)
            if not key:
                raise ValueError(f"Unknown query {query} in {handler}")
            build_schema(key)
            obj = SCHEMAS[key]
            for name, value in obj.get("properties", {}).items():
                # Optional query values are omitted, not encoded as JSON null.
                value = copy.deepcopy(value)
                if "anyOf" in value:
                    value = value["anyOf"][0]
                parameters.append({"name": name, "in": "query", "required": name in obj.get("required", []), "schema": value})
        op = {
            "operationId": method + "_" + re.sub(r"\W+", "_", path).strip("_"),
            "tags": [handler.rsplit("::", 1)[0] if "::" in handler else path.split("/")[2] if path.startswith("/v1/") else "health"],
            "summary": handler.split("::")[-1].replace("_", " ").capitalize(),
            "description": f"Implemented by `{handler}` in `{file.relative_to(ROOT).as_posix()}`.",
            "x-rust-handler": handler,
            "x-rust-source": file.relative_to(ROOT).as_posix(),
            "parameters": parameters,
            "responses": {"200": response({}, "Handler-specific JSON value; consult linked implementation.")},
        }
        if knowledge_runtime:
            op["security"] = [{"ProjectKnowledgeGrant": []}]
        if values_runtime:
            op["security"] = [{"SettingsValuesRunGrant": []}]
        returned = re.search(r"db_call\([^;]*?move\s*\|\|\s*(?:app\.)?store\s*\.\s*(\w+)\s*\(", body, re.S)
        if not returned and "runner_queue::receive(" in body:
            returned = re.search(r"runner_queue::receive\(.*?\bstore\.(\w+)\s*\(", body, re.S)
        if returned and returned[1] in STORE_RETURNS:
            typ, source = STORE_RETURNS[returned[1]]
            op["responses"]["200"] = response(schema(typ, source))
        if constructor := re.search(r"\bJson\(\s*([A-Z]\w*)\s*\{", body):
            op["responses"]["200"] = response(schema(constructor[1], file))
        known_responses = {
            "model_routes::catalog_changes": "factory_protocol::models::CatalogState",
            "releases::next_validation": "Option<factory_protocol::project_checks::Job>",
            "register": "Registration", "heartbeat": "Registration",
            "snapshot": "Snapshot", "desktop_snapshot": "Snapshot",
            "desktop::clients": "Vec<ClientPresence>",
            "desktop::instances": "Vec<OpenCodeInstance>",
            "project_sync_routes::local_targets": "factory_protocol::project_sync::TargetPage",
            "project_sync_routes::merger_git_log": "factory_protocol::project_sync::MergerGitLog",
            "project_sync_routes::status": "factory_protocol::project_sync::StatusView",
            "indexed_desktop_view": "factory_protocol::desktop_reads::ViewResponse",
            "indexed_desktop_view_json": "factory_protocol::desktop_reads::ViewResponse",
            "settings_values::factory_list": "factory_protocol::settings_values::Catalog",
            "settings_values::project_list": "factory_protocol::settings_values::Catalog",
            "settings_values::issue": "Option<factory_protocol::settings_values::RunGrant>",
            "file_preview::read": "factory_protocol::file_preview::Preview",
            "file_preview::poll": "Option<factory_protocol::file_preview::Job>",
            "file_preview::report": "bool",
            "model_routes::usage": "Vec<factory_protocol::provider_usage::ProviderUsage>",
            "work_routes::pending_session_interrupts": "Vec<CommandId>",
        }
        if handler in known_responses:
            op["responses"]["200"] = response(schema(known_responses[handler], file))
        if handler == "work_routes::pending_session_interrupts":
            op["description"] += " Independent cancellation lane. Waits up to 20 seconds for pending command IDs, waking on committed runner work; preserves queued prompts."
        if handler == "depart" and method == "delete" and path == "/v1/runners/{id}/registrations/{registration}":
            op["responses"] = {"204": {"description": "No content"}}
            op["responses"]["400"] = response(schema("ApiError", file), "Invalid runner or registration ID")
        if handler == "indexed_intent_context":
            op.setdefault("parameters", []).append({"in":"header","name":"If-None-Match",
                "schema":{"type":"string"},"description":"ETag of the last complete Intent document."})
            op["responses"]["200"] = response({"oneOf":[schema("IntentContext", file),schema("IntentDocument", file)]},
                "Complete Intent document for complete=true, otherwise a context page.")
            op["responses"]["304"] = {"description":"The complete Intent document is unchanged."}
        if handler == "archive_routes::runner_read":
            op.setdefault("parameters", []).append({"in": "header", "name": "x-factory-archive-bodies",
                "schema": {"const": "1"}, "description": "Request reusable message IDs, body sequences and SHA-256 fingerprints of the previous chat turn."})
            op["responses"]["200"] = response({"oneOf": [schema("ArchivePage", file),
                schema("factory_core::conversation_order::BodyInventory", file)]},
                "Archive page or, with x-factory-archive-bodies: 1 echoed, a session-scoped body inventory.")
        if handler == "project_knowledge_tool::issue":
            op["responses"]["200"] = response(schema("Option<factory_protocol::project_knowledge::Grant>", file), "Command-scoped read grant, or null when unavailable")
        if knowledge_runtime:
            op["responses"]["200"] = response(schema("Vec<factory_protocol::project_knowledge::Reference>", file), "Active references; an empty array means no matches")
            op["responses"]["404"] = response(schema("ApiError", file), "Grant or active scope unavailable")
        if handler == "activity_count":
            op["responses"]["200"] = response({"type": "object", "properties": {"running": {"type": "integer", "minimum": 0}}, "required": ["running"]})
        # Json is always the last generic body extractor, including Result<Json<T>, JsonRejection>.
        match = re.search(r"Json<", signature)
        if match:
            end = closing(signature, match.end() - 1, "<", ">")
            typ = signature[match.end():end].strip()
            op["requestBody"] = {"required": True, "content": {"application/json": {"schema": schema(typ, file)}}}
        if public:
            op["security"] = []
        if path in ("/healthz", "/v1/health"):
            op["responses"]["200"] = response({"type": "object", "properties": {"status": {"const": "ready"}, "version": {"type": "string"}}, "required": ["status", "version"]})
        if path == "/mcp-oauth/callback":
            op["responses"]["200"] = response({"type": "string"}, "OAuth completion page", "text/html")
            op["responses"]["400"] = response({"type": "string"}, "OAuth did not complete", "text/html")
        if path.endswith("/events/stream"):
            op["responses"]["200"] = response({"type": "string"}, "SSE stream; event IDs support Last-Event-ID and query cursor. Swagger UI does not render endless streams.", "text/event-stream")
        if path == "/v1/runners/{id}/reports":
            op["responses"].pop("200", None)
            op["responses"]["101"] = {"description": "WebSocket live reports, negotiated by x-factory-report-stream: 1 on registration. Text JSON or binary gzip JSON [command_id, kind, body]. Kinds archive, statistics, navigation, subagent, interrupt, selection, prompt_queue, questions, observe and excerpt use their HTTP request bodies. Control, termination and compaction reads use lowercase kind and {epoch}. One ordered JSON [status, response] receipt per report."}
        if path.startswith("/v1/runners/") and path.endswith("/presence"):
            op["responses"]["200"] = response({"type": "string"},
                "Continuous Runner presence SSE. Disconnect means offline immediately; replacement connections fence stale disconnects. Queue delivery does not close this transport.",
                "text/event-stream")
            parameters.append({"name": "Last-Event-ID", "in": "header", "required": False, "schema": {"type": "string"}})
        if "body: Body" in signature or "body: Bytes" in signature:
            op["requestBody"] = {"required": False, "content": {"application/octet-stream": {"schema": {"type": "string", "format": "binary"}}}}
        if handler in ("checkpoint_routes::download", "skill_routes::bundle"):
            op["responses"]["200"] = response({"type": "string", "format": "binary"}, "Binary bundle", "application/octet-stream")
        if handler in ("project_sync_routes::download", "project_sync_routes::local_bundle",
                       "git_tag_routes::download", "git_tag_routes::runner_download",
                       "git_tag_routes::upload", "git_tag_routes::runner_upload"):
            op["deprecated"] = True
            op.pop("requestBody", None)
            op["responses"].pop("200", None)
            op["responses"]["410"] = response(schema("ApiError", file), "Update client: use native Git over the Factory HTTPS remote. No export is generated.")
        if handler in ("project_sync_routes::offer", "project_sync_routes::personal_submission",
                       "project_sync_routes::intent_submission", "project_sync_routes::runner_checkout_submission",
                       "releases::return_result", "main_delivery_routes::offer"):
            op.pop("requestBody", None)
            op["description"] += " Metadata receipt only, with an empty body. Transfer objects first through the Factory Git remote."
        if handler in ("git_http::desktop", "git_http::runner"):
            op["description"] += " Native Git smart HTTP via git http-backend, using the existing Factory credential. Only info/refs and git-upload-pack/git-receive-pack are served. Pushes may create immutable refs/factory/incoming/<oid> only; main and tag publication require the existing workflow."
            media = (["application/x-git-upload-pack-advertisement", "application/x-git-receive-pack-advertisement"]
                     if method == "get" else ["application/x-git-upload-pack-result", "application/x-git-receive-pack-result"])
            op["responses"]["200"] = {"description": "Native Git protocol stream.", "content": {
                kind: {"schema": {"type": "string", "format": "binary"}} for kind in media}}
            if method == "get":
                op.pop("requestBody", None)
                parameters.append({"name": "service", "in": "query", "required": True,
                                   "schema": {"type": "string", "enum": ["git-upload-pack", "git-receive-pack"]}})
            else:
                op["requestBody"] = {"required": True, "content": {
                    kind: {"schema": {"type": "string", "format": "binary"}}
                    for kind in ["application/x-git-upload-pack-request", "application/x-git-receive-pack-request"]}}
        if gateway and method == "post":
            op["responses"]["200"] = {"description": "Provider-compatible JSON or SSE response.", "content": {"application/json": {"schema": {}}, "text/event-stream": {"schema": {"type": "string"}}}}
            op["requestBody"] = {"required": True, "content": {"application/json": {"schema": {"type": "object", "additionalProperties": True, "description": "Provider-native request. Model must be permitted for this access."}}}}
            if path.endswith("/responses"):
                op["requestBody"]["content"]["application/json"]["schema"].update({"properties": {"model": {"type": "string"}, "input": {}}, "required": ["model"]})
                op["description"] += " Stateless Responses only: previous_response_id and conversation are rejected; store=false and stream=true are enforced; max_output_tokens is removed. Maximum body: 4 MiB."
        if gateway and method == "get":
            if path.endswith("/native"):
                op["responses"]["200"] = response({
                    "type": "object",
                    "properties": {
                        "credential": {"type": "object", "description": "Bound native authorization and delegation expiry: ChatGPT access token/account ID, Copilot device bearer token, or API key. Never contains a rotating OAuth refresh token. API keys and Copilot tokens can outlive the delegation envelope."},
                        "provider": {"type": "object", "description": "Native provider identity, package and trusted endpoint settings. Does not contain credentials."},
                        "models": {"type": "array", "items": {"type": "object"}, "description": "Native OpenCode model metadata, restricted to this access's approved models."},
                    },
                    "required": ["credential", "provider", "models"],
                })
                op["description"] += " Control plane only: native OpenCode resolves the bound credential; model requests go directly from the executor to the upstream provider. Supports ChatGPT, Copilot, Gemini, Anthropic, OpenRouter, LiteLLM and Ollama. Only trusted executors may receive delegated provider secrets. Sensitive response uses Cache-Control: no-store."
            else:
                op["responses"]["200"] = response(schema("Vec<factory_protocol::models::ModelAccess>", file))
        if relay:
            doc["components"]["securitySchemes"]["McpLease"] = {"type": "http", "scheme": "bearer", "description": "Short-lived per-command MCP lease token, not a Factory device token."}
            op["security"] = [{"McpLease": []}]
            op["description"] += " MCP Streamable HTTP pass-through. Acquire URL and token from the runner command MCP lease endpoint."
            for name in ("Mcp-Session-Id", "MCP-Protocol-Version", "Last-Event-ID"):
                parameters.append({"name": name, "in": "header", "required": False, "schema": {"type": "string"}})
            if method == "post":
                op["requestBody"] = {"required": True, "content": {"application/json": {"schema": {"description": "MCP JSON-RPC message or batch."}}}}
            else:
                op.pop("requestBody", None)
            op["responses"] = {"200": {"description": "Upstream MCP JSON or SSE", "content": {"application/json": {"schema": {}}, "text/event-stream": {"schema": {"type": "string"}}}}, "202": {"description": "Accepted"}, "204": {"description": "No content"}, "default": {"description": "Upstream/lease error; may have an empty body."}}
        else:
            if not gateway:
                op["responses"]["default"] = response(schema("ApiError", file), "Factory error; extractor rejections may instead be text/plain.")
                op["responses"]["default"]["content"]["text/plain"] = {"schema": {"type": "string"}}
                if knowledge_runtime:
                    op["responses"]["401"] = response(schema("ApiError", file), "Missing or invalid read grant")
                elif not public:
                    for code, desc in (("401", "Missing or invalid credential"), ("403", "Device role does not permit route"), ("426", f"x-factory-protocol: {protocol} required")):
                        op["responses"][code] = response(schema("ApiError", file), desc)
            else:
                op["responses"]["default"] = response({"type": "object", "additionalProperties": True}, "Gateway/provider error (400/401/403/404/413/429/502/503).")
        if handler in ("snapshot", "desktop_snapshot", "runner_snapshot"):
            op["responses"].pop("200", None)
            op["responses"]["410"] = response(schema("ApiError", file), "Full snapshots were retired. Use /v1/desktop/view or scoped paginated resource endpoints.")
            op["deprecated"] = True
        doc["paths"].setdefault(path, {})[method] = op
    # Only include schemas actually reachable from this document.
    pending = re.findall(r'#/components/schemas/([^"]+)', json.dumps(doc))
    included = doc["components"]["schemas"]
    while pending:
        key = pending.pop()
        if key in included:
            continue
        included[key] = SCHEMAS[key]
        pending.extend(re.findall(r'#/components/schemas/([^"]+)', json.dumps(SCHEMAS[key])))
    doc["components"]["schemas"] = dict(sorted(included.items()))
    return doc


def gui_document():
    """The native GUI exposes only a short-lived OAuth HTTP callback."""
    protocol = (ROOT / "crates/factory-protocol/src/mcp.rs").read_text(encoding="utf-8")
    redirect = re.search(r'MCP_OAUTH_LOOPBACK_REDIRECT: &str = "([^"]+)"', protocol)[1]
    from urllib.parse import urlsplit
    url = urlsplit(redirect)
    return {
        "openapi": "3.1.0",
        "info": {
            "title": "YoloForge GUI OAuth Loopback",
            "version": re.search(r'version = "([^"]+)"', (ROOT / "Cargo.toml").read_text())[1],
            "description": "Temporary native desktop OAuth callback, not a general REST service. Binds only to IPv4 loopback during login; closes after a matching callback, cancellation or 600 seconds. A connection has a two-second timeout and a 16384-byte request-header limit. No Factory authentication or protocol header.",
        },
        "servers": [{"url": f"{url.scheme}://{url.netloc}"}],
        "security": [],
        "paths": {url.path: {"get": {
            "operationId": "gui_oauth_callback",
            "summary": "Receive the browser OAuth redirect",
            "description": "Requires the expected state and exactly one of code or error. Duplicate state/code/error parameters are rejected. Unknown query parameters are ignored. Invalid callbacks leave the listener waiting. Accepts HTTP/1.0 and HTTP/1.1; other paths/methods receive 400, not 404/405. Response text is localized and never echoes credentials.",
            "x-rust-source": "crates/factory-gui/src/mcp_settings/oauth_loopback.rs",
            "parameters": [
                {"name": "state", "in": "query", "required": True, "description": "Must equal the state of the pending authorization attempt.", "schema": {"type": "string"}},
                {"name": "code", "in": "query", "required": False, "description": "Required on success; mutually exclusive with error. Decoded UTF-8 length is limited to 4096 bytes.", "schema": {"type": "string", "minLength": 1}},
                {"name": "error", "in": "query", "required": False, "description": "OAuth failure; mutually exclusive with code. Internally normalized to authorization_failed.", "schema": {"type": "string"}},
            ],
            "responses": {code: {
                "description": description,
                "headers": {
                    "Cache-Control": {"schema": {"type": "string", "const": "no-store"}},
                    "Referrer-Policy": {"schema": {"type": "string", "const": "no-referrer"}},
                },
                "content": {"text/plain": {"schema": {"type": "string"}}},
            } for code, description in (("200", "Matching callback received, including OAuth denial; continue in YoloForge."), ("400", "Malformed request, unexpected state or invalid callback parameters."))},
        }}},
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args()
    load()
    for name, doc in (("factoryd", document()), ("model-gateway", document(True)), ("factory-gui", gui_document())):
        target = HERE / (name + ".openapi.json")
        rendered = json.dumps(doc, ensure_ascii=False, indent=2) + "\n"
        if args.check:
            if not target.exists() or target.read_text(encoding="utf-8") != rendered:
                raise SystemExit(f"{target.relative_to(ROOT)} is stale; run python3 docs/api/generate.py")
        else:
            target.write_text(rendered, encoding="utf-8", newline="\n")
        print(f"{name}: {len(doc['paths'])} paths, {sum(len(p) for p in doc['paths'].values())} operations, {len(doc.get('components', {}).get('schemas', {}))} schemas")


if __name__ == "__main__":
    main()
