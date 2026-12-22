package dev.yoloforge.mobile

import org.json.JSONArray
import org.json.JSONObject
import org.json.JSONTokener

/** Presentation only: keep native text unless the entire output is a JSON object or array. */
internal object ToolJson {
    fun pretty(text: String): String? = try {
        val parser = JSONTokener(text)
        val value = parser.nextValue()
        if (parser.nextClean() != '\u0000') null else when (value) {
            is JSONObject, is JSONArray -> format(value, 0)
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
                if (keys.isEmpty()) "{}" else keys.joinToString(",\n", "{\n", "\n$indent}") {
                    "$childIndent${JSONObject.quote(it)}: ${format(value.opt(it), depth + 1)}"
                }
            }
            is JSONArray -> if (value.length() == 0) "[]" else
                (0 until value.length()).joinToString(",\n", "[\n", "\n$indent]") {
                    "$childIndent${format(value.opt(it), depth + 1)}"
                }
            is String -> JSONObject.quote(value)
            else -> value?.toString() ?: "null"
        }
    }
}
