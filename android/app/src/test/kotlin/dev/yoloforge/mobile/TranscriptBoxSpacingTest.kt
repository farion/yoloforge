package dev.yoloforge.mobile

import android.widget.LinearLayout
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.width
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.onLast
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.PlatformTextStyle
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.viewinterop.AndroidView
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class TranscriptBoxSpacingTest {
    @get:Rule val compose = createComposeRule()

    @Test
    fun sharedBodyKeepsAndroidMonospaceMetricsWithoutFontPadding() {
        val sample = "Mg 0123\nÄgj"
        lateinit var expected: TextLayoutResult
        lateinit var actual: TextLayoutResult
        compose.setContent {
            YoloTheme {
                expected =
                    rememberTextMeasurer()
                        .measure(
                            sample,
                            TextStyle(
                                fontFamily = FontFamily.Monospace,
                                fontSize = 14.sp,
                                platformStyle = PlatformTextStyle(includeFontPadding = false),
                            ),
                        )
                TranscriptText(AnnotatedString(sample), FactoryStyle.TEXT) { actual = it }
            }
        }
        compose.runOnIdle {
            assertEquals(expected.size, actual.size)
            assertEquals(expected.firstBaseline, actual.firstBaseline, 0f)
            assertEquals(expected.lastBaseline, actual.lastBaseline, 0f)
        }
    }

    private fun assertSpacing(tag: String, first: String, last: String = first) {
        val outside = compose.onNodeWithTag("$tag-spacing").getUnclippedBoundsInRoot()
        val surface = compose.onNodeWithTag(tag).getUnclippedBoundsInRoot()
        val top =
            compose
                .onAllNodesWithText(first, useUnmergedTree = true)
                .onFirst()
                .getUnclippedBoundsInRoot()
        val bottom =
            compose
                .onAllNodesWithText(last, useUnmergedTree = true)
                .onLast()
                .getUnclippedBoundsInRoot()
        val line = top.bottom - top.top
        assertEquals("above box", line.value, (surface.top - outside.top).value, .01f)
        assertEquals("inside top", line.value, (top.top - surface.top).value, .01f)
        assertEquals("inside bottom", line.value, (surface.bottom - bottom.bottom).value, .01f)
        assertEquals("below box", line.value, (outside.bottom - surface.bottom).value, .01f)
    }

    @Test
    fun promptSpacingDoesNotDependOnMarkdownFactoryInstructionsOrSubmittedState() {
        val text = mutableStateOf("Original")
        val instructions = mutableStateOf("")
        val submitted = mutableStateOf(false)
        val factory = mutableStateOf(false)
        val open = mutableStateOf(false)
        val scale = mutableStateOf(1f)
        compose.setContent {
            val density = LocalDensity.current
            CompositionLocalProvider(LocalDensity provides Density(density.density, scale.value)) {
                YoloTheme {
                    Box(Modifier.width(360.dp)) {
                        TranscriptPromptScreen(
                            TranscriptPromptUi.create(
                                text.value,
                                instructions.value,
                                factory.value,
                                FactoryStyle.BLUE,
                                if (submitted.value)
                                    SubmittedPromptContent(emptyList(), emptyList(), null)
                                else null,
                            ),
                            open.value,
                            { open.value = !open.value },
                            null,
                            {},
                            {},
                        )
                    }
                }
            }
        }
        for (fontScale in listOf(1f, 1.5f)) {
            for (markdown in listOf(false, true)) for (hasInstructions in
                listOf(false, true)) for (isSubmitted in listOf(false, true)) {
                compose.runOnIdle {
                    scale.value = fontScale
                    text.value = if (markdown) "**Original**" else "Original"
                    instructions.value = if (hasInstructions) "Instructions" else ""
                    submitted.value = isSubmitted
                    factory.value = false
                    open.value = false
                }
                val caption =
                    androidx.test.core.app.ApplicationProvider.getApplicationContext<
                            android.content.Context
                        >()
                        .getString(R.string.prompt_additional_instructions)
                assertSpacing(
                    "transcript-prompt",
                    if (hasInstructions) caption else "Original",
                    "Original",
                )
            }
        }
        compose.runOnIdle {
            scale.value = 1f
            text.value = ""
            instructions.value = "Instructions"
            factory.value = true
            submitted.value = false
        }
        val caption =
            androidx.test.core.app.ApplicationProvider.getApplicationContext<
                    android.content.Context
                >()
                .getString(R.string.factory_full_request)
        assertSpacing("transcript-prompt", "Instructions", caption)
        compose.onNodeWithText(caption).performClick()
        assertSpacing("transcript-prompt", "Instructions", "Instructions")
    }

    @Test
    fun subagentAndHandoffUseTheSameSpacingIncludingExpandedContent() {
        val handoff = mutableStateOf(true)
        compose.setContent {
            YoloTheme {
                Box(Modifier.width(360.dp)) {
                    if (handoff.value) TranscriptHandoffScreen("Receipt", "Note")
                    else
                        TranscriptPanelScreen(
                            AndroidTranscriptPlatform,
                            listOf(
                                TranscriptPanelPart.Text("Subagent", FactoryStyle.TEXT),
                                TranscriptPanelPart.Text("Body", FactoryStyle.TEXT),
                            ),
                            subagent = true,
                            richText = { TranscriptRichText(it) },
                        )
                }
            }
        }
        assertSpacing("factory-handoff", "Receipt", "Note")
        compose.runOnIdle { handoff.value = false }
        val caption =
            androidx.test.core.app.ApplicationProvider.getApplicationContext<
                    android.content.Context
                >()
                .getString(R.string.open_code_subagent_answer)
        assertSpacing("subagent-result-box", "Subagent", caption)
        compose.onNodeWithText(caption).performClick()
        assertSpacing("subagent-result-box", "Subagent", "Body")
    }

    @Test
    fun toolCodeAndTableSurfacesHaveOneLineInsideAndOutside() {
        val kind = mutableStateOf("tool")
        compose.setContent {
            YoloTheme {
                Box(Modifier.width(360.dp)) {
                    when (kind.value) {
                        "tool" ->
                            ToolCardScreen(
                                "Full",
                                ToolCardState(listOf(ToolCardLine("Tool")), false),
                                false,
                                FactoryStyle.CELL,
                                null,
                            )
                        "code" ->
                            TranscriptCodeBlock(
                                RichTranscriptBlock.Code(
                                    listOf(TranscriptCodeLine("Code")),
                                    FactoryStyle.TEXT,
                                    true,
                                )
                            )
                        else ->
                            TranscriptRichText(
                                listOf(
                                    RichTranscriptBlock.TableRow(
                                        listOf(
                                            listOf(TranscriptDocument.Inline("Key")) to
                                                listOf(TranscriptDocument.Inline("Value"))
                                        )
                                    )
                                )
                            )
                    }
                }
            }
        }
        assertSpacing("transcript-tool", "Tool")
        compose.runOnIdle { kind.value = "code" }
        assertSpacing("transcript-code", "Code")
        compose.runOnIdle { kind.value = "table" }
        assertSpacing("transcript-table-row", "Key: Value")
    }

    @Test
    fun nativeTranscriptDoesNotAddSelectableBlankLinesAroundBoxedPrompts() {
        lateinit var rows: LinearLayout
        compose.setContent {
            AndroidView(
                factory = { context ->
                    LinearLayout(context).apply {
                        orientation = LinearLayout.VERTICAL
                        rows = this
                        val transcript = OpenCodeTranscript(this)
                        for (id in listOf("first", "second")) transcript.append(
                            JSONObject().put("id", id).put("type", "user").put("text", id)
                        )
                    }
                }
            )
        }
        compose.runOnIdle {
            assertEquals(2, rows.childCount)
            assertEquals(listOf("first"), (rows.getChildAt(0) as TranscriptPromptView).textBlocks())
            assertEquals(
                listOf("second"),
                (rows.getChildAt(1) as TranscriptPromptView).textBlocks(),
            )
        }
    }
}
