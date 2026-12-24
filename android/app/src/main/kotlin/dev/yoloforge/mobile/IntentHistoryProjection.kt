package dev.yoloforge.mobile

import org.json.JSONArray
import org.json.JSONObject

/** Revisions keep their original native turn envelope, even when a later
 * archive repeats the message. Native positions, never message clocks, order it. */
internal object IntentHistoryProjection {
    fun applyContext(snapshot: JSONObject?, context: JSONObject): JSONObject {
        val fresh = JSONObject(snapshot?.toString() ?: "{}")
        val intent = context.getJSONObject("intent")
        val id = intent.getString("id")
        val tickets = IntentFlow.records(fresh.optJSONArray("tickets"))
        val current = tickets.firstOrNull { it.optString("id") == id }
        if (current == null || current.optLong("revision") <= intent.optLong("revision")) {
            fresh.put("tickets", JSONArray(tickets.filter { it.optString("id") != id } + intent))
            val problems = IntentFlow.records(fresh.optJSONArray("intent_problems")).filter { it.optString("ticket_id") != id }
            fresh.put("intent_problems", JSONArray(problems + listOfNotNull(context.optJSONObject("problem"))))
        }
        IntentSessionContext.apply(fresh, context, false)
        val prior = IntentFlow.records(snapshot?.optJSONArray("commands")).associateBy { it.optString("id") }
        fresh.put("commands", JSONArray(mergeCommands(prior, IntentFlow.records(fresh.optJSONArray("commands"))).values))
        return fresh
    }

    fun ownedMessages(commands: Map<String, JSONObject>, messages: List<ConversationHistory.Message>): List<ConversationHistory.Message> {
        val boundaries = commands.keys.associateBy { "msg_factory_" + it.replace("-", "") }
        val owners = mutableMapOf<String, String>()
        return messages.map { message ->
            val command = commands[message.source()] ?: return@map message
            val root = IntentFlow.root(command)
            val owner = boundaries[message.value().optString("id")] ?: owners[root] ?: message.source()
            owners[root] = owner
            ConversationHistory.Message(owner, message.value(), message.sequence(), message.position(),
                message.capturedMs(), message.positionRevision())
        }
    }

    fun mergeCommands(prior: Map<String, JSONObject>, incoming: List<JSONObject>): Map<String, JSONObject> {
        val result = prior.toMutableMap()
        for (command in incoming) {
            val id = command.optString("id")
            val old = result[id]
            if (old?.optString("state") in listOf("succeeded", "failed") && command.optString("state") in listOf("pending", "accepted")) continue
            result[id] = if (old != null && old.optString("state") == command.optString("state") &&
                !old.isNull("result") && command.isNull("result")) {
                JSONObject(command.toString()).put("result", old.get("result"))
            } else command
        }
        return result
    }

    fun phase(command: JSONObject): String = when {
        IntentFlow.discussion(command) -> "Diskussion"
        IntentFlow.runRole(command) == "Implementer" -> "Implementierung"
        IntentFlow.runRole(command) == "Reviewer" -> "Review"
        IntentFlow.runRole(command) == "Integrator" -> "Agent Merge"
        else -> IntentFlow.runRole(command)
    }
    fun time(value: Long): String = java.text.SimpleDateFormat("dd.MM.yyyy HH:mm:ss", java.util.Locale.getDefault()).format(java.util.Date(value))
}
