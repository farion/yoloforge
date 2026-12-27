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
        val command: JSONObject? = null, val entry: JSONObject? = null,
        val source: String? = command?.optString("id"))
    data class Row(val native: ConversationHistory.Message? = null, val fact: Fact? = null,
        val question: OpenCodeQuestion? = null, val sourceQuestions: List<OpenCodeQuestion> = emptyList())

    /** Execution metadata owns boundaries, even outside the loaded archive window. */
    fun sections(commands: List<JSONObject>): List<Fact> =
        commands.mapIndexed { index, command ->
            val id = command.optString("id")
            Fact(command.optLong("created_unix_ms"), 0, index.toLong(), "intent-section/$id", command = command)
        }

    /** Same gap contract as intent_history::causal_slot: native positions are
     * authoritative; external clocks select gaps, never reorder messages. */
    fun merge(messages: List<ConversationHistory.Message>, facts: List<Fact>,
        questions: List<OpenCodeQuestion> = emptyList()): List<Row> {
        val placements = questions.sortedBy { it.row().optLong("observed_unix_ms", Long.MAX_VALUE) }
            .map { it to it.placement(messages) }
        val before = placements.filter { it.second.before() }.groupBy({ it.second.index() }, { it.first })
        val after = placements.filter { !it.second.before() }.groupBy({ it.second.index() }, { it.first })
        // Include receipts before choosing event gaps, not later during rendering:
        // otherwise all facts before a message also appear before its earlier questions.
        val native = buildList {
            messages.forEachIndexed { index, message ->
                before[index].orEmpty().forEach { add(Row(question = it)) }
                add(Row(native = message, sourceQuestions = after[index].orEmpty()))
                after[index].orEmpty().forEach { add(Row(question = it)) }
            }
            after[-1].orEmpty().forEach { add(Row(question = it)) }
        }
        fun rowSource(row: Row): String? = row.native?.source() ?: row.question?.command()
        var previousTime = 0L
        val times = native.map { row ->
            row.native?.let {
                val value = it.value()
                val time = value.optJSONObject("time") ?: value.optJSONObject("info")?.optJSONObject("time")
                previousTime = time?.optLong("created", it.capturedMs()) ?: it.capturedMs()
            }
            row.question?.row()?.optLong("observed_unix_ms", previousTime) ?: previousTime
        }
        fun bounds(source: String?): IntRange? {
            if (source == null) return null
            val first = native.indexOfFirst { rowSource(it) == source }
            return if (first < 0) null else first..native.indexOfLast { rowSource(it) == source }
        }
        val gaps = sortedMapOf<Int, MutableList<Fact>>()
        for (fact in facts) {
            val scope = bounds(fact.source)
            val first = scope?.first ?: 0
            val end = scope?.let { it.last + 1 } ?: native.size
            val slot = when {
                fact.command != null && fact.order == 0 && scope != null -> first
                fact.order == 3 && scope != null -> end
                fact.order == 2 && fact.entry != null && native.any { row -> row.native?.let {
                    val id = inputMessageId(fact.entry.optString("request_id"))
                    it.value().optString("parentID") == id || it.value().optJSONObject("info")?.optString("parentID") == id
                } == true } -> native.indexOfFirst { row -> row.native?.let {
                    val id = inputMessageId(fact.entry.optString("request_id"))
                    it.value().optString("parentID") == id || it.value().optJSONObject("info")?.optString("parentID") == id
                } == true }
                // Delayed status events may follow the next role's start.
                // Keep the command's lower bound, not its terminal upper bound.
                fact.order == 1 -> (first until native.size).firstOrNull { times[it] > fact.time } ?: native.size
                else -> (first until end).firstOrNull { times[it] > fact.time } ?: end
            }
            gaps.getOrPut(slot) { mutableListOf() }.add(fact)
        }
        return buildList {
            for (index in 0..native.size) {
                gaps[index]?.sortedWith(compareBy({ it.time }, { it.order }, { it.sequence }))?.forEach { add(Row(fact = it)) }
                native.getOrNull(index)?.let { add(it) }
            }
        }
    }

    fun applyContext(snapshot: JSONObject?, context: JSONObject, currentIntent: JSONObject?): JSONObject {
        val fresh = JSONObject(snapshot?.toString() ?: "{}")
        val intent = context.getJSONObject("intent")
        val id = intent.getString("id")
        if (currentIntent == null || currentIntent.optLong("revision") <= intent.optLong("revision")) {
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
