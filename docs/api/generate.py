#!/usr/bin/env python3
"""Generate the Factory HTTP inventory and wire schemas from Rust (stdlib only).

Deliberately preserves unconstrained JSON where handlers return dynamic values.
Run --check in CI to detect route, DTO and documentation drift.
"""

import argparse
import copy
import json
import re

if __package__:
    from . import rust_schema
else:
    import rust_schema


# These responses are published as unconstrained JSON. Inferring the internal
# store type would narrow the public contract without an API decision.
OPEN_JSON_RESPONSES = {
    "answer_delivery",
    "archive_routes::file_chunk",
    "archive_routes::files",
    "archive_routes::read",
    "archive_routes::write",
    "archive_routes::write_file",
    "checkpoint_routes::runner_read",
    "compaction_routes::create",
    "compaction_routes::report",
    "compaction_routes::runner_read",
    "desktop::desktop_events",
    "desktop::event_history",
    "events",
    "knowledge_routes::context",
    "knowledge_routes::retire",
    "knowledge_routes::set_budget",
    "mcp_routes::save_catalog",
    "mcp_routes::save_project",
    "model_routes::set_project",
    "model_routes::submit",
    "releases::cancel",
    "releases::detail",
    "releases::overview",
    "remote_mcp::oauth::commit",
    "remote_mcp::remove",
    "remote_mcp::save",
    "report_control",
    "report_excerpt",
    "review_routes::hosted",
    "scheduler_routes::dependencies",
    "skill_routes::import",
    "skill_routes::save",
    "supervisor_routes::evaluations",
    "termination_routes::bind",
    "termination_routes::create",
    "termination_routes::report",
    "termination_routes::runner_read",
}


def router_sources(path):
    """Follow local router composition, keeping the separately merged gateway independent."""
    text = rust_schema.SOURCES[path]
    for child in re.findall(r"\b(\w+)::routes\s*\(", text):
        if re.search(rf"\bmod\s+{child}\s*;", text):
            yield from router_sources(path.with_suffix("") / f"{child}.rs")
    yield path


def routes(path):
    for source in router_sources(path):
        yield from route_entries(rust_schema.SOURCES[source])


def route_entries(text):
    for m in re.finditer(r'\.route\(\s*"([^"]+)"\s*,', text):
        end = rust_schema.closing(text, m.start() + len(".route"), "(", ")")
        for method, handler in re.findall(
            r"\b(get|post|put|patch|delete)\(\s*([\w:]+)\s*,?\s*\)", text[m.end() : end]
        ):
            # Axum's catch-all marker is routing syntax, not part of an
            # OpenAPI parameter name.
            yield re.sub(r"\{\*(\w+)\}", r"{\1}", m[1]), method, handler


def handler_source(handler, route_file):
    parts = handler.split("::")
    name = parts[-1]
    if len(parts) > 1:
        base = rust_schema.ROOT / "crates/factoryd/src"
        path = base.joinpath(*parts[:-1]).with_suffix(".rs")
    else:
        path = route_file
    choices = [
        path,
        path.with_suffix("") / "mod.rs",
        route_file.with_suffix("").joinpath(*parts[:-1]).with_suffix(".rs"),
        *(
            rust_schema.ROOT / "crates/factoryd/src" / name
            for name in (
                "lib.rs",
                "runner_registration.rs",
                "access.rs",
                "work_routes.rs",
                "work_routes/receive.rs",
                "live.rs",
            )
        ),
    ]
    visited = set()
    for path in choices:
        if path in visited:
            continue
        visited.add(path)
        text = rust_schema.SOURCES.get(path, "")
        if not text:
            continue
        choices.extend(child for child, parent in rust_schema.INCLUDED_BY.items() if parent == path)
        m = re.search(r"\basync\s+fn\s+" + re.escape(name) + r"\s*\(", text)
        if m:
            end = rust_schema.closing(text, m.end() - 1, "(", ")")
            start = text.index("{", end)
            return path, text[m.end() : end], text[start : rust_schema.closing(text, start) + 1]
        for reexport in re.finditer(r"\buse\s+(\w+)::(\{[^}]+\}|\w+|\*)\s*;", text):
            if reexport[2] != "*" and name not in rust_schema.split(reexport[2].strip("{}")):
                continue
            child = reexport[1]
            explicit = re.search(
                r'#\[path\s*=\s*"([^"]+)"\]\s*mod\s+' + re.escape(child) + r"\s*;", text
            )
            if explicit:
                choices.append((path.parent / explicit[1]).resolve())
            else:
                base = path.parent if path.stem in ("lib", "mod") else path.with_suffix("")
                choices.extend((base / f"{child}.rs", base / child / "mod.rs"))
    raise ValueError(f"Missing handler: {handler}")


