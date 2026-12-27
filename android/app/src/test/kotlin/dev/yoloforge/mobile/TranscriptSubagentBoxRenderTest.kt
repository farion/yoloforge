package dev.yoloforge.mobile

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.width
import androidx.compose.material3.Text
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.toPixelMap
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import org.junit.Assert.*
import org.json.JSONObject
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class TranscriptSubagentBoxRenderTest {
    @get:Rule val compose = createComposeRule()

    @Test fun startAndResultUseTheSameGreenTurquoiseSurfaceAndMarker() {
        compose.setContent {
            YoloTheme {
                Column(Modifier.width(220.dp)) {
                    for (start in listOf(true, false)) {
                        TranscriptPanelScreen(
                            listOf(TranscriptPanelPart.Text("Subagent", FactoryStyle.SUBAGENT_ACCENT)),
                            null, subagent = true, subagentStart = start,
                        )
                    }
                }
            }
        }
        for (tag in listOf("subagent-start-box", "subagent-result-box")) {
            val pixels = compose.onNodeWithTag(tag).captureToImage().toPixelMap()
            assertEquals(Color(0xFF4FBC9F), pixels[0, 0])
            assertEquals(Color(0xFF112323), pixels[pixels.width - 1, 0])
        }
    }

    @Test fun spawnUsesTheMarkedBoxWithoutACompletedToolIcon() {
        val part = JSONObject("""{"type":"tool","name":"subagent","state":{"status":"completed",
            "input":{"description":"Check build","prompt":"Preserve this entire task","agent":"explore"},
            "output":"Started ses_one"}}""")
        val activity = OpenCodeTranscript.Activity("tool", part, "", null, "spawn", null)
        var title = ""
        var prompt = ""
        var opened = 0
        compose.setContent {
            YoloTheme {
                Column(Modifier.width(360.dp)) {
                    AndroidView(factory = {
                        title = it.getString(R.string.open_code_subagent_start)
                        prompt = it.getString(R.string.open_code_subagent_prompt)
                        TranscriptPanelView.subagentStart(it, activity) { opened++ }
                    })
                    Text("Parent reply outside")
                }
            }
        }
        compose.onNodeWithText("Preserve this entire task", substring = true, useUnmergedTree = true).assertDoesNotExist()
        compose.onNodeWithText(prompt).performClick()
        val box = compose.onNodeWithTag("subagent-start-box").fetchSemanticsNode().boundsInRoot
        for (text in listOf(title, "Check build", "Preserve this entire task", "Started ses_one")) {
            val node = compose.onNodeWithText(text, substring = true, useUnmergedTree = true)
            node.assertIsDisplayed()
            val bounds = node.fetchSemanticsNode().boundsInRoot
            assertTrue(box.left < bounds.left && bounds.right < box.right)
            assertTrue(box.top < bounds.top && bounds.bottom < box.bottom)
        }
        assertTrue(compose.onNodeWithText("Parent reply outside").fetchSemanticsNode().boundsInRoot.top >= box.bottom)
        compose.onNodeWithText(prompt).performClick()
        compose.onNodeWithText("Preserve this entire task", substring = true, useUnmergedTree = true).assertDoesNotExist()
        compose.onNodeWithText(title).performClick()
        assertEquals(1, opened)
    }

    @Test fun oneBoxContainsMetadataAndTheWholeReplyButNotTheParentAnswer() {
        val result = TranscriptSubagentResult.Result(listOf("kind" to "subagent", "sessionID" to "ses_one",
            "state" to "completed"), "**Seven tests passed**\n\nLast line")
        var title = ""
        var answer = ""
        compose.setContent {
            YoloTheme {
                Column(Modifier.width(220.dp)) {
                    AndroidView(factory = {
                        title = it.getString(R.string.open_code_subagent_result)
                        answer = it.getString(R.string.open_code_subagent_answer)
                        TranscriptPanelView.subagent(it, result, null)
                    })
                    Text("Parent reply outside")
                }
            }
        }
        compose.onNodeWithText("Seven tests passed", substring = true).assertDoesNotExist()
        compose.onNodeWithText(answer).performClick()
        val box = compose.onNodeWithTag("subagent-result-box").fetchSemanticsNode().boundsInRoot
        for (text in listOf(title, result.metadata, "Seven tests passed", "Last line")) {
            val node = compose.onNodeWithText(text, substring = true)
            node.assertIsDisplayed()
            val bounds = node.fetchSemanticsNode().boundsInRoot
            assertTrue(box.left < bounds.left && bounds.right < box.right)
            assertTrue(box.top < bounds.top && bounds.bottom < box.bottom)
        }
        assertTrue(compose.onNodeWithText("Parent reply outside").fetchSemanticsNode().boundsInRoot.top >= box.bottom)
        val header = compose.onNodeWithText(answer).fetchSemanticsNode().boundsInRoot
        val body = compose.onNodeWithText("Seven tests passed", substring = true).fetchSemanticsNode().boundsInRoot
        assertTrue("A blank text line precedes the reply", body.top - header.bottom >= header.height - 1f)
        compose.onNodeWithText(answer).performClick()
        compose.onNodeWithText("Seven tests passed", substring = true).assertDoesNotExist()
    }
}
