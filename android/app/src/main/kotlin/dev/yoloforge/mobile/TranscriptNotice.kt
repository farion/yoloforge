package dev.yoloforge.mobile

import org.json.JSONObject

internal data class TranscriptNotice(
    val title: Int,
    val titleArguments: List<Any>,
    val detail: String?,
    val color: Int,
    val background: Int,
    val errorType: String,
    val status: String?,
    val retryAt: Long?,
    val payload: Any?,
    val interrupted: Boolean = false,
)

/** Exact native retry/interruption contracts. Unrecognized retries stay in the JSON fallback. */
internal object TranscriptNoticeProjection {
    fun isInterruption(error: Any?): Boolean = text(error as? JSONObject, "message") == "Step interrupted"

    @JvmStatic
    fun retry(message: JSONObject): TranscriptNotice? {
        val retry = message.optJSONObject("retry") ?: return null
        val attempt = retry.opt("attempt") as? Number ?: return null
        val at = retry.opt("at") as? Number ?: return null
        if (!at.toDouble().isFinite()) return null
        val count = attempt.toLong()
        val error = retry.optJSONObject("error")
        val detail = text(error, "message")
        if (count < 1 || count > 9_007_199_254_740_991L || attempt.toDouble() != count.toDouble() || TextPolicy.blank(detail)) return null
        return create(
            R.string.open_code_retry_scheduled, listOf(count), detail, FactoryStyle.AMBER, FactoryStyle.CELL,
            error, at.toLong(), message,
        )
    }

    @JvmStatic
    fun failure(error: Any?, title: Int): TranscriptNotice {
        val fields = error as? JSONObject
        val interrupted = isInterruption(error)
        var detail = text(fields, "message")
        if (TextPolicy.blank(detail)) detail = text(fields?.optJSONObject("data"), "message")
        if (error is String) detail = error
        return create(
            if (interrupted) R.string.open_code_turn_interrupted else title,
            emptyList(), detail.takeUnless(TextPolicy::blank),
            if (interrupted) FactoryStyle.MUTED else FactoryStyle.RED,
            if (interrupted) FactoryStyle.CELL else 0xff1d181d.toInt(),
            fields, null, error,
        ).copy(interrupted = interrupted)
    }

    private fun create(
        title: Int, arguments: List<Any>, detail: String?, color: Int, background: Int,
        error: JSONObject?, at: Long?, payload: Any?,
    ): TranscriptNotice {
        val type = text(error, "type").ifEmpty { text(error, "name") }
        val status = error?.opt("status").let { if (it is Number) it else error?.optJSONObject("data")?.opt("statusCode") }
        return TranscriptNotice(title, arguments.toList(), detail, color, background, type, (status as? Number)?.toString(), at, payload)
    }

    private fun text(value: JSONObject?, key: String): String = value?.opt(key) as? String ?: ""
}
