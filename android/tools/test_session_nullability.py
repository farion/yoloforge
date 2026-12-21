"""Keep optional session paths/blockers nullable across the Android UI boundary."""
from pathlib import Path
import unittest

SOURCES = Path(__file__).resolve().parents[1] / "app/src/main/kotlin/dev/yoloforge/mobile"


class SessionNullabilityTest(unittest.TestCase):
    def test_intent_without_run_passes_optional_path_to_editor(self):
        source = (SOURCES / "ActivityConversationProjection.kt").read_text(encoding="utf-8")
        waiting = source.split("if (run == null) {", 1)[1].split(
            'openRun = run!!.optString("id")', 1
        )[0]
        # Queued/new Intents have neither a run nor a continuation prompt path.
        self.assertRegex(waiting, r"updateEditor\(\s*path\s*,\s*path\s*,")
        self.assertNotIn("path!!", waiting)

    def test_session_blockers_are_not_forced_non_null(self):
        source = (SOURCES / "ActivitySessions.kt").read_text(encoding="utf-8")
        self.assertNotRegex(source, r"blocked\s*!!")
        self.assertNotRegex(source, r"(?:discussion|completed)PromptBlocker\([^;{}]*?\)\s*!!")


if __name__ == "__main__":
    unittest.main()
