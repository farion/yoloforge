package dev.yoloforge.mobile

import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class SessionFamilyNavigationTest {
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
        for (step in IntentFlow.records(trace.getJSONArray("steps"))) {
            val child =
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
                        .put("entries", JSONArray().put(child)),
                )
            assertEquals(step.getInt("total"), state.count)
            assertEquals(step.getInt("working"), state.working)
            assertEquals(step.getInt("total"), state.children.size)
            if (step.getString("status") == "needs_input") {
                val waiting = state.children.first { it.id == step.getString("id") }
                assertEquals(NativeChildStatus.NeedsInput, waiting.status)
                assertFalse(waiting.working)
            }
        }
        assertEquals(2, state.count)
        assertEquals(0, state.working)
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
        val refreshed =
            ArchiveHttpFixture().use { http ->
                val path = "/v1/commands/run/subagents/child"
                http.reply(path, json = newest.toString())
                http.reply(
                    "$path?before=10",
                    json = page("order", 1, "Original task", 0).toString(),
                )
                val older = http.client.readSubsessionHistory("run", "child", null)
                assertEquals(2, older.getJSONArray("entries").length())
                http.reply(path, json = page("answer", 21, "Final answer continued", 20).toString())
                http.client.readSubsessionHistory("run", "child", older)
            }
        val rows = IntentFlow.records(refreshed.getJSONArray("entries"))
        assertEquals(
            listOf("Original task", "Final answer continued"),
            rows.map { it.getJSONObject("message").getString("text") },
        )
        assertEquals(0, refreshed.getInt("next_before"))
    }
}