def requires_runner_registration(body):
    """Include the registration checks delegated to shared runner and queue helpers."""
    return bool(
        re.search(
            r"\b(?:runner_access|current_runner_registration|runner_db_call|"
            r"require_runner_capability|checkpoint_access|runtime_access|runner_queue::receive|"
            r"receive_commands|receive_catalog|receive_session_interrupts)\s*\(",
            rust_schema.masked_literals(body),
        )
    )


def response(value, description="Success", media="application/json"):
    return {"description": description, "content": {media: {"schema": value}}}


def document(gateway=False):
    protocol = re.search(
        r"pub const PROTOCOL_VERSION: u16 = (\d+);",
        (rust_schema.ROOT / "crates/factory-protocol/src/lib.rs").read_text(),
    )[1]
    route_file = (
        rust_schema.ROOT
        / "crates/factoryd/src"
        / ("model_gateway.rs" if gateway else "http_router.rs")
    )
    doc = {
        "openapi": "3.1.0",
        "info": {
            "title": "YoloForge " + ("Model Gateway" if gateway else "Factory API"),
            "version": re.search(
                r'version = "([^"]+)"', (rust_schema.ROOT / "Cargo.toml").read_text()
            )[1],
            "description": (
                "Provider-compatible model proxy hosted by factoryd. Requires a model key or authorized runner credential, not an operator token. No x-factory-protocol header."
                if gateway
                else f"Factory control API, runner protocol, SSE and MCP relay. All non-public control requests require Bearer credentials and x-factory-protocol: {protocol}. Admin has full access; operators cannot access /v1/devices or /v1/runners; runner devices are limited to registration and their own runner prefix. Mutations use request_id and expected revisions where specified by their DTO. Dynamic responses are intentionally unconstrained; see x-rust-handler and linked source."
            ),
        },
        "servers": [
            {
                "url": "http://127.0.0.1:8080",
                "description": "Local server / SSH tunnel; adjust to your deployment",
            }
        ],
        "security": [{"ModelKey" if gateway else "FactoryToken": []}],
        "paths": {},
        "components": {
            "securitySchemes": {
                "ModelKey" if gateway else "FactoryToken": {
                    "type": "http",
                    "scheme": "bearer",
                    "description": "Model key or runner device token"
                    if gateway
                    else "Factory admin token or issued device token",
                }
            },
            "schemas": {},
        },
    }
    for path, method, handler in routes(route_file):
        file, signature, body = handler_source(handler, route_file)
        public = path in ("/healthz", "/mcp-oauth/callback", "/mcp-oauth/client.json")
        relay = path.startswith("/mcp-runtime/")
        knowledge_runtime = path.startswith("/project-knowledge-runtime/")
        values_runtime = path.startswith(("/values-runtime/", "/runner-diagnostics-runtime/"))
        if knowledge_runtime:
            doc["components"]["securitySchemes"]["ProjectKnowledgeGrant"] = {
                "type": "http",
                "scheme": "bearer",
                "description": "Read-only grant bound to the current Factory command and Runner registration",
            }
        if values_runtime:
            doc["components"]["securitySchemes"]["SettingsValuesRunGrant"] = {
                "type": "http",
                "scheme": "bearer",
                "description": "Grant bound to the active Factory command, role, project and Runner registration",
            }
        parameters = []
        path_names = re.findall(r"{(\w+)}", path)
        path_types = []
        if extractor := re.search(r"Path<", signature):
            end = rust_schema.closing(signature, extractor.end() - 1, "<", ">")
            typ = signature[extractor.end() : end].strip()
            path_types = rust_schema.split(typ[1:-1]) if typ.startswith("(") else [typ]
        for i, name in enumerate(path_names):
            value = (
                rust_schema.schema(path_types[i], file)
                if i < len(path_types)
                else {"type": "string"}
            )
            parameters.append({"name": name, "in": "path", "required": True, "schema": value})
        if (
            not gateway
            and not public
            and not relay
            and not knowledge_runtime
            and not values_runtime
        ):
            parameters.append(
                {
                    "name": "x-factory-protocol",
                    "in": "header",
                    "required": True,
                    "schema": {"type": "string", "enum": [protocol], "default": protocol},
                }
            )
        if requires_runner_registration(body):
            parameters.append(
                {
                    "name": "x-factory-runner-registration",
                    "in": "header",
                    "required": True,
                    "schema": {"type": "string", "format": "uuid"},
                    "description": "Current registration ID from runner registration; invalidated by re-registration.",
                }
            )
        for query in re.findall(r"Query<([^>]+)>", signature):
            key = rust_schema.resolve(query, file)
            if not key:
                raise ValueError(f"Unknown query {query} in {handler}")
            rust_schema.build_schema(key)
            obj = rust_schema.SCHEMAS[key]
            for name, value in obj.get("properties", {}).items():
                # Optional query values are omitted, not encoded as JSON null.
                value = copy.deepcopy(value)
                if "anyOf" in value:
                    value = value["anyOf"][0]
                parameters.append(
                    {
                        "name": name,
                        "in": "query",
                        "required": name in obj.get("required", []),
                        "schema": value,
                    }
                )
        op = {
            "operationId": method + "_" + re.sub(r"\W+", "_", path).strip("_"),
            "tags": [
                handler.rsplit("::", 1)[0]
                if "::" in handler
                else path.split("/")[2]
                if path.startswith("/v1/")
                else "health"
            ],
            "summary": handler.split("::")[-1].replace("_", " ").capitalize(),
            "description": f"Implemented by `{handler}` in `{file.relative_to(rust_schema.ROOT).as_posix()}`.",
            "x-rust-handler": handler,
            "x-rust-source": file.relative_to(rust_schema.ROOT).as_posix(),
            "parameters": parameters,
            "responses": {
                "200": response({}, "Handler-specific JSON value; consult linked implementation.")
            },
        }
        if knowledge_runtime:
            op["security"] = [{"ProjectKnowledgeGrant": []}]
        if values_runtime:
            op["security"] = [{"SettingsValuesRunGrant": []}]
        returned = rust_schema.returned_store_method(body)
        if handler not in OPEN_JSON_RESPONSES and returned in rust_schema.STORE_RETURNS:
            typ, source = rust_schema.STORE_RETURNS[returned]
            op["responses"]["200"] = response(rust_schema.schema(typ, source))
        if constructor := re.search(r"\bJson\(\s*([A-Z]\w*)\s*\{", body):
            op["responses"]["200"] = response(rust_schema.schema(constructor[1], file))
        known_responses = {
            "model_routes::catalog_changes": "factory_protocol::models::CatalogState",
            "releases::next_validation": "Option<factory_protocol::project_checks::Job>",
            "register": "Registration",
            "heartbeat": "Registration",
            "snapshot": "Snapshot",
            "desktop_snapshot": "Snapshot",
            "desktop::clients": "Vec<ClientPresence>",
            "desktop::instances": "Vec<OpenCodeInstance>",
            "project_sync_routes::local_targets": "factory_protocol::project_sync::TargetPage",
            "project_sync_routes::merger_git_log": "factory_protocol::project_sync::MergerGitLog",
            "project_sync_routes::status": "factory_protocol::project_sync::StatusView",
            "sync_cli::read": "factory_protocol::sync_cli::CliPage",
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
            op["responses"]["200"] = response(rust_schema.schema(known_responses[handler], file))
        if handler in ("sync_cli::runner", "sync_cli::desktop"):
            op["responses"].pop("200", None)
            op["responses"]["204"] = {"description": "Output accepted"}
        if handler == "work_routes::pending_session_interrupts":
            op["description"] += (
                " Independent cancellation lane. Waits up to 20 seconds for pending command IDs, waking on committed runner work; preserves queued prompts."
            )
        if (
            handler == "depart"
            and method == "delete"
            and path == "/v1/runners/{id}/registrations/{registration}"
        ):
            op["responses"] = {"204": {"description": "No content"}}
            op["responses"]["400"] = response(
                rust_schema.schema("ApiError", file), "Invalid runner or registration ID"
            )
        if handler == "indexed_intent_context":
            op.setdefault("parameters", []).append(
                {
                    "in": "header",
                    "name": "If-None-Match",
                    "schema": {"type": "string"},
                    "description": "ETag of the last complete Intent document.",
                }
            )
            op["responses"]["200"] = response(
                {
                    "oneOf": [
                        rust_schema.schema("IntentContext", file),
                        rust_schema.schema("IntentDocument", file),
                    ]
                },
                "Complete Intent document for complete=true, otherwise a context page.",
            )
            op["responses"]["304"] = {"description": "The complete Intent document is unchanged."}
        if handler == "archive_routes::runner_read":
            op.setdefault("parameters", []).append(
                {
                    "in": "header",
                    "name": "x-factory-archive-bodies",
                    "schema": {"const": "1"},
                    "description": "Request reusable message IDs, body sequences and SHA-256 fingerprints of the previous chat turn.",
                }
            )
            op["responses"]["200"] = response(
                {
                    "oneOf": [
                        rust_schema.schema("ArchivePage", file),
                        rust_schema.schema("factory_core::conversation_order::BodyInventory", file),
                    ]
                },
                "Archive page or, with x-factory-archive-bodies: 1 echoed, a session-scoped body inventory.",
            )
        if handler == "project_knowledge_tool::issue":
            op["responses"]["200"] = response(
                rust_schema.schema("Option<factory_protocol::project_knowledge::Grant>", file),
                "Command-scoped read grant, or null when unavailable",
            )
        if knowledge_runtime:
            op["responses"]["200"] = response(
                rust_schema.schema("Vec<factory_protocol::project_knowledge::Reference>", file),
                "Active references; an empty array means no matches",
            )
            op["responses"]["404"] = response(
                rust_schema.schema("ApiError", file), "Grant or active scope unavailable"
            )
        if handler == "activity_count":
            op["responses"]["200"] = response(
                {
                    "type": "object",
                    "properties": {"running": {"type": "integer", "minimum": 0}},
                    "required": ["running"],
                }
            )
        # Json is always the last generic body extractor, including Result<Json<T>, JsonRejection>.
        match = re.search(r"Json<", signature)
        if match:
            end = rust_schema.closing(signature, match.end() - 1, "<", ">")
            typ = signature[match.end() : end].strip()
            op["requestBody"] = {
                "required": True,
                "content": {"application/json": {"schema": rust_schema.schema(typ, file)}},
            }
        if public:
            op["security"] = []
        if path in ("/healthz", "/v1/health"):
            op["responses"]["200"] = response(
                {
                    "type": "object",
                    "properties": {"status": {"const": "ready"}, "version": {"type": "string"}},
                    "required": ["status", "version"],
                }
            )
        if path == "/mcp-oauth/callback":
            op["responses"]["200"] = response(
                {"type": "string"}, "OAuth completion page", "text/html"
            )
            op["responses"]["400"] = response(
                {"type": "string"}, "OAuth did not complete", "text/html"
            )
        if path.endswith("/events/stream"):
            op["responses"]["200"] = response(
                {"type": "string"},
                "SSE stream; event IDs support Last-Event-ID and query cursor. Swagger UI does not render endless streams.",
                "text/event-stream",
            )
        if path == "/v1/runners/{id}/reports":
            op["responses"].pop("200", None)
            op["responses"]["101"] = {
                "description": "WebSocket live reports, negotiated by x-factory-report-stream: 1 on registration. Text JSON or binary gzip JSON [command_id, kind, body]. Kinds archive, statistics, navigation, subagent, interrupt, selection, prompt_queue, questions, observe and excerpt use their HTTP request bodies. Control, termination and compaction reads use lowercase kind and {epoch}. One ordered JSON [status, response] receipt per report."
            }
        if path.startswith("/v1/runners/") and path.endswith("/presence"):
            op["responses"]["200"] = response(
                {"type": "string"},
                "Continuous Runner presence SSE. Disconnect means offline immediately; replacement connections fence stale disconnects. Queue delivery does not close this transport.",
                "text/event-stream",
            )
            parameters.append(
                {
                    "name": "Last-Event-ID",
                    "in": "header",
                    "required": False,
                    "schema": {"type": "string"},
                }
            )
        if "body: Body" in signature or "body: Bytes" in signature:
            op["requestBody"] = {
                "required": False,
                "content": {
                    "application/octet-stream": {"schema": {"type": "string", "format": "binary"}}
                },
            }
        if handler in ("checkpoint_routes::download", "skill_routes::bundle"):
            op["responses"]["200"] = response(
                {"type": "string", "format": "binary"}, "Binary bundle", "application/octet-stream"
            )
        if handler in (
            "project_sync_routes::download",
            "project_sync_routes::local_bundle",
            "git_tag_routes::download",
            "git_tag_routes::runner_download",
            "git_tag_routes::upload",
            "git_tag_routes::runner_upload",
        ):
            op["deprecated"] = True
            op.pop("requestBody", None)
            op["responses"].pop("200", None)
            op["responses"]["410"] = response(
                rust_schema.schema("ApiError", file),
                "Update client: use native Git over the Factory HTTPS remote. No export is generated.",
            )
        if handler in (
            "project_sync_routes::offer",
            "project_sync_routes::personal_submission",
            "project_sync_routes::intent_submission",
            "project_sync_routes::runner_checkout_submission",
            "releases::return_result",
            "main_delivery_routes::offer",
        ):
            op.pop("requestBody", None)
            op["description"] += (
                " Metadata receipt only, with an empty body. Transfer objects first through the Factory Git remote."
            )
        if handler in ("git_http::desktop", "git_http::runner"):
            op["description"] += (
                " Native Git smart HTTP via git http-backend, using the existing Factory credential. Only info/refs and git-upload-pack/git-receive-pack are served. Pushes may create immutable refs/factory/incoming/<oid> only; main and tag publication require the existing workflow."
            )
            media = (
                [
                    "application/x-git-upload-pack-advertisement",
                    "application/x-git-receive-pack-advertisement",
                ]
                if method == "get"
                else [
                    "application/x-git-upload-pack-result",
                    "application/x-git-receive-pack-result",
                ]
            )
            op["responses"]["200"] = {
                "description": "Native Git protocol stream.",
                "content": {
                    kind: {"schema": {"type": "string", "format": "binary"}} for kind in media
                },
            }
            if method == "get":
                op.pop("requestBody", None)
                parameters.append(
                    {
                        "name": "service",
                        "in": "query",
                        "required": True,
                        "schema": {
                            "type": "string",
                            "enum": ["git-upload-pack", "git-receive-pack"],
                        },
                    }
                )
            else:
                op["requestBody"] = {
                    "required": True,
                    "content": {
                        kind: {"schema": {"type": "string", "format": "binary"}}
                        for kind in [
                            "application/x-git-upload-pack-request",
                            "application/x-git-receive-pack-request",
                        ]
                    },
                }
        if gateway and method == "post":
            op["responses"]["200"] = {
                "description": "Provider-compatible JSON or SSE response.",
                "content": {
                    "application/json": {"schema": {}},
                    "text/event-stream": {"schema": {"type": "string"}},
                },
            }
            op["requestBody"] = {
                "required": True,
                "content": {
                    "application/json": {
                        "schema": {
                            "type": "object",
                            "additionalProperties": True,
                            "description": "Provider-native request. Model must be permitted for this access.",
                        }
                    }
                },
            }
            if path.endswith("/responses"):
                op["requestBody"]["content"]["application/json"]["schema"].update(
                    {
                        "properties": {"model": {"type": "string"}, "input": {}},
                        "required": ["model"],
                    }
                )
                op["description"] += (
                    " Stateless Responses only: previous_response_id and conversation are rejected; store=false and stream=true are enforced; max_output_tokens is removed. Body limit accommodates 32 MiB images plus 64 MiB files, Base64 and JSON overhead."
                )
        if gateway and method == "get":
            if path.endswith("/native"):
                op["responses"]["200"] = response(
                    {
                        "type": "object",
                        "properties": {
                            "credential": {
                                "type": "object",
                                "description": "Bound native authorization and delegation expiry: ChatGPT access token/account ID, Copilot device bearer token, or API key. Never contains a rotating OAuth refresh token. API keys and Copilot tokens can outlive the delegation envelope.",
                            },
                            "provider": {
                                "type": "object",
                                "description": "Native provider identity, package and trusted endpoint settings. Does not contain credentials.",
                            },
                            "models": {
                                "type": "array",
                                "items": {"type": "object"},
                                "description": "Native OpenCode model metadata, restricted to this access's approved models.",
                            },
                        },
                        "required": ["credential", "provider", "models"],
                    }
                )
                op["description"] += (
                    " Control plane only: native OpenCode resolves the bound credential; model requests go directly from the executor to the upstream provider. Supports ChatGPT, Copilot, Gemini, Anthropic, OpenRouter, LiteLLM and Ollama. Only trusted executors may receive delegated provider secrets. Sensitive response uses Cache-Control: no-store."
                )
            else:
                op["responses"]["200"] = response(
                    rust_schema.schema("Vec<factory_protocol::models::ModelAccess>", file)
                )
        if relay:
            doc["components"]["securitySchemes"]["McpLease"] = {
                "type": "http",
                "scheme": "bearer",
                "description": "Short-lived per-command MCP lease token, not a Factory device token.",
            }
            op["security"] = [{"McpLease": []}]
            op["description"] += (
                " MCP Streamable HTTP pass-through. Acquire URL and token from the runner command MCP lease endpoint."
            )
            for name in ("Mcp-Session-Id", "MCP-Protocol-Version", "Last-Event-ID"):
                parameters.append(
                    {"name": name, "in": "header", "required": False, "schema": {"type": "string"}}
                )
            if method == "post":
                op["requestBody"] = {
                    "required": True,
                    "content": {
                        "application/json": {
                            "schema": {"description": "MCP JSON-RPC message or batch."}
                        }
                    },
                }
            else:
                op.pop("requestBody", None)
            op["responses"] = {
                "200": {
                    "description": "Upstream MCP JSON or SSE",
                    "content": {
                        "application/json": {"schema": {}},
                        "text/event-stream": {"schema": {"type": "string"}},
                    },
                },
                "202": {"description": "Accepted"},
                "204": {"description": "No content"},
                "default": {"description": "Upstream/lease error; may have an empty body."},
            }
        else:
            if not gateway:
                op["responses"]["default"] = response(
                    rust_schema.schema("ApiError", file),
                    "Factory error; extractor rejections may instead be text/plain.",
                )
                op["responses"]["default"]["content"]["text/plain"] = {"schema": {"type": "string"}}
                if knowledge_runtime:
                    op["responses"]["401"] = response(
                        rust_schema.schema("ApiError", file), "Missing or invalid read grant"
                    )
                elif not public:
                    for code, desc in (
                        ("401", "Missing or invalid credential"),
                        ("403", "Device role does not permit route"),
                        ("426", f"x-factory-protocol: {protocol} required"),
                    ):
                        op["responses"][code] = response(rust_schema.schema("ApiError", file), desc)
            else:
                op["responses"]["default"] = response(
                    {"type": "object", "additionalProperties": True},
                    "Gateway/provider error (400/401/403/404/413/429/502/503).",
                )
        if handler in ("snapshot", "desktop_snapshot", "runner_snapshot"):
            op["responses"].pop("200", None)
            op["responses"]["410"] = response(
                rust_schema.schema("ApiError", file),
                "Full snapshots were retired. Use /v1/desktop/view or scoped paginated resource endpoints.",
            )
            op["deprecated"] = True
        doc["paths"].setdefault(path, {})[method] = op
    # Only include schemas actually reachable from this document.
    pending = re.findall(r'#/components/schemas/([^"]+)', json.dumps(doc))
    included = doc["components"]["schemas"]
    while pending:
        key = pending.pop()
        if key in included:
            continue
        included[key] = rust_schema.SCHEMAS[key]
        pending.extend(
            re.findall(r'#/components/schemas/([^"]+)', json.dumps(rust_schema.SCHEMAS[key]))
        )
    doc["components"]["schemas"] = dict(sorted(included.items()))
    return doc


def gui_document():
    """The native GUI exposes only a short-lived OAuth HTTP callback."""
    protocol = (rust_schema.ROOT / "crates/factory-protocol/src/mcp.rs").read_text(encoding="utf-8")
    redirect = re.search(r'MCP_OAUTH_LOOPBACK_REDIRECT: &str = "([^"]+)"', protocol)[1]
    from urllib.parse import urlsplit

    url = urlsplit(redirect)
    return {
        "openapi": "3.1.0",
        "info": {
            "title": "YoloForge GUI OAuth Loopback",
            "version": re.search(
                r'version = "([^"]+)"', (rust_schema.ROOT / "Cargo.toml").read_text()
            )[1],
            "description": "Temporary native desktop OAuth callback, not a general REST service. Binds only to IPv4 loopback during login; closes after a matching callback, cancellation or 600 seconds. A connection has a two-second timeout and a 16384-byte request-header limit. No Factory authentication or protocol header.",
        },
        "servers": [{"url": f"{url.scheme}://{url.netloc}"}],
        "security": [],
        "paths": {
            url.path: {
                "get": {
                    "operationId": "gui_oauth_callback",
                    "summary": "Receive the browser OAuth redirect",
                    "description": "Requires the expected state and exactly one of code or error. Duplicate state/code/error parameters are rejected. Unknown query parameters are ignored. Invalid callbacks leave the listener waiting. Accepts HTTP/1.0 and HTTP/1.1; other paths/methods receive 400, not 404/405. Response text is localized and never echoes credentials.",
                    "x-rust-source": "crates/factory-gui/src/mcp_settings/oauth_loopback.rs",
                    "parameters": [
                        {
                            "name": "state",
                            "in": "query",
                            "required": True,
                            "description": "Must equal the state of the pending authorization attempt.",
                            "schema": {"type": "string"},
                        },
                        {
                            "name": "code",
                            "in": "query",
                            "required": False,
                            "description": "Required on success; mutually exclusive with error. Decoded UTF-8 length is limited to 4096 bytes.",
                            "schema": {"type": "string", "minLength": 1},
                        },
                        {
                            "name": "error",
                            "in": "query",
                            "required": False,
                            "description": "OAuth failure; mutually exclusive with code. Internally normalized to authorization_failed.",
                            "schema": {"type": "string"},
                        },
                    ],
                    "responses": {
                        code: {
                            "description": description,
                            "headers": {
                                "Cache-Control": {
                                    "schema": {"type": "string", "const": "no-store"}
                                },
                                "Referrer-Policy": {
                                    "schema": {"type": "string", "const": "no-referrer"}
                                },
                            },
                            "content": {"text/plain": {"schema": {"type": "string"}}},
                        }
                        for code, description in (
                            (
                                "200",
                                "Matching callback received, including OAuth denial; continue in YoloForge.",
                            ),
                            (
                                "400",
                                "Malformed request, unexpected state or invalid callback parameters.",
                            ),
                        )
                    },
                }
            }
        },
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args()
    rust_schema.load()
    for name, doc in (
        ("factoryd", document()),
        ("model-gateway", document(True)),
        ("factory-gui", gui_document()),
    ):
        target = rust_schema.HERE / (name + ".openapi.json")
        rendered = json.dumps(doc, ensure_ascii=False, indent=2) + "\n"
        if args.check:
            if not target.exists() or target.read_text(encoding="utf-8") != rendered:
                raise SystemExit(
                    f"{target.relative_to(rust_schema.ROOT)} is stale; run python3 docs/api/generate.py"
                )
        else:
            target.write_text(rendered, encoding="utf-8", newline="\n")
        print(
            f"{name}: {len(doc['paths'])} paths, {sum(len(p) for p in doc['paths'].values())} operations, {len(doc.get('components', {}).get('schemas', {}))} schemas"
        )


if __name__ == "__main__":
    main()
