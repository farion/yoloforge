package dev.yoloforge.mobile

import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class OpenCodeTranscriptTest {
    @Test
    fun executionCompletionStopsActivityWithoutNativeHistoryMarkers() {
        assertFalse(TranscriptNativeProjection.executionFinished(null))
        for (state in arrayOf<String>("pending", "accepted", "succeeded", "failed")) {
            for (phase in
                arrayOf<String>(
                    "starting",
                    "running",
                    "waiting_input",
                    "finalizing",
                    "succeeded",
                    "failed",
                    "interrupted",
                )) {
                val command =
                    JSONObject()
                        .put("state", state)
                        .put("agent_progress", JSONObject().put("phase", phase))
                val ended =
                    mutableListOf<String>("succeeded", "failed").contains(state) ||
                        mutableListOf<String>("succeeded", "failed", "interrupted").contains(phase)
                assertEquals(
                    state + "/" + phase,
                    ended,
                    TranscriptNativeProjection.executionFinished(command),
                )
                val turn = OpenCodeTranscript.ActivityTurn()
                if (TranscriptNativeProjection.executionFinished(command)) turn.complete()
                val nativeTool =
                    JSONObject("{\"type\":\"tool\",\"state\":{\"status\":\"running\"}}")
                val activity =
                    OpenCodeTranscript.Activity("tool", nativeTool, "", null, "partial", null, turn)
                assertEquals(!ended, activity.running())
                assertEquals("running", nativeTool.getJSONObject("state").getString("status"))
            }
        }
    }

    @Test
    fun sharedTurnOutcomesMatchDesktopWithoutLosingUnknownContent() {
        val cases = JSONArray(SharedFixtures.read("opencode-turn-outcomes.json"))
        for (i in 0..<cases.length()) {
            val test = cases.getJSONObject(i)
            assertEquals(
                test.getString("name"),
                if (test.isNull("outcome")) null else test.getString("outcome"),
                TranscriptFooterProjection.turnOutcome(test.getJSONObject("value")),
            )
        }
    }

    @Test
    fun activityAnimationBelongsToOneTurn() {
        val turn = OpenCodeTranscript.ActivityTurn()
        val tool =
            JSONObject().put("type", "tool").put("state", JSONObject().put("status", "running"))
        val first = OpenCodeTranscript.Activity("tool", tool, "", null, "first", null, turn)
        val second = OpenCodeTranscript.Activity("tool", tool, "", null, "second", null, turn)
        val updates = intArrayOf(0)
        turn.onComplete({
            assertFalse(first.running())
            assertFalse(second.running())
            updates[0]++
        })
        assertTrue(first.running())
        assertTrue(second.running())
        turn.complete()
        turn.complete()
        assertEquals(1, updates[0].toLong())
        val next = OpenCodeTranscript.ActivityTurn()
        val live = OpenCodeTranscript.Activity("tool", tool, "", null, "next", null, next)
        assertTrue(live.running())
        assertFalse(first.running())
        assertEquals("running", tool.getJSONObject("state").getString("status"))
        next.complete()
        assertFalse(live.running())
    }

    @Test
    fun activityTurnCompletionMatchesDesktopMarkersAndFinalSteps() {
        assertTrue(
            TranscriptNativeProjection.activityTurnComplete(
                JSONObject(
                    "{\"type\":\"assistant\",\"text\":\"Done\",\"time\":{\"created\":1,\"completed\":2}}"
                )
            )
        )
        for (outcome in arrayOf<String>("succeeded", "failed", "interrupted")) {
            val marker = JSONObject().put("type", "idle").put("outcome", outcome)
            assertTrue(TranscriptNativeProjection.activityTurnComplete(marker))
            assertTrue(
                TranscriptNativeProjection.activityTurnComplete(
                    JSONObject().put("type", "assistant").put("_factory_turn_marker", marker)
                )
            )
        }
        for (finish in arrayOf<String>("stop", "length", "content-filter", "error")) {
            val message = JSONObject().put("type", "assistant").put("finish", finish)
            assertFalse(TranscriptNativeProjection.activityTurnComplete(message))
            assertTrue(
                TranscriptNativeProjection.activityTurnComplete(
                    message.put("time", JSONObject().put("completed", 2))
                )
            )
        }
        for (message in
            arrayOf<String>(
                "{\"type\":\"assistant\",\"finish\":\"tool-calls\",\"time\":{\"completed\":2}}",
                "{\"type\":\"assistant\",\"time\":{\"completed\":2}}",
                "{\"type\":\"assistant\",\"retry\":{\"attempt\":1}}",
                "{\"type\":\"idle\",\"outcome\":\"future\"}",
                "{\"type\":\"user\",\"finish\":\"stop\",\"time\":{\"completed\":2}}",
            )) assertFalse(
            message,
            TranscriptNativeProjection.activityTurnComplete(JSONObject(message)),
        )
    }

    @Test
    fun shellHeadingUsesOnlyTheReportedCommandAndStatus() {
        for (alias in arrayOf<String>("shell", "bash")) {
            val state = JSONObject().put("status", "streaming").put("input", "{\"command\":\"cargo")
            val part =
                JSONObject()
                    .put("type", "tool")
                    .put("id", "call")
                    .put("name", alias)
                    .put("state", state)
            var heading =
                TranscriptToolHeading.project(part, state.get("input"), TOOL_LABELS::getValue)
            assertEquals("$ Shell · Befehl wird geschrieben …", heading.text)
            assertTrue(heading.showRawInput)

            val input = JSONObject().put("description", "Check build").put("command", "cargo check")
            state.put("status", "running").put("input", input)
            heading = TranscriptToolHeading.project(part, input, TOOL_LABELS::getValue)
            assertEquals("$ Shell · cargo check · läuft", heading.text)
            assertEquals("command", heading.argumentKey)

            input.remove("command")
            heading = TranscriptToolHeading.project(part, input, TOOL_LABELS::getValue)
            assertEquals("$ Shell · läuft – kein Befehl übermittelt", heading.text)
            assertEquals("", heading.argumentKey)
            assertNotEquals("$ · läuft", heading.text)
        }
    }

    @Test
    fun namelessToolHeadingPreservesReportedStatus() {
        val state = JSONObject().put("status", "running")
        val part = JSONObject().put("type", "tool").put("name", " ").put("state", state)
        val input = JSONObject().put("command", "cargo check")
        assertEquals(
            "$ Tool-Aufruf ohne Namen · läuft",
            TranscriptToolHeading.project(part, input, TOOL_LABELS::getValue).text,
        )
        state.put("status", "completed")
        assertEquals(
            "$ Tool-Aufruf ohne Namen · abgeschlossen",
            TranscriptToolHeading.project(part, input, TOOL_LABELS::getValue).text,
        )
        state.put("status", "paused")
        assertEquals(
            "$ Tool-Aufruf ohne Namen · paused",
            TranscriptToolHeading.project(part, input, TOOL_LABELS::getValue).text,
        )
    }

    @Test
    fun metadataOnlyAssistantStepUsesTheModelLabel() {
        val message = OpenCodeTranscriptTest.nativeStep()
        assertEquals("gpt-6.2-sol", TranscriptNativeProjection.emptyAssistantModel(message))
        assertEquals(
            "gpt-6.2-sol",
            TranscriptNativeProjection.emptyAssistantModel(message.put("content", JSONArray())),
        )
    }

    @Test
    fun outputAndUnknownFieldsDoNotUseTheEmptyLabel() {
        for (type in arrayOf<String>("text", "tool", "reasoning")) {
            val message = OpenCodeTranscriptTest.nativeStep()
            message
                .getJSONArray("content")
                .getJSONObject(0)
                .put("type", type)
                .put("text", "actual output")
            assertNull(TranscriptNativeProjection.emptyAssistantModel(message))
        }
        var message = OpenCodeTranscriptTest.nativeStep()
        message.getJSONArray("content").getJSONObject(0).put("extension", "future payload")
        assertNull(TranscriptNativeProjection.emptyAssistantModel(message))
        message = OpenCodeTranscriptTest.nativeStep()
        message.getJSONObject("model").put("extension", "other data")
        assertNull(TranscriptNativeProjection.emptyAssistantModel(message))
        assertNull(
            TranscriptNativeProjection.emptyAssistantModel(
                OpenCodeTranscriptTest.nativeStep().put("error", JSONObject())
            )
        )
    }

    companion object {
        private val TOOL_LABELS =
            mapOf(
                R.string.open_code_tool_unnamed to "Tool-Aufruf ohne Namen",
                R.string.open_code_tool_writing_command to "Befehl wird geschrieben …",
                R.string.open_code_tool_writing_input to "Eingabe wird geschrieben …",
                R.string.open_code_tool_missing_command to "läuft – kein Befehl übermittelt",
                R.string.open_code_tool_running to "läuft",
                R.string.open_code_tool_completed to "abgeschlossen",
            )

        private fun nativeStep(): JSONObject {
            return JSONObject(
                """
                {"type":"assistant","id":"msg_empty","agent":"build",
                 "model":{"id":"gpt-6.2-sol","providerID":"factory-provider","variant":"default"},
                 "content":[{"type":"text","text":""}],"snapshot":{"start":"native-snapshot"},
                 "time":{"created":1796825075004,"firstToken":1796825077531}}
                
                """
                    .trimIndent()
            )
        }
    }
}
