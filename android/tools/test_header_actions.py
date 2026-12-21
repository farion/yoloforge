"""All Android header helpers must share overflow placement and role icons."""
from pathlib import Path
import re
import unittest

SOURCES = Path(__file__).resolve().parents[1] / "app/src/main/kotlin/dev/yoloforge/mobile"


class HeaderActionsTest(unittest.TestCase):
    def test_navigation_icons_use_the_same_placement_as_icon_buttons(self):
        source = (SOURCES / "ActivityWidgets.kt").read_text()
        helper = source.split("internal fun MainActivity.navigationIcon(", 1)[1].split(
            "internal fun MainActivity.text(", 1
        )[0]
        self.assertIn("iconButton(parent, icon, label, null)", helper)
        self.assertNotIn("addView(", helper)
        self.assertIn("it.blocked = blocked", helper)
        self.assertIn("it.action = action", helper)

    def test_shared_icon_button_marks_overflow_for_order_independent_placement(self):
        source = (SOURCES / "ActivityScreens.kt").read_text()
        self.assertIn("addAction(target, button, resource == R.drawable.ic_dots_three)", source)

    def test_overview_integrator_uses_the_shared_integrator_icon(self):
        source = (SOURCES / "ActivityOverview.kt").read_text()
        self.assertRegex(source, re.compile(
            r'navigationIcon\(header,\s*R\.drawable\.ic_plugs_connected,\s*"Integrator öffnen"'
        ))


if __name__ == "__main__":
    unittest.main()
