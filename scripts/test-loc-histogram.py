#!/usr/bin/env python3
"""Database-free tests, including the real provisioned cloc."""

import contextlib
import importlib.util
import io
import hashlib
import json
from pathlib import Path, PurePosixPath, PureWindowsPath
import subprocess
import tempfile
import unittest
from unittest.mock import patch


SPEC = importlib.util.spec_from_file_location(
    "loc_histogram", Path(__file__).with_name("loc-histogram.py")
)
hist = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(hist)


class ClocProvisioningTests(unittest.TestCase):
    def test_installed_tool_and_explicit_overrides_do_not_download(self):
        tool = hist.cloc_tool
        with (
            patch.object(tool.shutil, "which", return_value="/tools/cloc"),
            patch.object(tool, "provision") as provision,
        ):
            self.assertEqual("/tools/cloc", tool.resolve())
            self.assertEqual("/custom/missing.pl", tool.resolve("/custom/missing.pl"))
            provision.assert_not_called()
        with (
            patch.object(tool.shutil, "which", return_value=None),
            patch.object(tool, "provision", return_value="/cached/cloc.pl") as provision,
        ):
            self.assertEqual("/cached/cloc.pl", tool.resolve())
            provision.assert_called_once_with()

    def test_official_assets_are_verified_and_cached_for_both_platforms(self):
        tool = hist.cloc_tool
        data = b"official test asset"
        pins = dict.fromkeys(("exe", "pl"), hashlib.sha256(data).hexdigest())
        for windows, suffix in ((True, "exe"), (False, "pl")):
            with (
                self.subTest(windows=windows),
                tempfile.TemporaryDirectory() as raw,
                patch.object(tool, "PINS", pins),
                patch.object(tool.shutil, "which", return_value="/usr/bin/perl"),
                patch.object(tool.urllib.request, "urlopen") as download,
            ):
                download.return_value.__enter__.return_value.read.return_value = data
                target = Path(tool.provision(raw, windows=windows))
                self.assertEqual(f"cloc-{tool.VERSION}.{suffix}", target.name)
                self.assertEqual(data, target.read_bytes())
                self.assertEqual(
                    f"https://github.com/AlDanial/cloc/releases/download/v{tool.VERSION}/{target.name}",
                    download.call_args.args[0],
                )
                self.assertEqual(str(target), tool.provision(raw, windows=windows))
                download.assert_called_once()
                target.write_bytes(b"corrupted")
                with self.assertRaisesRegex(ValueError, "checksum"):
                    tool.provision(raw, windows=windows)
                download.assert_called_once()

    def test_bad_or_oversized_downloads_are_not_installed(self):
        tool = hist.cloc_tool
        for data in (b"incorrect checksum", b"x" * (tool.MAX_BYTES + 1)):
            with (
                self.subTest(size=len(data)),
                tempfile.TemporaryDirectory() as raw,
                patch.object(tool.urllib.request, "urlopen") as download,
            ):
                download.return_value.__enter__.return_value.read.return_value = data
                with self.assertRaises(ValueError):
                    tool.provision(raw, windows=True)
                self.assertEqual([], list(Path(raw).iterdir()))

    def test_windows_standalone_asset_does_not_require_perl(self):
        tool = hist.cloc_tool
        with (
            tempfile.TemporaryDirectory() as raw,
            patch.object(tool.shutil, "which", return_value=None) as which,
            patch.object(tool.urllib.request, "urlopen", side_effect=OSError("offline")),
        ):
            with self.assertRaisesRegex(OSError, "offline"):
                tool.provision(raw, windows=True)
            which.assert_not_called()
            with self.assertRaises(FileNotFoundError) as failure:
                tool.provision(raw, windows=False)
            self.assertEqual("perl", failure.exception.filename)

    def test_provisioned_windows_asset_is_executed_without_perl(self):
        with (
            patch.object(hist.cloc_tool, "resolve", return_value="C:/cache/cloc.exe"),
            patch.object(
                hist.subprocess, "run", return_value=subprocess.CompletedProcess([], 0, stdout="{}")
            ) as run,
        ):
            self.assertEqual({}, hist.file_report(Path(".")))
            self.assertEqual(["C:/cache/cloc.exe", "."], run.call_args.args[0][:2])


