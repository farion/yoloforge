package dev.yoloforge.mobile

import dev.yoloforge.mobile.ConversationHistory.Message
import org.json.JSONObject

/** Archive JSON is translated here; excerpts never masquerade as archive revisions. */
internal object ConversationArchiveTransport {
    data class Window(
        val sequence: Long,
        val before: Long,
        val complete: Boolean,
        val messages: List<Message>,
    )

    fun path(id: String): String = "/v1/commands/$id"

    fun endpoint(id: String): String = "${path(id)}/archive/window?conversation=true"

    fun emptyArchive(window: Window): Boolean =
        window.sequence == 0L && window.before == 0L && window.messages.isEmpty()

    fun latest(client: Api, id: String): Window {
        val page =
            try {
                client.optionalObject(endpoint(id))
            } catch (failure: Api.HttpFailure) {
                if (failure.status != 404) throw failure
                null
            } ?: return excerpt(client, id)
        return Window(
            page.optLong("next_after", page.optLong("latest_sequence")),
            page.optLong("next_before"),
            complete(page),
            messages(id, page),
        )
    }

    fun delta(client: Api, id: String, previous: Window): Window {
        var cursor = previous.sequence
        val changes = ArrayList<Message>()
        while (true) {
            checkCancelled()
            val page = client.request("GET", "${endpoint(id)}&after=$cursor", null)
            val next = page.getLong("next_after")
            for (row in messages(id, page)) {
                check(
                    row.sequence > cursor ||
                        next > cursor &&
                            page.optJSONObject("positions")?.has(row.sequence.toString()) == true
                ) {
                    "Invalid conversation position update"
                }
                changes.add(row)
            }
            check(next >= cursor && (!page.optBoolean("more_newer") || next != cursor)) {
                "Conversation cursor did not advance"
            }
            if (!page.optBoolean("more_newer")) {
                return Window(
                    next,
                    previous.before,
                    complete(page) && next >= page.optLong("latest_sequence"),
                    ConversationOrdering.applyChanges(previous.messages, changes),
                )
            }
            cursor = next
        }
    }

    fun excerpt(client: Api, id: String): Window {
        val all = ArrayList<Message>()
        val excerpt = client.optionalObject("${path(id)}/excerpt")
        for (value in IntentFlow.records(excerpt?.optJSONArray("messages"))) {
            value.remove(ArchiveContent.KEY)
            all.add(Message(id, value, all.size.toLong(), all.size.toLong()))
        }
        return Window(-1, 0, false, all)
    }

    fun messages(id: String, page: JSONObject): List<Message> {
        val all = ArrayList<Message>()
        val positions = page.optJSONObject("positions")
        val entries = page.optJSONArray("entries") ?: return emptyList()
        for (index in 0 until entries.length()) {
            val entry = entries.optJSONObject(index) ?: continue
            val value = entry.optJSONObject("message") ?: continue
            val sequence = entry.optLong("sequence")
            value.remove(ArchiveContent.KEY)
            all.add(
                Message(
                    id,
                    value,
                    sequence,
                    positions?.optLong(sequence.toString(), sequence) ?: sequence,
                    entry.optLong("captured_unix_ms"),
                    page.optLong("latest_sequence"),
                )
            )
        }
        return all
    }

    fun checkCancelled() {
        if (Thread.currentThread().isInterrupted)
            throw InterruptedException("Conversation view closed")
    }

    private fun complete(page: JSONObject): Boolean =
        page.optJSONObject("status")?.optBoolean("final_scan_complete") == true
}
