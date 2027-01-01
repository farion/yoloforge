#!/usr/bin/env python3
"""Textuelle Histogramme der Codezeilen pro Datei, gezählt mit cloc.

    python3 scripts/loc-histogram.py
    python3 scripts/loc-histogram.py /anderes/projekt --languages Rust Python
    python3 scripts/loc-histogram.py --cloc /pfad/zu/cloc.pl

Verwendet installiertes cloc oder lädt eine prüfsummengepinnte offizielle Version.
Außerhalb von Windows wird Perl benötigt. Kommentare und
Leerzeilen zählen nicht mit. Vendor-Code wird mitgezählt, Build-/Cache-Ordner
werden ausgelassen. Identische Dateien werden jeweils einzeln gezählt.
"""

import argparse
from collections import defaultdict
from concurrent.futures import ThreadPoolExecutor
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

import cloc_tool
from preflight import command_directory


ROOT = Path(__file__).resolve().parents[1]
LANGUAGES = ("Rust", "Kotlin", "Python", "Java", "JavaScript")
EXCLUDED_DIRS = (
    ".git",
    "target",
    "build",
    "node_modules",
    ".gradle",
    ".kotlin",
    ".factory-data",
)
UPPER_BOUNDS = (0, 50, 100, 200, 500, 800, 1000, 2000, 5000, None)
LIMIT = 800


def positive_width(value):
    width = int(value)
    if not 1 <= width <= 120:
        raise argparse.ArgumentTypeError("Die Balkenbreite muss zwischen 1 und 120 liegen.")
    return width


def file_report(root, cloc=None, languages=(), *, file_list=None):
    """Delegate language detection and comment/string handling to cloc."""
    cloc = cloc_tool.resolve(cloc)
    executable = ["perl", cloc] if Path(cloc).suffix.lower() == ".pl" else [cloc]
    result = subprocess.run(
        [
            *executable,
            "--list-file=" + command_directory(file_list)
            if file_list is not None
            else command_directory(root),
            "--by-file",
            "--json",
            "--quiet",
            "--skip-uniqueness",
            "--exclude-dir=" + ",".join(EXCLUDED_DIRS),
            *(["--include-lang=" + ",".join(languages)] if languages else []),
        ],
        check=True,
        capture_output=True,
        text=True,
        encoding="utf-8",
    )
    return json.loads(result.stdout)


def parallel_file_report(root, cloc=None, languages=()):
    """Use cloc's list-file input; its built-in multiprocessing excludes Windows."""
    cloc = cloc_tool.resolve(cloc)
    files = []
    for directory, children, names in os.walk(root):
        children[:] = [name for name in children if name not in EXCLUDED_DIRS]
        files.extend(Path(command_directory(Path(directory) / name)).as_posix() for name in names)
    with tempfile.TemporaryDirectory(prefix="yoloforge-cloc-") as raw:
        lists = []
        for index in range(min(4, len(files))):
            path = Path(raw) / f"{index}.txt"
            path.write_text("\n".join(files[index::4]) + "\n", encoding="utf-8")
            lists.append(path)
        with ThreadPoolExecutor(max_workers=4) as pool:
            reports = pool.map(
                lambda path: file_report(root, cloc, languages, file_list=path), lists
            )
            return {
                path: entry
                for report in reports
                for path, entry in report.items()
                if path not in ("header", "SUM")
            }


def count_files(root, cloc=None):
    return group_files(file_report(root, cloc))


def file_counts(report):
    for path, entry in report.items():
        if path in ("header", "SUM"):
            continue
        language = entry["language"]
        code = entry["code"]
        if not isinstance(language, str) or type(code) is not int or code < 0:
            raise ValueError(f"Ungültige cloc-Dateistatistik für {path}.")
        yield path, language, code


def group_files(report):
    languages = defaultdict(list)
    for _, language, code in file_counts(report):
        languages[language].append(code)
    return dict(languages)


def histogram(values):
    counts = [0] * len(UPPER_BOUNDS)
    for value in values:
        for index, upper in enumerate(UPPER_BOUNDS):
            if upper is None or value <= upper:
                counts[index] += 1
                break
    return counts


