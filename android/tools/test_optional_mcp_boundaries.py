"""Architectural regression: no optional catalog dependency in durable submission paths."""
from pathlib import Path
import re
import unittest

ROOT = Path(__file__).resolve().parents[1]


class OptionalMcpBoundaries(unittest.TestCase):
    def body(self, method):
        declarations = []
        pattern = rf"(?:internal )?fun MainActivity\.{method}\("
        for path in (ROOT / "app/src/main/kotlin/dev/yoloforge/mobile").glob("Activity*.kt"):
            source = path.read_text(encoding="utf-8")
            match = re.search(pattern, source)
            if match:
                body = re.split(r"\n(?:internal )?fun MainActivity\.", source[match.end():], maxsplit=1)[0]
                declarations.append(body)
        self.assertEqual(len(declarations), 1, method)
        return declarations[0]

    def compact(self, body):
        return re.sub(r"\s+", "", body).replace("!!", "").replace(".Companion.", ".")

    def assert_no_catalog_dependency(self, body):
        for forbidden in ("loadMcps(", "mcpSubmitChecking", "mcpChecking",
                          "/mcp/local", "MCPs werden geladen"):
            self.assertNotIn(forbidden, body)

    def test_intent_submission_prepares_outbox_without_catalog_read(self):
        body = self.body("submitDraft")
        self.assert_no_catalog_dependency(body)
        self.assertIn("Outbox(vault).prepare(", body)
        self.assertIn('retry("Der Intent wird gerade übermittelt.")', body)

    def test_chat_submission_uses_the_same_existing_write_protocol_without_catalog_read(self):
        body = self.body("sessionComposer").split("state.sendDelivery", 1)[1]
        self.assert_no_catalog_dependency(body)
        self.assertIn('write("POST",target,body,draftPath)', self.compact(body))

    def test_explicit_option_save_does_not_block_delivery_queue_with_catalog_read(self):
        body = self.body("showSessionOptions")
        self.assert_no_catalog_dependency(body)
        self.assertIn('write("PUT",requireNotNull(path),body)', self.compact(body))

    def test_mcp_dialogs_do_not_load_the_unrelated_model_catalog(self):
        intent = self.compact(self.body("chooseIntentOptions"))
        session = self.compact(self.body("loadSessionOptions"))
        self.assertIn("if(model)DirectOptions.load(api(),project)elseDirectOptions()", intent)
        self.assertIn("if(model)DirectOptions.load(", session)
        self.assertIn("elseif(current.optBoolean(\"mcp_editable\"))DirectOptions()elsenull", session)

    def test_intent_mcp_dialog_restores_saved_ids_before_catalog_and_saves_its_canonical_selection(self):
        body = self.compact(self.body("chooseIntentOptions"))
        self.assertIn("selected.add(composeMcps.optString(i))", body)
        self.assertIn("composeMcps=JSONArray(chosen)", body)
        self.assertIn("picker.replaceChoices(fresh.mcps,composeMcps==null)", body)
        self.assertNotIn("renderMcpChecks", body)


if __name__ == "__main__":
    unittest.main()
