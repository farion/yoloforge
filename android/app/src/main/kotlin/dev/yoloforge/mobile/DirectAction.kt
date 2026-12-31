package dev.yoloforge.mobile

import java.util.regex.Pattern
import org.json.JSONObject

/** Each Markdown action ends one independent brief. */
internal data class DirectAction(val kind: Kind, val source: String, val brief: String) {
    enum class Kind {
        FOLLOW_UP,
        RELEASE,
    }

    data class Created(val ticket: String, val title: String)

    data class Offer(val key: String, val brief: String)

    data class Blocks(val actions: List<DirectAction>, val tail: String)

    fun consumeOnOpen(): Boolean = false

    companion object {
        fun keepOpenKey(server: String, chat: String) = "direct-action/keep-open/$server/$chat"

        fun closesChat(result: JSONObject, openChat: String?): Boolean =
            !openChat.isNullOrEmpty() &&
                result.optString("id") == openChat &&
                result.optString("state") == "archived"

        fun answerId(row: ConversationHistory.Message): String =
            IntentFlow.field(row.value, "id").ifEmpty { "${row.source}/${row.sequence}" }

        fun created(direct: JSONObject?, message: String): Created? {
            val link = direct?.optJSONObject("follow_ups")?.optJSONObject(message) ?: return null
            val ticket =
                IntentFlow.field(link, "ticket_id").ifEmpty {
                    return null
                }
            return Created(ticket, IntentFlow.field(link, "title").ifBlank { "Intent" })
        }

        fun releaseDeferred(direct: JSONObject?): Boolean {
            val current = direct?.optString("current_command_id").orEmpty()
            return current.isNotEmpty() &&
                current != "null" &&
                current == direct?.optString("deferred_release_command_id")
        }

        fun followUpChat(path: String): String? =
            Regex("^/v1/directs/([^/]+)/finish/intent/[^/]+(?:/without-changes|/with-changes)?$")
                .matchEntire(path)
                ?.groupValues
                ?.get(1)

        fun confirmedFollowUp(pending: JSONObject): String {
            val path = pending.optString("path")
            return if (followUpChat(path) != null) pending.optString("direct_action") else ""
        }

        val FENCE: Pattern = Pattern.compile("^ {0,3}(`{3,}|~{3,})([^\\r\\n]*)$")

        private fun texts(message: JSONObject): List<String> {
            val time = message.optJSONObject("time")
            if (
                message.optString("type", message.optString("role")) != "assistant" ||
                    !message.isNull("error") ||
                    !(message.optString("finish") == "stop" ||
                        message.isNull("finish") && time?.opt("completed") is Number)
            )
                return emptyList()
            val texts = mutableListOf<String>()
            val first = message.opt("text") as? String
            first?.takeUnless(TextPolicy::blank)?.let(texts::add)
            (message.opt("content") as? String)
                ?.takeUnless { it == first || TextPolicy.blank(it) }
                ?.let(texts::add)
            val parts = TranscriptNativeProjection.nativeParts(message)
            if (parts != null) {
                for (i in 0 until parts.length()) {
                    val part = parts.optJSONObject(i)
                    val text = IntentFlow.field(part, "text")
                    if (
                        IntentFlow.field(part, "type") == "text" &&
                            !TextPolicy.blank(text) &&
                            text != IntentFlow.field(message, "text")
                    ) {
                        texts.add(text)
                    }
                }
            }
            return texts
        }

        fun offers(message: JSONObject, answer: String): List<Offer> {
            val actions =
                texts(message).flatMap { blocks(it).actions }.filter { it.kind == Kind.FOLLOW_UP }
            return actions.mapIndexed { index, action ->
                // The terminal link already has receipts under the original answer ID.
                Offer(
                    if (index == actions.lastIndex) answer else "$answer#follow-up:$index",
                    action.brief,
                )
            }
        }

        fun fromMessage(message: JSONObject): DirectAction? =
            texts(message).lastOrNull()?.let(::parse)

        fun parse(source: String): DirectAction? {
            return blocks(source).actions.lastOrNull()
                ?: if (ReleaseContext.pendingRollout(source))
                    DirectAction(Kind.RELEASE, source, source)
                else null
        }

        private fun kind(actionLine: String): Kind? {
            val labelEnd = actionLine.indexOf("](")
            if (!actionLine.startsWith("[") || labelEnd < 1 || !actionLine.endsWith(")"))
                return null
            val label = TextPolicy.strip(actionLine.substring(1, labelEnd))
            val destination = actionLine.substring(labelEnd + 2, actionLine.length - 1)
            return when (label) {
                "Folge-Intent erstellen" ->
                    if (destination == "yoloforge://direct/follow-up") Kind.FOLLOW_UP else null
                "Release anlegen",
                "Release vorbereiten" ->
                    if (destination == "yoloforge://direct/release") Kind.RELEASE else null
                else -> null
            }
        }

        fun blocks(source: String): Blocks {
            if (!source.contains("](yoloforge://direct/")) return Blocks(emptyList(), source)
            val text = TextPolicy.stripTrailing(source)
            val actions = mutableListOf<DirectAction>()
            var fence: String? = null
            var start = 0
            var offset = 0
            var blank = false
            for (raw in text.splitToSequence('\n')) {
                val line = TextPolicy.stripTrailing(raw)
                val match = FENCE.matcher(line)
                if (match.matches()) {
                    val marker = requireNotNull(match.group(1))
                    if (fence == null) fence = marker
                    else if (marker.startsWith(fence) && TextPolicy.blank(match.group(2).orEmpty()))
                        fence = null
                } else if (fence == null && blank && offset > start) {
                    val kind = kind(line)
                    if (
                        kind == Kind.FOLLOW_UP ||
                            kind == Kind.RELEASE && offset + raw.length == text.length
                    ) {
                        val brief = TextPolicy.stripTrailing(text.substring(start, offset))
                        if (!TextPolicy.blank(brief)) {
                            actions.add(DirectAction(kind, source, brief))
                            start = (offset + raw.length + 1).coerceAtMost(text.length)
                            while (start < text.length && text[start] in "\r\n") start++
                        }
                    }
                }
                blank = line.isEmpty()
                offset += raw.length + 1
            }
            return Blocks(actions, text.substring(start))
        }

        fun visible(text: String, action: DirectAction?): String {
            val blocks = blocks(text)
            return (blocks.actions.map { it.brief } + blocks.tail)
                .filter { it.isNotEmpty() }
                .joinToString("\n\n")
        }

        fun latestMessage(messages: List<JSONObject>): Int {
            for (i in messages.lastIndex downTo 0) {
                val message = messages[i]
                if (
                    message.optString("type", message.optString("role")) in
                        setOf("user", "assistant")
                ) {
                    return if (fromMessage(message) == null) -1 else i
                }
            }
            return -1
        }
    }
}
