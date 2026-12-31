package dev.yoloforge.mobile

import android.text.Spanned
import android.text.style.ImageSpan
import android.widget.LinearLayout
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.width
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.assertCountEquals
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onAllNodesWithContentDescription
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.test.platform.app.InstrumentationRegistry
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test

class TranscriptFooterComposeTest {
    @get:Rule val compose = createComposeRule()
    private val context
        get() = InstrumentationRegistry.getInstrumentation().targetContext

    @Test
    fun allNativeOutcomesRemainAccessibleAlongsideModelAndPublication() {
        val footer = mutableStateOf(TranscriptFooter("native-model · 1.5 s · 40.0 tok/s"))
        compose.setContent { YoloTheme { TranscriptFooterScreen(footer.value) } }
        for (outcome in TranscriptTurnOutcome.entries) {
            compose.runOnIdle {
                footer.value =
                    TranscriptFooter("native-model · 1.5 s · 40.0 tok/s")
                        .mark(outcome.wire)
                        .append(" · Änderungen übernommen")
            }
            val description = footer.value.description { context.getString(it) }
            compose.onNodeWithContentDescription(description).assertIsDisplayed()
            compose.onNodeWithText("native-model", substring = true).assertIsDisplayed()
            compose.onNodeWithText("Änderungen übernommen", substring = true).assertIsDisplayed()
            compose.onAllNodesWithContentDescription(description).assertCountEquals(1)
        }
    }

    @Test
    fun narrowFooterWrapsAtLargeFontScaleWithoutTruncatingItsTextOrStatus() {
        val footer =
            TranscriptFooter("Long native model name · 1.5 s · 40.0 tok/s")
                .mark("interrupted")
                .append(" · Änderungen übernommen")
        val description = footer.description { context.getString(it) }
        compose.setContent {
            val density = LocalDensity.current
            CompositionLocalProvider(LocalDensity provides Density(density.density, 2f)) {
                Box(Modifier.width(220.dp)) { YoloTheme { TranscriptFooterScreen(footer) } }
            }
        }
        val result = mutableListOf<TextLayoutResult>()
        compose.onNodeWithContentDescription(description).performSemanticsAction(
            SemanticsActions.GetTextLayoutResult
        ) {
            assertTrue(it(result))
        }
        assertTrue(result.single().lineCount > 1)
        assertFalse(result.single().hasVisualOverflow)
        assertTrue(result.single().layoutInput.text.text.contains("Änderungen übernommen"))
    }

    @Test
    fun actualTranscriptUpdatesExistingFooterAndKeepsNewTurnAndUnknownEventsSeparate() {
        lateinit var transcript: OpenCodeTranscript
        lateinit var rows: LinearLayout
        val marker =
            JSONObject(
                """{"id":"end","type":"idle","outcome":"succeeded","time":{"created":2001}}"""
            )
        val reply =
            JSONObject(
                """
                    {"id":"reply","type":"assistant","text":"Original answer",
                     "model":{"id":"native-model"},"time":{"created":1000,"completed":2000}}
                """
                    .trimIndent()
            )
        compose.setContent {
            AndroidView(
                factory = { owner ->
                    LinearLayout(owner).apply {
                        orientation = LinearLayout.VERTICAL
                        rows = this
                        transcript = OpenCodeTranscript(this)
                        transcript.append(reply)
                    }
                }
            )
        }
        var before = 0
        lateinit var footer: TranscriptFooterView
        compose.runOnIdle {
            before = rows.childCount
            footer = rows.getChildAt(before - 1) as TranscriptFooterView
            transcript.append(marker)
            assertEquals(before, rows.childCount)
            assertSame(footer, rows.getChildAt(before - 1))
        }
        val completed = context.getString(R.string.open_code_turn_completed)
        compose
            .onNodeWithContentDescription("native-model · 1.0 s · $completed")
            .assertIsDisplayed()
        compose.runOnIdle {
            transcript.append(
                JSONObject("""{"type":"factory_publication","publication":{"outcome":"local"}}""")
            )
            assertEquals(before, rows.childCount)
            val preview = TranscriptPreviewCollector.lines(rows).last().text as Spanned
            assertTrue(preview.toString().contains("Änderungen übernommen"))
            assertEquals(1, preview.getSpans(0, preview.length, ImageSpan::class.java).size)
        }
        compose
            .onNodeWithContentDescription(
                "native-model · 1.0 s · $completed · Änderungen übernommen"
            )
            .assertIsDisplayed()
        compose.runOnIdle {
            transcript.append(JSONObject("""{"id":"next","type":"user","text":"Next"}"""))
            transcript.append(marker)
            assertNotSame(footer, rows.getChildAt(rows.childCount - 1))
            transcript.append(
                JSONObject(
                    """
                        {"id":"future","type":"idle","outcome":"succeeded","time":{"created":2002},"future":"Preserve me"}
                    """
                        .trimIndent()
                )
            )
            val raw = rows.getChildAt(rows.childCount - 1) as TranscriptPanelView
            assertTrue(raw.textBlocks().single().contains("Preserve me"))
        }
        compose.onNodeWithContentDescription(completed).assertIsDisplayed()
    }

    @Test
    fun footerOverviewRetainsMultilineOrderAndItsLastThreeStyledLines() {
        compose.runOnUiThread {
            val footer = TranscriptFooterView(context, "old\none\r\ntwo\nthree")
            footer.markOutcome("failed")
            val preview = footer.previewLines()
            assertEquals(listOf("one", "two", "three  \uFFFC"), preview.map { it.text.toString() })
            assertTrue(preview.all { it.color == FactoryStyle.MUTED && !it.active })
            val last = preview.last().text as Spanned
            assertEquals(1, last.getSpans(0, last.length, ImageSpan::class.java).size)
        }
    }
}
