package dev.yoloforge.mobile

import androidx.lifecycle.SavedStateHandle
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.test.runTest
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class ConversationViewModelTest {
    private fun reply(): OpenCodeQuestion.Reply {
        val fields =
            listOf(
                JSONObject()
                    .put("key", "q0")
                    .put("title", "Auswahl")
                    .put("description", "Welche Variante?")
                    .put("type", "string")
                    .put("custom", true)
                    .put(
                        "options",
                        JSONArray().put(JSONObject().put("value", "now").put("label", "Zeitnah")),
                    )
            )
        return OpenCodeQuestion.Reply(
            OpenCodeQuestion(
                JSONObject().put("id", "question").put("revision", 1),
                JSONObject(),
                fields,
            ),
            null,
        )
    }

    @Test
    fun processRestorationKeepsAnchorAndExpandedIdsButDoesNotPersistAnswerText() {
        val saved = SavedStateHandle()
        val model = ConversationViewModel(saved)
        val route = "https://factory.example/direct/chat"
        model.activate(route)
        val viewport =
            ChatViewportState("message/answer/2", -15, false, 1_234, setOf("activity/tool-id"))
        model.remember(route, viewport)
        val reply = reply()
        reply.active()!!.own = true
        reply.active()!!.text = "private answer"
        model.presentReply(reply, false, false, false)
        val encoded = requireNotNull(saved.get<String>("chatViewport"))
        assertFalse(encoded.contains("private answer"))
        assertFalse(encoded.contains("credentials"))
        val restarted = ConversationViewModel(SavedStateHandle(mapOf("chatViewport" to encoded)))
        assertEquals(viewport, restarted.activate(route))
        assertNull(restarted.state.value.reply)
        assertEquals(ChatViewportState(), restarted.activate("https://other.example/direct/chat"))
    }

    @Test
    fun retainedViewModelRestoresEachRouteAndIgnoresLateUpdatesToAnotherRoute() {
        val saved = SavedStateHandle()
        val model = ConversationViewModel(saved)
        model.activate("first")
        val first = ChatViewportState("message/first/0", -5, false)
        model.remember("first", first)
        model.activate("second")
        val second = ChatViewportState("message/second/0", -10, false)
        model.remember("second", second)
        model.remember("first", first.copy(offset = -20))
        assertEquals("second", model.state.value.route)
        assertEquals(second, model.state.value.viewport)
        assertEquals(second, ChatViewportCodec.restore(saved.get("chatViewport"), "second"))
        assertEquals(first.copy(offset = -20), model.activate("first"))
    }

    @Test
    fun originalMutableObjectsCannotChangeAlreadyPublishedState() {
        val model = ConversationViewModel(SavedStateHandle())
        model.activate("chat")
        val expanded = linkedSetOf("one")
        model.remember("chat", ChatViewportState(expanded = expanded))
        expanded.add("not-published")
        assertEquals(setOf("one"), model.state.value.viewport.expanded)
        val reply = reply()
        model.presentReply(reply, false, true, false)
        val before = requireNotNull(model.state.value.reply)
        reply.active()!!.select("now")
        reply.question.row.put("revision", 2)
        assertFalse(before.options[0].selected)
        assertEquals("question:1", before.version)
        model.presentReply(reply, false, true, false)
        assertTrue(model.state.value.reply!!.options[0].selected)
        assertEquals("question:2", model.state.value.reply!!.version)
    }

    @Test
    fun collectionAndRecompositionInputsDoNotTriggerReadsOrMutations() = runTest {
        val model = ConversationViewModel(SavedStateHandle())
        model.activate("chat")
        val before = model.state.value
        repeat(5) { assertSame(before, model.state.first()) }
        assertSame(before, model.state.value)
    }

    @Test
    fun changingLoginClearsEphemeralReplyAndProcessRestorationState() {
        val saved = SavedStateHandle()
        val model = ConversationViewModel(saved)
        model.activate("chat")
        model.remember("chat", ChatViewportState(scrollY = 500))
        model.presentReply(reply(), false, false, false)
        model.clear()
        assertEquals(ConversationUiState(), model.state.value)
        assertNull(saved.get<String>("chatViewport"))
        assertNull(saved.get<String>("chatReplyTab"))
        assertEquals(ChatViewportState(), model.activate("chat"))
    }

    @Test
    fun replyTabRestoresOnlyForTheSameRouteAndQuestionRevisionWithoutSavingItsText() {
        val saved = SavedStateHandle()
        val model = ConversationViewModel(saved)
        model.activate("chat")
        val first = reply()
        val fields = first.question.fields + JSONObject().put("key", "q1").put("type", "string")
        val multi =
            OpenCodeQuestion.Reply(
                OpenCodeQuestion(first.question.row, first.question.payload, fields),
                null,
            )
        multi.index = 1
        multi.choices[1].text = "private answer"
        model.presentReply(multi, false, false, false)
        val encoded = requireNotNull(saved.get<String>("chatReplyTab"))
        assertFalse(encoded.contains("private answer"))
        val restarted = ConversationViewModel(SavedStateHandle(mapOf("chatReplyTab" to encoded)))
        restarted.activate("chat")
        assertEquals(1, restarted.restoredReplyIndex("question:1", 2))
        assertNull(restarted.restoredReplyIndex("question:2", 2))
        restarted.activate("other")
        assertNull(restarted.restoredReplyIndex("question:1", 2))
    }
}
