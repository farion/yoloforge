import tempfile
import unittest
from pathlib import Path

from check_kotlin_size import code_lines, io_path, violations


class KotlinSizeTests(unittest.TestCase):
    def test_windows_runner_paths_keep_verbatim_prefixes(self):
        long_path = "C:\\runner\\" + "nested\\" * 60 + "android"
        self.assertEqual("\\\\?\\" + long_path, io_path(long_path, windows=True))
        self.assertEqual(
            "\\\\?\\UNC\\host\\share\\android", io_path("\\\\host\\share\\android", windows=True)
        )
        self.assertEqual("\\\\?\\C:\\runner", io_path("\\\\?\\C:\\runner", windows=True))
        self.assertEqual("/runner/android", io_path("/runner/android", windows=False))

    def test_blank_lines_and_nested_comments_are_not_code(self):
        self.assertEqual(
            2, code_lines("// comment\n\nclass Example {\n/* outer\n/* inner */\n*/\n}\n")
        )

    def test_strings_characters_and_backtick_names_are_not_comments(self):
        self.assertEqual(
            5,
            code_lines(
                'val url = "https://factory.example"\n'
                'val escaped = "\\"/* still a string"\n'
                "val quote = '\\''\n"
                "val `/* not a comment */` = 1\n"
                'val end = "end" // trailing comment\n'
            ),
        )

    def test_raw_strings_count_content_and_do_not_hide_code(self):
        self.assertEqual(
            5, code_lines('val content = """\n// content\n/* content */\n"""\nval end = 1\n')
        )

    def test_exact_limit_is_allowed_and_nested_and_top_level_code_are_bounded(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            allowed = root / "app/src/main/kotlin/Allowed.kt"
            allowed.parent.mkdir(parents=True)
            allowed.write_text("val value = 1\n" * 800)
            self.assertEqual([], list(violations(root)))
            allowed.write_text("class Outer {\nclass Inner {\n" + "val v = 1\n" * 797 + "}\n}\n")
            self.assertEqual([(Path(io_path(allowed)), 801)], list(violations(root)))

    def test_windows_paths_preserve_drive_unc_and_existing_verbatim_prefixes(self):
        self.assertEqual(r"\\?\C:\checkout\android", io_path(r"C:\checkout\android", windows=True))
        self.assertEqual(
            r"\\?\UNC\server\share\android", io_path(r"\\server\share\android", windows=True)
        )
        self.assertEqual(r"\\?\C:\checkout", io_path(r"\\?\C:\checkout", windows=True))
        self.assertEqual("/checkout/android", io_path("/checkout/android", windows=False))

    def test_long_checkout_paths_are_read_without_skipping_oversized_sources(self):
        with tempfile.TemporaryDirectory(dir=io_path(tempfile.gettempdir())) as directory:
            root = Path(io_path(directory))
            for index in range(6):
                root /= f"checkout-{index}-" + "x" * 40
            source = root / "app/src/androidTest/kotlin/Large.kt"
            source.parent.mkdir(parents=True)
            source.write_text("fun action() = Unit\n" * 801, encoding="utf-8")
            ordinary_root = str(root).removeprefix("\\\\?\\")
            self.assertGreater(len(ordinary_root), 260)
            self.assertEqual([(source, 801)], list(violations(Path(ordinary_root))))

    def test_every_source_set_including_kotlin_tests_is_checked(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            expected = []
            modules = {
                "app": ("main", "test", "androidTest", "release"),
                "shared": (
                    "commonMain",
                    "commonTest",
                    "androidMain",
                    "androidUnitTest",
                    "androidInstrumentedTest",
                    "iosMain",
                    "iosTest",
                    "iosArm64Main",
                    "iosSimulatorArm64Test",
                ),
            }
            for module, sets in modules.items():
                for source in sets:
                    path = root / module / "src" / source / "kotlin/dev/yoloforge/mobile/Large.kt"
                    path.parent.mkdir(parents=True)
                    path.write_text("fun action() = Unit\n" * 801, encoding="utf-8")
                    expected.append((Path(io_path(path)), 801))
                generated = root / module / "build/generated/Large.kt"
                generated.parent.mkdir(parents=True)
                generated.write_text("generated\n" * 801, encoding="utf-8")
            self.assertCountEqual(expected, violations(root))


if __name__ == "__main__":
    unittest.main()
