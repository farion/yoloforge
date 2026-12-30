package dev.yoloforge.mobile

import java.util.regex.Pattern
import org.json.JSONObject

/** Terminal Markdown actions offered by the manual Direct prompt, never automatic execution. */
internal data class DirectAction(private val kind: Kind, private val source: String, private val brief: String) {
    enum class Kind { FOLLOW_UP, RELEASE }
    data class Created(val ticket: String, val title: String)
    fun kind(): Kind = kind
    fun source(): String = source
    fun brief(): String = brief
    fun consumeOnOpen(): Boolean = false

    companion object {
        fun answerId(row: ConversationHistory.Message): String =
            IntentFlow.field(row.value(), "id").ifEmpty { "${row.source()}/${row.sequence()}" }

        fun created(direct: JSONObject?, message: String): Created? {
            val link = direct?.optJSONObject("follow_ups")?.optJSONObject(message) ?: return null
            val ticket = IntentFlow.field(link, "ticket_id").ifEmpty { return null }
            return Created(ticket, IntentFlow.field(link, "title").ifBlank { "Intent" })
        }

        fun releaseDeferred(direct: JSONObject?): Boolean {
            val current = direct?.optString("current_command_id").orEmpty()
            return current.isNotEmpty() && current != "null" &&
                current == direct?.optString("deferred_release_command_id")
        }

        @JvmStatic
        fun followUpChat(path: String): String? =
            Regex("^/v1/directs/([^/]+)/finish/intent/[^/]+(?:/without-changes|/with-changes)?$")
                .matchEntire(path)?.groupValues?.get(1)

        @JvmStatic
        fun confirmedFollowUp(pending: JSONObject): String {
            val path = pending.optString("path")
            return if (followUpChat(path) != null)
                pending.optString("direct_action") else ""
        }
        @JvmField val FENCE: Pattern = Pattern.compile("^ {0,3}(`{3,}|~{3,})([^\\r\\n]*)$")

        @JvmStatic
        fun fromMessage(message: JSONObject): DirectAction? {
            val time = message.optJSONObject("time")
            if (message.optString("type", message.optString("role")) != "assistant" || !message.isNull("error") ||
                !(message.optString("finish") == "stop" || message.isNull("finish") && time?.opt("completed") is Number)
            ) return null
            var last = IntentFlow.field(message, "text")
            val content = IntentFlow.field(message, "content")
            if (message.opt("content") is String && !TextPolicy.blank(content)) last = content
            val parts = OpenCodeTranscript.nativeParts(message)
            if (parts != null) {
                for (i in 0 until parts.length()) {
                    val part = parts.optJSONObject(i)
                    val text = IntentFlow.field(part, "text")
                    if (IntentFlow.field(part, "type") == "text" && !TextPolicy.blank(text) && text != IntentFlow.field(message, "text")) {
                        last = text
                    }
                }
            }
            return parse(last)
        }

        @JvmStatic
        fun parse(source: String): DirectAction? {
            return explicit(source) ?: if (ReleaseContext.pendingRollout(source))
                DirectAction(Kind.RELEASE, source, source) else null
        }

        private fun explicit(source: String): DirectAction? {
            val text = TextPolicy.stripTrailing(source)
            val end = text.lastIndexOf('\n')
            if (end < 0) return null
            val actionLine = text.substring(end + 1)
            val labelEnd = actionLine.indexOf("](")
            if (!actionLine.startsWith("[") || labelEnd < 1 || !actionLine.endsWith(")")) return null
            val label = TextPolicy.strip(actionLine.substring(1, labelEnd))
            val destination = actionLine.substring(labelEnd + 2, actionLine.length - 1)
            val kind = when (label) {
                "Folge-Intent erstellen" -> if (destination == "yoloforge://direct/follow-up") Kind.FOLLOW_UP else null
                "Release anlegen", "Release vorbereiten" -> if (destination == "yoloforge://direct/release") Kind.RELEASE else null
                else -> null
            } ?: return null
            val blank = text.lastIndexOf('\n', end - 1)
            if (blank < 0 || !TextPolicy.blank(text.substring(blank + 1, end))) return null
            val brief = TextPolicy.stripTrailing(text.substring(0, blank))
            if (TextPolicy.blank(brief)) return null
            var fence: String? = null
            for (line in brief.split(Regex("\\r\\n|\\n|\\r"))) {
                val match = FENCE.matcher(line)
                if (!match.matches()) continue
                val marker = requireNotNull(match.group(1))
                val suffix = requireNotNull(match.group(2))
                if (fence == null) fence = marker
                else if (marker.startsWith(fence) && TextPolicy.blank(suffix)) fence = null
            }
            return if (fence == null) DirectAction(kind, source, brief) else null
        }

        @JvmStatic
        fun visible(text: String, action: DirectAction?): String = parse(text)?.brief ?: text

        @JvmStatic
        fun latestMessage(messages: List<JSONObject>): Int {
            for (i in messages.lastIndex downTo 0) {
                val message = messages[i]
                if (message.optString("type", message.optString("role")) in setOf("user", "assistant")) {
                    return if (fromMessage(message) == null) -1 else i
                }
            }
            return -1
        }
    }
}
