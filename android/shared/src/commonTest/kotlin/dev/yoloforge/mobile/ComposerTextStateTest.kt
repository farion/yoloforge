package dev.yoloforge.mobile

import androidx.compose.ui.text.TextRange
import kotlin.test.*

class ComposerTextStateTest {
    @Test
    fun receiptDuringFurtherInputPreservesTheEditedDraftAndReversedSelectionAcrossAnswers() {
        val state = ComposerTextState("sent")
        val edits = mutableListOf<String>()
        state.field.edit {
            append(" more")
            selection = TextRange(9, 4)
        }
        assertFalse(state.acknowledge("sent"))
        state.publish(edits::add)
        state.answer("first", entering = true)
        state.answer("second", entering = false)
        assertFalse(state.acknowledge("sent"))
        assertEquals("second", state.text())
        state.resume()
        state.publish(edits::add)
        assertEquals(listOf("sent more"), edits)
        assertEquals("sent more", state.text())
        assertEquals(TextRange(9, 4), state.field.selection)
    }

    @Test
    fun programmaticAnswerChangesDoNotEchoAsUserEditsAndNormalSelectionIsRestored() {
        val state = ComposerTextState("normal draft")
        state.field.edit { selection = TextRange(2, 5) }
        state.answer("first answer", entering = true)
        assertFalse(state.observe(state.text()))
        assertEquals("normal draft", state.normalText())
        state.answer("second answer", entering = false)
        assertFalse(state.observe(state.text()))
        state.resume()
        assertEquals("normal draft", state.text())
        assertEquals(TextRange(2, 5), state.field.selection)
        assertFalse(state.observe(state.text()))
    }

    @Test
    fun realEditsAreObservedOnceWithoutBeingSavedOrSubmittedByTheModel() {
        val state = ComposerTextState("")
        state.field.edit { append("new text") }
        assertTrue(state.observe(state.text()))
        assertFalse(state.observe(state.text()))
        assertEquals("new text", state.normalText())
    }

    @Test
    fun oldReceiptCannotEraseNewEditsAndNormalReceiptCannotEraseAnAnswer() {
        val state = ComposerTextState("newer")
        assertFalse(state.acknowledge("older"))
        assertEquals("newer", state.text())
        state.answer("private answer", entering = true)
        assertTrue(state.acknowledge("newer"))
        assertEquals("private answer", state.text())
        assertEquals("", state.normalText())
        state.resume()
        assertEquals("", state.text())
        assertEquals(TextRange.Zero, state.field.selection)
    }

    @Test
    fun semanticCommandsSeeTheLastEditBeforeAnyAsynchronousCompositionObserver() {
        val state = ComposerTextState("normal")
        val edits = mutableListOf<String>()
        state.answer("answer", entering = true)
        state.field.edit { append(" immediately submitted") }
        state.publish(edits::add)
        assertEquals(listOf("answer immediately submitted"), edits)
        state.publish(edits::add)
        assertFalse(state.observe(state.text()))
        assertEquals(1, edits.size)
        state.answer("other choice", entering = false)
        state.publish(edits::add)
        assertEquals(1, edits.size)
    }
}
