package dev.yoloforge.mobile

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNull
import kotlin.test.assertSame

class ConversationStateTest {
    private class SavedState(var viewport: String? = null, var replyTab: String? = null) {
        fun open() = ConversationState(viewport, replyTab, { viewport = it }, { replyTab = it })
    }

    @Test
    fun eachRouteKeepsItsViewportButOnlyTheActiveRouteCanChangeProcessState() {
        val saved = SavedState()
        val state = saved.open()
        state.activate("first")
        val first = ChatViewportState("message/first/0", -5, false)
        state.remember("first", first)
        state.activate("second")
        val second =
            ChatViewportState("message/second/0", -10, false, 400, setOf("activity/tool-id"))
        state.remember("second", second)
        val updatedFirst = first.copy(offset = -20)
        state.remember("first", updatedFirst)
        assertEquals(ConversationUiState("second", second), state.state.value)
        assertEquals(updatedFirst, state.activate("first"))
        val restarted = saved.open()
        assertEquals(ChatViewportState(), restarted.activate("first"))
        assertEquals(second, restarted.activate("second"))
    }

    @Test
    fun rememberingCopiesExpandedIdsAndActivatingTheSameRouteKeepsItsPublishedState() {
        val state = SavedState().open()
        state.activate("chat")
        val expanded = linkedSetOf("one")
        state.remember("chat", ChatViewportState(expanded = expanded))
        val before = state.state.value
        expanded.add("not-published")
        assertEquals(setOf("one"), state.activate("chat").expanded)
        assertSame(before, state.state.value)
    }

    @Test
    fun replyTabRestorationMatchesRouteAndRevisionAndClampsToTheReviewTab() {
        val saved = SavedState()
        val state = saved.open()
        state.activate("chat")
        val reply = projection(index = 5)
        state.presentReply(reply)
        assertEquals(reply, state.state.value.reply)
        state.activate("other")
        assertNull(state.state.value.reply)
        assertNull(state.restoredReplyIndex("question:1", 2))
        state.activate("chat")
        assertEquals(2, state.restoredReplyIndex("question:1", 2))

        val restarted = saved.open()
        restarted.activate("chat")
        assertNull(restarted.state.value.reply)
        assertEquals(2, restarted.restoredReplyIndex("question:1", 2))
        assertNull(restarted.restoredReplyIndex("question:2", 2))
    }

    @Test
    fun aHiddenReplyRetainsItsTabButClearingRemovesMemoryAndProcessState() {
        val saved = SavedState()
        val state = saved.open()
        state.activate("chat")
        state.remember("chat", ChatViewportState(scrollY = 500))
        state.presentReply(projection(index = 1))
        state.presentReply(null)
        assertNull(state.state.value.reply)
        assertEquals(1, state.restoredReplyIndex("question:1", 2))

        state.clear()
        assertEquals(ConversationUiState(), state.state.value)
        assertNull(saved.viewport)
        assertNull(saved.replyTab)
        assertEquals(ChatViewportState(), state.activate("chat"))
        assertNull(state.restoredReplyIndex("question:1", 2))
    }

    @Test
    fun legacyViewportAndReplyTabAreReadableAndMalformedReplyTabIsIgnored() {
        val saved =
            SavedState(
                viewport =
                    """{"route":"chat","following":false,"scrollY":400,"expanded":["tool"]}""",
                replyTab = """{"route":"chat","version":"question:1","index":-1}""",
            )
        val state = saved.open()
        assertEquals(
            ChatViewportState(following = false, scrollY = 400, expanded = setOf("tool")),
            state.activate("chat"),
        )
        assertEquals(0, state.restoredReplyIndex("question:1", 2))
        saved.replyTab = """{"route":"chat","version":"question:1"}"""
        val restarted = saved.open()
        restarted.activate("chat")
        assertNull(restarted.restoredReplyIndex("question:1", 2))
    }

    private fun projection(index: Int) =
        QuestionReplyUiState(
            version = "question:1",
            index = index,
            tabs = emptyList(),
            review = null,
            heading = "",
            options = emptyList(),
            multiple = false,
            locked = false,
            promptToggle = false,
            writingPrompt = false,
        )
}
