package dev.yoloforge.mobile

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.width
import androidx.compose.material3.Text
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.toPixelMap
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import org.json.JSONObject
import org.junit.Assert.*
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

    @Test
    fun startAndResultUseTheSameGreenTurquoiseSurfaceAndMarker() {
        lateinit var view: android.view.View
        compose.setContent {
            view = LocalView.current
            YoloTheme {
                Column(Modifier.width(220.dp)) {
                    for (start in listOf(true, false)) {
                        TranscriptPanelScreen(
                            AndroidTranscriptPlatform,
                            listOf(
                                TranscriptPanelPart.Text("Subagent", FactoryStyle.SUBAGENT_ACCENT)
                            ),
                            subagent = true,
                            richText = { TranscriptRichText(it) },
                            subagentStart = start,
                        )
                    }
                }
            }
        }
        lateinit var pixels: androidx.compose.ui.graphics.PixelMap
        compose.runOnIdle {
            // Draw the actual Compose view without WindowCapture's forced
            // platform redraw, which Robolectric does not deliver.
            val bitmap =
                android.graphics.Bitmap.createBitmap(
                    view.width,
                    view.height,
                    android.graphics.Bitmap.Config.ARGB_8888,
                )
            view.draw(android.graphics.Canvas(bitmap))
            pixels = bitmap.asImageBitmap().toPixelMap()
        }
        for (tag in listOf("subagent-start-box", "subagent-result-box")) {
            val bounds = compose.onNodeWithTag(tag).fetchSemanticsNode().boundsInRoot
            assertEquals(Color(0xFF4FBC9F), pixels[bounds.left.toInt(), bounds.top.toInt()])
            assertEquals(Color(0xFF112323), pixels[bounds.right.toInt() - 1, bounds.top.toInt()])
        }
    }

    @Test
    fun spawnUsesTheMarkedBoxWithoutACompletedToolIcon() {
        val part =
            JSONObject(
                """{"type":"tool","name":"subagent","state":{"status":"completed",
            "input":{"description":"Check build","prompt":"Preserve this entire task","agent":"explore"},
            "output":"sessionID: ses_one\nThe subagent is working in the background (sessionID: ses_one). You will receive a <background-result kind=\"subagent\"> message."}}"""
            )
        val activity = OpenCodeTranscript.Activity("tool", part, "", null, "spawn", null)
        var title = ""
        var prompt = ""
        var opened = 0
        compose.setContent {
            YoloTheme {
                Column(Modifier.width(360.dp)) {
                    AndroidView(
                        factory = {
                            title =
                                "Subagent \"Check build\" ses_one " +
                                    it.getString(R.string.open_code_subagent_start)
                            prompt = it.getString(R.string.open_code_subagent_prompt)
                            TranscriptPanelView.subagentStart(it, activity) { opened++ }
                        }
                    )
                    Text("Parent reply outside")
                }
            }
        }
        compose
            .onNodeWithText("Preserve this entire task", substring = true, useUnmergedTree = true)
            .assertDoesNotExist()
        compose.onNodeWithText(prompt).performClick()
        val box = compose.onNodeWithTag("subagent-start-box").fetchSemanticsNode().boundsInRoot
        for (text in listOf(title, "Preserve this entire task")) {
            val node = compose.onNodeWithText(text, substring = true, useUnmergedTree = true)
            node.assertIsDisplayed()
            val bounds = node.fetchSemanticsNode().boundsInRoot
            assertTrue(box.left < bounds.left && bounds.right < box.right)
            assertTrue(box.top < bounds.top && bounds.bottom < box.bottom)
        }
        for (text in listOf("sessionID:", "<background-result", "The subagent is working")) {
            compose
                .onNodeWithText(text, substring = true, useUnmergedTree = true)
                .assertDoesNotExist()
        }
        assertTrue(
            compose.onNodeWithText("Parent reply outside").fetchSemanticsNode().boundsInRoot.top >=
                box.bottom
        )
        compose.onNodeWithText(prompt).performClick()
        compose
            .onNodeWithText("Preserve this entire task", substring = true, useUnmergedTree = true)
            .assertDoesNotExist()
        compose.onNodeWithText(title).performClick()
        assertEquals(1, opened)
    }

    @Test
    fun oneBoxContainsMetadataAndTheWholeReplyButNotTheParentAnswer() {
        val result =
            TranscriptSubagentResult.Result(
                listOf("kind" to "subagent", "sessionID" to "ses_one", "state" to "completed"),
                "**Seven tests passed**\n\nLast line",
            )
        var title = ""
        var answer = ""
        compose.setContent {
            YoloTheme {
                Column(Modifier.width(220.dp)) {
                    AndroidView(
                        factory = {
                            title = result.heading(it.getString(R.string.open_code_subagent_result))
                            answer = it.getString(R.string.open_code_subagent_answer)
                            TranscriptPanelView.subagent(it, result, null)
                        }
                    )
                    Text("Parent reply outside")
                }
            }
        }
        compose.onNodeWithText("Seven tests passed", substring = true).assertDoesNotExist()
        compose.onNodeWithText(answer).performClick()
        val box = compose.onNodeWithTag("subagent-result-box").fetchSemanticsNode().boundsInRoot
        for (text in listOf(title, "Seven tests passed", "Last line")) {
            val node = compose.onNodeWithText(text, substring = true)
            node.assertIsDisplayed()
            val bounds = node.fetchSemanticsNode().boundsInRoot
            assertTrue(box.left < bounds.left && bounds.right < box.right)
            assertTrue(box.top < bounds.top && bounds.bottom < box.bottom)
        }
        assertTrue(
            compose.onNodeWithText("Parent reply outside").fetchSemanticsNode().boundsInRoot.top >=
                box.bottom
        )
        val header = compose.onNodeWithText(answer).fetchSemanticsNode().boundsInRoot
        val body =
            compose
                .onNodeWithText("Seven tests passed", substring = true)
                .fetchSemanticsNode()
                .boundsInRoot
        assertTrue(
            "A blank text line precedes the reply",
            body.top - header.bottom >= header.height - 1f,
        )
        compose.onNodeWithText(answer).performClick()
        compose.onNodeWithText("Seven tests passed", substring = true).assertDoesNotExist()
    }
}
