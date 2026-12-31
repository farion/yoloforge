"""Source contracts must read UTF-8 independently of the runner's locale."""

import io
from pathlib import Path
import unittest
from unittest.mock import patch


class SourceEncodingTest(unittest.TestCase):
    def test_android_contracts_with_windows_default_encoding(self):
        # Load the other contracts before patching I/O; Python imports already
        # decode Python source as UTF-8, even on legacy Windows locales.
        suite = unittest.TestSuite()
        for path in sorted(Path(__file__).parent.glob("test_*.py")):
            if path.stem != Path(__file__).stem:
                suite.addTests(unittest.defaultTestLoader.loadTestsFromName(path.stem))
        real_open = io.open

        def windows_open(
            file,
            mode="r",
            buffering=-1,
            encoding=None,
            errors=None,
            newline=None,
            closefd=True,
            opener=None,
        ):
            if "b" not in mode and encoding in (None, "locale"):
                encoding = "cp1252"
            return real_open(file, mode, buffering, encoding, errors, newline, closefd, opener)

        result = unittest.TestResult()
        # Also override UTF-8 mode on Linux hosts: pathlib resolves omitted
        # encodings through text_encoding before calling io.open.
        with (
            patch("io.text_encoding", lambda encoding, stacklevel=2: encoding or "locale"),
            patch("io.open", windows_open),
        ):
            suite.run(result)
        self.assertGreater(result.testsRun, 0)
        self.assertFalse(result.skipped)
        self.assertTrue(
            result.wasSuccessful(),
            "\n".join(detail for _, detail in result.failures + result.errors),
        )


if __name__ == "__main__":
    unittest.main()
