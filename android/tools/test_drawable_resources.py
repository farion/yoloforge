"""Catch orphaned drawable icons before the Android lint build."""
from pathlib import Path
import re
import unittest


MAIN = Path(__file__).resolve().parents[1] / "app/src/main"


class DrawableResourcesTest(unittest.TestCase):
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
