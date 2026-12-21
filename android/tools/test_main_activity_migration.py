"""The Android entry point must be Kotlin, not a facade over the former Java Activity."""
from pathlib import Path
import re
import unittest

ROOT = Path(__file__).resolve().parents[1]
SOURCES = ROOT / "app/src/main/kotlin/dev/yoloforge/mobile"


class MainActivityMigration(unittest.TestCase):
    def test_real_kotlin_entry_point_has_no_java_activity_fallback(self):
        self.assertFalse((ROOT / "app/src/main/java/dev/yoloforge/mobile/MainActivity.java").exists())
        source = (SOURCES / "MainActivity.kt").read_text(encoding="utf-8")
        self.assertRegex(source, r"class MainActivity\s*:\s*ComponentActivity\(\)")
        for method in ("onCreate", "onStart", "onStop", "onDestroy", "onSaveInstanceState"):
            self.assertRegex(source, rf"override fun {method}\(")
        self.assertIn("@Synchronized", source)

    def test_lifecycle_observation_is_installed_at_creation_not_each_start(self):
        source = (SOURCES / "MainActivity.kt").read_text(encoding="utf-8")
        creation = source.split("override fun onCreate(", 1)[1].split("override fun onNewIntent(", 1)[0]
        start = source.split("override fun onStart(", 1)[1].split("override fun onStop(", 1)[0]
        self.assertIn("McpObservation.install(this)", creation)
        self.assertNotIn("McpObservation.install", start)
        self.assertNotIn("repeatOnLifecycle", start)

    def test_delivery_and_history_are_actual_kotlin_implementations(self):
        for name, signature in (
            ("ActivityDeliveryTransport.kt", r"fun MainActivity\.deliver\("),
            ("ActivityComposer.kt", r"fun MainActivity\.submitDraft\("),
            ("ActivityConversationHistory.kt", r"fun ActivityConversation\.request\("),
            ("ActivityConversationTranscript.kt", r"fun ActivityConversation\.renderMessages\("),
        ):
            source = (SOURCES / name).read_text(encoding="utf-8")
            self.assertRegex(source, signature)
            self.assertNotIn("LegacyMainActivity", source)

    def test_cold_start_checks_initialization_before_reading_the_lateinit_frame(self):
        activity = (SOURCES / "MainActivity.kt").read_text(encoding="utf-8")
        loading = (SOURCES / "ActivitySnapshotLoading.kt").read_text(encoding="utf-8")
        self.assertRegex(activity, r"val hasScreen: Boolean\s+get\(\) = ::frame\.isInitialized")
        self.assertIn('if (!hasScreen) screen("Verbinden")', loading)
        self.assertIn("BooleanSupplier { hasScreen &&", activity)
        for source in (activity, loading):
            self.assertNotRegex(source, r"\bframe\s*[!=]=\s*null")


if __name__ == "__main__":
    unittest.main()
