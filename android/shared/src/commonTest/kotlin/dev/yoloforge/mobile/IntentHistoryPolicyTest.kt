package dev.yoloforge.mobile

import dev.yoloforge.mobile.IntentHistoryPolicy.InputState
import dev.yoloforge.mobile.IntentHistoryPolicy.Mode
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertTrue

class SharedIntentHistoryPolicyTest {
    @Test
    fun disconnectedLiveWindowsRequireACompleteDocumentInsteadOfPagingOlder() {
        assertFalse(IntentHistoryPolicy.hasGap(0, 0))
        assertFalse(IntentHistoryPolicy.hasGap(10, 34))
        assertFalse(IntentHistoryPolicy.hasGap(34, 34))
        assertTrue(IntentHistoryPolicy.hasGap(100, 34))
        assertTrue(IntentHistoryPolicy.hasGap(10, 0))
        assertFalse(IntentHistoryPolicy.hasGap(100, 124))
    }

    @Test
    fun discussionClosureLocksSendingWhileQuestionsAndApprovalsRequireAnswers() {
        assertEquals(Mode.DISCUSSION, IntentHistoryPolicy.mode(IntentState.DiscussionRunning))
        assertEquals(Mode.ANSWER, IntentHistoryPolicy.mode(IntentState.DiscussionNeedsReply))
        assertEquals(Mode.ANSWER, IntentHistoryPolicy.mode(IntentState.DiscussionNeedsApproval))
        assertEquals(Mode.LOCKED, IntentHistoryPolicy.mode(IntentState.DiscussionClosed))
        assertEquals(Mode.REWORK, IntentHistoryPolicy.mode(IntentState.WaitingAcceptance))
    }

    @Test
    fun processingIsFinalEvenIfDeliveryReceiptHasNotArrived() {
        assertEquals(
            InputState.QUEUED,
            IntentHistoryPolicy.inputState(delivered = false, processed = false),
        )
        assertEquals(
            InputState.DELIVERED,
            IntentHistoryPolicy.inputState(delivered = true, processed = false),
        )
        for (delivered in listOf(false, true)) {
            assertEquals(
                InputState.PROCESSED,
                IntentHistoryPolicy.inputState(delivered, processed = true),
            )
        }
    }

    @Test
    fun phaseChangesNeverDisableDraftEditingAndOnlyImplementerOffersDeliveryActions() {
        val base = ComposerUiState(editable = false, deliveryMenu = true)
        for (mode in Mode.entries) {
            val blocked = if (mode == Mode.LOCKED) "Review läuft" else null
            val ui = IntentHistoryPolicy.composer(base, mode, blocked)
            assertTrue(ui.editable, mode.name)
            assertEquals(mode.label, ui.sendLabel)
            assertEquals(mode == Mode.INTERJECT, ui.deliveryMenu)
            assertEquals(blocked, ui.blocked)
            val delivery =
                when (mode) {
                    Mode.SUPPLEMENT,
                    Mode.INTERJECT -> "steer"
                    Mode.ANSWER,
                    Mode.DISCUSSION,
                    Mode.REWORK,
                    Mode.LOCKED -> "queue"
                }
            assertEquals(delivery, ui.defaultDelivery)
        }
        val pending = IntentHistoryPolicy.composer(base, Mode.INTERJECT, "Sending", "Interject")
        assertFalse(pending.deliveryMenu)
        assertTrue(pending.editable)
        assertEquals("Interject", pending.sendLabel)
        assertFalse(
            IntentHistoryPolicy.composer(ComposerUiState(), Mode.INTERJECT, null).deliveryMenu
        )
    }
}
