package dev.yoloforge.mobile

import dev.yoloforge.mobile.ConversationHistory.Message
import org.json.JSONArray
import org.json.JSONObject

/** Content revision and authoritative native display position are separate. */
internal object ConversationOrdering {
    // Archive cursors track position updates even if the current projection
    // still has the same elements, positions and native content.
    fun samePresentation(before: List<Message>, after: List<Message>): Boolean =
        before === after ||
            before.size == after.size &&
                before.indices.all { i ->
                    val a = before[i]
                    val b = after[i]
                    a === b ||
                        a.source == b.source &&
                            a.sequence == b.sequence &&
                            a.position == b.position &&
                            a.capturedMs == b.capturedMs &&
                            sameNativeValue(a.value, b.value)
                }

    private fun sameNativeValue(a: Any?, b: Any?): Boolean =
        when {
            a === b -> true
            a is JSONObject && b is JSONObject ->
                a.length() == b.length() &&
                    a.keys().asSequence().all { key ->
                        b.has(key) && sameNativeValue(a.opt(key), b.opt(key))
                    }
            a is JSONArray && b is JSONArray ->
                a.length() == b.length() &&
                    (0 until a.length()).all { sameNativeValue(a.opt(it), b.opt(it)) }
            else -> a == b
        }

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
                    if (content === first && order === first) first
                    else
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
