"""Keep Android's native answer typography aligned with the desktop palette."""

import re
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
COMMON = ROOT / "android/shared/src/commonMain/kotlin/dev/yoloforge/mobile"


class TranscriptTypographyContractTest(unittest.TestCase):
    def test_emphasis_color_matches_desktop_not_status_amber(self):
        desktop = (ROOT / "crates/factory-gui/src/conversation.rs").read_text(encoding="utf-8")
        mobile = (COMMON / "TranscriptTypography.kt").read_text(encoding="utf-8")
        rgb = re.search(r"pub const EMPHASIS:.*?from_rgb\((\d+), (\d+), (\d+)\)", desktop)
        self.assertIsNotNone(rgb)
        expected = "0xff" + "".join(f"{int(value):02x}" for value in rgb.groups())
        self.assertRegex(mobile, rf"\bEMPHASIS\s*:\s*Int\s*=\s*{expected}\b")

    def test_inline_code_background_matches_desktop(self):
        desktop = (ROOT / "crates/factory-gui/src/conversation/selection.rs").read_text(
            encoding="utf-8"
        )
        mobile = (COMMON / "TranscriptTypography.kt").read_text(encoding="utf-8")
        rgb = re.search(r"code_bg_color = Color32::from_rgb\((\d+), (\d+), (\d+)\)", desktop)
        self.assertIsNotNone(rgb)
        expected = "0xff" + "".join(f"{int(value):02x}" for value in rgb.groups())
        self.assertRegex(mobile, r"\bCODE_BACKGROUND\s*:\s*Int\s*=\s*FactoryColors\.PANEL\b")
        palette = (COMMON / "FactoryColors.kt").read_text(encoding="utf-8")
        self.assertRegex(palette, rf"\bPANEL\s*:\s*Int\s*=\s*{expected}\b")


if __name__ == "__main__":
    unittest.main()
