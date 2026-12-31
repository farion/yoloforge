package dev.yoloforge.mobile

import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class TranscriptBackgroundShellsTest {
    private fun launch(id: String, command: String = "cargo check") =
        JSONObject()
            .put("type", "tool")
            .put("name", "shell")
            .put("callId", id)
            .put(
                "state",
                JSONObject()
                    .put("status", "completed")
                    .put("input", JSONObject().put("command", command).put("background", true))
                    .put(
                        "output",
                        "Command moved to the background (shell ID: $id).\nPID: 123\nOutput is streaming to: task.out",
                    ),
            )

    private fun result(
        id: String? = null,
        state: String = "completed",
        command: String = "cargo check",
    ): OpenCodeTranscript.Activity {
        val message =
            JSONObject()
                .put("type", "synthetic")
                .put(
                    "text",
                    "<background-result kind=\"shell\" ${id?.let { "id=\"$it\" " }.orEmpty()}state=\"$state\" command=\"$command\">\nFinal background output\n</background-result>",
                )
        return requireNotNull(OpenCodeTranscript.ToolKey("result", -1, "").resolve(message))
    }

    @Test
    fun processStaysAnimatedAfterAssistantTurnAndResultSettlesItWithoutChangingNativeData() {
        val tracker = TranscriptBackgroundShells()
        val part = launch("sh_one")
        val original = part.toString()
        val task = requireNotNull(tracker.launch(part))
        val turn = OpenCodeTranscript.ActivityTurn()
        val activity =
            OpenCodeTranscript.Activity("command", part, "", null, "one", null, turn, task)
        var completions = 0
        activity.turn()?.onComplete { completions++ }
        turn.complete()
        assertEquals(0, completions)
        assertTrue(activity.running())
        assertTrue(tracker.complete(result("sh_one")))
        assertEquals(1, completions)
        assertFalse(activity.running())
        assertEquals("completed", CompactToolCall.from(activity, "unnamed").status)
        assertEquals("Final background output", task.result?.output)
        assertEquals(original, part.toString())
        val detail = ToolCardProjection.from(activity, false) { "Background task" }
        assertTrue(
            detail.lines.any {
                it.text.contains("sh_one") ||
                    it.code?.any { line -> line.text.contains("sh_one") } == true
            }
        )
        assertTrue(
            detail.lines.any {
                it.code?.any { line -> line.text.contains("Final background output") } == true
            }
        )
    }

    @Test
    fun identicalCommandsUseTaskIdEvenWhenResultsArriveOutOfOrder() {
        val tracker = TranscriptBackgroundShells()
        val first = requireNotNull(tracker.launch(launch("sh_one")))
        val second = requireNotNull(tracker.launch(launch("sh_two")))
        assertFalse(tracker.complete(result("other")))
        assertTrue(tracker.complete(result("sh_two", "failed")))
        assertTrue(first.running())
        assertFalse(second.running())
        assertEquals("failed", second.result?.status())
        assertTrue(tracker.complete(result()))
        assertFalse(first.running())
        assertFalse(tracker.complete(result()))
    }

    @Test
    fun onlyNativeProcessResultsStopShellsAndNonShellTextCannotCreateTasks() {
        val tracker = TranscriptBackgroundShells()
        val active = requireNotNull(tracker.launch(launch("active")))
        assertTrue(active.running())
        assertTrue(tracker.complete(result("active")))
        assertFalse(active.running())
        assertNull(tracker.launch(launch("not-shell").put("name", "read")))
        assertNull(
            tracker.launch(
                launch("ordinary")
                    .put(
                        "state",
                        JSONObject()
                            .put("status", "completed")
                            .put("input", JSONObject().put("background", true))
                            .put("output", "ordinary output"),
                    )
            )
        )
    }

    @Test
    fun contentEncodedLaunchAndResultKeepCompleteOutputAndSuccessState() {
        val part = launch("content")
        part
            .getJSONObject("state")
            .put(
                "content",
                JSONArray()
                    .put(
                        JSONObject()
                            .put("type", "text")
                            .put("text", part.getJSONObject("state").getString("output"))
                    ),
            )
        val tracker = TranscriptBackgroundShells()
        val task = requireNotNull(tracker.launch(part))
        val value = result("content").value
        value.put(
            "content",
            JSONArray().put(JSONObject().put("type", "text").put("text", value.getString("text"))),
        )
        value.remove("text")
        val activity = requireNotNull(OpenCodeTranscript.ToolKey("result", -1, "").resolve(value))
        assertTrue(tracker.complete(activity))
        assertEquals("completed", CompactToolCall.from(activity, "unnamed").status)
        assertEquals("Final background output", task.result?.output)
    }

    @Test
    fun dialogRefreshResolvesTheSameTaskIncludingItsResultAndIgnoresOtherExecutions() {
        val part = launch("dialog")
        val message =
            JSONObject()
                .put("id", "launch")
                .put("type", "assistant")
                .put("parts", JSONArray().put(part))
        val rows =
            listOf(
                ConversationHistory.Message("run", message, 1, 1),
                ConversationHistory.Message("other", result("dialog", "failed").value, 2, 2),
                ConversationHistory.Message("run", result("dialog").value, 3, 3),
            )
        val selected =
            requireNotNull(
                TranscriptBackgroundShells.resolve(
                    rows,
                    "run",
                    OpenCodeTranscript.ToolKey("launch", 0, "dialog"),
                )
            )
        assertSame(part, selected.value)
        assertFalse(selected.running())
        assertEquals("completed", selected.status())
        assertEquals("Final background output", selected.background?.result?.output)
    }
}
