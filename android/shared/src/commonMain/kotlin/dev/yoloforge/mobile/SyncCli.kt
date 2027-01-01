package dev.yoloforge.mobile

import kotlin.time.Instant
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive

data class SyncCliLine(val source: String, val text: String, val atMs: Long) {
    fun formatted(): String {
        val stamp = if (atMs == 0L) "—" else Instant.fromEpochMilliseconds(atMs).toString()
        return "[$stamp] $source · $text"
    }
}

data class SyncCliBatch(val cursor: ULong, val lines: List<SyncCliLine>, val truncated: Boolean) {
    companion object {
        fun decode(text: String): SyncCliBatch {
            val value = Json.parseToJsonElement(text).jsonObject
            return SyncCliBatch(
                value.getValue("cursor").jsonPrimitive.content.toULong(),
                value.getValue("lines").jsonArray.map { element ->
                    val line = element.jsonObject
                    SyncCliLine(
                        line.getValue("source").jsonPrimitive.content,
                        line.getValue("text").jsonPrimitive.content,
                        line.getValue("at_ms").jsonPrimitive.content.toLong(),
                    )
                },
                value.getValue("truncated").jsonPrimitive.content.toBooleanStrict(),
            )
        }
    }
}

/** Bounded display buffer; the cursor always follows the source, never the device filter. */
data class SyncCliFeed(
    val cursor: ULong = 0u,
    val lines: List<SyncCliLine> = emptyList(),
    val truncated: Boolean = false,
    val firstLineIndex: Long = 0,
    val generation: Long = 0,
) {
    fun append(batch: SyncCliBatch): SyncCliFeed {
        val reset = batch.cursor < cursor && batch.truncated
        require(batch.cursor >= cursor || reset) { "Live-CLI-Cursor ist zurückgesprungen" }
        val combined = (if (reset) emptyList() else lines) + batch.lines
        var characters = 0
        var start = combined.size
        while (start > 0 && combined.size - start < MAX_LINES) {
            val line = combined[start - 1]
            val size = line.text.length + line.source.length
            if (characters + size > MAX_CHARACTERS) break
            characters += size
            start--
        }
        return SyncCliFeed(
            batch.cursor,
            combined.subList(start, combined.size).toList(),
            truncated || batch.truncated || start > 0,
            (if (reset) 0 else firstLineIndex) + start,
            generation + if (reset) 1 else 0,
        )
    }

    fun visible(source: String? = null): List<SyncCliLine> =
        lines.filter { source == null || it.source == source }

    fun preview(): List<SyncCliLine> = lines.filter { it.text.isNotBlank() }.takeLast(3)

    fun sources(): List<String> = lines.map { it.source }.distinct().sorted()

    companion object {
        const val MAX_LINES = 4000
        const val MAX_CHARACTERS = 512 * 1024
    }
}
