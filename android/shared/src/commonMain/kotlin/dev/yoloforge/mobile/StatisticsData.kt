package dev.yoloforge.mobile

import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json

/** Only the prepared, dimensionless measurements are used by the table. */
class StatisticsData private constructor(rows: List<Measurement>) {
    @Serializable private data class Response(val rows: List<Measurement>)

    @Serializable
    private data class Measurement(
        val section: String,
        val metric: String,
        val dimension: String = "",
        val value: String? = null,
    )

    private val summaries =
        rows.filter { it.dimension.isEmpty() }.associate { (it.section to it.metric) to it.value }

    fun value(section: String, metric: String): String? = summaries[section to metric]

    fun formatted(section: String, metric: String, german: Boolean): String {
        val raw = value(section, metric)
        if (raw.isNullOrEmpty() || raw.any { it !in '0'..'9' }) return "–"
        if (section == "time") {
            // Drop subsecond digits without passing large decimal integers through Double.
            val seconds = raw.dropLast(3).ifEmpty { "0" }.toULongOrNull() ?: return "–"
            return "${(seconds / 3600u).toString().padStart(2, '0')}:" +
                "${(seconds / 60u % 60u).toString().padStart(2, '0')}:" +
                (seconds % 60u).toString().padStart(2, '0')
        }
        val sign =
            when (metric) {
                "net_added" -> "+"
                "net_removed" -> "−"
                else -> ""
            }
        return sign + raw.reversed().chunked(3).joinToString(if (german) "." else ",").reversed()
    }

    companion object {
        private val json = Json { ignoreUnknownKeys = true }

        fun decode(body: String) = StatisticsData(json.decodeFromString<Response>(body).rows)
    }
}
