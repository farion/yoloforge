package dev.yoloforge.mobile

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
            result[id] = command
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
}
