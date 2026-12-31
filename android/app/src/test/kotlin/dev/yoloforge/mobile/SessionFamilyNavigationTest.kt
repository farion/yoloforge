package dev.yoloforge.mobile

import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class SessionFamilyNavigationTest {
    @Test
    fun nativeStatusesUseSharedReadyWorkingAndInputColors() {
        assertEquals(FactoryStyle.GREEN, nativeChildStatus("idle").second)
        assertEquals("Fertig", nativeChildStatus("idle").first)
        assertEquals(FactoryStyle.BLUE, nativeChildStatus("working").second)
        assertEquals(FactoryStyle.PURPLE, nativeChildStatus("needs_input").second)
    }

    @Test
    fun sessionSwitchesReuseTheEstablishedViewportStoreWithoutEvictingEarlierChildren() {
        val model = ConversationViewModel(androidx.lifecycle.SavedStateHandle())
        model.activate("main")
        model.remember("main", ChatViewportState("main-answer", 12, false, 700))
        for (index in 1..12) {
            model.activate("main/subsession/$index")
            model.remember(
                "main/subsession/$index",
                ChatViewportState("answer-$index", index, false, index * 100),
            )
        }
        assertEquals(700, model.activate("main").scrollY)
        assertEquals("main-answer", model.state.value.viewport.anchor)
        assertEquals(100, model.activate("main/subsession/1").scrollY)
        val text = ComposerTextState("Unsent main prompt")
        text.answer("Native child reply", true)
        text.resume()
        assertEquals("Unsent main prompt", text.normalText())
    }

    @Test
    fun yolo739CountsNativeIdentitiesAcrossCompletionQuestionsAndRepeatedCalls() {
        val trace = JSONObject(SharedFixtures.read("session-navigation-yolo-739.json"))
        var state = SessionFamilyNavigation()
        val children = linkedMapOf<String, JSONObject>()
        for (step in IntentFlow.records(trace.getJSONArray("steps"))) {
            children[step.getString("id")] =
                JSONObject()
                    .put("session_id", step.getString("id"))
                    .put("parent_session_id", trace.getString("main"))
                    .put("title", step.getString("title"))
                    .put("status", step.getString("status"))
                    .put("complete", step.getBoolean("complete"))
            state =
                state.merge(
                    "root",
                    JSONObject()
                        .put("main_session_id", trace.getString("main"))
                        .put("count", children.size)
                        .put(
                            "working",
                            children.values.count { it.optString("status") == "working" },
                        )
                        .put("entries", JSONArray(children.values)),
                )
            assertEquals(step.getInt("total"), state.count)
            assertEquals(step.getInt("working"), state.working)
            assertEquals(children.size, state.children.size)
            if (step.getString("status") == "needs_input") {
                assertTrue(state.children.first { it.id == step.getString("id") }.needsInput)
                assertFalse(state.children.first { it.id == step.getString("id") }.working)
                assertEquals(FactoryStyle.PURPLE, nativeChildStatus("needs_input").second)
            }
        }
        assertEquals(2, state.count)
        assertEquals(0, state.working)
    }

    @Test
    fun partialRosterRefreshKeepsSelectedTitleAndQuestionsStayInTheirNativeSession() {
        val page =
            JSONObject(
                """{"main_session_id":"main","count":2,"working":0,"entries":[
            {"session_id":"one","title":"Original task","status":"succeeded","complete":true},
            {"session_id":"two","title":"Other task","status":"succeeded","complete":true}]}"""
            )
        var state = SessionFamilyNavigation().merge("root", page).copy(selected = "two")
        state =
            state.merge(
                "root",
                JSONObject(
                    """{"main_session_id":"main","count":2,"working":1,"entries":[
            {"session_id":"one","title":"Original task","status":"working","complete":true}]}"""
                ),
            )
        assertEquals("Other task", state.selectedChild?.title)
        assertTrue(state.acceptsQuestion(JSONObject().put("session_id", "two")))
        assertFalse(state.acceptsQuestion(JSONObject().put("session_id", "main")))
        assertEquals(2, state.children.size)
    }

    @Test
    fun refreshingAndPrependingChildHistoryNeverDropsTheOriginalOrderOrFinalAnswer() {
        fun page(id: String, sequence: Int, text: String, before: Int) =
            JSONObject()
                .put(
                    "entries",
                    JSONArray()
                        .put(
                            JSONObject()
                                .put("sequence", sequence)
                                .put(
                                    "message",
                                    JSONObject()
                                        .put("id", id)
                                        .put("type", "assistant")
                                        .put("text", text),
                                )
                        ),
                )
                .put("next_before", before)
        val newest = page("answer", 20, "Final answer", 10)
        val older = mergeChildPage(newest, page("order", 1, "Original task", 0), true)
        val refreshed =
            mergeChildPage(older, page("answer", 21, "Final answer continued", 10), false)
        val rows = IntentFlow.records(refreshed.getJSONArray("entries"))
        assertEquals(
            listOf("Original task", "Final answer continued"),
            rows.map { it.getJSONObject("message").getString("text") },
        )
        assertEquals(0, refreshed.getInt("next_before"))
    }
}
