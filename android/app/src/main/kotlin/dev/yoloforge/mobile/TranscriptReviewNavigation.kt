package dev.yoloforge.mobile

import dev.yoloforge.mobile.TranscriptNativeProjection.string
import org.json.JSONObject

/** Match only messages owned by the exact Reviewer execution referenced by the event. */
internal object TranscriptReviewNavigation {
    fun answerKey(message: String): String = "message/$message/review-answer"

    fun command(event: JSONObject): String? =
        if (event.optBoolean("review_rework")) string(event, "command_id").ifEmpty { null }
        else null

    fun targets(
        events: Collection<JSONObject>,
        messages: List<ConversationHistory.Message>,
        commands: Map<String, JSONObject> = emptyMap(),
    ): Map<String, String> {
        val owners = events.mapNotNull(::command).toSet()
        if (owners.isEmpty()) return emptyMap()
        val answers = mutableMapOf<String, Pair<Int, String>>()
        for ((owner, value) in messages) {
            if (
                owner !in owners ||
                    value.optString("type", value.optString("role")) != "assistant" ||
                    !value.isNull("error")
            )
                continue
            val finish = string(value, "finish")
            if (finish.isNotEmpty() && finish != "stop") continue
            val id = string(value, "id")
            if (id.isEmpty()) continue
            val text = string(value, "text")
            val content = string(value, "content")
            val parts = TranscriptNativeProjection.nativeParts(value)
            val original = TranscriptReviewDecision.answerText(text, content, parts)
            if (original.isBlank()) continue
            val expected =
                string(commands[owner]?.optJSONObject("result")?.optJSONObject("agent"), "summary")
            val rank =
                when {
                    expected.isNotBlank() && expected.trim() == original.trim() -> 4
                    !value.optBoolean("truncated") &&
                        TranscriptReviewDecision.parse(original)?.status ==
                            R.string.open_code_review_rework -> 3
                    finish == "stop" -> 2
                    else -> 1
                }
            if (rank >= (answers[owner]?.first ?: 0)) answers[owner] = rank to answerKey(id)
        }
        return answers.mapValues { it.value.second }
    }
}
