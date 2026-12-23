"""Catch orphaned drawable icons before the Android lint build."""
from pathlib import Path
import re
import unittest
import xml.etree.ElementTree as ET


MAIN = Path(__file__).resolve().parents[1] / "app/src/main"


class DrawableResourcesTest(unittest.TestCase):
    def test_acceptance_actions_use_plain_check(self):
        source = MAIN / "kotlin/dev/yoloforge/mobile"
        card = (source / "WorkCardView.kt").read_text(encoding="utf-8")
        details = (source / "ActivityIntentDetails.kt").read_text(encoding="utf-8")
        self.assertIn(
            "Icon(painterResource(R.drawable.ic_check), IntentAction.Accept.label,", card)
        self.assertIn(
            "iconButton(R.drawable.ic_check, IntentAction.Accept.label, null)", details)
        self.assertRegex(
            details,
            r'if \(includeAccept && IntentFlow\.permits\(ticket, "accept"\)\) menu\.action\('
            r'\s*action\.label,\s*R\.drawable\.ic_check,')

    def test_plain_check_has_no_circle(self):
        vector = ET.parse(MAIN / "res/drawable/ic_check.xml").getroot()
        paths = vector.findall("path")
        self.assertEqual(1, len(paths))
        android = "{http://schemas.android.com/apk/res/android}"
        self.assertEqual("M216,72 L104,184 L48,128", paths[0].get(android + "pathData"))
        self.assertEqual("round", paths[0].get(android + "strokeLineCap"))
        self.assertEqual("round", paths[0].get(android + "strokeLineJoin"))

    def test_drawable_icons_have_production_references(self):
        references = set()
        for path in MAIN.rglob("*"):
            if path.suffix not in {".kt", ".java", ".xml"}:
                continue
            references.update(re.findall(
                r"(?:\bR\.drawable\.|@drawable/)(ic_\w+)\b",
                path.read_text(encoding="utf-8")))
        icons = {path.stem for path in (MAIN / "res").glob("drawable*/ic_*.xml")}
        self.assertTrue(icons, "Expected production drawable icons")
        self.assertEqual(
            [], sorted(icons - references),
            "Remove unused icons rather than suppressing UnusedResources lint")


if __name__ == "__main__":
    unittest.main()
