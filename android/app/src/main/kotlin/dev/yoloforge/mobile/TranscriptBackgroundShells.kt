package dev.yoloforge.mobile

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import org.json.JSONArray
import org.json.JSONObject

/** Process lifetimes are independent of the assistant turn that launched them. */
internal class TranscriptBackgroundShells {
    class Task(val id: String) {
        val lifetime = OpenCodeTranscript.ActivityTurn()
        var result: OpenCodeTranscript.Activity? by mutableStateOf(null)
            private set

        fun running(): Boolean = lifetime.running(true)

        fun complete(result: OpenCodeTranscript.Activity? = null) {
            this.result = result
            lifetime.complete()
        }
    }

    private val pending = LinkedHashMap<String, ArrayDeque<Task>>()

    fun launch(part: JSONObject): Task? {
        val id = taskId(part) ?: return null
        val state = part.optJSONObject("state")
        val input = state?.optJSONObject("input") ?: part.optJSONObject("input")
        val command = input?.opt("command") as? String ?: return null
        return Task(id).also { pending.getOrPut(command) { ArrayDeque() }.addLast(it) }
    }

    fun complete(result: OpenCodeTranscript.Activity): Boolean {
        val queue = pending[result.command] ?: return false
        val id = result.attribute("id")
        val task =
            if (id == null) queue.removeFirstOrNull()
            else queue.firstOrNull { it.id == id }?.also { queue.remove(it) }
        if (task == null) return false
        task.complete(result)
        if (queue.isEmpty()) pending.remove(result.command)
        return true
    }

    companion object {
        fun taskId(part: JSONObject): String? {
            if (!TranscriptToolHeading.shell(TranscriptToolHeading.name(part))) return null
            val state = part.optJSONObject("state")
            val output = state?.opt("content") ?: state?.opt("output") ?: part.opt("output")
            val text =
                when (output) {
                    is String -> output
                    is JSONArray ->
                        (0 until output.length()).joinToString("\n") {
                            output.optJSONObject(it)?.optString("text").orEmpty()
                        }
                    else -> ""
                }
            val prefix = "Command moved to the background (shell ID: "
            if (!text.trimStart().startsWith(prefix)) return null
            return text.trimStart().removePrefix(prefix).substringBefore(')').takeIf {
                it.isNotEmpty() && text.contains(')')
            }
        }

        fun resolve(
            rows: List<ConversationHistory.Message>,
            source: String,
            key: OpenCodeTranscript.ToolKey,
        ): OpenCodeTranscript.Activity? {
            val tracker = TranscriptBackgroundShells()
            var selected: OpenCodeTranscript.Activity? = null
            for (row in rows) {
                if (row.source != source) continue
                val message = row.value
                val id = message.optString("id", source + "/" + row.sequence)
                val result = OpenCodeTranscript.ToolKey(id, -1, "").resolve(message)
                if (
                    result != null &&
                        message.optString("type", message.optString("role")) == "synthetic" &&
                        result.kind == "command"
                )
                    tracker.complete(result)
                val parts = TranscriptNativeProjection.nativeParts(message) ?: continue
                for (index in 0 until parts.length()) {
                    val activity =
                        OpenCodeTranscript.ToolKey(id, index, "").resolve(message) ?: continue
                    val task = tracker.launch(activity.value)
                    if (id == key.message && key.resolve(message)?.value === activity.value)
                        selected = activity.copy(background = task)
                }
            }
            return selected
        }
    }
}
