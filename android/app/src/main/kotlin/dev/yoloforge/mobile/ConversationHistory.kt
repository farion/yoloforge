package dev.yoloforge.mobile

import org.json.JSONObject

/** Native message order, turn outcomes and source selection for conversation history. */
internal object ConversationHistory {
    data class Message(
        val source: String,
        val value: JSONObject,
        val sequence: Long,
        val position: Long,
        val capturedMs: Long = 0,
        val positionRevision: Long = 0,
    )

    data class Page(
        val messages: List<Message>,
        val hasOlder: Boolean,
        val confirmedEmpty: Boolean,
        val prompts: Map<String, TranscriptPrompt.Metadata> = emptyMap(),
    )

    fun currentTurnEnded(messages: List<Message>, source: String): Boolean =
        currentTurnOutcome(messages, source) != null

    fun currentTurnOutcome(messages: List<Message>, source: String): String? {
        if (source.isEmpty()) return null
        var sequence = Long.MIN_VALUE
        var outcome: String? = null
        for (message in messages) {
            if (source != message.source || message.position < sequence) continue
            val row = message.value
            when (row.optString("type", row.optString("role"))) {
                "user" -> {
                    sequence = message.position
                    outcome = null
                }
                "idle" ->
                    when (val result = row.optString("outcome")) {
                        "error",
                        "failed",
                        "succeeded",
                        "interrupted" -> {
                            sequence = message.position
                            outcome = result
                        }
                    }
            }
        }
        return outcome
    }

    fun sources(
        flow: IntentFlow,
        run: JSONObject?,
        ticket: JSONObject? = null,
        integrator: Boolean =
            ticket != null && IntentFlow.RunPhase.of(run) == IntentFlow.RunPhase.MERGER,
    ): List<String> {
        if (integrator) {
            val timeline = ticket?.let { flow.integrationTimeline(it) }
            if (timeline != null)
                return IntentFlow.records(timeline.optJSONArray("tasks"))
                    .flatMap { task ->
                        val commands = task.optJSONArray("commands")
                        if (commands == null) emptyList()
                        else (0 until commands.length()).map(commands::optString)
                    }
                    .distinct()
            return if (ticket == null) emptyList()
            else
                flow
                    .runs(ticket)
                    .filter { IntentFlow.RunPhase.of(it) == IntentFlow.RunPhase.MERGER }
                    .map { it.optString("id") }
        }
        if (!IntentFlow.agent(run)) return emptyList()
        val selected = requireNotNull(run).optString("id")
        val owned =
            if (ticket != null && IntentFlow.RunPhase.of(run) == IntentFlow.RunPhase.ORCHESTRATOR) {
                flow.runs(ticket).map { it.optString("id") }.toSet()
            } else null
        val ids = ArrayList<String>()
        for (command in flow.sessionRuns(IntentFlow.root(run))) {
            val id = command.optString("id")
            if (owned == null || id in owned || selected == id) ids.add(id)
            if (selected == id) return ids
        }
        return listOf(selected)
    }

    fun ordered(batches: List<List<Message>>): MutableList<Message> =
        ConversationOrdering.ordered(batches)

    fun orderedWindow(batches: List<List<Message>>): List<Message> =
        ordered(batches).sortedBy { it.position }
}
