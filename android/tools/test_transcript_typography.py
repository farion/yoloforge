"""Keep Android's native answer typography aligned with the desktop palette."""
import re
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
MOBILE = ROOT / "android/app/src/main/kotlin/dev/yoloforge/mobile"


class TranscriptTypographyContractTest(unittest.TestCase):
    def test_emphasis_color_matches_desktop_not_status_amber(self):
        desktop = (ROOT / "crates/factory-gui/src/conversation.rs").read_text(encoding="utf-8")
        mobile = (MOBILE / "TranscriptTypography.kt").read_text(encoding="utf-8")
        rgb = re.search(r"pub const EMPHASIS:.*?from_rgb\((\d+), (\d+), (\d+)\)", desktop)
        self.assertIsNotNone(rgb)
        expected = "0xff" + "".join(f"{int(value):02x}" for value in rgb.groups())
        self.assertIn(f"EMPHASIS: Int = {expected}.toInt()", mobile)
        self.assertIn("strong(run) -> EMPHASIS", mobile)

    def test_inline_code_background_matches_desktop(self):
        desktop = (ROOT / "crates/factory-gui/src/conversation/selection.rs").read_text(encoding="utf-8")
        mobile = (MOBILE / "TranscriptTypography.kt").read_text(encoding="utf-8")
        rgb = re.search(r"code_bg_color = Color32::from_rgb\((\d+), (\d+), (\d+)\)", desktop)
        self.assertIsNotNone(rgb)
        expected = "0xff" + "".join(f"{int(value):02x}" for value in rgb.groups())
        self.assertIn(f"CODE_BACKGROUND: Int = {expected}.toInt()", mobile)


if __name__ == "__main__":
    unittest.main()
