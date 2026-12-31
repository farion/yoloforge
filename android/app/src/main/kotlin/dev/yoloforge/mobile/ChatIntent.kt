package dev.yoloforge.mobile

import org.json.JSONObject

/**
 * Explicit chat requests and Factory-confirmed links; never inferred from ordinary conversation.
 */
internal data class ChatIntent(
    val title: String,
    val prompt: String,
    val enqueue: Boolean,
    val ticket: String,
    val draft: Boolean,
) {
    fun action(): Int =
        if (enqueue) R.string.chat_intent_enqueue else R.string.chat_intent_save_draft

    fun savedLabel(): Int =
        if (draft) R.string.chat_intent_draft_saved else R.string.chat_intent_saved

    companion object {
        fun from(question: JSONObject): ChatIntent? {
            val external = IntentFlow.child(question, "external")
            val payload = IntentFlow.child(external, "payload")
            if (IntentFlow.field(external, "kind") != "permission" || payload == null) return null
            val intent = IntentFlow.child(IntentFlow.child(payload, "metadata"), "direct_intent")
            var ticket = IntentFlow.field(payload, "ticket_id")
            if (payload.optString("stage") !in setOf("draft", "queued")) ticket = ""
            if (payload.optString("action") != "factory_direct_intent" && ticket.isEmpty())
                return null
            if (intent == null && ticket.isEmpty()) return null
            return ChatIntent(
                IntentFlow.field(intent, "title"),
                IntentFlow.field(intent, "prompt"),
                intent?.optBoolean("enqueue") == true,
                ticket,
                payload.optString("stage") == "draft",
            )
        }

        fun savedResults(
            full: List<JSONObject>,
            headers: List<JSONObject>,
            sources: Set<String>,
        ): List<JSONObject> {
            val saved = LinkedHashMap<String, JSONObject>()
            for (rows in listOf(headers, full)) for (row in rows) {
                val intent = from(row)
                if (
                    intent != null &&
                        intent.ticket.isNotEmpty() &&
                        row.optString("command_id") in sources
                ) {
                    saved[row.optString("id")] = row
                }
            }
            return saved.values.toList()
        }
    }
}
