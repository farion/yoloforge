package dev.yoloforge.mobile

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.width
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.dp
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test

class CompactToolCallComposeTest {
    @get:Rule val compose = createComposeRule()

    @Test
    fun headerTextDoesNotMoveWhenTheSpinnerStartsOrStops() {
        val state =
            mutableStateOf(
                TranscriptDisclosureState(
                    AnnotatedString("1 Tool"),
                    false,
                    false,
                    false,
                    null,
                    "",
                    activityGroup = true,
                )
            )
        compose.setContent {
            Box(Modifier.width(300.dp)) {
                YoloTheme { TranscriptDisclosureScreen(AndroidTranscriptPlatform, state.value) {} }
            }
        }
        val original =
            compose
                .onNodeWithText("1 Tool", useUnmergedTree = true)
                .fetchSemanticsNode()
                .boundsInRoot
        compose.runOnIdle { state.value = state.value.copy(active = true) }
        assertEquals(
            original,
            compose
                .onNodeWithText("1 Tool", useUnmergedTree = true)
                .fetchSemanticsNode()
                .boundsInRoot,
        )
        compose.runOnIdle { state.value = state.value.copy(active = false, open = true) }
        assertEquals(
            original,
            compose
                .onNodeWithText("1 Tool", useUnmergedTree = true)
                .fetchSemanticsNode()
                .boundsInRoot,
        )
    }

    @Test fun markerAlignsWithTranscriptAndCallsAreIndentedByTwoCharacters() = checkIndent(1f)

    @Test fun largeTextPreservesTheTwoCharacterIndent() = checkIndent(1.6f)

    private fun checkIndent(fontScale: Float) {
        compose.setContent {
            CompositionLocalProvider(
                LocalDensity provides Density(LocalDensity.current.density, fontScale)
            ) {
                Box(Modifier.width(300.dp)) {
                    YoloTheme {
                        Column {
                            TranscriptDisclosureScreen(
                                AndroidTranscriptPlatform,
                                TranscriptDisclosureState(
                                    AnnotatedString("1 Tool"),
                                    true,
                                    false,
                                    false,
                                    null,
                                    "",
                                    activityGroup = true,
                                ),
                            ) {}
                            CompactToolCallScreen(
                                AndroidTranscriptPlatform,
                                CompactToolCall("shell", "check", "completed"),
                                false,
                                open = {},
                            )
                        }
                    }
                }
            }
        }
        // Clickable rows merge their children's text semantics. Measure the Text nodes,
        // not the entire row (and its combined GetTextLayoutResult action).
        val marker =
            compose.onNodeWithText("- ", useUnmergedTree = true).fetchSemanticsNode().boundsInRoot
        val call =
            compose
                .onNodeWithText("shell", useUnmergedTree = true)
                .fetchSemanticsNode()
                .boundsInRoot
        // The marker is one monospace glyph followed by one space.
        assertEquals(marker.left + marker.width, call.left, 1f)
        val result = mutableListOf<TextLayoutResult>()
        compose.onNodeWithText("shell", useUnmergedTree = true).performSemanticsAction(
            SemanticsActions.GetTextLayoutResult
        ) {
            it(result)
        }
        assertEquals("shell", result.single().layoutInput.text.text)
        assertEquals(FactoryStyle.MUTED, result.single().layoutInput.style.color.toArgb())
    }

    @Test
    fun runningAndFailedCallsOpenFromTheirOnlyLineAndEllipsisTracksWidth() {
        val width = mutableStateOf(240)
        val call =
            mutableStateOf(CompactToolCall("shell", "very long command ".repeat(40), "running"))
        var opened = 0
        compose.setContent {
            Box(Modifier.width(width.value.dp)) {
                YoloTheme {
                    CompactToolCallScreen(
                        AndroidTranscriptPlatform,
                        call.value,
                        call.value.status == "running",
                        open = { opened++ },
                    )
                }
            }
        }
        fun layout(): TextLayoutResult {
            val result = mutableListOf<TextLayoutResult>()
            compose.onNodeWithText(call.value.input, useUnmergedTree = true).performSemanticsAction(
                SemanticsActions.GetTextLayoutResult
            ) {
                it(result)
            }
            assertEquals(call.value.input, result.single().layoutInput.text.text)
            return result.single()
        }
        val narrow = layout()
        assertEquals(1, narrow.lineCount)
        assertTrue(narrow.isLineEllipsized(0))
        compose.onNodeWithText("shell").performClick()
        compose.runOnIdle {
            width.value = 320
            call.value = call.value.copy(status = "error")
        }
        val wide = layout()
        assertEquals(1, wide.lineCount)
        assertTrue(wide.isLineEllipsized(0))
        assertTrue(wide.size.width > narrow.size.width)
        compose.onNodeWithText("shell").performClick()
        compose.runOnIdle { assertEquals(2, opened) }
    }
}
