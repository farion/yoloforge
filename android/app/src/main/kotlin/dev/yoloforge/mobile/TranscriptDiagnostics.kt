package dev.yoloforge.mobile

import org.json.JSONArray
import org.json.JSONException
import org.json.JSONObject
import org.json.JSONTokener

internal object TranscriptDiagnostics {
    fun fields(payload: Any?): String = buildString { appendFields(this, "OpenCode", payload, 0) }

    private fun appendFields(text: StringBuilder, label: String, value: Any?, depth: Int) {
        val decoded =
            if (
                (label == "body" || label == "responseBody") &&
                    value is String &&
                    TranscriptJson.isDocument(value)
            ) {
                try {
                    JSONTokener(value).nextValue()
                } catch (_: JSONException) {
                    value
                }
            } else value
        if (text.isNotEmpty()) text.append('\n')
        repeat(depth) { text.append("  ") }
        text.append(label).append(':')
        when {
            decoded is JSONObject && decoded.length() > 0 ->
                for (key in decoded.keys().asSequence().sorted()) appendFields(
                    text,
                    key,
                    decoded.opt(key),
                    depth + 1,
                )
            decoded is JSONArray && decoded.length() > 0 ->
                for (index in 0 until decoded.length()) appendFields(
                    text,
                    (index + 1).toString(),
                    decoded.opt(index),
                    depth + 1,
                )
            else ->
                text
                    .append(' ')
                    .append(
                        if (decoded is JSONObject || decoded is JSONArray) "—"
                        else decoded.toString()
                    )
        }
    }
}
