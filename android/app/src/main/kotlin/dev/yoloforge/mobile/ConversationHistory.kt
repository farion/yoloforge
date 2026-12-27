package dev.yoloforge.mobile

import org.json.JSONObject

/** Java interoperability facade for paged, lossless conversation history. */
internal object ConversationHistory {
    data class Message @JvmOverloads constructor(
        private val source: String,
        private val value: JSONObject,
        private val sequence: Long,
        private val position: Long,
        private val capturedMs: Long = 0,
        private val positionRevision: Long = 0,
    ) {
        fun source(): String = source
        fun value(): JSONObject = value
        fun sequence(): Long = sequence
        fun position(): Long = position
        fun capturedMs(): Long = capturedMs
        fun positionRevision(): Long = positionRevision
    }

    data class Page @JvmOverloads constructor(
        private val messages: List<Message>,
        private val hasOlder: Boolean,
        private val confirmedEmpty: Boolean,
        private val prompts: Map<String, TranscriptPrompt.Metadata> = emptyMap(),
    ) {
        fun messages(): List<Message> = messages
        fun hasOlder(): Boolean = hasOlder
        fun confirmedEmpty(): Boolean = confirmedEmpty
        fun prompts(): Map<String, TranscriptPrompt.Metadata> = prompts
    }

    /** One reader owns one conversation's cursor and metadata caches. */
    class Reader @JvmOverloads constructor(readPrompts: Boolean = false, unified: Boolean = false) {
        private val reader = ConversationArchiveReader(readPrompts, unified)
        fun push(id: String, archive: JSONObject) = reader.push(id, archive)
        fun cached(): Page? = reader.cached()

        fun finalScanComplete(source: String): Boolean = reader.finalScanComplete(source)
        fun loadedSources(): Set<String> = reader.loadedSources()
        fun document(client: Api, sources: List<String>, archives: JSONObject, commands: List<JSONObject>): Page =
            reader.document(client, sources, archives, commands)
        fun openAt(client: Api, sources: List<String>, target: String): Page = reader.openAt(client, sources, target)

        @JvmOverloads
        @Throws(Exception::class)
        fun read(client: Api, sources: List<String>, force: Boolean, active: String, multiRun: Boolean = false): Page =
            reader.read(client, sources, force, active, multiRun)

        @Throws(Exception::class)
        fun older(client: Api): Page = reader.older(client)
    }

    @JvmStatic
    fun currentTurnEnded(messages: List<Message>, source: String): Boolean = currentTurnOutcome(messages, source) != null

    @JvmStatic
    fun currentTurnOutcome(messages: List<Message>, source: String): String? {
        if (source.isEmpty()) return null
        var sequence = Long.MIN_VALUE
        var outcome: String? = null
        for (message in messages) {
            if (source != message.source() || message.position() < sequence) continue
            val row = message.value()
            when (row.optString("type", row.optString("role"))) {
                "user" -> { sequence = message.position(); outcome = null }
                "idle" -> if (row.optString("outcome") in setOf("error", "failed", "succeeded", "interrupted")) {
                    sequence = message.position()
                    outcome = row.optString("outcome")
                }
            }
        }
        return outcome
    }

    @JvmStatic
    fun sources(flow: IntentFlow, run: JSONObject?): List<String> = sources(flow, run, null)

    @JvmStatic
    fun sources(flow: IntentFlow, run: JSONObject?, ticket: JSONObject?): List<String> =
        sources(flow, run, ticket, ticket != null && IntentFlow.RunPhase.of(run) == IntentFlow.RunPhase.MERGER)

    @JvmStatic
    fun sources(flow: IntentFlow, run: JSONObject?, ticket: JSONObject?, integrator: Boolean): List<String> {
        if (integrator) {
            val timeline = ticket?.let { flow.integrationTimeline(it) }
            if (timeline != null) return IntentFlow.records(timeline.optJSONArray("tasks"))
                .flatMap { task ->
                    val commands = task.optJSONArray("commands")
                    if (commands == null) emptyList() else (0 until commands.length()).map(commands::optString)
                }.distinct()
            return if (ticket == null) emptyList() else flow.runs(ticket)
                .filter { IntentFlow.RunPhase.of(it) == IntentFlow.RunPhase.MERGER }.map { it.optString("id") }
        }
        if (!IntentFlow.agent(run)) return emptyList()
        val selected = requireNotNull(run).optString("id")
        val owned = if (ticket != null && IntentFlow.RunPhase.of(run) == IntentFlow.RunPhase.ORCHESTRATOR) {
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

    @JvmStatic
    fun ordered(batches: List<List<Message>>): MutableList<Message> = ConversationOrdering.ordered(batches)

    @JvmStatic
    fun orderedWindow(batches: List<List<Message>>): List<Message> =
        ordered(batches).sortedBy { it.position() }

}
