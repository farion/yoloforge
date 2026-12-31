package dev.yoloforge.mobile

import org.json.JSONArray
import org.json.JSONObject

/** Transport decimals never pass through floating point or optLong defaults. */
internal object StatisticsData {
    val SECTIONS =
        arrayOf(
            arrayOf("tokens", "Tokens", "total"),
            arrayOf("workflow", "Ablauf", "executions"),
            arrayOf("files", "Dateiänderungen", "net_files"),
            arrayOf("tools", "Werkzeuge", "calls"),
            arrayOf("time", "Zeit", "active_elapsed_ms"),
            arrayOf("cost", "Kosten", "reported_usd"),
            arrayOf("reviews", "Review-Ergebnisse", "accepted"),
            arrayOf("coverage", "Messabdeckung", "messages_missing_tokens"),
        )

    fun metrics(section: String): List<String> =
        when (section) {
            "tokens" -> listOf("total", "input", "output", "reasoning", "cache_read", "cache_write")
            "workflow" ->
                listOf(
                    "executions",
                    "implementation_rounds",
                    "review_steps",
                    "user_prompts",
                    "factory_prompts",
                )
            "files" ->
                listOf(
                    "net_files",
                    "net_added",
                    "net_removed",
                    "volume_files",
                    "volume_added",
                    "volume_removed",
                )
            "tools" -> listOf("calls", "succeeded", "failed", "cancelled", "retries")
            "time" ->
                listOf(
                    "active_elapsed_ms",
                    "llm_sum_ms",
                    "llm_elapsed_ms",
                    "tool_sum_ms",
                    "tool_elapsed_ms",
                    "user_wait_ms",
                    "infrastructure_wait_ms",
                )
            "cost" -> listOf("reported_usd")
            "reviews" -> listOf("accepted", "rework_required", "aborted", "retry_required")
            "coverage" ->
                listOf(
                    "messages_missing_tokens",
                    "messages_missing_cost",
                    "tools_missing_duration",
                    "tools_without_file_measurements",
                    "files_without_contiguous_baseline",
                    "activity_missing_terminal",
                )
            else -> emptyList()
        }

    fun find(rows: JSONArray?, section: String, metric: String): JSONObject? {
        if (rows != null)
            for (i in 0 until rows.length()) {
                val row = rows.optJSONObject(i) ?: continue
                if (
                    section == row.optString("section") &&
                        metric == row.optString("metric") &&
                        row.optString("dimension").isEmpty()
                )
                    return row
            }
        return null
    }

    fun value(row: JSONObject?): String =
        if (row == null || row.isNull("value")) "Nicht erfasst" else row.optString("value")

    fun dimension(value: String): String {
        try {
            val group = JSONArray(value)
            if (group.length() == 3)
                return group.getString(0) + " · " + group.getString(2) + " / " + group.getString(1)
        } catch (_: Exception) {
            // A file type or category is not a JSON group.
        }
        return when (value) {
            "shell" -> "Shell"
            "read_search" -> "Lesen/Suchen"
            "write_edit" -> "Schreiben/Editieren"
            "other" -> "Weitere Tools"
            "binary" -> "Binärdateien"
            "extensionless" -> "Endungslose Dateien"
            else -> value
        }
    }

    fun label(metric: String): String =
        when (metric) {
            "total" -> "Gesamt"
            "input" -> "Input"
            "output" -> "Output"
            "reasoning" -> "Reasoning"
            "cache_read" -> "Cache gelesen"
            "cache_write" -> "Cache geschrieben"
            "executions" -> "Ausführungen"
            "implementation_rounds" -> "Implementierungsrunden"
            "review_steps" -> "Reviewschritte"
            "user_prompts" -> "Nutzerprompts"
            "factory_prompts" -> "Factory-Prompts"
            "calls" -> "Tool-Aufrufe"
            "succeeded" -> "Erfolgreich"
            "failed" -> "Fehler"
            "cancelled",
            "aborted" -> "Abgebrochen"
            "retries" -> "Wiederholungen"
            "active_elapsed_ms" -> "Aktive Agentenzeit (verstrichen, ms)"
            "llm_sum_ms" -> "LLM-Anfragedauer (Summe, ms)"
            "llm_elapsed_ms" -> "LLM-Anfragedauer (verstrichen, ms)"
            "tool_sum_ms" -> "Tool-Ausführungsdauer (Summe, ms)"
            "tool_elapsed_ms" -> "Tool-Ausführungsdauer (verstrichen, ms)"
            "user_wait_ms" -> "Warten auf Nutzer (ms)"
            "infrastructure_wait_ms" -> "Warten auf Infrastruktur (ms)"
            "reported_usd" -> "Gemeldete Kosten (USD)"
            "accepted" -> "Akzeptiert"
            "rework_required" -> "Nacharbeit erforderlich"
            "completed" -> "Abgeschlossen"
            "retry_required" -> "Erneuter Review erforderlich"
            "net_added" -> "Netto hinzugefügte Zeilen"
            "net_removed" -> "Netto entfernte Zeilen"
            "net_files" -> "Netto betroffene Dateien"
            "volume_added" -> "Bearbeitungsvolumen: hinzugefügte Zeilen"
            "volume_removed" -> "Bearbeitungsvolumen: entfernte Zeilen"
            "volume_files" -> "Bearbeitungsvolumen: betroffene Dateien"
            "messages_missing_tokens" -> "Nachrichten ohne Tokenmessung"
            "messages_missing_cost" -> "Nachrichten ohne Kostenmeldung"
            "tools_missing_duration" -> "Tools ohne Dauermessung"
            "tools_without_file_measurements" -> "Tools ohne vollständige Dateiänderungsdaten"
            "files_without_contiguous_baseline" -> "Dateien mit unterbrochener Änderungsfolge"
            "activity_missing_terminal" -> "Aktivintervalle ohne Abschlussereignis"
            else -> metric
        }
}
