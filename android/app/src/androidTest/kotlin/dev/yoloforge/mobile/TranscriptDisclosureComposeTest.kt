package dev.yoloforge.mobile

import android.text.SpannableString
import android.text.Spanned
import android.text.style.ForegroundColorSpan
import android.widget.LinearLayout
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.width
import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsNotDisplayed
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test

class TranscriptDisclosureComposeTest {
    @get:Rule val compose = createComposeRule()

    @Test
    fun explicitDisclosureLazilyBuildsOncePreservesExpansionAndRecompositionDoesNotReload() {
        val saved = mutableSetOf("unrelated")
        val width = mutableStateOf(220)
        var fills = 0
        lateinit var group: TranscriptDisclosure
        compose.setContent {
            Box(Modifier.width(width.value.dp)) {
                AndroidView(
                    factory = { context ->
                        TranscriptDisclosure(
                                context,
                                "Factory Prompt",
                                true,
                                "prompt",
                                null,
                                saved,
                                null,
                                false,
                            ) { details ->
                                fills++
                                details.addView(
                                    TranscriptRichTextView.code(
                                        context,
                                        "Full factory instructions",
                                        FactoryStyle.MUTED,
                                        false,
                                        "",
                                    )
                                )
                            }
                            .also { group = it }
                    }
                )
            }
        }
        compose.runOnIdle {
            assertEquals(0, fills)
            assertEquals(setOf("unrelated"), saved)
        }
        compose.onNodeWithContentDescription("Factory Prompt · ausklappen").performClick()
        compose.onNodeWithText("Full factory instructions").assertIsDisplayed()
        compose.runOnIdle {
            assertEquals(1, fills)
            assertEquals(setOf("unrelated", "prompt"), saved)
            width.value = 600
        }
        compose.onNodeWithText("Full factory instructions").assertIsDisplayed()
        compose.onNodeWithContentDescription("Factory Prompt · einklappen").performClick()
        compose.onNodeWithText("Full factory instructions").assertIsNotDisplayed()
        compose.onNodeWithContentDescription("Factory Prompt · ausklappen").performClick()
        compose.runOnIdle {
            assertEquals(1, fills)
            assertTrue(group.state().open)
        }
    }

    @Test
    fun actualActivityHeaderStopsAtTurnCompletionWithoutMutatingToolStateOrLosingItsPreview() {
        val saved = mutableSetOf<String>()
        val message =
            JSONObject(
                """
                    {"type":"assistant","parts":[{"type":"tool","name":"read",
                     "state":{"status":"running","input":{"path":"notes.md"},"output":"Original tool output"}}]}
                """
                    .trimIndent()
            )
        lateinit var renderer: OpenCodeTranscript
        lateinit var rows: LinearLayout
        lateinit var group: TranscriptDisclosure
        compose.setContent {
            AndroidView(
                factory = { context ->
                    LinearLayout(context).apply {
                        orientation = LinearLayout.VERTICAL
                        rows = this
                        renderer = OpenCodeTranscript(this, null, saved)
                        renderer.append(message, "reply")
                        renderer.finish(false)
                        group = getChildAt(0) as TranscriptDisclosure
                    }
                }
            )
        }
        lateinit var caption: String
        compose.runOnIdle {
            caption = group.state().caption.text
            assertTrue(group.state().working)
            assertTrue(TranscriptPreviewCollector.lines(rows).first().active)
        }
        val layout = mutableListOf<TextLayoutResult>()
        compose.onNodeWithText(caption).performSemanticsAction(
            SemanticsActions.GetTextLayoutResult
        ) {
            it(layout)
        }
        assertEquals(FontFamily.Monospace, layout.single().layoutInput.style.fontFamily)
        compose.onNodeWithContentDescription("$caption · ausklappen").performClick()
        compose.onNodeWithText("Original tool output").assertIsDisplayed()
        compose.runOnIdle {
            assertTrue(saved.isNotEmpty())
            renderer.append(
                JSONObject(
                    """{"id":"end","type":"idle","outcome":"succeeded","time":{"created":2}}"""
                )
            )
            assertFalse(group.state().working)
            assertEquals(
                "running",
                message
                    .getJSONArray("parts")
                    .getJSONObject(0)
                    .getJSONObject("state")
                    .getString("status"),
            )
            assertFalse(TranscriptPreviewCollector.lines(group).first().active)
        }
        compose.onNodeWithContentDescription("$caption · einklappen").performClick()
        compose.runOnIdle { assertTrue(saved.isEmpty()) }
    }

    @Test
    fun taskCaptionRetainsNativeStatusColorSpans() {
        lateinit var group: TranscriptDisclosure
        val caption = SpannableString("Task · validation failed")
        caption.setSpan(
            ForegroundColorSpan(FactoryStyle.RED),
            7,
            caption.length,
            Spanned.SPAN_EXCLUSIVE_EXCLUSIVE,
        )
        compose.setContent {
            AndroidView(
                factory = { context ->
                    TranscriptDisclosure(
                            context,
                            caption,
                            true,
                            "task",
                            null,
                            mutableSetOf(),
                            -1,
                            false,
                        ) {}
                        .also { group = it }
                }
            )
        }
        val layout = mutableListOf<TextLayoutResult>()
        compose.onNodeWithText(caption.toString()).performSemanticsAction(
            SemanticsActions.GetTextLayoutResult
        ) {
            it(layout)
        }
        assertEquals(
            Color(FactoryStyle.RED),
            layout.single().layoutInput.text.spanStyles.single().item.color,
        )
        assertEquals(7, layout.single().layoutInput.text.spanStyles.single().start)
        compose.runOnIdle {
            val text = TranscriptPreviewCollector.lines(group).single().text as Spanned
            assertEquals(
                FactoryStyle.RED,
                text
                    .getSpans(0, text.length, ForegroundColorSpan::class.java)
                    .single()
                    .foregroundColor,
            )
        }
    }

    @Test
    fun imageControlStartsAtTheActivityMarkerInTheRealCompositionHost() {
        val message =
            JSONObject(
                """
                    {"type":"assistant","content":[{"type":"tool","name":"read"},
                     {"type":"file","name":"example.png","mime":"image/png","data":"AA=="}]}
                """
                    .trimIndent()
            )
        lateinit var rows: LinearLayout
        compose.setContent {
            Box(Modifier.width(320.dp)) {
                AndroidView(
                    factory = { context ->
                        LinearLayout(context).apply {
                            orientation = LinearLayout.VERTICAL
                            rows = this
                            OpenCodeTranscript(this, null, mutableSetOf(), {}).append(message)
                        }
                    }
                )
            }
        }
        compose.onNodeWithContentDescription("Bild vergrößern: example.png").assertIsDisplayed()
        compose.runOnIdle {
            val group = rows.getChildAt(0) as TranscriptDisclosure
            val toggle = group.getChildAt(0)
            val strip = rows.getChildAt(rows.childCount - 1) as LinearLayout
            val image = strip.getChildAt(0) as ImageThumbnailView
            assertEquals(FactoryStyle.dp(rows.context, 80), image.width)
            assertEquals(image.width, image.height)
            assertEquals(group.left + toggle.left + toggle.paddingStart, strip.left + image.left)
        }
    }
}
