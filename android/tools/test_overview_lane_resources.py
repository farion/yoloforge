"""Lane counts must select localized singular/plural forms using the count."""
from pathlib import Path
import unittest
import xml.etree.ElementTree as ET


MAIN = Path(__file__).resolve().parents[1] / "app/src/main"


class OverviewLaneResourcesTest(unittest.TestCase):
    def test_limit_caption_has_singular_and_plural_in_each_locale(self):
        for locale in ("values", "values-en"):
            with self.subTest(locale=locale):
                root = ET.fromstring(
                    (MAIN / "res" / locale / "strings.xml").read_text(encoding="utf-8"))
                self.assertIsNone(root.find("string[@name='overview_lane_count_limit']"))
                plural = root.find("plurals[@name='overview_lane_count_limit']")
                self.assertIsNotNone(plural)
                forms = {item.attrib["quantity"]: item.text for item in plural}
                self.assertEqual(set(forms), {"one", "other"})
                self.assertIn("(%2$d Intent)", forms["one"])
                self.assertIn("(%2$d Intents)", forms["other"])
                for text in forms.values():
                    for argument in ("%1$s", "%2$d", "%3$d"):
                        self.assertIn(argument, text)

    def test_limit_caption_selects_quantity_from_count_not_limit(self):
        source = (MAIN / "kotlin/dev/yoloforge/mobile/OverviewLane.kt").read_text(
            encoding="utf-8")
        self.assertIn(
            "resources.getQuantityString(R.plurals.overview_lane_count_limit, count, title, count, limit)",
            source)
        self.assertNotIn("R.string.overview_lane_count_limit", source)

    def test_capacity_caption_pluralizes_waiting_not_occupied(self):
        for locale in ("values", "values-en"):
            with self.subTest(locale=locale):
                root = ET.fromstring(
                    (MAIN / "res" / locale / "strings.xml").read_text(encoding="utf-8"))
                self.assertIsNone(root.find("string[@name='overview_lane_capacity']"))
                plural = root.find("plurals[@name='overview_lane_capacity']")
                self.assertIsNotNone(plural)
                forms = {item.attrib["quantity"]: item.text for item in plural}
                self.assertEqual(set(forms), {"one", "other"})
                self.assertIn("%4$d Intent ", forms["one"])
                self.assertIn("%4$d Intents ", forms["other"])
                for text in forms.values():
                    for argument in ("%1$s", "%2$d", "%3$d", "%4$d"):
                        self.assertIn(argument, text)
        source = (MAIN / "kotlin/dev/yoloforge/mobile/OverviewLane.kt").read_text(
            encoding="utf-8")
        self.assertIn(
            "resources.getQuantityString(R.plurals.overview_lane_capacity, waiting, title, occupied, limit, waiting)",
            source)
        self.assertNotIn("R.string.overview_lane_capacity", source)


if __name__ == "__main__":
    unittest.main()