def number(value):
    return f"{value:,}".replace(",", ".")


def file_count(value):
    return f"{number(value)} {'Datei' if value == 1 else 'Dateien'}"


def bin_labels():
    lower = 0
    for upper in UPPER_BOUNDS:
        if upper is None:
            yield f"> {number(lower - 1)}"
        elif lower == upper:
            yield str(upper)
        else:
            yield f"{number(lower)}–{number(upper)}"
        if upper is not None:
            lower = upper + 1


def render(languages, selected=LANGUAGES, width=32):
    sections = [
        "LOC pro Datei (ohne Leerzeilen und Kommentare).",
        "Balken: Anzahl Dateien, je Sprache separat skaliert.",
        "Ausgeschlossen: " + ", ".join(EXCLUDED_DIRS) + ". Vendor-Code ist enthalten.",
    ]
    for language in dict.fromkeys(selected):
        values = languages.get(language, [])
        if not values:
            sections.append(f"\n{language}: keine Dateien")
            continue
        counts = histogram(values)
        peak = max(counts)
        oversized = sum(value > LIMIT for value in values)
        lines = [
            f"\n{language}: {file_count(len(values))}, {number(sum(values))} LOC, "
            f"{file_count(oversized)} > {LIMIT} LOC",
            f"{'LOC/Datei':>12}  {'Dateien':>7}  {'Anteil':>6}",
        ]
        for label, count in zip(bin_labels(), counts):
            bar = "#" * max(1, round(count * width / peak)) if count else ""
            lines.append(
                f"{label:>12}  {number(count):>7}  {count / len(values):5.1%}  {bar}".rstrip()
            )
        sections.append("\n".join(lines))
    return "\n".join(sections)


def main(argv=None):
    parser = argparse.ArgumentParser(
        description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter
    )
    parser.add_argument(
        "root",
        nargs="?",
        type=Path,
        default=ROOT,
        help="Projektverzeichnis (Standard: dieses Repository)",
    )
    selection = parser.add_mutually_exclusive_group()
    selection.add_argument(
        "--languages", nargs="+", default=LANGUAGES, help="Sprachnamen gemäß cloc"
    )
    selection.add_argument(
        "--all-languages",
        action="store_true",
        help="Alle von cloc gefundenen Sprachen/Formate anzeigen",
    )
    parser.add_argument(
        "--width", type=positive_width, default=32, help="Maximale Balkenbreite (Standard: 32)"
    )
    parser.add_argument(
        "--cloc", help="cloc-Programm oder Pfad zu cloc.pl (Standard: PATH oder gepinnter Download)"
    )
    parser.add_argument(
        "--check-limit",
        action="store_true",
        help="Mit Fehler beenden, falls eine ausgewählte Datei mehr als 800 Codezeilen hat",
    )
    args = parser.parse_args(argv)
    if not args.root.is_dir():
        parser.error(f"Kein Projektverzeichnis: {args.root}")
    try:
        counter = parallel_file_report if os.name == "nt" else file_report
        report = counter(
            args.root.resolve(), args.cloc, () if args.all_languages else args.languages
        )
        languages = group_files(report)
    except FileNotFoundError as error:
        parser.error(
            f"Programm fehlt: {error.filename}. cloc installieren oder --cloc /pfad/zu/cloc.pl angeben; .pl benötigt Perl."
        )
    except OSError as error:
        parser.error(f"cloc kann nicht gestartet werden: {error}")
    except subprocess.CalledProcessError as error:
        parser.error("cloc fehlgeschlagen: " + (error.stderr or error.stdout or str(error)).strip())
    except (ValueError, KeyError, TypeError) as error:
        parser.error(f"Ungültige cloc-Ausgabe: {error}")
    selected = sorted(languages) if args.all_languages else args.languages
    print(render(languages, selected, args.width))
    oversized = (
        sorted(
            (path, code)
            for path, language, code in file_counts(report)
            if language in selected and code > LIMIT
        )
        if args.check_limit
        else []
    )
    for path, code in oversized:
        print(f"{path}: {code} Codezeilen (maximal {LIMIT})", file=sys.stderr)
    return int(bool(oversized))


if __name__ == "__main__":
    raise SystemExit(main())
