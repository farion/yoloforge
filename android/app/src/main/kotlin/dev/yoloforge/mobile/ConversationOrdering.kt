package dev.yoloforge.mobile

import org.json.JSONObject
import dev.yoloforge.mobile.ConversationHistory.Message

/** Archive revisions update content, not the original prompt owner or display slot. */
internal object ConversationOrdering {
    fun ordered(batches: List<List<Message>>): MutableList<Message> {
        val rows = ArrayList<Message>()
        val positions = HashMap<String, Int>()
        for (batch in batches) for (row in batch) {
            val id = row.value().optString("id")
            if (id.isEmpty()) { rows.add(row); continue }
            val position = positions.putIfAbsent(id, rows.size)
            if (position == null) {
                rows.add(row)
            } else if (row.sequence() >= rows[position].sequence()) {
                val first = rows[position]
                rows[position] = Message(
                    first.source(), row.value(), row.sequence(),
                    if (first.source() == row.source()) minOf(first.position(), row.position()) else first.position(),
                    row.capturedMs(),
                )
            }
        }
        return rows
    }

    fun placeDirectPrompts(messages: List<Message>): List<Message> {
        val rows = messages.toMutableList()
        for (index in rows.indices) {
            val prompt = rows[index]
            val value = prompt.value()
            if (value.optString("type") != "user" || !value.optString("id").startsWith("msg_factory_")) continue
            val time = created(value)
            if (!time.isFinite() || time <= 0) continue
            var position = index
            for (previous in index - 1 downTo 0) {
                val row = rows[previous].value()
                val start = created(row)
                if (!start.isFinite() || start <= time) break
                when (row.optString("type")) {
                    "assistant" -> position = previous
                    "idle" -> Unit
                    else -> break
                }
            }
            if (position != index) { rows.removeAt(index); rows.add(position, prompt) }
        }
        return rows
    }

    fun extendsPlainAssistantText(archived: JSONObject, sample: JSONObject): Boolean {
        if (archived.optString("type", archived.optString("role")) != "assistant" || !archived.isNull("error")) return false
        val time = archived.optJSONObject("time")
        if (time != null && !time.isNull("completed")) return false
        if (!archived.isNull("files") || !archived.isNull(ArchiveContent.KEY)) return false
        val old = OpenCodeTranscript.plainAssistantText(archived)
        val newer = TextPolicy.trim(sample.optString("text"))
        return !TextPolicy.blank(old) && newer.length > old.length && newer.startsWith(old) && !newer.contains("\n[Tool:")
    }

    private fun created(message: JSONObject): Double =
        (message.optJSONObject("time")?.opt("created") as? Number)?.toDouble() ?: Double.NaN
}
