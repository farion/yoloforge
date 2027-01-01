package dev.yoloforge.mobile

import android.util.JsonReader
import android.util.JsonToken
import java.io.IOException
import java.io.StringReader
import org.json.JSONArray
import org.json.JSONObject

internal data class TranscriptReviewDecision(
    val status: Int,
    val color: Int,
    val reason: String?,
    val problem: String?,
    val evidence: String?,
    val followup: String?,
    val original: String = "",
) {

    companion object {
        fun fromMessage(message: JSONObject): TranscriptReviewDecision? {
            if (message.optBoolean("truncated")) return null
            return parse(
                TranscriptNativeProjection.string(message, "text"),
                TranscriptNativeProjection.string(message, "content"),
                TranscriptNativeProjection.nativeParts(message),
            )
        }

        fun parse(text: String, content: String, parts: JSONArray?): TranscriptReviewDecision? =
            parse(answerText(text, content, parts))

        fun parse(original: String): TranscriptReviewDecision? {
            if (original.isBlank()) return null
            // Same strict streaming parser as the Java implementation. JSONObject would
            // erase duplicate keys on Android, including a duplicate whose first value is null.
            try {
                JsonReader(StringReader(original)).use { reader ->
                    val fields = HashMap<String, String?>()
                    reader.beginObject()
                    while (reader.hasNext()) {
                        val key = reader.nextName()
                        if (fields.containsKey(key)) return null
                        when (reader.peek()) {
                            JsonToken.STRING -> fields[key] = reader.nextString()
                            JsonToken.NULL -> {
                                reader.nextNull()
                                fields[key] = null
                            }
                            else -> return null
                        }
                    }
                    reader.endObject()
                    if (reader.peek() != JsonToken.END_DOCUMENT) return null
                    return fromFields(fields)?.copy(original = original)
                }
            } catch (_: IOException) {
                return null
            } catch (_: IllegalStateException) {
                return null
            }
        }

        fun answerText(text: String, content: String, parts: JSONArray?): String {
            val texts = ArrayList<String>()
            if (TextPolicy.trim(text).isNotEmpty()) texts.add(text)
            if (TextPolicy.trim(content).isNotEmpty() && content != text) texts.add(content)
            if (parts != null)
                for (index in 0 until parts.length()) {
                    val part = parts.optJSONObject(index)
                    if (TranscriptNativeProjection.string(part, "type") != "text") continue
                    val body = TranscriptNativeProjection.string(part, "text")
                    if (TextPolicy.trim(body).isNotEmpty() && body != text) texts.add(body)
                }
            return texts.joinToString("\n")
        }

        /** Match the shared Rust decision schema; unrecognized fields retain the literal reply. */
        fun fromFields(fields: Map<String, String?>): TranscriptReviewDecision? {
            val reason = fields["no_change_reason"]
            val followup = fields["followup"]
            return when (fields["action"]) {
                "request_snapshot" ->
                    if (fields.size == 1) {
                        TranscriptReviewDecision(
                            R.string.open_code_review_snapshot_requested,
                            FactoryStyle.BLUE,
                            null,
                            null,
                            null,
                            null,
                        )
                    } else null
                "approve_stop" ->
                    if (reason != null && fields.size == 2) {
                        TranscriptReviewDecision(
                            R.string.open_code_review_stop_approved,
                            FactoryStyle.GREEN,
                            reason,
                            null,
                            null,
                            null,
                        )
                    } else null
                "approve" ->
                    if (setOf("action", "no_change_reason").containsAll(fields.keys)) {
                        TranscriptReviewDecision(
                            R.string.phase_approved,
                            FactoryStyle.GREEN,
                            reason,
                            null,
                            null,
                            null,
                        )
                    } else null
                "approve_decision" ->
                    if (reason != null && fields.size == 2) {
                        TranscriptReviewDecision(
                            R.string.open_code_review_decision_approved,
                            FactoryStyle.GREEN,
                            reason,
                            null,
                            null,
                            null,
                        )
                    } else null
                "rework" ->
                    if (
                        followup != null &&
                            setOf("action", "problem", "evidence", "followup")
                                .containsAll(fields.keys)
                    ) {
                        TranscriptReviewDecision(
                            R.string.open_code_review_rework,
                            FactoryStyle.AMBER,
                            null,
                            fields["problem"],
                            fields["evidence"],
                            followup,
                        )
                    } else null
                else -> null
            }
        }
    }
}

internal object TranscriptJson {
    fun isDocument(body: String): Boolean {
        try {
            JsonReader(StringReader(body)).use { reader ->
                val first = reader.peek()
                if (first != JsonToken.BEGIN_OBJECT && first != JsonToken.BEGIN_ARRAY) return false
                reader.skipValue()
                return reader.peek() == JsonToken.END_DOCUMENT
            }
        } catch (_: IOException) {
            return false
        } catch (_: IllegalStateException) {
            return false
        }
    }
}
