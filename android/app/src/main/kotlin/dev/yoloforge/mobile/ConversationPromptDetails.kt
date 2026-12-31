package dev.yoloforge.mobile

import dev.yoloforge.mobile.ConversationHistory.Message

/** Full prompt metadata is read only for visible Factory prompts and cached per conversation. */
internal class ConversationPromptDetails {
    private val cache = HashMap<String, TranscriptPrompt.Metadata?>()

    fun remember(commands: List<org.json.JSONObject>) {
        for (command in commands) {
            cache[command.getString("id")] =
                TranscriptPrompt.Metadata.from(IntentFlow.spec(command))
        }
    }

    fun read(
        client: Api,
        sources: List<String>,
        rows: List<Message>,
    ): Map<String, TranscriptPrompt.Metadata> {
        val owners = sources.associateBy { TranscriptPrompt.messageId(it) }
        val visible = HashMap<String, TranscriptPrompt.Metadata>()
        for (row in rows) {
            val message = row.value
            if (
                message.optString("type", message.optString("role", message.optString("kind"))) !=
                    "user"
            )
                continue
            val id = message.optString("id")
            val owner = owners[id] ?: continue
            ConversationArchiveTransport.checkCancelled()
            if (owner !in cache) {
                try {
                    val context =
                        client.optionalObject(
                            "${ConversationArchiveTransport.path(owner)}/execution-context"
                        )
                    val command = context?.optJSONObject("command")
                    if (owner == IntentFlow.field(command, "id")) {
                        cache[owner] = TranscriptPrompt.Metadata.from(IntentFlow.spec(command))
                    } else if (context == null) {
                        cache[owner] = null
                    }
                } catch (failure: Exception) {
                    ConversationArchiveTransport.checkCancelled()
                    if (failure is Api.HttpFailure && failure.status == 404) cache[owner] = null
                    else
                        android.util.Log.w(
                            "YoloForge",
                            "OpenCode prompt metadata read failed",
                            failure,
                        )
                }
            }
            cache[owner]?.let { visible[id] = it }
        }
        return visible.toMap()
    }
}
