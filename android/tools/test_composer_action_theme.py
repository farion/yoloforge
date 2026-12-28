"""View-hosted composer actions need readable icons and space above the IME."""
from pathlib import Path
import unittest

SOURCES = Path(__file__).resolve().parents[1] / "app/src/main/kotlin/dev/yoloforge/mobile"


class ComposerActionThemeTest(unittest.TestCase):
    def test_prompt_button_row_has_its_own_subtle_background(self):
        screen = (SOURCES / "ComposerScreen.kt").read_text(encoding="utf-8")
        actions = screen.split("private fun CompactComposerActions(", 1)[1]
        self.assertIn(
            'Modifier.fillMaxWidth().background(Color(FactoryStyle.CONTROL)).testTag("prompt-actions")',
            actions,
        )
        self.assertIn("Modifier.fillMaxWidth().background(Color(FactoryStyle.CELL))", screen)

    def test_theme_provides_foreground_without_requiring_a_surface_host(self):
        theme = (SOURCES / "YoloTheme.kt").read_text(encoding="utf-8")
        self.assertRegex(
            theme,
            r"MaterialTheme\(colorScheme = yoloColors\)\s*\{\s*"
            r"CompositionLocalProvider\(LocalContentColor provides "
            r"MaterialTheme\.colorScheme\.onSurface, content = content\)",
        )
        self.assertIn("onSurface = Color(FactoryStyle.TEXT)", theme)
        composer = (SOURCES / "IntentComposer.kt").read_text(encoding="utf-8")
        actions = composer.split("@JvmField val actions", 1)[1]
        self.assertRegex(actions, r"YoloTheme\s*\{\s*IntentComposerActions\(")

    def test_action_row_has_spacing_inside_the_keyboard_safe_area(self):
        actions = (SOURCES / "IntentComposerActions.kt").read_text(encoding="utf-8")
        self.assertIn("Modifier.padding(horizontal = 10.dp, vertical = 8.dp)", actions)
        # Insets belong to the Activity, not each embedded ComposeView.
        self.assertNotIn("imePadding", actions)
        container = (SOURCES / "ActivityContainer.kt").read_text(encoding="utf-8")
        self.assertIn("WindowInsetsCompat.Type.ime()", container)
        self.assertIn("bottom + edges.bottom", container)


if __name__ == "__main__":
    unittest.main()
