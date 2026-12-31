"""Architectural regression: no optional catalog dependency in durable submission paths."""

import re
import unittest

from mobile_sources import kotlin_files


class OptionalMcpBoundaries(unittest.TestCase):
    def body(self, method):
        declarations = []
        pattern = rf"(?:internal )?fun MainActivity\.{method}\("
        for path in kotlin_files():
            if not path.name.startswith("Activity"):
                continue
            source = path.read_text(encoding="utf-8")
            for match in re.finditer(pattern, source):
                body = re.split(
                    r"\n(?:(?:internal|private) )?fun ", source[match.end() :], maxsplit=1
                )[0]
                declarations.append(body)
        self.assertTrue(declarations, method)
        return "\n".join(declarations)

    def assert_no_catalog_dependency(self, body):
        for forbidden in (
            "loadMcps(",
            "mcpSubmitChecking",
            "mcpChecking",
            "McpObservation",
            "/mcp/local",
            "McpPickerDialog",
            "MCPs werden geladen",
        ):
            self.assertNotIn(forbidden, body)

    def test_submission_and_delivery_are_independent_of_catalogs(self):
        for method in ("submitDraft", "sessionComposer", "write", "deliver"):
            with self.subTest(method=method):
                self.assert_no_catalog_dependency(self.body(method))

    def test_options_persistence_must_not_fetch_the_catalog(self):
        # This screen also hosts the picker. Background observation is allowed.
        source = self.body("showSessionOptions")
        for forbidden in ("loadMcps(", "/mcp/local", "mcpSubmitChecking", "mcpChecking"):
            self.assertNotIn(forbidden, source)


if __name__ == "__main__":
    unittest.main()
