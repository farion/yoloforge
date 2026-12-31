"""Filled and outlined actions must not fall back to Material's pill shape."""

import re
import unittest

from mobile_sources import kotlin_files

BUTTON = re.compile(r"\b(?:Button|OutlinedButton|FilledTonalButton|ElevatedButton)\s*\(")
TOKENS = re.compile(r'"(?:\\.|[^"\\])*"|//[^\n]*|/\*[\s\S]*?\*/|[()]')


def button_arguments(source, start):
    depth = 1
    for token in TOKENS.finditer(source, start):
        if token.group() == "(":
            depth += 1
        elif token.group() == ")":
            depth -= 1
            if depth == 0:
                return source[start : token.start()]
    raise AssertionError("Button argument list is not closed")


class ButtonShapesTest(unittest.TestCase):
    def test_all_compose_action_buttons_use_the_shared_control_shape(self):
        checked = 0
        for path in kotlin_files():
            source = path.read_text(encoding="utf-8")
            for match in BUTTON.finditer(source):
                if "import android.widget.Button" in source and not source[
                    : match.start()
                ].endswith("androidx.compose.material3."):
                    continue
                with self.subTest(file=path.name, line=source.count("\n", 0, match.start()) + 1):
                    arguments = button_arguments(source, match.end())
                    # The send group clips its rectangular inner button at the outer Surface.
                    if path.name == "ComposerScreen.kt":
                        self.assertRegex(arguments, r"\bshape\s*=\s*RectangleShape\b")
                        self.assertRegex(source, r"\bshape\s*=\s*FactoryControlShape\b")
                    else:
                        self.assertRegex(arguments, r"\bshape\s*=\s*FactoryControlShape\b")
                    checked += 1
        self.assertGreater(checked, 0)

    def test_argument_reader_handles_nested_callbacks_and_quoted_parentheses(self):
        source = 'onClick = { submit(mode, ")") }, shape = FactoryControlShape) { Text("x") }'
        self.assertEqual(button_arguments(source, 0), source.split(") { Text")[0])


if __name__ == "__main__":
    unittest.main()
