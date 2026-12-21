package dev.yoloforge.mobile

import org.json.JSONObject

/** Call-list data only: never inspect or lay out output, errors, or patches here. */
internal data class CompactToolCall(val name: String, val input: String, val status: String) {
    val text: String get() = "$name $input".trimEnd()

    companion object {
        fun from(part: JSONObject, unnamed: String): CompactToolCall {
            val name = TranscriptToolHeading.name(part)
            val state = part.optJSONObject("state")
            val raw = state?.opt("input")?.takeUnless { it === JSONObject.NULL } ?: part.opt("input")
            val keys = if (TranscriptToolHeading.shell(name)) listOf("command")
                else listOf("command", "filePath", "file_path", "path", "pattern", "query", "description")
            val input = keys.firstNotNullOfOrNull { key ->
                ((raw as? JSONObject)?.opt(key) as? String)?.takeIf { it.isNotBlank() }
            } ?: (raw as? String)?.takeUnless { TranscriptToolHeading.shell(name) }.orEmpty()
            return CompactToolCall(name.ifEmpty { unnamed }, input.split(Regex("\\s+")).joinToString(" ").trim(),
                ProjectAutomation.toolStatus(part))
        }
    }
}
