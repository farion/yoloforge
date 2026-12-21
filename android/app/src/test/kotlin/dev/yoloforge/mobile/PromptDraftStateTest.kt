package dev.yoloforge.mobile

import org.junit.Assert.*
import org.junit.Test

class PromptDraftStateTest {
    @Test
    fun answerModeNeverOverwritesNormalPromptOrItsSelection() {
        val state = PromptDraftState()
        state.suspendPrompt("normal draft", 2, 5)
        state.suspendPrompt("answer draft", 0, 3)
        assertEquals("normal draft", state.normalText("edited answer"))
        assertEquals(PromptDraftState.TextSelection("normal draft", 2, 5), state.resumePrompt())
        assertFalse(state.hasSuspendedPrompt())
        assertEquals("new normal draft", state.normalText("new normal draft"))
    }

    @Test
    fun lateReceiptCannotEraseNewNormalText() {
        val state = PromptDraftState()
        assertFalse(state.acknowledge("sent", "edited after send"))
        assertEquals("edited after send", state.normalText("edited after send"))
    }

    @Test
    fun normalPromptReceiptDuringAnswerModeClearsOnlySuspendedPrompt() {
        val state = PromptDraftState()
        state.suspendPrompt("sent", 0, 4)
        assertTrue(state.acknowledge("sent", "current answer"))
        assertTrue(state.hasSuspendedPrompt())
        assertEquals("", state.normalText("current answer"))
        assertEquals("", state.resumePrompt()!!.text)
    }

    @Test
    fun receiptForDifferentPromptDoesNotClearSuspendedEdits() {
        val state = PromptDraftState()
        state.suspendPrompt("new prompt", 0, 10)
        assertFalse(state.acknowledge("older prompt", "answer"))
        assertEquals("new prompt", state.normalText("answer"))
    }
}
