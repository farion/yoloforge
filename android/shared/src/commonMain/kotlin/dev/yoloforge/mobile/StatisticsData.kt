package dev.yoloforge.mobile

import kotlinx.serialization.Serializable
import kotlinx.serialization.SerializationException
import kotlinx.serialization.json.Json

/** Keep decimal strings intact and index each response once, off the UI thread. */
class StatisticsData private constructor(rows: List<Measurement>) {
    @Serializable private data class Response(val rows: List<Measurement>)

    @Serializable
    private data class Measurement(
        val section: String,
        val metric: String,
        val dimension: String = "",
        val value: String? = null,
    )

    data class Group(val dimension: String, val metric: String, val value: String)

    data class Section(val key: String, val title: String, val metrics: List<String>)

    private val summaries = mutableMapOf<Pair<String, String>, String>()
    private val grouped = mutableMapOf<String, MutableList<Group>>()

    init {
        for (row in rows) {
            val value = row.value ?: MISSING
            if (row.dimension.isEmpty()) summaries.getOrPut(row.section to row.metric) { value }
            else
                grouped
                    .getOrPut(row.section) { mutableListOf() }
                    .add(Group(dimension(row.dimension), row.metric, value))
        }
    }

    fun groups(section: String): List<Group> = grouped[section].orEmpty()

    fun value(section: String, metric: String): String = summaries[section to metric] ?: MISSING

    companion object {
        private const val MISSING = "Nicht erfasst"
        private val json = Json { ignoreUnknownKeys = true }

        fun decode(body: String) = StatisticsData(json.decodeFromString<Response>(body).rows)

        val sections =
            listOf(
                Section(
                    "tokens",
                    "Tokens",
                    listOf("total", "input", "output", "reasoning", "cache_read", "cache_write"),
                ),
                Section(
                    "workflow",
                    "Ablauf",
                    listOf(
                        "executions",
                        "implementation_rounds",
                        "review_steps",
                        "user_prompts",
                        "factory_prompts",
                    ),
                ),
                Section(
                    "files",
                    "Dateiänderungen",
                    listOf(
                        "net_files",
                        "net_added",
                        "net_removed",
                        "volume_files",
                        "volume_added",
                        "volume_removed",
                    ),
                ),
                Section(
                    "tools",
                    "Werkzeuge",
                    listOf("calls", "succeeded", "failed", "cancelled", "retries"),
                ),
                Section(
                    "time",
                    "Zeit",
                    listOf(
                        "active_elapsed_ms",
                        "llm_sum_ms",
                        "llm_elapsed_ms",
                        "tool_sum_ms",
                        "tool_elapsed_ms",
                        "user_wait_ms",
                        "infrastructure_wait_ms",
                    ),
                ),
                Section("cost", "Kosten", listOf("reported_usd")),
                Section(
                    "reviews",
                    "Review-Ergebnisse",
                    listOf("accepted", "rework_required", "aborted", "retry_required"),
                ),
                Section(
                    "coverage",
                    "Messabdeckung",
                    listOf(
                        "messages_missing_tokens",
                        "messages_missing_cost",
                        "tools_missing_duration",
                        "tools_without_file_measurements",
                        "files_without_contiguous_baseline",
                        "activity_missing_terminal",
                    ),
                ),
            )

        private fun dimension(value: String): String {
            if (value.trimStart().startsWith("[")) {
                try {
                    val group = json.decodeFromString<List<String>>(value)
                    if (group.size == 3) return "${group[0]} · ${group[2]} / ${group[1]}"
                } catch (_: SerializationException) {
                    // Unknown dimensions are shown verbatim.
                }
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
}