class LocHistogramTests(unittest.TestCase):
    def test_parallel_cloc_matches_directory_count_without_losing_files(self):
        with tempfile.TemporaryDirectory() as raw:
            root = Path(raw)
            for name in (
                "src/main.rs",
                "tests/identical.rs",
                "vendor/identical.rs",
                "space dir/script.py",
                "other/config.toml",
                "build/ignored.rs",
                "nested/target/ignored.py",
            ):
                path = root / name
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text(
                    "# comment\nprint('fixture')\n" if path.suffix == ".py" else "fn item() {}\n",
                    encoding="utf-8",
                )
            sequential = hist.file_report(root, languages=("Rust", "Python"))
            parallel = hist.parallel_file_report(root, languages=("Rust", "Python"))

            def entries(report):
                return {
                    Path(path): (language, code)
                    for path, language, code in hist.file_counts(report)
                }

            expected = {
                root / "src/main.rs": ("Rust", 1),
                root / "tests/identical.rs": ("Rust", 1),
                root / "vendor/identical.rs": ("Rust", 1),
                root / "space dir/script.py": ("Python", 1),
            }
            self.assertEqual(entries(sequential), expected)
            self.assertEqual(entries(parallel), expected)

    def test_parallel_cloc_propagates_each_partition_failure(self):
        with tempfile.TemporaryDirectory() as raw:
            root = Path(raw)
            for index in range(4):
                (root / f"{index}.rs").write_text("fn item() {}\n")
            for failed_index in range(4):
                with self.subTest(failed_index=failed_index):

                    def report(root, cloc, languages, *, file_list):
                        if file_list.stem == str(failed_index):
                            raise subprocess.CalledProcessError(7, ["cloc"])
                        return {}

                    with patch.object(hist, "file_report", side_effect=report):
                        with self.assertRaises(subprocess.CalledProcessError):
                            hist.parallel_file_report(root)

    def test_bins_cover_boundaries_and_separate_the_800_line_limit(self):
        values = [
            0,
            1,
            50,
            51,
            100,
            101,
            200,
            201,
            500,
            501,
            800,
            801,
            1000,
            1001,
            2000,
            2001,
            5000,
            5001,
            100_000,
        ]
        self.assertEqual([1, 2, 2, 2, 2, 2, 2, 2, 2, 2], hist.histogram(values))
        self.assertEqual(
            [
                "0",
                "1–50",
                "51–100",
                "101–200",
                "201–500",
                "501–800",
                "801–1.000",
                "1.001–2.000",
                "2.001–5.000",
                "> 5.000",
            ],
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
        text = hist.render(
            {"Rust": [10] * 100 + [900], "Python": [20]}, ["Rust", "Python"], width=10
        )
        self.assertEqual(2, text.count("##########"))
        row = next(line for line in text.splitlines() if "801–1.000" in line and "#" in line)
        self.assertTrue(row.endswith("  #"))
        self.assertEqual(1, hist.render({"Rust": [1]}, ["Rust", "Rust"]).count("Rust:"))
        self.assertIn("Rust: 1 Datei, 0 LOC", hist.render({"Rust": [0]}, ["Rust"]))

    def test_cloc_is_called_without_git_and_without_duplicate_suppression(self):
        result = subprocess.CompletedProcess(
            [],
            0,
            stdout=json.dumps(
                {
                    "file.kt": {"language": "Kotlin", "code": 12},
                }
            ),
        )
        native_root = Path("/project with spaces")
        for root, expected in (
            (native_root, str(native_root)),
            (PurePosixPath("/project with spaces"), "/project with spaces"),
            (PureWindowsPath("C:/project with spaces"), "C:\\project with spaces"),
        ):
            with (
                self.subTest(root=root),
                patch.object(hist.subprocess, "run", return_value=result) as run,
            ):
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
        with patch.object(
            hist,
            "file_report",
            return_value={
                "schema.sql": {"language": "SQL", "code": 2},
                "lib.rs": {"language": "Rust", "code": 3},
            },
        ):
            with contextlib.redirect_stdout(io.StringIO()) as output:
                self.assertEqual(0, hist.main(["--all-languages"]))
            self.assertIn("SQL:", output.getvalue())
            with contextlib.redirect_stdout(io.StringIO()) as output:
                hist.main(["--languages", "Rust", "--width", "5"])
            self.assertIn("Rust:", output.getvalue())
            self.assertNotIn("SQL:", output.getvalue())

    def test_invalid_width_and_directory_are_rejected_before_counting(self):
        for arguments in (
            ["--width", "0"],
            ["--width", "121"],
            [str(Path(__file__))],
            ["--all-languages", "--languages", "Rust"],
        ):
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
                    for language, counts in values.items()
                    for index, code in enumerate(counts)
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
        with (
            patch.object(hist, "file_report", return_value=report),
            contextlib.redirect_stdout(io.StringIO()),
            contextlib.redirect_stderr(io.StringIO()) as errors,
        ):
            self.assertEqual(1, hist.main(["--languages", "Rust", "--check-limit"]))
        self.assertEqual(
            errors.getvalue().splitlines(),
            [
                "tests/cases.rs: 801 Codezeilen (maximal 800)",
                "tests/identical.rs: 801 Codezeilen (maximal 800)",
                "vendor/bindings.rs: 900 Codezeilen (maximal 800)",
            ],
        )

    def test_real_cloc_counts_comments_raw_strings_tests_and_vendor(self):
        import tempfile

        with tempfile.TemporaryDirectory() as raw:
            root = Path(raw)
            for name in ("src/main.rs", "tests/cases.rs", "vendor/bindings.rs"):
                path = root / name
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text(
                    "// comment\n\n/* outer /* nested */ comment */\n"
                    'const TEXT: &str = r###"\n// raw string content\n"###;\n'
                    + "fn item() {}\n"
                    * 798,
                    encoding="utf-8",
                )
            (root / "node_modules").mkdir()
            (root / "node_modules/dependency.rs").write_text("fn item() {}\n" * 1000)
            with (
                contextlib.redirect_stdout(io.StringIO()),
                contextlib.redirect_stderr(io.StringIO()) as errors,
            ):
                self.assertEqual(1, hist.main([raw, "--languages", "Rust", "--check-limit"]))
            diagnostics = errors.getvalue()
            for name in ("src/main.rs", "tests/cases.rs", "vendor/bindings.rs"):
                self.assertIn(f"{root / name}: 801 Codezeilen", diagnostics)
            self.assertNotIn("dependency.rs", diagnostics)


if __name__ == "__main__":
    unittest.main()
