package dev.yoloforge.mobile

import java.util.Locale
import org.json.JSONObject

internal enum class TranscriptTurnOutcome(
    val wire: String,
    val icon: Int,
    val label: Int,
    val color: Int,
) {
    SUCCEEDED(
        "succeeded",
        R.drawable.ic_check_circle,
        R.string.open_code_turn_completed,
        FactoryStyle.MUTED,
    ),
    FAILED(
        "failed",
        R.drawable.ic_warning_circle,
        R.string.open_code_turn_failed,
        FactoryStyle.RED,
    ),
    INTERRUPTED(
        "interrupted",
        R.drawable.ic_pause_circle,
        R.string.open_code_turn_interrupted,
        FactoryStyle.AMBER,
    );

    companion object {
        fun fromWire(value: String?): TranscriptTurnOutcome? =
            entries.firstOrNull { it.wire == value }
    }
}

internal sealed interface TranscriptFooterPart {
    data class Text(val text: String) : TranscriptFooterPart

    data class Outcome(val outcome: TranscriptTurnOutcome) : TranscriptFooterPart
}

/** Ordered content: a later publication must not move or replace a native turn marker. */
internal data class TranscriptFooter(val parts: List<TranscriptFooterPart>) {
    constructor(
        text: String
    ) : this(if (text.isEmpty()) emptyList() else listOf(TranscriptFooterPart.Text(text)))

    fun append(text: String): TranscriptFooter =
        copy(parts = parts + TranscriptFooterPart.Text(text))

    fun mark(value: String?): TranscriptFooter {
        val outcome = TranscriptTurnOutcome.fromWire(value) ?: return this
        return copy(parts = parts + TranscriptFooterPart.Outcome(outcome))
    }

    fun text(): String =
        parts.filterIsInstance<TranscriptFooterPart.Text>().joinToString("") { it.text }

    fun description(label: (Int) -> String): String = buildString {
        for (part in parts) when (part) {
            is TranscriptFooterPart.Text -> append(part.text)
            is TranscriptFooterPart.Outcome -> {
                if (isNotEmpty()) append(" · ")
                append(label(part.outcome.label))
            }
        }
    }
}

/** Snapshot-only projections shared by the Java host and Compose. No reads or status requests. */
internal object TranscriptFooterProjection {
    fun footer(message: JSONObject): String {
        val time = message.optJSONObject("time") ?: return ""
        if (!time.has("completed") || message.optString("finish") == "tool-calls") return ""
        val created = time.optDouble("created")
        val completed = time.optDouble("completed")
        if (!created.isFinite() || !completed.isFinite() || completed < created) return ""
        val model = message.optJSONObject("model")
        val tokens = message.optJSONObject("tokens")
        val name = string(model, "name").ifEmpty { string(model, "id") }
        val result =
            (if (name.isEmpty()) "" else "$name · ") +
                String.format(Locale.ROOT, "%.1f s", (completed - created) / 1000)
        val elapsed = time.optDouble("streamed", completed) - time.optDouble("firstToken", created)
        val output = tokens?.optDouble("output", 0.0) ?: 0.0
        return if (elapsed > 0 && output > 0) {
            result + String.format(Locale.ROOT, " · %.1f tok/s", output * 1000 / elapsed)
        } else result
    }

    // Keep lossless recognition aligned with desktop native_blocks::turn_outcome.
    // Unrecognized fields must be rendered as JSON by the host, never hidden behind an icon.
    fun turnOutcome(value: JSONObject?): String? {
        if (
            value == null ||
                value.opt("type") != "idle" ||
                value.opt("id") !is String ||
                !knownFields(
                    value,
                    Any::class.java,
                    "id",
                    "type",
                    "time",
                    "outcome",
                    "error",
                    "metadata",
                )
        )
            return null
        val time = value.optJSONObject("time")
        if (!knownFields(time, Number::class.java, "created") || time?.opt("created") !is Number)
            return null
        if (!value.isNull("metadata")) {
            val metadata = value.optJSONObject("metadata") ?: return null
            if (metadata.length() != 0) return null
        }
        return TranscriptTurnOutcome.fromWire(value.optString("outcome"))?.wire
    }

    private fun knownFields(value: JSONObject?, type: Class<*>, vararg keys: String): Boolean {
        if (value == null) return false
        return value.keys().asSequence().all { it in keys && type.isInstance(value.opt(it)) }
    }

    private fun string(value: JSONObject?, key: String): String = value?.opt(key) as? String ?: ""
}
