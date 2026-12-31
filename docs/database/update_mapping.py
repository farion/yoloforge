#!/usr/bin/env python3
"""Refresh implementation-table coverage while preserving hand-written decisions."""

import argparse
import re
import generate

PATH = generate.HERE / "proposal/mapping.md"
START = "<!-- generated implementation relations -->"
END = "<!-- end generated implementation relations -->"


def names(values):
    return ", ".join(f"`{value}`" for value in values)


def group(component, table, model):
    if table.startswith("archive_native"):
        return (
            "Native Archivvarianten",
            ["messages", "message_parts", "tool_calls", "archive_files"]
            if component == "Factory"
            else ["message_revisions", "message_parts", "archive_upload_files"],
            "Feste native Spalten und geordnete fachliche Relationen; unbekannte Varianten blockieren atomar, kein Ersatzbaum.",
        )
    if component == "Factory" and table.startswith("history_"):
        roots = {
            name
            for name, value in model["tables"].items()
            if name.startswith("history_")
            and {"event_sequence", "request_id"} <= {c["name"] for c in value["columns"]}
        }
        root = next(
            (
                name
                for name in sorted(roots, key=len, reverse=True)
                if table == name or table.startswith(name + "_")
            ),
            None,
        )
        if root is None:
            raise ValueError(f"No historical root for {table}")
        return (
            root,
            ["domain_events", "mutation_requests"],
            "Geschlossene historische Variante mit typisierten Kindrelationen. Replay bezieht sich auf den ursprünglichen Stand; Header-Referenzen schließen eine zweite Wertkopie aus.",
        )
    if component == "Runner":
        if table.startswith("question_"):
            return (
                "Fragen und Zustellung",
                [
                    "question_versions",
                    "question_fields",
                    "question_options",
                    "question_answers",
                    "answer_values",
                    "question_observations",
                ],
                "Unveränderliche native Frage-/Antwortgrundlage, geordnete Beobachtungen und einmalige Zustellquittungen; verlorene Waiter bleiben rekonstruierbar.",
            )
        if (
            table in ("workspace_specs", "workspace_spec_harness_instructions")
            or table.startswith("command_agent_")
            and not table.endswith("_results")
            or table == "command_inputs"
        ):
            return (
                "Gepinnte Eingaben",
                [
                    "workspace_specs",
                    "command_skills",
                    "command_mcps",
                    "mcp_inputs",
                    "mcp_arguments",
                    "mcp_runner_rules",
                    "prompts",
                    "prompt_files",
                    "files",
                ],
                "Unveränderliche empfangene Eingaben; Workspace-/Git-Ausführungen referenzieren denselben Spec statt eigener Plan-Kopien.",
            )
        if table.startswith("agent_"):
            return (
                "Agent-Ausführung",
                ["runtimes", "prompt_deliveries", "prompt_files", "files"],
                "Native Ausführungsidentität, Zustellgrenzen und geordnete Input-Batches sind autoritative Fachrelationen.",
            )
        if table.endswith("_results") or table == "command_outcomes":
            return (
                "Empfangene und lokale Ergebnisse",
                ["results"],
                "Empfangener Serverstand und lokale Ergebnis-Outbox sind verschiedene Nachweise mit expliziter Herkunft.",
            )
        if table == "command_review_evidence":
            return (
                "Review-Nachweise",
                ["review_operations", "operation_receipts"],
                "Originale Prüfgrundlage, Kandidat und Runtime-Nachweise bleiben an dieselbe Ausführung gebunden.",
            )
        if table in ("archive_blobs", "archive_cursors", "archive_outbox"):
            return (
                "Archive-Outbox",
                ["archive_uploads", "archive_upload_messages", "archive_upload_files"],
                "Cursor, Originalbatch und Uploadfortschritt bleiben atomar; keine neue Sendung nach unsicherer Zustellung erfinden.",
            )
    raise ValueError(f"Unmapped implementation relation: {component}/{table}")


def update(section, component, model):
    section = re.sub(re.escape(START) + r".*?" + re.escape(END) + r"\n*", "", section, flags=re.S)
    lines, mapped = [], set()
    for line in section.splitlines():
        if line.startswith("| `"):
            cells = line.split("|")
            sources = [name for name in re.findall(r"`(\w+)`", cells[1]) if name in model["tables"]]
            if not sources:
                continue
            cells[1] = " " + names(sources) + " "
            line = "|".join(cells)
            mapped.update(sources)
        lines.append(line)
    groups = {}
    for table in sorted(set(model["tables"]) - mapped):
        label, targets, decision = group(component, table, model)
        groups.setdefault(label, ([], targets, decision))[0].append(table)
    generated = [
        START,
        "",
        "### Implementierte zusätzliche Fachrelationen",
        "",
        "| Bestehende Tabellen | Zieltabellen | Entscheidung und zu bewahrende Semantik |",
        "| --- | --- | --- |",
    ]
    for label, (sources, targets, decision) in sorted(groups.items()):
        generated.append(f"| {names(sources)} | {names(targets)} | {decision} |")
    generated += ["", END]
    return "\n".join(lines).rstrip() + "\n\n" + "\n".join(generated) + "\n\n"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args()
    factory, runner = PATH.read_text().split("## Runner\n", 1)
    content = (
        update(factory, "Factory", generate.factory())
        + "## Runner\n"
        + update(runner, "Runner", generate.runner())
    )
    content = content.rstrip() + "\n"
    if args.check:
        if PATH.read_text() != content:
            raise SystemExit("mapping.md stale; run python3 docs/database/update_mapping.py")
    else:
        PATH.write_text(content)


if __name__ == "__main__":
    main()
