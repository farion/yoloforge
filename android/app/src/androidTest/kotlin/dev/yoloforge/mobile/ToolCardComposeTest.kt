package dev.yoloforge.mobile

import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.viewinterop.AndroidView
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test

class ToolCardComposeTest {
    @get:Rule val compose = createComposeRule()

    @Test
    fun nativeTurnCompletionRemovesTheActivityPrefixWithoutChangingCapturedToolStatus() {
        val turn = OpenCodeTranscript.ActivityTurn()
        val part =
            JSONObject(
                """{"type":"tool","name":"read","state":{"status":"running","input":{"path":"notes.md"},"output":"Read file notes.md, lines 1-1\n1: captured text"}}"""
            )
        val activity = OpenCodeTranscript.Activity("tool", part, "", null, "message/0", null, turn)
        compose.setContent {
            AndroidView(
                factory = { context ->
                    ToolCardView.create(context, activity, FactoryStyle.CELL, null)
                }
            )
        }
        compose.onNodeWithContentDescription("arbeitet").assertExists()
        compose.onNodeWithText("Read file notes.md, lines 1-1\n1: captured text").assertExists()
        compose.runOnIdle { turn.complete() }
        compose.onNodeWithContentDescription("arbeitet").assertDoesNotExist()
        assertEquals("running", part.getJSONObject("state").getString("status"))
    }

    @Test
    fun callRowOpensEveryCallAndCarriesTheOriginalSelectionAndActivity() {
        val key = OpenCodeTranscript.ToolKey("message", 0, "call")
        val part =
            JSONObject()
                .put("type", "tool")
                .put("name", "custom")
                .put(
                    "state",
                    JSONObject()
                        .put("status", "completed")
                        .put("output", "line\n".repeat(40) + "tail"),
                )
        val activity = OpenCodeTranscript.Activity("tool", part, "", null, "message/0", key)
        val calls = mutableListOf<String>()
        compose.setContent {
            AndroidView(
                factory = { context ->
                    ToolCardView.create(context, activity, FactoryStyle.CELL) { selected, captured
                        ->
                        assertSame(key, selected)
                        assertSame(activity, captured)
                        calls.add("opened")
                    }
                }
            )
        }
        compose.runOnIdle { assertTrue(calls.isEmpty()) }
        compose.onNodeWithText("tail", substring = true).assertDoesNotExist()
        compose.onNodeWithText("custom").performClick()
        compose.runOnIdle { assertEquals(listOf("opened"), calls) }
    }
}
