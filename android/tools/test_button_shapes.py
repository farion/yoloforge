"""Filled and outlined actions must not fall back to Material's pill shape."""
from pathlib import Path
import re
import unittest

SOURCES = Path(__file__).resolve().parents[1] / "app/src/main/kotlin/dev/yoloforge/mobile"
BUTTON = re.compile(r"\b(?:Button|OutlinedButton|FilledTonalButton|ElevatedButton)\(")
TOKENS = re.compile(r'"(?:\\.|[^"\\])*"|//[^\n]*|/\*[\s\S]*?\*/|[()]')


def button_arguments(source, start):
    depth = 1
    for token in TOKENS.finditer(source, start):
        if token.group() == "(":
            depth += 1
        elif token.group() == ")":
            depth -= 1
            if depth == 0:
                return source[start:token.start()]
    raise AssertionError("Button argument list is not closed")


class ButtonShapesTest(unittest.TestCase):
    def test_all_compose_action_buttons_use_the_shared_control_shape(self):
        checked = 0
        for path in SOURCES.glob("*.kt"):
            source = path.read_text(encoding="utf-8")
            for match in BUTTON.finditer(source):
                if ("import android.widget.Button" in source
                        and not source[:match.start()].endswith("androidx.compose.material3.")):
                    continue
                with self.subTest(file=path.name, line=source.count("\n", 0, match.start()) + 1):
                    arguments = button_arguments(source, match.end())
                    # The send group clips its rectangular inner button at the outer Surface.
                    if path.name == "ComposerScreen.kt":
                        self.assertIn("shape = RectangleShape", arguments)
                        self.assertIn("shape = FactoryControlShape", source)
                    else:
                        self.assertIn("shape = FactoryControlShape", arguments)
                    checked += 1
        self.assertGreaterEqual(checked, 13)

    def test_control_shape_is_fixed_not_proportional_to_button_height(self):
        theme = (SOURCES / "YoloTheme.kt").read_text(encoding="utf-8")
        self.assertIn("FactoryControlShape = RoundedCornerShape(4.dp)", theme)

    def test_argument_reader_handles_nested_callbacks_and_quoted_parentheses(self):
        source = 'onClick = { submit(mode, ")") }, shape = FactoryControlShape) { Text("x") }'
        self.assertEqual(button_arguments(source, 0), source.split(') { Text')[0])


if __name__ == "__main__":
    unittest.main()
