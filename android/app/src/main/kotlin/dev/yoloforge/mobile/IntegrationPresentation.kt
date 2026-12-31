package dev.yoloforge.mobile

import kotlin.math.max
import org.json.JSONObject

internal object IntegrationPresentation {
    fun gitTitle(operation: JSONObject): String {
        val args = operation.optJSONArray("arguments") ?: return "Git"
        val action = args.optString(if (args.optString(0) == "-c") 6 else 0)
        return when (action) {
            "" -> "Git"
            "merge",
            "merge-tree",
            "commit-tree" -> "Git Merge"
            else -> "Git $action"
        }
    }

    fun gitStatus(operation: JSONObject): String {
        if (operation.optBoolean("spawn_failed")) return "Git konnte nicht gestartet werden."
        if (operation.isNull("exit_code")) return "Durch Signal beendet"
        val exit = operation.optInt("exit_code")
        val args = operation.optJSONArray("arguments")
        if (
            exit == 1 &&
                args != null &&
                "merge-base" == args.optString(if ("-c" == args.optString(0)) 6 else 0)
        ) {
            for (i in 0..<args.length()) if ("--is-ancestor" == args.optString(i))
                return "Kein Vorfahr (Exit 1)"
        }
        return if (exit == 0) "Erfolgreich" else "Exit " + exit
    }

    fun gitDetails(operation: JSONObject): String {
        val arguments: MutableList<String> = ArrayList<String>()
        val values = operation.optJSONArray("arguments")
        if (values != null)
            for (i in 0..<values.length()) {
                val value = values.optString(i)
                arguments.add(
                    if (value.matches("[A-Za-z0-9/._=:\\-]+".toRegex())) value
                    else "'" + value.replace("'", "'\\''") + "'"
                )
            }
        val duration = max(0, operation.optLong("finished_ms") - operation.optLong("started_ms"))
        return "$ git " +
            java.lang.String.join(" ", arguments) +
            "\n" +
            operation.optString("directory") +
            "\n" +
            gitStatus(operation) +
            " · " +
            duration +
            " ms"
    }

    fun gitLog(result: JSONObject, missing: String?, empty: String?, truncated: String?): String {
        val text = StringBuilder(gitDetails(IntentFlow.child(result, "operation")!!))
        val stdout: String = IntentFlow.field(result, "stdout")
        val stderr: String = IntentFlow.field(result, "stderr")
        if (result.isNull("stdout") && result.isNull("stderr")) text.append("\n\n").append(missing)
        else if (stdout.isEmpty() && stderr.isEmpty()) text.append("\n\n").append(empty)
        else {
            if (!stdout.isEmpty()) text.append("\n\nstdout:\n").append(stdout)
            if (!stderr.isEmpty()) text.append("\n\nstderr:\n").append(stderr)
        }
        if (result.optBoolean("truncated")) text.append("\n… ").append(truncated)
        return text.toString()
    }

    fun integrationProgress(view: JSONObject): JSONObject? {
        val progress = view.optJSONObject("integration_progress")
        if (progress == null || "integrated" != progress.optString("status")) return progress
        val events = view.optJSONArray("integration_events")
        if (events != null)
            for (i in 0..<events.length()) {
                val item = events.optJSONObject(i)
                if (
                    item != null &&
                        item.optLong("integration", -1) == progress.optLong("integration") &&
                        "factory_merged" == item.optString("step")
                )
                    return null
            }
        return progress
    }

    fun integrationStatus(progress: JSONObject): String {
        return when (progress.optString("status")) {
            "integrated" -> "Im Factory-Stand übernommen"
            "proposed" ->
                when (progress.optString("validation_state")) {
                    "running" -> "Validierung läuft"
                    "queued" -> "Validierung wartet auf geeigneten Projekt-Runner"
                    "succeeded" -> "Validiert · wartet auf Übernahme in den Factory-Stand"
                    "failed",
                    "script_error" -> "Validierung fehlgeschlagen"
                    "interrupted" -> "Validierung unterbrochen · wartet auf Wiederholung"
                    else ->
                        if (progress.optBoolean("working")) "Validierung läuft"
                        else "Integrationskandidat wartet auf erfolgreiche Validierung"
                }

            "queued" ->
                if (progress.optBoolean("working")) "Factory führt den Git Merge aus"
                else "Wartet auf Git Merge"
            "conflict" ->
                if (progress.optBoolean("working")) "Factory arbeitet am Git-Konflikt"
                else "Wartet auf Bearbeitung des Git-Konflikts"
            else -> progress.optString("status")
        }
    }
}
