package dev.yoloforge.mobile

import dev.yoloforge.mobile.QuestionReplyUiState.Readiness.*
import kotlin.test.*

class QuestionReplyTest {
    private val option = QuestionChoice.Option("a", "Alpha", "Alpha\nDetails")
    private val single =
        QuestionChoice("Plan", "Plan\nWelche Variante?", listOf(option), false, true, true)
    private val multi = QuestionChoice("Extras", "Extras", listOf(option), true, true, false, 2, 2)
    private val reply =
        object : QuestionReply<QuestionChoice>(listOf(single, multi)) {
            override fun version() = "question:7"
        }

    private fun state(locked: Boolean = false) =
        QuestionReplyProjection.from(reply, locked, promptToggle = true, writingPrompt = false)

    @Test
    fun singleChoiceRestoresOwnTextWithoutMutatingPublishedOptions() {
        val before = state()
        assertEquals("question:7", before.version)
        assertEquals("Plan\nWelche Variante?", before.heading)
        assertEquals(listOf("Alpha\nDetails", "Eigene Antwort"), before.options.map { it.label })
        assertEquals(listOf(OPEN, OPTIONAL), before.tabs.map { it.state })
        reply.selectOption("", custom = true, locked = false) {}
        reply.selectOption("a", custom = false, locked = false) { single.text = "Entwurf" }
        assertFalse(single.editable())
        assertEquals("Alpha", single.editorText())
        assertTrue(reply.ready())
        assertEquals(listOf(true, false), state().options.map { it.selected })
        repeat(2) { reply.selectOption("", custom = true, locked = false) {} }
        assertEquals("Entwurf", single.editorText())
        assertEquals(listOf(false, true), state().options.map { it.selected })
        assertTrue(before.options.none { it.selected })
    }

    @Test
    fun multipleSelectionCountsDistinctAnswersAndPreservesPreviewOrder() {
        single.select("a")
        assertTrue(reply.selectTab(1) { assertSame(single, reply.active()) })
        assertTrue(state().multiple)
        reply.selectOption("a", false, false) {}
        assertFalse(reply.ready())
        assertEquals(OPEN, state().tabs.last().state)
        reply.selectOption("", true, false) {}
        multi.text = "a"
        assertFalse(reply.ready())
        multi.text = "Eigen\nDetails"
        assertTrue(state().options.all { it.selected })
        assertEquals(READY, state().tabs.last().state)
        reply.selectOption("", true, false) {}
        assertFalse(reply.ready())
        reply.selectOption("", true, false) {}
        reply.selectOption("a", false, false) {}
        assertEquals(listOf(false, true), state().options.map { it.selected })
        reply.selectOption("a", false, false) {}
        assertTrue(reply.selectTab(2) {})
        assertTrue(reply.ready())
        assertEquals(listOf("Plan: Alpha", "Extras: Alpha, Eigen\nDetails"), state().review)
    }

    @Test
    fun lockedRepliesAllowNavigationWithoutAcceptingEdits() {
        reply.restoreTab(null, 1, open = false)
        assertEquals(listOf("Plan: Antwort fehlt", "Extras: Keine Antwort"), state(true).review)
        assertFalse(reply.selectOption("a", false, false) { fail() })
        assertTrue(reply.selectTab(0) {})
        for (index in listOf(-1, 0, 3)) assertFalse(reply.selectTab(index) { fail() })
        val locked = state(true)
        assertTrue(locked.locked)
        assertTrue(locked.promptToggle)
        for (option in locked.options) {
            assertFalse(reply.selectOption(option.value, option.custom, locked.locked) { fail() })
        }
        assertEquals(locked, state(true))
        reply.restoreTab(1, null, open = false)
        assertSame(multi, reply.active())
        reply.restoreTab(null, 5, open = true)
        assertTrue(reply.review())
    }

    @Test
    fun plainTextUsesCodePointsAndJavaWhitespaceWithoutShowingAnExtraOption() {
        val field = QuestionChoice("Text", "Text", emptyList(), false, true, false, 1, 1)
        val plain =
            object : QuestionReply<QuestionChoice>(listOf(field)) {
                override fun version() = "text:1"
            }
        val state = QuestionReplyProjection.from(plain, false, false, false)
        assertTrue(state.options.isEmpty() && state.tabs.isEmpty())
        assertTrue(field.editable())
        for (value in listOf("", "\u2003", "😀a")) {
            field.text = value
            assertFalse(plain.ready())
        }
        for (value in listOf("\u00a0", "😀")) {
            field.text = value
            assertTrue(plain.ready())
        }
    }
}
