"""Contract inventory tests; no live Factory/OpenCode process is required."""

import hashlib
import json
import re
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

if __package__:
    from . import generate as gen, rust_schema
else:
    import generate as gen
    import rust_schema

HERE = Path(__file__).resolve().parent


def walk(value):
    yield value
    if isinstance(value, dict):
        for child in value.values():
            yield from walk(child)
    elif isinstance(value, list):
        for child in value:
            yield from walk(child)


class ApiTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        rust_schema.load()
        cls.docs = {
            name: json.loads((HERE / f"{name}.openapi.json").read_text(encoding="utf-8"))
            for name in ("factoryd", "model-gateway", "factory-gui", "opencode")
        }

    def test_main_delivery_preserves_nullable_read_and_typed_offer(self):
        routes = gen.document(False)["paths"]
        base = "/v1/runners/{id}/main-delivery"
        for path, verb, model, nullable in (
            (base, "get", "MainDelivery", True),
            (base + "/{request}/offer", "put", "Integration", False),
        ):
            response = routes[path][verb]["responses"]["200"]
            ref = {"$ref": f"#/components/schemas/protocol.project_sync.{model}"}
            expected = {"anyOf": [ref, {"type": "null"}]} if nullable else ref
            self.assertEqual(response["content"]["application/json"]["schema"], expected)

    def test_generated_files_are_current(self):
        for name in ("factoryd", "model-gateway"):
            self.assertEqual(self.docs[name], gen.document(name == "model-gateway"))
        self.assertEqual(self.docs["factory-gui"], gen.gui_document())

    def test_retired_archive_order_contract_is_absent_and_current_archive_is_preserved(self):
        document = self.docs["factoryd"]
        self.assertFalse(any(path.endswith("/archive-order") for path in document["paths"]))
        schemas = document["components"]["schemas"]
        self.assertFalse(
            any(name.endswith(("ArchiveOrderRepair", "ArchiveOrderReport")) for name in schemas)
        )
        archive = schemas["protocol.desktop.ArchiveWindow"]["properties"]
        self.assertNotIn("order_pending", archive)
        for field in ("entries", "positions", "status", "next_after", "next_before"):
            self.assertIn(field, archive)

    def test_retired_registration_feature_negotiation_is_absent(self):
        registration = self.docs["factoryd"]["components"]["schemas"]["protocol.Registration"][
            "properties"
        ]
        for field in (
            "runner_presence",
            "runner_health_retrying",
            "runner_health",
            "claude_catalog",
            "claude_usage",
            "resource_telemetry",
        ):
            self.assertNotIn(field, registration)
        self.assertIn("registration_id", registration)
        self.assertIn("boot_id", registration)
        self.assertIn("heartbeat_seconds", registration)

    def test_only_current_intent_submission_routes_are_published(self):
        paths = self.docs["factoryd"]["paths"]
        self.assertNotIn("/v1/tasks", paths)
        self.assertIn("post", paths["/v1/tasks/submit"])
        self.assertIn("post", paths["/v1/tasks/submit-with-model"])

    def test_runner_registration_contract_across_all_routes(self):
        exceptions = {
            ("post", "/v1/runners/{runner}/mcp-tests/take"),
            ("post", "/v1/runners/{id}/heartbeat"),
            ("delete", "/v1/runners/{id}/registrations/{registration}"),
            ("get", "/v1/runners/{id}/snapshot"),
            ("get", "/v1/runners/{id}/presence-candidates"),
        }
        paths = self.docs["factoryd"]["paths"]
        for path, methods in paths.items():
            for method, operation in methods.items():
                with self.subTest(path=path, method=method):
                    headers = [
                        p
                        for p in operation["parameters"]
                        if p["name"] == "x-factory-runner-registration"
                    ]
                    if not path.startswith("/v1/runners/{") or (method, path) in exceptions:
                        self.assertEqual(headers, [])
                        continue
                    self.assertEqual(len(headers), 1)
                    self.assertEqual(headers[0]["in"], "header")
                    self.assertIs(headers[0]["required"], True)
                    self.assertEqual(headers[0]["schema"], {"type": "string", "format": "uuid"})

    def test_runner_helpers_preserve_registration_and_store_result(self):
        for body in (
            "runner_db_call(app, runner, headers, id, move |store| store.complete(id)).await",
            "runner_db_call(registry, runner, headers, id, move || Store::complete(id)).await",
            "work_routes::runner_db_call(\n app, runner, headers, id, move |store| {"
            " store\n.complete(id) },\n).await",
        ):
            with self.subTest(body=body):
                self.assertTrue(gen.requires_runner_registration(body))
                self.assertEqual(rust_schema.returned_store_method(body), "complete")
        self.assertTrue(gen.requires_runner_registration("require_runner_capability(app).await"))
        self.assertFalse(gen.requires_runner_registration('log("runner_access(app)")'))
        paths = self.docs["factoryd"]["paths"]
        for endpoint in ("runtime-binding", "termination"):
            for operation in paths[
                f"/v1/runners/{{runner}}/commands/{{command}}/{endpoint}"
            ].values():
                headers = {p["name"]: p for p in operation["parameters"] if p["in"] == "header"}
                self.assertTrue(headers["x-factory-runner-registration"]["required"])
        result = paths["/v1/runners/{runner}/commands/{command}/result"]["post"]
        self.assertEqual(
            result["responses"]["200"]["content"]["application/json"]["schema"],
            {"$ref": "#/components/schemas/core.RunnerCommand"},
        )

    def test_model_catalog_notifications_require_registration_and_use_an_opaque_cursor(self):
        operation = self.docs["factoryd"]["paths"]["/v1/runners/{id}/model-catalog/events"]["get"]
        parameters = {item["name"]: item for item in operation["parameters"]}
        self.assertIn("after", parameters)
        self.assertTrue(parameters["x-factory-runner-registration"]["required"])
        schema = operation["responses"]["200"]["content"]["application/json"]["schema"]
        self.assertEqual(schema, {"$ref": "#/components/schemas/protocol.models.CatalogState"})

    def test_statistics_source_accepts_an_optional_revision_bound(self):
        operation = self.docs["factoryd"]["paths"][
            "/v1/runners/{runner}/commands/{id}/statistics-source"
        ]["get"]
        parameters = {item["name"]: item for item in operation["parameters"]}
        self.assertEqual(
            parameters["through"],
            {
                "name": "through",
                "in": "query",
                "required": False,
                "schema": {"type": "integer", "minimum": 0},
            },
        )

    def test_included_rust_types_and_handlers_keep_their_owning_module(self):
        source = rust_schema.ROOT / "crates/factory-protocol/src/execution_requests.rs"
        self.assertEqual(rust_schema.module(source), "protocol.")
        self.assertEqual(rust_schema.resolve("CommandResult", source), "protocol.CommandResult")
        route = rust_schema.ROOT / "crates/factoryd/src/http_router.rs"
        handler, _, _ = gen.handler_source("model_gateway::remove_access", route)
        self.assertEqual(handler.name, "authentication.rs")
        self.assertEqual(rust_schema.module(handler), "http.model_gateway.")

    def test_handler_lookup_follows_a_reexport_into_an_explicit_submodule(self):
        route = rust_schema.ROOT / "crates/factoryd/src/http_router.rs"
        handler, signature, body = gen.handler_source("remote_mcp::relay", route)
        self.assertEqual(handler, rust_schema.ROOT / "crates/factoryd/src/remote_mcp/proxy.rs")
        self.assertIn("HeaderMap", signature)
        self.assertIn("upstream(&url)", body)

    def test_runner_presence_is_a_continuous_registered_sse_transport(self):
        operation = self.docs["factoryd"]["paths"]["/v1/runners/{id}/presence"]["get"]
        self.assertIn("text/event-stream", operation["responses"]["200"]["content"])
        parameters = {item["name"]: item for item in operation["parameters"]}
        self.assertTrue(parameters["x-factory-runner-registration"]["required"])
        self.assertIn("offline immediately", operation["responses"]["200"]["description"])

    def test_validation_long_poll_returns_only_the_job_not_internal_retry_metadata(self):
        operation = self.docs["factoryd"]["paths"]["/v1/runners/{id}/validations/next"]["post"]
        schema = operation["responses"]["200"]["content"]["application/json"]["schema"]
        self.assertEqual(
            schema,
            {
                "anyOf": [
                    {"$ref": "#/components/schemas/protocol.project_checks.Job"},
                    {"type": "null"},
                ]
            },
        )
        parameters = {item["name"] for item in operation["parameters"]}
        self.assertIn("wait_seconds", parameters)
        self.assertIn("x-factory-runner-registration", parameters)

    def test_intent_states_are_the_shared_typed_contract_not_prose(self):
        rows = [
            line.split("\t")
            for line in (rust_schema.ROOT / "shared/intent-states.tsv")
            .read_text(encoding="utf-8")
            .splitlines()
            if line and not line.startswith("#")
        ]
        schema = self.docs["factoryd"]["components"]["schemas"]["core.TicketState"]
        self.assertEqual(schema["enum"], [row[0] for row in rows])
        self.assertEqual(
            [item["code"] for item in schema["x-intent-state-contract"]], schema["enum"]
        )
        for item, row in zip(schema["x-intent-state-contract"], rows):
            self.assertEqual(item["labels"], {"de": row[4], "en": row[5]})
            self.assertEqual(item["overview"], row[3])
            self.assertEqual(item["actions"], row[6].split(","))
        self.assertNotIn("default", schema)

    def test_all_registered_methods_are_present(self):
        for name, source in (("factoryd", "http_router.rs"), ("model-gateway", "model_gateway.rs")):
            file = rust_schema.ROOT / "crates/factoryd/src" / source
            expected = {(path, method) for path, method, _ in gen.routes(file)}
            actual = {
                (path, method) for path, item in self.docs[name]["paths"].items() for method in item
            }
            self.assertEqual(expected, actual)
            # Independent assertion prevents an empty/broken extractor from passing.
            self.assertEqual(
                sum(
                    len(re.findall(r'\.route\(\s*"', rust_schema.SOURCES[source]))
                    for source in gen.router_sources(file)
                ),
                len(self.docs[name]["paths"]),
            )
        self.assertGreater(len(self.docs["factoryd"]["paths"]), 150)

    def test_native_git_catchall_paths_use_openapi_parameter_names(self):
        for path in (
            "/v1/projects/{project}/git/{path}",
            "/v1/runners/{runner}/git/{project}/{path}",
        ):
            for method in ("get", "post"):
                op = self.docs["factoryd"]["paths"][path][method]
                names = {param["name"] for param in op["parameters"] if param["in"] == "path"}
                self.assertIn("path", names)
                self.assertNotIn("*path", names)

    def test_refs_and_operation_ids(self):
        for doc in self.docs.values():
            ids = []
            for item in walk(doc):
                if isinstance(item, dict) and "$ref" in item:
                    ref = item["$ref"]
                    self.assertTrue(ref.startswith("#/"), ref)
                    target = doc
                    for part in ref[2:].split("/"):
                        target = target[part.replace("~1", "/").replace("~0", "~")]
            for path, item in doc["paths"].items():
                for method, op in item.items():
                    if method not in ("get", "post", "put", "patch", "delete", "head", "options"):
                        continue
                    ids.append(op["operationId"])
                    self.assertTrue(op["responses"])
                    params = [p for p in op.get("parameters", []) if p.get("in") == "path"]
                    self.assertEqual(
                        set(re.findall(r"{([^}]+)}", path)), {p["name"] for p in params}
                    )
                    self.assertTrue(all(p["required"] for p in params))
            self.assertEqual(len(ids), len(set(ids)))

    def test_security_boundaries(self):
        factory = self.docs["factoryd"]
        self.assertEqual(factory["paths"]["/healthz"]["get"]["security"], [])
        self.assertNotIn("security", factory["paths"]["/v1/health"]["get"])
        for path, methods in factory["paths"].items():
            for op in methods.values():
                if path.startswith("/mcp-runtime/"):
                    self.assertEqual(op["security"], [{"McpLease": []}])
                elif path.startswith("/project-knowledge-runtime/"):
                    self.assertEqual(op["security"], [{"ProjectKnowledgeGrant": []}])
                    self.assertNotIn("x-factory-protocol", [p["name"] for p in op["parameters"]])
                elif path.startswith(("/values-runtime/", "/runner-diagnostics-runtime/")):
                    self.assertEqual(op["security"], [{"SettingsValuesRunGrant": []}])
                    self.assertNotIn("x-factory-protocol", [p["name"] for p in op["parameters"]])
                elif op.get("security") != []:
                    self.assertIn("x-factory-protocol", [p["name"] for p in op["parameters"]])
        gateway = self.docs["model-gateway"]
        self.assertEqual(gateway["security"], [{"ModelKey": []}])
        self.assertNotIn("x-factory-protocol", json.dumps(gateway["paths"]))

    def test_requests_and_special_transports(self):
        factory = self.docs["factoryd"]["paths"]
        request = factory["/v1/runners/register"]["post"]["requestBody"]
        self.assertEqual(
            request["content"]["application/json"]["schema"]["$ref"],
            "#/components/schemas/protocol.RegisterRunner",
        )
        departure = factory["/v1/runners/{id}/registrations/{registration}"]["delete"]["responses"]
        self.assertNotIn("200", departure)
        self.assertNotIn("content", departure["204"])
        self.assertIn("400", departure)
        query = factory["/v1/events/stream"]["get"]
        self.assertIn("text/event-stream", query["responses"]["200"]["content"])
        self.assertIn("after", [p["name"] for p in query["parameters"]])
        bundle = factory["/v1/runners/{id}/project-sync/{project}"]
        self.assertNotIn("requestBody", bundle["put"])
        self.assertTrue(bundle["get"]["deprecated"])
        self.assertIn("410", bundle["get"]["responses"])
        self.assertNotIn("200", bundle["get"]["responses"])
        git = factory["/v1/runners/{runner}/git/{project}/{path}"]
        self.assertIn(
            "application/x-git-upload-pack-result", git["post"]["responses"]["200"]["content"]
        )
        self.assertIn(
            "application/x-git-receive-pack-request", git["post"]["requestBody"]["content"]
        )

    def test_intent_interview_is_backward_compatible(self):
        schemas = self.docs["factoryd"]["components"]["schemas"]
        submit, edit = (schemas[f"protocol.{name}"] for name in ("SubmitTask", "TaskEdit"))
        self.assertNotIn("grill_me", submit.get("required", []))
        self.assertNotIn("grill_me", edit.get("required", []))
        self.assertIn({"type": "boolean"}, submit["properties"]["grill_me"]["anyOf"])
        self.assertEqual(edit["properties"]["grill_me"], {"type": "boolean"})

    def test_chat_analysis_replaces_engineer_and_local_wire_aliases(self):
        source = rust_schema.ROOT / "crates/factoryd/src/store/project_checks.rs"
        self.assertEqual(rust_schema.resolve("wire::Run", source), "protocol.project_checks.Run")
        source = rust_schema.ROOT / "crates/factoryd/src/store/project_integrations.rs"
        self.assertEqual(
            rust_schema.resolve("wire::Integration", source), "protocol.project_sync.Integration"
        )
        paths = self.docs["factoryd"]["paths"]
        self.assertNotIn("/v1/projects/{id}/project-engineer", paths)
        self.assertNotIn("/v1/projects/{id}/release-agent", paths)
        self.assertNotIn("/engineer-runtime/{runner}/{command}", paths)
        self.assertIn("post", paths["/chat-runtime/{runner}/{command}"])
        self.assertIn("post", paths["/v1/runners/{id}/validations/next"])
        self.assertNotIn("/v1/runners/{id}/project-engineer/{project}", paths)

    def test_parser_nesting_serde_and_raw_strings(self):
        self.assertEqual(
            rust_schema.split("Option<Vec<String>>, u64"), ["Option<Vec<String>>", "u64"]
        )
        text = '{ let url = "https://example.test/}"; let value = r#"{"x":"}"}"#; } tail'
        self.assertEqual(rust_schema.closing(text, 0), text.index(" tail") - 1)
        source = rust_schema.ROOT / "crates/factory-protocol/src/lib.rs"
        request = rust_schema.schema("RegisterRunner", source)
        runner = rust_schema.SCHEMAS[request["$ref"].split("/")[-1]]
        self.assertNotIn("capabilities", runner["required"])
        self.assertFalse(runner["additionalProperties"])
        self.assertEqual(
            rust_schema.schema(
                "Vec<Observation>", rust_schema.ROOT / "crates/factory-protocol/src/releases.rs"
            )["items"]["$ref"],
            "#/components/schemas/protocol.releases.Observation",
        )
        source = rust_schema.ROOT / "crates/factory-protocol/src/desktop_reads.rs"
        self.assertEqual(
            rust_schema.resolve("super::IntentArchiveCursor", source),
            "protocol.IntentArchiveCursor",
        )
        self.assertEqual(
            rust_schema.resolve("self::ViewQuery", source), "protocol.desktop_reads.ViewQuery"
        )
        source = rust_schema.ROOT / "crates/factory-protocol/src/subagents.rs"
        self.assertEqual(
            rust_schema.resolve("crate::ArchiveWindow", source), "protocol.desktop.ArchiveWindow"
        )
        self.assertIsNone(rust_schema.resolve("crate::nonexistent::ArchiveWindow", source))

    def test_store_result_is_independent_of_closure_layout(self):
        for expression in (
            "app.store.chat_admin_grant(project, root)",
            "{\n app.store\n .chat_admin_grant(project, root)\n }",
            "{ app.store.chat_admin_grant(project, root).map(|grant| grant) }",
        ):
            with self.subTest(expression=expression):
                body = f"no_cache(db_call(RequestId::new(), move || {expression},).await)"
                self.assertEqual(rust_schema.returned_store_method(body), "chat_admin_grant")
        self.assertIsNone(
            rust_schema.returned_store_method(
                "db_call(id, move || { store.check(id)?; store.save(id) }).await"
            )
        )

    def test_multiline_includes_reexports_and_serde_attributes(self):
        self.addCleanup(rust_schema.load)
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory).resolve()
            protocol = root / "crates/factory-protocol/src"
            server = root / "crates/factoryd/src"
            core = root / "crates/factory-core/src"
            for path in (protocol, server / "access", core, root / "shared"):
                path.mkdir(parents=True)
            (root / "shared/intent-states.tsv").write_text("", encoding="utf-8")
            (core / "lib.rs").write_text("", encoding="utf-8")
            (protocol / "lib.rs").write_text('include!(\n "actions.rs"\n);', encoding="utf-8")
            (server / "access.rs").write_text(
                "mod grants;\npub use grants::{other,\n grant,};", encoding="utf-8"
            )
            (server / "access/grants.rs").write_text('include!("read.rs");', encoding="utf-8")
            handler = server / "access/read.rs"
            handler.write_text("pub async fn grant() -> Response { read() }", encoding="utf-8")
            with patch.object(rust_schema, "ROOT", root):
                for attr in ('rename_all="snake_case"', '\n rename_all = "snake_case",\n'):
                    (protocol / "actions.rs").write_text(
                        f"#[serde({attr})]\npub enum Action {{ WaitForTurn, }}", encoding="utf-8"
                    )
                    rust_schema.load()
                    rust_schema.build_schema("protocol.Action")
                    self.assertEqual(
                        rust_schema.SCHEMAS["protocol.Action"]["enum"], ["wait_for_turn"]
                    )
                    self.assertEqual(
                        gen.handler_source("access::grant", server / "http_router.rs")[0], handler
                    )

    def test_delimiter_scans_reuse_masking_without_changing_offsets(self):
        text = '{ let value = r##"{"nested":"}"}"##; call(")"); } tail'
        rust_schema.masked_literals.cache_clear()
        with patch.object(rust_schema.re, "sub", wraps=rust_schema.re.sub) as substitute:
            self.assertEqual(rust_schema.closing(text, 0), text.index(" tail") - 1)
            self.assertEqual(
                rust_schema.closing(text, text.index("("), "(", ")"), text.index("; }") - 1
            )
        self.assertEqual(substitute.call_count, 1)
        self.assertEqual(len(rust_schema.masked_literals(text)), len(text))

    def test_type_resolution_only_reads_wire_aliases_once_per_source(self):
        source = rust_schema.ROOT / "crates/factoryd/src/store/project_checks.rs"
        rust_schema.wire_module.cache_clear()
        with patch.object(
            Path, "read_text", return_value="use factory_protocol::project_checks as wire;"
        ) as read:
            self.assertIsNone(rust_schema.resolve("String", source))
            read.assert_not_called()
            self.assertEqual(
                rust_schema.resolve("wire::Run", source), "protocol.project_checks.Run"
            )
            self.assertEqual(
                rust_schema.resolve("wire::Run", source), "protocol.project_checks.Run"
            )
            read.assert_called_once_with(encoding="utf-8")
        # A new generation must observe changed source, not a previous alias.
        rust_schema.load()
        with patch.object(
            Path, "read_text", return_value="use factory_protocol::project_sync::{self as wire};"
        ):
            self.assertEqual(
                rust_schema.resolve("wire::Integration", source),
                "protocol.project_sync.Integration",
            )
        rust_schema.wire_module.cache_clear()

    def test_store_read_module_inherits_the_parent_protocol_alias(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / "checks.rs").write_text(
                "use factory_protocol::project_checks as wire;\nmod reads;", encoding="utf-8"
            )
            (root / "checks").mkdir()
            reads = root / "checks/reads.rs"
            reads.write_text("use super::*;", encoding="utf-8")
            self.assertEqual(rust_schema.resolve("wire::Run", reads), "protocol.project_checks.Run")

    def test_retired_snapshots_and_gui_callback(self):
        for path in ("/v1/snapshot", "/v1/desktop/snapshot", "/v1/runners/{id}/snapshot"):
            op = self.docs["factoryd"]["paths"][path]["get"]
            self.assertTrue(op["deprecated"])
            self.assertIn("410", op["responses"])
            self.assertNotIn("200", op["responses"])
        gui = self.docs["factory-gui"]
        self.assertEqual(gui["security"], [])
        self.assertEqual(gui["servers"][0]["url"], "http://127.0.0.1:52818")
        callback = gui["paths"]["/mcp-oauth/callback"]["get"]
        self.assertEqual({p["name"] for p in callback["parameters"]}, {"state", "code", "error"})
        self.assertEqual(set(callback["responses"]), {"200", "400"})

    def test_swagger_is_local_and_no_external_validator(self):
        html = (HERE / "index.html").read_text()
        for asset in re.findall(r'(?:src|href)="(\./[^"]+)"', html):
            self.assertTrue((HERE / asset).is_file(), asset)
        js = (HERE / "swagger-initializer.js").read_text()
        self.assertIn("validatorUrl: null", js)
        self.assertIn("persistAuthorization: false", js)
        self.assertIn("supportedSubmitMethods: []", js)
        for doc in self.docs:
            self.assertIn(f"./{doc}.openapi.json", js)
        manifest = json.loads((HERE / "vendor/checksums.json").read_text())
        for name, digest in manifest.items():
            self.assertEqual(
                hashlib.sha256((HERE / "vendor" / name).read_bytes()).hexdigest(), digest
            )


if __name__ == "__main__":
    unittest.main()
