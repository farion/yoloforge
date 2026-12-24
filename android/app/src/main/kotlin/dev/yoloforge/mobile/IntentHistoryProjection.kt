package dev.yoloforge.mobile

import org.json.JSONArray
import org.json.JSONObject

/** Revisions keep their original native turn envelope, even when a later
 * archive repeats the message. Native positions, never message clocks, order it. */
internal object IntentHistoryProjection {
    fun replyQuestions(commands: Set<String>, questions: List<JSONObject>): List<JSONObject> =
        questions.filter { it.optString("command_id") in commands &&
            (OpenCodeQuestion.isOpen(it) || IntentFlow.answerQueued(it)) }

    fun inputContent(input: JSONObject): SubmittedPromptContent {
        val attachments = input.optJSONArray("attachments")?.let { values ->
            (0 until values.length()).map(values::optString)
        }.orEmpty()
        return SubmittedPromptContent.create(IntentFlow.records(input.optJSONArray("images")), attachments, null, null)
    }

    fun inputMessageId(request: String): String = "msg_factory_queue_" + request.replace("-", "")
    fun currentCommand(commands: Map<String, JSONObject>, assigned: JSONObject?): JSONObject? {
        if (assigned == null) return null
        val root = IntentFlow.root(assigned)
        return commands.values.filter { it.optString("kind") == assigned.optString("kind") && IntentFlow.root(it) == root }
            .maxWithOrNull(compareBy({ it.optLong("created_unix_ms") }, { it.optString("id") })) ?: assigned
    }
    fun completionTime(events: Collection<JSONObject>, command: JSONObject): Long? {
        val level = when (command.optString("state")) { "succeeded" -> "success"; "failed" -> "error"; else -> return null }
        return events.filter { it.optString("command_id") == command.optString("id") &&
            it.isNull("factory_order") && it.optString("level") == level }
            .minByOrNull { it.optLong("sequence") }?.optLong("created_unix_ms")
    }
    data class Fact(val time: Long, val order: Int, val sequence: Long, val key: String,
        val command: JSONObject? = null, val entry: JSONObject? = null, val gap: Boolean = false,
        val source: String? = command?.optString("id"))
    data class Row(val native: ConversationHistory.Message? = null, val fact: Fact? = null)

    /** Same gap contract as intent_history::causal_slot: native positions are
     * authoritative; external clocks select gaps, never reorder messages. */
    fun merge(messages: List<ConversationHistory.Message>, facts: List<Fact>): List<Row> {
        fun bounds(source: String?): IntRange? {
            val first = messages.indexOfFirst { it.source() == source }
            return if (first < 0) null else first..messages.indexOfLast { it.source() == source }
        }
        val gaps = sortedMapOf<Int, MutableList<Fact>>()
        for (fact in facts) {
            val scope = bounds(fact.source)
            val first = scope?.first ?: 0
            val end = scope?.let { it.last + 1 } ?: messages.size
            val slot = when {
                fact.command != null && fact.order == 0 && scope != null -> first
                fact.order == 3 && scope != null -> end
                fact.order == 2 && fact.entry != null && messages.any {
                    val id = inputMessageId(fact.entry.optString("request_id"))
                    it.value().optString("parentID") == id || it.value().optJSONObject("info")?.optString("parentID") == id
                } -> messages.indexOfFirst {
                    val id = inputMessageId(fact.entry.optString("request_id"))
                    it.value().optString("parentID") == id || it.value().optJSONObject("info")?.optString("parentID") == id
                }
                else -> (first until end).firstOrNull {
                    val value = messages[it].value()
                    val time = value.optJSONObject("time") ?: value.optJSONObject("info")?.optJSONObject("time")
                    (time?.optLong("created", messages[it].capturedMs()) ?: messages[it].capturedMs()) > fact.time
                } ?: end
            }
            gaps.getOrPut(slot) { mutableListOf() }.add(fact)
        }
        return buildList {
            for (index in 0..messages.size) {
                gaps[index]?.sortedWith(compareBy({ it.time }, { it.order }, { it.sequence }))?.forEach { add(Row(fact = it)) }
                messages.getOrNull(index)?.let { add(Row(native = it)) }
            }
        }
    }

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

    fun time(value: Long): String = java.text.SimpleDateFormat("dd.MM.yyyy HH:mm:ss", java.util.Locale.getDefault()).format(java.util.Date(value))
}
