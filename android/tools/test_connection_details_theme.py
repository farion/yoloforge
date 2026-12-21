"""The View-hosted connection screen must establish its own Material surface."""
from pathlib import Path
import unittest

SOURCES = Path(__file__).resolve().parents[1] / "app/src/main/kotlin/dev/yoloforge/mobile"


class ConnectionDetailsThemeTest(unittest.TestCase):
    def test_connection_screen_provides_surface_before_rendering_content(self):
        source = (SOURCES / "ConnectionDetailsScreen.kt").read_text(encoding="utf-8")
        self.assertIn("import androidx.compose.material3.Surface", source)
        self.assertRegex(
            source,
            r"fun ConnectionDetailsScreen\(state: ConnectionUiState\)\s*\{\s*"
            r"Surface\s*\{\s*ConnectionDetailsContent\(state\)\s*\}",
        )

    def test_dark_surface_and_foreground_are_paired_in_the_theme(self):
        theme = (SOURCES / "YoloTheme.kt").read_text(encoding="utf-8")
        self.assertIn("surface = Color(FactoryStyle.PANEL)", theme)
        self.assertIn("onSurface = Color(FactoryStyle.TEXT)", theme)


if __name__ == "__main__":
    unittest.main()
