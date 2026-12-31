package dev.yoloforge.mobile

import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class TranscriptShellLifetimeTest {
    @Test
    fun foregroundShellsUseNativeToolStateAfterAssistantCompletion() {
        for (name in listOf("shell", "bash")) {
            for (status in listOf("running", "completed", "error")) {
                val part =
                    JSONObject()
                        .put("type", "tool")
                        .put("name", name)
                        .put(
                            "state",
                            JSONObject()
                                .put("status", status)
                                .put("input", JSONObject().put("command", "long command")),
                        )
                val original = part.toString()
                val turn = OpenCodeTranscript.ActivityTurn()
                turn.complete()
                val activity =
                    OpenCodeTranscript.Activity(
                        "command",
                        part,
                        "long command",
                        null,
                        "call",
                        null,
                        turn,
                    )
                assertEquals(status == "running", activity.running())
                assertEquals(original, part.toString())
            }
        }
    }

    @Test
    fun backgroundResultNotExecutionCompletionEndsTheProcess() {
        val tracker = TranscriptBackgroundShells()
        val part =
            JSONObject()
                .put("type", "tool")
                .put("name", "shell")
                .put(
                    "state",
                    JSONObject()
                        .put("status", "completed")
                        .put("input", JSONObject().put("command", "long command"))
                        .put("output", "Command moved to the background (shell ID: sh_long)."),
                )
        val task = requireNotNull(tracker.launch(part))
        val turn = OpenCodeTranscript.ActivityTurn()
        val activity =
            OpenCodeTranscript.Activity(
                "command",
                part,
                "long command",
                null,
                "call",
                null,
                turn,
                task,
            )
        turn.complete()
        assertTrue(activity.running())
        val result =
            JSONObject()
                .put("type", "synthetic")
                .put(
                    "text",
                    "<background-result kind=\"shell\" id=\"sh_long\" state=\"completed\" command=\"long command\">\nFinished\n</background-result>",
                )
        assertTrue(
            tracker.complete(
                requireNotNull(OpenCodeTranscript.ToolKey("result", -1, "").resolve(result))
            )
        )
        assertFalse(activity.running())
    }
}
