"""Drawer groups retain the desktop separators without changing other headings."""
from pathlib import Path
import re
import unittest

ROOT = Path(__file__).resolve().parents[2]
SOURCES = ROOT / "android/app/src/main/kotlin/dev/yoloforge/mobile"


class DrawerSectionsTest(unittest.TestCase):
    def test_agent_shortcuts_and_their_status_polling_are_removed(self):
        drawer = (SOURCES / "ActivityDrawer.kt").read_text(encoding="utf-8")
        self.assertIn('"Agenten", selected == Section.ACTIVITY', drawer)
        self.assertIn("Runnable { projectAgents() }", drawer)
        self.assertNotIn("AgentNavigationView", drawer)
        self.assertNotIn("agentsMenuActions", drawer)
        refresh = (SOURCES / "ActivityDrawerData.kt").read_text(encoding="utf-8")
        self.assertNotIn("/agents", refresh)
        self.assertNotIn("renderAgentsMenu", refresh)
        self.assertIn("renderDirectsMenu(result); renderIntentsMenu(result)", refresh)

    def test_drawer_separates_groups_but_not_first_project_heading(self):
        source = (SOURCES / "ActivityDrawer.kt").read_text(encoding="utf-8")
        headings = re.findall(
            r'sectionLabel\(rows, "([^"]+)"(, separated = true)?\)', source
        )
        self.assertEqual(headings, [
            ("PROJEKT", ""),
            ("FACTORY", ", separated = true"),
            ("AI PROVIDER", ", separated = true"),
            ("APP", ", separated = true"),
        ])

    def test_separator_is_opt_in_and_rendered_above_label_in_same_column(self):
        source = (SOURCES / "ActivityWidgets.kt").read_text(encoding="utf-8")
        heading = source.split("internal fun MainActivity.sectionLabel(", 1)[1]
        heading = heading.split("internal fun MainActivity.navigationRow(", 1)[0]
        self.assertIn("separated: Boolean = false", heading)
        self.assertRegex(heading, r"Column\s*\{\s*if \(separated\)\s*\{\s*HorizontalDivider\(")
        self.assertLess(heading.index("HorizontalDivider("), heading.index("material3.Text("))
        self.assertIn("padding(top = 16.dp, bottom = 1.dp)", heading)
        self.assertIn("thickness = 1.dp", heading)
        self.assertIn("Color(FactoryStyle.LINE)", heading)
        self.assertIn("padding(top = 9.dp, bottom = 6.dp)", heading)

    def test_desktop_reference_separates_factory_and_provider_groups(self):
        desktop = ROOT / "crates/factory-gui/src"
        for filename, label, collapsed in [
            ("views/shell.rs", "FACTORY", "collapsed"),
            ("ai_providers.rs", "AI PROVIDER", "app.settings.sidebar_collapsed"),
        ]:
            source = (desktop / filename).read_text(encoding="utf-8")
            # Desktop's icon rail keeps group separators but hides headings.
            self.assertRegex(source, rf'ui\.separator\(\);\s*ui\.add_space\(10\.0\);\s*'
                             rf'if !{re.escape(collapsed)}\s*\{{\s*'
                             rf'ui\.colored_label\(MUTED,\s*"{label}"\)')


if __name__ == "__main__":
    unittest.main()
