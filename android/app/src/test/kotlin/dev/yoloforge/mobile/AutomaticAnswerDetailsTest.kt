package dev.yoloforge.mobile

import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class AutomaticAnswerDetailsTest {
    private fun question(note: String, answer: Boolean = true): OpenCodeQuestion {
        val row = JSONObject().put("orchestration_note", note)
        if (answer) row.put("answer", JSONObject().put("q0", "A"))
        return OpenCodeQuestion(row, null, emptyList())
    }

    @Test
    fun automaticAnswersRetainTheirSourceAndEntireReason() {
        val reason = "The intent explicitly selects A. " + "ü → ".repeat(100)
        assertEquals(
            Pair("Orchestrator", reason.trim()),
            question("answer queued: $reason").automaticAnswerDetails(),
        )
        assertEquals(
            Pair("Factory", "approved project FAQ source revision 2"),
            question("answer queued: approved project FAQ source revision 2")
                .automaticAnswerDetails(),
        )
    }

    @Test
    fun manualPendingAndMissingAnswersAreNotAttributedToAnAgent() {
        for (note in
            listOf("", "automation pending", "human: requires a decision", "answer queued: ")) {
            assertNull(question(note).automaticAnswerDetails())
        }
        assertNull(question("answer queued: follows the intent", false).automaticAnswerDetails())
        val handoff = question("answer queued: follows the intent")
        handoff.row.put(
            "external",
            JSONObject("""{"kind":"permission","payload":{"action":"factory_handoff"}}"""),
        )
        assertNull(handoff.automaticAnswerDetails())
    }
}
