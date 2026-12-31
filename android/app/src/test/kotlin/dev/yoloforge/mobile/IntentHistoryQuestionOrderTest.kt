package dev.yoloforge.mobile

import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class IntentHistoryQuestionOrderTest {
    private fun question(at: Long?, id: String = "question") =
        requireNotNull(
            OpenCodeQuestion.from(
                JSONObject(
                        """{"id":"$id","command_id":"run","state":"answered",
            "external":{"kind":"form","payload":{"title":"Questions","fields":[
                {"key":"q0","type":"string","description":"Continue?"}]}}}"""
                    )
                    .apply { if (at != null) put("observed_unix_ms", at) }
            )
        )

    private fun message(id: String, at: Long) =
        ConversationHistory.Message(
            "run",
            JSONObject().put("id", id).put("time", JSONObject().put("created", at)),
            at,
            at,
        )

    private fun event(at: Long, id: String, source: String? = "run") =
        IntentHistoryProjection.Fact(at, 1, at, id, source = source)

    private fun labels(rows: List<IntentHistoryProjection.Row>) =
        rows.map { it.native?.value?.optString("id") ?: it.question?.id() ?: it.fact!!.key }

    @Test
    fun leadingQuestionsFollowStartEventsAndIncludeTheirCommandScope() {
        for (messages in listOf(emptyList(), listOf(message("later", 900)))) {
            val questions = listOf(question(750, "second"), question(600, "first"))
            val facts =
                listOf(
                    event(100, "queued", null),
                    event(200, "orchestrator"),
                    event(700, "between"),
                )
            val rows = IntentHistoryProjection.merge(messages, facts, questions)
            assertEquals(
                listOf("queued", "orchestrator", "first", "between", "second") +
                    if (messages.isEmpty()) emptyList() else listOf("later"),
                labels(rows),
            )
            val command = JSONObject().put("id", "run")
            val section = IntentHistoryProjection.Fact(0, 0, 0, "section", command = command)
            assertEquals(
                "section",
                labels(IntentHistoryProjection.merge(messages, listOf(section), questions)).first(),
            )
        }
    }

    @Test
    fun questionUsesItsOwnTimeBetweenMessages() {
        val messages = listOf(message("before", 100), message("after", 900))
        val rows =
            IntentHistoryProjection.merge(
                messages,
                listOf(event(500, "earlier"), event(700, "later")),
                listOf(question(600)),
            )
        assertEquals(listOf("before", "earlier", "question", "later", "after"), labels(rows))
        assertEquals(messages, rows.mapNotNull { it.native })
    }

    @Test
    fun sourceIdentityOutranksSkewedClocksAndUnknownTimeKeepsItsAnchor() {
        val source = message("source", 900)
        val q = question(600)
        q.payload!!.put("source", JSONObject().put("type", "tool").put("messageID", "source"))
        val rows =
            IntentHistoryProjection.merge(
                listOf(source, message("continuation", 100)),
                listOf(event(500, "earlier")),
                listOf(q),
            )
        assertEquals(listOf("earlier", "source", "question", "continuation"), labels(rows))
        val unknown = question(null)
        unknown.payload!!.put("source", JSONObject().put("type", "tool").put("messageID", "before"))
        assertEquals(
            listOf("before", "question", "event", "after"),
            labels(
                IntentHistoryProjection.merge(
                    listOf(message("before", 100), message("after", 900)),
                    listOf(event(500, "event")),
                    listOf(unknown),
                )
            ),
        )
    }
}
