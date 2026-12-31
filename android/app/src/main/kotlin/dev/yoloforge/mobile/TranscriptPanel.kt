package dev.yoloforge.mobile

import org.json.JSONObject

internal sealed interface TranscriptPanelPart {
    data class Text(
        val text: String,
        val color: Int,
        val selectable: Boolean = true,
        val badge: Boolean = false,
    ) : TranscriptPanelPart

    data class Rich(val blocks: List<RichTranscriptBlock>) : TranscriptPanelPart
}

internal data class TranscriptCompaction(
    val title: Int,
    val reason: Int,
    val color: Int,
    val summary: String?,
    val detail: String?,
    val raw: String?,
) {
    companion object {
        fun project(message: JSONObject): TranscriptCompaction {
            val summary = message.opt("summary")
            val status = message.opt("status") as? String ?: ""
            val title =
                when (status) {
                    "running" -> if (summary is String) R.string.open_code_compacting else 0
                    "completed" -> if (summary is String) R.string.open_code_compacted else 0
                    "failed" ->
                        if (!message.isNull("error")) R.string.open_code_compaction_failed else 0
                    else -> 0
                }
            val reason =
                when (message.opt("reason") as? String) {
                    "auto" -> R.string.open_code_compaction_auto
                    "manual" -> R.string.open_code_compaction_manual
                    else -> 0
                }
            if (title == 0 || reason == 0)
                return TranscriptCompaction(
                    0,
                    0,
                    FactoryStyle.MUTED,
                    null,
                    null,
                    message.toString(),
                )
            val error = if (message.isNull("error")) null else message.opt("error")
            val detail =
                when (error) {
                    is JSONObject -> error.opt("message") as? String ?: ""
                    is String -> error
                    else -> ""
                }
            return TranscriptCompaction(
                title,
                reason,
                if (status == "failed") FactoryStyle.RED else FactoryStyle.MUTED,
                (summary as? String)?.takeIf { TextPolicy.trim(it).isNotEmpty() },
                if (error == null) null
                else if (TextPolicy.trim(detail).isEmpty()) error.toString() else detail,
                null,
            )
        }
    }
}

/**
 * UI-thread claim precedes the callback, including when that callback changes the current screen.
 */
internal class TranscriptActionClaim(executed: Boolean) {
    var executed = executed
        private set

    fun claim(): Boolean {
        if (executed) return false
        executed = true
        return true
    }
}
