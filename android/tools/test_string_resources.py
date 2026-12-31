"""Catch orphaned localized strings before the Android lint build."""

import re
import unittest
import xml.etree.ElementTree as ET


from mobile_sources import android_references, android_resources


class StringResourcesTest(unittest.TestCase):
    def test_strings_have_production_references_in_every_locale(self):
        references = set()
        for source in android_references():
            references.update(re.findall(r"(?:\bR\.string\.|@string/)(\w+)\b", source))
        resources = sorted(
            path for folder in android_resources() for path in folder.glob("res/values*/*.xml")
        )
        self.assertTrue(resources, "Expected production string resources")
        for path in resources:
            with self.subTest(resource=str(path)):
                names = {item.attrib["name"] for item in ET.parse(path).getroot().findall("string")}
                self.assertEqual(
                    [],
                    sorted(names - references),
                    "Remove obsolete strings in every locale rather than "
                    "suppressing UnusedResources lint",
                )


if __name__ == "__main__":
    unittest.main()
