package dev.yoloforge.mobile

import android.widget.LinearLayout
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.toPixelMap
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.viewinterop.AndroidView
import androidx.test.platform.app.InstrumentationRegistry
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test

class TranscriptHandoffComposeTest {
    @get:Rule val compose = createComposeRule()

    @Test
    fun handoffUsesPetrolOnTheRightAndRendersTheCompleteReceiptAndNote() {
        compose.setContent {
            YoloTheme {
                TranscriptHandoffScreen(
                    "Runner sichert den Review-Snapshot.",
                    "Vollständiger Hinweis\nZweite Zeile",
                )
            }
        }
        compose.onNodeWithText("Runner sichert den Review-Snapshot.").assertIsDisplayed()
        compose.onNodeWithText("Vollständiger Hinweis\nZweite Zeile").assertIsDisplayed()
        val pixels = compose.onNodeWithTag("factory-handoff").captureToImage().toPixelMap()
        assertEquals(Color(FactoryStyle.PETROL), pixels[pixels.width - 1, pixels.height / 2])
        assertEquals(Color(FactoryStyle.FACTORY_BACKGROUND), pixels[0, pixels.height / 2])
        assertNotEquals(Color(FactoryStyle.PURPLE), pixels[pixels.width - 1, pixels.height / 2])
    }

    @Test
    fun actualTranscriptKeepsReceiptAfterTheAnswerAndOmitsTheOldNoteAfterCompletedTransfer() {
        val question =
            JSONObject(
                """
                    {"state":"answered","orchestration_note":"Runner sichert den Review-Snapshot.",
                     "external":{"kind":"permission","payload":{"action":"factory_handoff","source":{"id":"call_native"}}},
                     "answer":{"decision":"once"}}
                """
                    .trimIndent()
            )
        val command = JSONObject("""{"state":"succeeded","agent_spec":{"role":"implementer"}}""")
        val saved = mutableSetOf<String>()
        lateinit var rows: LinearLayout
        compose.setContent {
            AndroidView(
                factory = { context ->
                    LinearLayout(context).apply {
                        orientation = LinearLayout.VERTICAL
                        rows = this
                        OpenCodeTranscript(this, null, saved).apply {
                            append(JSONObject("""{"type":"assistant","text":"Original answer"}"""))
                            factoryControl("handoff", question, command, true)
                        }
                    }
                }
            )
        }
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        compose.onNodeWithText("Original answer").assertIsDisplayed()
        compose
            .onNodeWithText(context.getString(R.string.open_code_handoff_to, "Reviewer"))
            .assertIsDisplayed()
        compose.onNodeWithText("Runner sichert den Review-Snapshot.").assertDoesNotExist()
        compose.onNodeWithText("call_native", substring = true).assertDoesNotExist()
        compose.runOnIdle {
            assertTrue(saved.isEmpty())
            val handoff = rows.getChildAt(rows.childCount - 1) as TranscriptHandoffView
            assertEquals(1, handoff.textBlocks().size)
            assertEquals(
                FactoryStyle.PETROL,
                TranscriptPreviewCollector.lines(handoff).single().color,
            )
            assertEquals("message/factory-control/handoff/0", handoff.tag)
        }
    }
}
