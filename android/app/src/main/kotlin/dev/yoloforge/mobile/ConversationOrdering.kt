package dev.yoloforge.mobile

import dev.yoloforge.mobile.ConversationHistory.Message
import org.json.JSONObject

/** Content revision and authoritative native display position are separate. */
internal object ConversationOrdering {
    fun ordered(batches: List<List<Message>>): MutableList<Message> {
        val rows = ArrayList<Message>()
        val positions = HashMap<String, Int>()
        for (batch in batches) for (row in batch) {
            val id = row.value.optString("id")
            if (id.isEmpty()) {
                rows.add(row)
                continue
            }
            val position = positions.putIfAbsent(id, rows.size)
            if (position == null) {
                rows.add(row)
            } else {
                val first = rows[position]
                val content = if (row.sequence >= first.sequence) row else first
                val order = if (row.positionRevision >= first.positionRevision) row else first
                rows[position] =
                    Message(
                        first.source,
                        content.value,
                        content.sequence,
                        order.position,
                        content.capturedMs,
                        order.positionRevision,
                    )
            }
        }
        return rows
            .sortedWith(
                compareBy<Message> { it.position }
                    .thenBy { it.value.optString("id") }
                    .thenBy { it.sequence }
            )
            .toMutableList()
    }

    fun extendsPlainAssistantText(archived: JSONObject, sample: JSONObject): Boolean {
        if (
            archived.optString("type", archived.optString("role")) != "assistant" ||
                !archived.isNull("error")
        )
            return false
        val time = archived.optJSONObject("time")
        if (time != null && !time.isNull("completed")) return false
        if (!archived.isNull("files") || !archived.isNull(ArchiveContent.KEY)) return false
        val old = TranscriptNativeProjection.plainAssistantText(archived)
        val newer = TextPolicy.trim(sample.optString("text"))
        return !TextPolicy.blank(old) &&
            newer.length > old.length &&
            newer.startsWith(old) &&
            !newer.contains("\n[Tool:")
    }
}
