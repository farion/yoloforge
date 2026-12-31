"""Gradle source sets shared by the Android host and Compose Multiplatform checks."""

from check_kotlin_size import ROOT, source_roots


def production_sets(root=ROOT):
    for sources in source_roots(root):
        for folder in sources.iterdir():
            if (
                folder.is_dir()
                and "test" not in folder.name.lower()
                and "fixture" not in folder.name.lower()
            ):
                yield folder


def kotlin_files(root=ROOT):
    for folder in production_sets(root):
        yield from folder.rglob("*.kt")


def android_resources(root=ROOT):
    """Only Android-compatible source sets can use or supply Android R resources."""
    for folder in production_sets(root):
        if folder.parent.parent.name == "app" or folder.name in ("commonMain", "androidMain"):
            yield folder


def android_references(root=ROOT):
    for folder in android_resources(root):
        for path in folder.rglob("*"):
            if path.suffix in {".kt", ".java", ".xml"}:
                yield path.read_text(encoding="utf-8")
