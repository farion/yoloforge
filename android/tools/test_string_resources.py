"""Catch orphaned localized strings before the Android lint build."""
from pathlib import Path
import re
import unittest
import xml.etree.ElementTree as ET


MAIN = Path(__file__).resolve().parents[1] / "app/src/main"


class StringResourcesTest(unittest.TestCase):
    def test_strings_have_production_references_in_every_locale(self):
        references = set()
        for path in MAIN.rglob("*"):
            if path.suffix not in {".kt", ".java", ".xml"}:
                continue
            references.update(re.findall(
                r"(?:\bR\.string\.|@string/)(\w+)\b",
                path.read_text(encoding="utf-8")))
        resources = sorted((MAIN / "res").glob("values*/*.xml"))
        self.assertTrue(resources, "Expected production string resources")
        for path in resources:
            with self.subTest(resource=str(path.relative_to(MAIN))):
                names = {
                    item.attrib["name"]
                    for item in ET.parse(path).getroot().findall("string")
                }
                self.assertEqual(
                    [], sorted(names - references),
                    "Remove obsolete strings in every locale rather than "
                    "suppressing UnusedResources lint")


if __name__ == "__main__":
    unittest.main()
