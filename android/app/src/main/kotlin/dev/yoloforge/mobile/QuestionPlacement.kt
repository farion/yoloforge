package dev.yoloforge.mobile

import dev.yoloforge.mobile.ConversationHistory.Message
import dev.yoloforge.mobile.IntentFlow.Companion.child
import dev.yoloforge.mobile.IntentFlow.Companion.field
import dev.yoloforge.mobile.IntentFlow.Companion.records
import dev.yoloforge.mobile.OpenCodeQuestion.Placement

/** Form receipts are anchored to their original native turn, including continuation archives. */
internal object QuestionPlacement {
    fun resolve(question: OpenCodeQuestion, rows: List<Message>): Placement {
        val native = nativePlacement(question, rows)
        if (!IntentFlow.factoryHandoff(question.row)) return native
        if (native.index >= 0) {
            var last = native.index
            val owner = rows[last].source
            for (i in last + 1 until rows.size) {
                val message = rows[i]
                if (
                    owner != message.source ||
                        field(message.value, "type") in setOf("user", "factory_publication")
                )
                    break
                last = i
            }
            return Placement(last, false)
        }
        return Placement(rows.indexOfLast { it.source == question.command() }, false)
    }

    private fun nativePlacement(question: OpenCodeQuestion, rows: List<Message>): Placement {
        val payload = question.payload
        val tool = child(child(payload, "metadata"), "tool")
        val source = child(payload, "source")
        val messageId = field(tool, "messageID")
        val sourceId = if (field(source, "type") == "tool") field(source, "messageID") else ""
        var sourceMessage = -1
        var fallback = -1
        var matched = -1
        var header = -1
        var provider = -1
        var matches = 0
        var headers = 0
        var providers = 0
        for ((i, row) in rows.withIndex()) {
            val message = row.value
            val id = message.optString("id")
            if (id.isNotEmpty() && (id == messageId || id == sourceId)) sourceMessage = i
            val sameCommand = question.command() == row.source
            if (sameCommand) fallback = i
            val parts = message.optJSONArray("content") ?: message.optJSONArray("parts")
            for (part in records(parts)) {
                if (question.identifiesPart(part)) return Placement(i, question.beforeSource())
                val name = part.optString("name", part.optString("tool"))
                if (question.beforeSource()) {
                    if (sameCommand && name == "websearch") {
                        provider = i
                        providers++
                    }
                } else if (question.matchesPrompts(part)) {
                    matched = i
                    matches++
                } else if (
                    name == "question" &&
                        QuestionToolPresentation.prompts(part).any { prompt ->
                            val title = field(prompt, "header")
                            !TextPolicy.blank(title) &&
                                (title == field(payload, "title") ||
                                    question.fields.any { title == field(it, "title") })
                        }
                ) {
                    header = i
                    headers++
                }
            }
        }
        if (sourceMessage >= 0) return Placement(sourceMessage, question.beforeSource())
        if (question.beforeSource() && providers == 1) return Placement(provider, true)
        if (matches == 1) return Placement(matched, false)
        if (matches == 0 && headers == 1) return Placement(header, false)
        if (!IntentFlow.factoryHandoff(question.row) && !question.row.isNull("observed_unix_ms")) {
            val observed = question.row.optLong("observed_unix_ms")
            for ((i, row) in rows.withIndex()) {
                val time = child(row.value, "time")
                if (time != null && time.optLong("created") > observed) return Placement(i, true)
            }
        }
        return Placement(if (question.beforeSource()) -1 else fallback, false)
    }
}
