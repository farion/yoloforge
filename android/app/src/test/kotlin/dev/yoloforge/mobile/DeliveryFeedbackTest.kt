package dev.yoloforge.mobile

import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class DeliveryFeedbackTest {
    private val feedback = DeliveryFeedback()
    private val body = JSONObject().put("prompt_request_id", "p").put("request_id", "a")
    private val snapshot =
        JSONObject().put("prompt_request_id", "p").put("operation_id", "p").put("actual", "steer")
    private val attempt = DeliveryAttempt("p", "a", "queue")

    @Test
    fun delayedReceiptKeepsOneActionAcrossTranscriptReplacement() {
        val row = feedback.row("p")
        assertTrue(feedback.begin("p", attempt))
        repeat(5) {
            feedback.observe(snapshot)
            assertFalse(feedback.begin("p", attempt.copy(action = "interrupt")))
            val content =
                SubmittedPromptContent.create(
                    emptyList(),
                    emptyList(),
                    snapshot,
                    null,
                    feedback = feedback,
                )
            assertSame(row, content.delivery!!.feedback)
            assertEquals(DeliveryPhase.Sending, row.value!!.phase)
            assertNull(feedback["other"])
        }
        feedback.update(body, DeliveryPhase.Accepted)
        feedback.observe(snapshot)
        assertEquals(DeliveryPhase.Accepted, row.value!!.phase)
        snapshot.put("operation_id", "a").put("pending", true)
        feedback.observe(snapshot)
        assertSame(row, feedback.row("p"))
        feedback.observe(snapshot.put("actual", "queue").put("pending", false))
        assertNull(feedback["p"])
        assertEquals(DeliveryPhase.Accepted, row.value!!.phase)
    }

    @Test
    fun failureRetriesSameActionAndLateFailureCannotOverrideFactorySnapshot() {
        feedback.begin("p", attempt)
        feedback.update(body, DeliveryPhase.Failed)
        assertEquals(DeliveryPhase.Failed, feedback["p"]!!.phase)
        assertFalse(feedback.begin("p", attempt.copy(action = "interrupt")))
        assertTrue(feedback.begin("p", attempt.copy(operation = "b")))
        feedback.update(body, DeliveryPhase.Accepted)
        assertEquals(DeliveryPhase.Sending, feedback["p"]!!.phase)
        feedback.observe(snapshot.put("operation_id", "b").put("pending", true))
        feedback.update(body.put("request_id", "b"), DeliveryPhase.Failed)
        assertEquals(DeliveryPhase.Accepted, feedback["p"]!!.phase)
    }

    @Test
    fun requiresTrueFactoryReceipt() {
        val path = "/v1/commands/root/prompt-delivery"
        for (invalid in listOf(false, "true", JSONObject())) {
            assertThrows(IllegalStateException::class.java) {
                OutboxReceipts.validate("POST", path, body, invalid)
            }
        }
        OutboxReceipts.validate("POST", path, body, true)
    }
}
