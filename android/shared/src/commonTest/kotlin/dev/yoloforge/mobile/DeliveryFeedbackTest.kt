package dev.yoloforge.mobile

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNull
import kotlin.test.assertTrue

class DeliveryFeedbackTest {
    private val feedback = DeliveryFeedback()
    private val attempt = DeliveryAttempt("p", "a", "queue")

    @Test
    fun failureRetriesSameActionAndLateFailureCannotOverrideFactorySnapshot() {
        feedback.begin("p", attempt)
        feedback.update("p", "a", DeliveryPhase.Failed)
        assertEquals(DeliveryPhase.Failed, feedback["p"]?.phase)
        assertFalse(feedback.begin("p", attempt.copy(action = "interrupt")))
        assertTrue(feedback.begin("p", attempt.copy(operation = "b")))
        feedback.update("p", "a", DeliveryPhase.Accepted)
        assertEquals(DeliveryPhase.Sending, feedback["p"]?.phase)
        assertTrue(feedback.observe("p", "b", "steer", pending = true))
        feedback.update("p", "b", DeliveryPhase.Failed)
        assertEquals(DeliveryPhase.Accepted, feedback["p"]?.phase)
    }

    @Test
    fun terminalAndSupersedingSnapshotsReleaseOnlyTheMatchingPrompt() {
        feedback.begin("p", attempt)
        feedback.begin("other", attempt.copy(operation = "b"))
        assertFalse(feedback.observe("p", "foreign", "steer", pending = true))
        assertNull(feedback["p"])
        assertEquals(DeliveryPhase.Sending, feedback["other"]?.phase)
        assertTrue(feedback.observe("other", "b", "delivered", pending = true))
        assertNull(feedback["other"])
    }
}
