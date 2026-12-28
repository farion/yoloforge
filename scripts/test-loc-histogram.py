#!/usr/bin/env python3
"""Database-free tests; cloc itself is optional for running this suite."""
import contextlib
import importlib.util
import io
import json
from pathlib import Path, PurePosixPath, PureWindowsPath
import subprocess
import unittest
from unittest.mock import patch


SPEC = importlib.util.spec_from_file_location("loc_histogram", Path(__file__).with_name("loc-histogram.py"))
hist = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(hist)


class LocHistogramTests(unittest.TestCase):
    def test_bins_cover_boundaries_and_separate_the_800_line_limit(self):
        values = [0, 1, 50, 51, 100, 101, 200, 201, 500, 501, 800, 801,
                  1000, 1001, 2000, 2001, 5000, 5001, 100_000]
        self.assertEqual([1, 2, 2, 2, 2, 2, 2, 2, 2, 2], hist.histogram(values))
        self.assertEqual(
            ["0", "1–50", "51–100", "101–200", "201–500", "501–800",
             "801–1.000", "1.001–2.000", "2.001–5.000", "> 5.000"],
            list(hist.bin_labels()),
        )

    def test_only_code_counts_and_identical_files_remain_separate(self):
        report = {
            "header": {"cloc_version": "2.08"},
            "a.rs": {"language": "Rust", "code": 800, "comment": 100, "blank": 20},
            "b.rs": {"language": "Rust", "code": 800, "comment": 100, "blank": 20},
            "script.py": {"language": "Python", "code": 801},
            "SUM": {"code": 2401},
        }
        self.assertEqual({"Rust": [800, 800], "Python": [801]}, hist.group_files(report))
        text = hist.render(hist.group_files(report))
        self.assertIn("Rust: 2 Dateien, 1.600 LOC, 0 Dateien > 800 LOC", text)
        self.assertIn("Python: 1 Datei, 801 LOC, 1 Datei > 800 LOC", text)
        self.assertIn("Java: keine Dateien", text)

    def test_render_scales_per_language_and_shows_rare_files(self):
        text = hist.render({"Rust": [10] * 100 + [900], "Python": [20]}, ["Rust", "Python"], width=10)
        self.assertEqual(2, text.count("##########"))
        row = next(line for line in text.splitlines() if "801–1.000" in line and "#" in line)
        self.assertTrue(row.endswith("  #"))
        self.assertEqual(1, hist.render({"Rust": [1]}, ["Rust", "Rust"]).count("Rust:"))
        self.assertIn("Rust: 1 Datei, 0 LOC", hist.render({"Rust": [0]}, ["Rust"]))

    def test_cloc_is_called_without_git_and_without_duplicate_suppression(self):
        result = subprocess.CompletedProcess([], 0, stdout=json.dumps({
            "file.kt": {"language": "Kotlin", "code": 12},
        }))
        native_root = Path("/project with spaces")
        for root, expected in (
            (native_root, str(native_root)),
            (PurePosixPath("/project with spaces"), "/project with spaces"),
            (PureWindowsPath("C:/project with spaces"), "C:\\project with spaces"),
        ):
            with self.subTest(root=root), \
                    patch.object(hist.subprocess, "run", return_value=result) as run:
                self.assertEqual({"Kotlin": [12]}, hist.count_files(root, "/tools/cloc.pl"))
                args = run.call_args.args[0]
                self.assertEqual(["perl", "/tools/cloc.pl", expected], args[:3])
                self.assertIn("--by-file", args)
                self.assertIn("--skip-uniqueness", args)
                self.assertIn("--exclude-dir=" + ",".join(hist.EXCLUDED_DIRS), args)
                self.assertTrue(run.call_args.kwargs["check"])
                self.assertNotIn("shell", run.call_args.kwargs)

    def test_missing_cloc_and_failed_or_invalid_output_are_explicit_errors(self):
        errors = [
            FileNotFoundError(2, "not found", "cloc"),
            PermissionError(13, "not executable", "cloc"),
            subprocess.CalledProcessError(1, ["cloc"], stderr="cannot read source"),
            ValueError("invalid JSON"),
        ]
        for error in errors:
            with self.subTest(error=error), patch.object(hist, "file_report", side_effect=error):
                with contextlib.redirect_stderr(io.StringIO()) as output:
                    with self.assertRaises(SystemExit) as failure:
                        hist.main([])
                self.assertEqual(2, failure.exception.code)
                self.assertIn("error:", output.getvalue())

    def test_cli_can_select_languages_or_all_formats(self):
        with patch.object(hist, "file_report", return_value={
            "schema.sql": {"language": "SQL", "code": 2},
            "lib.rs": {"language": "Rust", "code": 3},
        }):
            with contextlib.redirect_stdout(io.StringIO()) as output:
                self.assertEqual(0, hist.main(["--all-languages"]))
            self.assertIn("SQL:", output.getvalue())
            with contextlib.redirect_stdout(io.StringIO()) as output:
                hist.main(["--languages", "Rust", "--width", "5"])
            self.assertIn("Rust:", output.getvalue())
            self.assertNotIn("SQL:", output.getvalue())

    def test_invalid_width_and_directory_are_rejected_before_counting(self):
        for arguments in (["--width", "0"], ["--width", "121"], [str(Path(__file__))],
                          ["--all-languages", "--languages", "Rust"]):
            with self.subTest(arguments=arguments), patch.object(hist, "file_report") as count:
                with contextlib.redirect_stderr(io.StringIO()):
                    with self.assertRaises(SystemExit):
                        hist.main(arguments)
                count.assert_not_called()

    def test_invalid_counts_are_not_silently_reported_as_empty_languages(self):
        with self.assertRaises(ValueError):
            hist.group_files({"bad.rs": {"language": "Rust", "code": -1}})
        with self.assertRaises(KeyError):
            hist.group_files({"bad.rs": {"code": 10}})

    def test_limit_check_is_inclusive_and_applies_only_to_selected_languages(self):
        for values, arguments, expected in (
            ({"Rust": [800]}, ["--languages", "Rust", "--check-limit"], 0),
            ({"Rust": [801]}, ["--languages", "Rust", "--check-limit"], 1),
            ({"Rust": [800], "Python": [900]}, ["--languages", "Rust", "--check-limit"], 0),
            ({"Rust": [800], "Python": [900]}, ["--all-languages", "--check-limit"], 1),
            ({"Rust": [801]}, ["--languages", "Rust"], 0),
        ):
            with self.subTest(arguments=arguments, values=values):
                report = {
                    f"{language}/{index}": {"language": language, "code": code}
                    for language, counts in values.items() for index, code in enumerate(counts)
                }
                with patch.object(hist, "file_report", return_value=report):
                    with contextlib.redirect_stdout(io.StringIO()):
                        with contextlib.redirect_stderr(io.StringIO()):
                            self.assertEqual(expected, hist.main(arguments))

    def test_limit_failure_names_each_file_and_checks_identical_tests_and_vendor(self):
        report = {
            "src/lib.rs": {"language": "Rust", "code": 800},
            "tests/cases.rs": {"language": "Rust", "code": 801},
            "tests/identical.rs": {"language": "Rust", "code": 801},
            "vendor/bindings.rs": {"language": "Rust", "code": 900},
            "other.py": {"language": "Python", "code": 901},
        }
        with patch.object(hist, "file_report", return_value=report), \
                contextlib.redirect_stdout(io.StringIO()), \
                contextlib.redirect_stderr(io.StringIO()) as errors:
            self.assertEqual(1, hist.main(["--languages", "Rust", "--check-limit"]))
        self.assertEqual(errors.getvalue().splitlines(), [
            "tests/cases.rs: 801 Codezeilen (maximal 800)",
            "tests/identical.rs: 801 Codezeilen (maximal 800)",
            "vendor/bindings.rs: 900 Codezeilen (maximal 800)",
        ])

    def test_real_cloc_counts_comments_raw_strings_tests_and_vendor(self):
        import shutil
        import tempfile
        if not shutil.which("cloc"):
            self.skipTest("cloc is not installed")
        with tempfile.TemporaryDirectory() as raw:
            root = Path(raw)
            for name in ("src/main.rs", "tests/cases.rs", "vendor/bindings.rs"):
                path = root / name
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text(
                    "// comment\n\n/* outer /* nested */ comment */\n"
                    'const TEXT: &str = r###"\n// raw string content\n"###;\n'
                    + "fn item() {}\n" * 798, encoding="utf-8",
                )
            (root / "node_modules").mkdir()
            (root / "node_modules/dependency.rs").write_text("fn item() {}\n" * 1000)
            with contextlib.redirect_stdout(io.StringIO()), \
                    contextlib.redirect_stderr(io.StringIO()) as errors:
                self.assertEqual(1, hist.main([raw, "--languages", "Rust", "--check-limit"]))
            diagnostics = errors.getvalue()
            for name in ("src/main.rs", "tests/cases.rs", "vendor/bindings.rs"):
                self.assertIn(f"{root / name}: 801 Codezeilen", diagnostics)
            self.assertNotIn("dependency.rs", diagnostics)


if __name__ == "__main__":
    unittest.main()
