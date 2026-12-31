package dev.yoloforge.mobile

import org.json.JSONArray
import org.json.JSONObject
import org.json.JSONTokener

/** Presentation only: JSON uses the native parser; accompanying text stays intact. */
internal object ToolJson {
    data class Section(val text: String, val json: Boolean)

    fun outputSections(text: String): List<Section> =
        try {
            val parser = JSONTokener(text)
            val value = parser.nextValue()
            if (value is JSONObject || value is JSONArray) {
                val suffix = buildString { while (parser.more()) append(parser.next()) }
                buildList {
                    add(Section(format(value, 0), true))
                    if (suffix.isNotEmpty()) add(Section(suffix, false))
                }
            } else listOf(Section(text, false))
        } catch (_: org.json.JSONException) {
            listOf(Section(text, false))
        }

    fun pretty(text: String): String? =
        try {
            val parser = JSONTokener(text)
            val value = parser.nextValue()
            if (parser.nextClean() != '\u0000') null
            else
                when (value) {
                    is JSONObject,
                    is JSONArray -> format(value, 0)
                    else -> null
                }
        } catch (_: org.json.JSONException) {
            null
        }

    private fun format(value: Any?, depth: Int): String {
        val indent = "  ".repeat(depth)
        val childIndent = "$indent  "
        return when (value) {
            is JSONObject -> {
                val keys = value.keys().asSequence().toList()
                if (keys.isEmpty()) "{}"
                else
                    keys.joinToString(",\n", "{\n", "\n$indent}") {
                        "$childIndent${JSONObject.quote(it)}: ${format(value.opt(it), depth + 1)}"
                    }
            }
            is JSONArray ->
                if (value.length() == 0) "[]"
                else
                    (0 until value.length()).joinToString(",\n", "[\n", "\n$indent]") {
                        "$childIndent${format(value.opt(it), depth + 1)}"
                    }
            is String -> JSONObject.quote(value)
            else -> value?.toString() ?: "null"
        }
    }
}
