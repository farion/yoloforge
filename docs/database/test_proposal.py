"""Static proposal consistency only: no DB, application process or migration."""

import importlib.util
import re
import unittest
from collections import Counter
from pathlib import Path

HERE = Path(__file__).resolve().parent
PROPOSAL = HERE / "proposal"
spec = importlib.util.spec_from_file_location("proposal_inventory", HERE / "generate.py")
gen = importlib.util.module_from_spec(spec)
spec.loader.exec_module(gen)


def table_names(text):
    return re.findall(r"^\| `([a-z_]+)` \|", text, re.M)


def mapping_rows(text):
    for row in text.splitlines():
        if row.startswith("| `"):
            cells = row.split("|")
            yield (re.findall(r"`(\w+)`", cells[1]), re.findall(r"`(\w+)`", cells[2]))


def struct_fields(path, name):
    text = path.read_text()
    body = re.search(r"\bstruct " + name + r"\s*\{(.*?)^\}", text, re.S | re.M)[1]
    return set(re.findall(r"^\s*(?:pub(?:\([^)]*\))?\s+)?(\w+)\s*:", body, re.M))


def field_mapping(text, heading):
    section = text.split(heading + "\n", 1)[1].split("\n## ", 1)[0]
    return [field for fields, _ in mapping_rows(section) for field in fields]


class ProposalTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.catalog = (PROPOSAL / "catalog.md").read_text()
        cls.runner = (PROPOSAL / "runner.md").read_text()
        cls.factory_targets = table_names(cls.catalog.split("## Runner:", 1)[0])
        cls.runner_targets = table_names(cls.runner.split("## Vollständige Inhaltsabdeckung", 1)[0])
        cls.models = {"Factory": gen.factory(), "Runner": gen.runner()}
        text = (PROPOSAL / "mapping.md").read_text()
        cls.mapping = dict(zip(("Factory", "Runner"), text.split("## Runner\n", 1)))

    def test_counted_catalogs_are_unique_and_match_claims(self):
        self.assertEqual(len(self.factory_targets), 148)
        self.assertEqual(len(self.runner_targets), 40)
        for names in (self.factory_targets, self.runner_targets):
            self.assertEqual(len(names), len(set(names)))
        self.assertIn("**148**", (PROPOSAL / "README.md").read_text())
        self.assertIn("**40**", (PROPOSAL / "README.md").read_text())

    def test_every_existing_table_is_mapped_exactly_once(self):
        for component, model in self.models.items():
            fields = [
                name for sources, _ in mapping_rows(self.mapping[component]) for name in sources
            ]
            self.assertEqual(set(fields), set(model["tables"]), component)
            self.assertTrue(all(count == 1 for count in Counter(fields).values()), component)

    def test_mapping_targets_exist_in_the_respective_database_model(self):
        for component, allowed in (
            ("Factory", self.factory_targets),
            ("Runner", self.runner_targets),
        ):
            targets = {name for _, names in mapping_rows(self.mapping[component]) for name in names}
            self.assertFalse(targets - set(allowed), (component, targets - set(allowed)))

    def test_runner_does_not_mirror_factory_catalogs_or_preserve_generic_nodes(self):
        forbidden = {
            "configuration_versions",
            "configuration_role_models",
            "project_versions",
            "model_accesses",
            "model_access_versions",
            "skills",
            "skill_versions",
            "mcp_endpoints",
            "mcp_versions",
            "command_nodes",
            "request_nodes",
            "event_nodes",
        }
        self.assertFalse(set(self.runner_targets) & forbidden)
        self.assertNotIn("command_nodes", self.factory_targets)
        self.assertFalse(
            any(name.endswith("_nodes") for name in self.factory_targets + self.runner_targets)
        )

    def test_runner_domain_counts_and_shared_inputs(self):
        counts = []
        section = self.runner.split("## Lokaler Tabellenkatalog", 1)[1].split("### Warum 40", 1)[0]
        for group in re.split(r"^### [A-D]\.", section, flags=re.M)[1:]:
            counts.append(len(table_names(group)))
        self.assertEqual(counts, [11, 12, 7, 10])
        self.assertIn("mcp_inputs", self.runner_targets)
        self.assertNotIn("git_execution_commands", self.runner_targets)
        self.assertNotIn("command_report_outbox", self.runner_targets)
        self.assertIn("commands.git_execution_id", self.runner)

    def test_record_and_agent_cursor_field_name_coverage(self):
        root = gen.ROOT / "crates/factory-runner/src"
        checks = [
            (root / "journal.rs", "Record", "## Vollständige Inhaltsabdeckung des heutigen Record"),
            (root / "agent.rs", "Execution", "## Unterfelder: Agent Execution"),
            (root / "archive.rs", "Cursor", "## Unterfelder: Archive Cursor"),
            (
                gen.ROOT / "crates/factory-core/src/command_domain.rs",
                "RunnerCommand",
                "## Unterfelder: empfangener RunnerCommand",
            ),
            (
                gen.ROOT / "crates/factory-core/src/command_domain.rs",
                "AgentSpec",
                "## Unterfelder: empfangener AgentSpec",
            ),
        ]
        for path, name, heading in checks:
            mapped = field_mapping(self.runner, heading)
            self.assertEqual(set(mapped), struct_fields(path, name), name)
            self.assertEqual(len(mapped), len(set(mapped)), name)

    def test_pending_archive_batch_and_sidecar_states_are_not_silently_discarded(self):
        section = self.runner.split("## Unterfelder: Archive Cursor", 1)[1].split("\n## ", 1)[0]
        pending = next(targets for fields, targets in mapping_rows(section) if "pending" in fields)
        self.assertIn("archive_upload_messages", pending)
        self.assertIn("message_revisions", pending)
        self.assertIn("message_parts", pending)
        self.assertIn("binding.json", self.runner)
        self.assertIn("CheckpointSpec.context", self.runner)
        self.assertIn("Hosting-Quittung", self.runner)

    def test_core_diagram_is_an_explicit_package_free_subset(self):
        for file, allowed in (("core", self.factory_targets), ("runner-core", self.runner_targets)):
            source = (PROPOSAL / f"{file}.laml").read_text()
            names = re.findall(r"^\s*class (\w+)", source, re.M)
            self.assertEqual(len(names), len(set(names)))
            self.assertFalse(set(names) - set(allowed))
            self.assertIn("type: class", source)
            self.assertNotIn("package ", source)
            self.assertTrue((PROPOSAL / f"{file}.svg").is_file())

    def test_local_proposal_links_resolve(self):
        for path in PROPOSAL.glob("*.md"):
            for link in re.findall(r"\]\(([^)]+)\)", path.read_text()):
                if "://" not in link and not link.startswith("#"):
                    self.assertTrue((path.parent / link.split("#", 1)[0]).is_file(), (path, link))


if __name__ == "__main__":
    unittest.main()
