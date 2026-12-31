package dev.yoloforge.mobile

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.width
import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** Render-only: no emulator, server, database or user Activity. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class IntentHistorySectionRenderTest {
    @get:Rule val compose = createComposeRule()

    @Test
    fun runSectionHasFullWidthDividerAndWrapsOnNarrowScreens() {
        val width = mutableStateOf(320)
        val title = "Implementer · Run 2"
        val time = "26.12.2026 14:23:06"
        compose.setContent {
            Box(Modifier.width(width.value.dp)) {
                AndroidView(factory = { IntentHistorySectionView(it, title, time) })
            }
        }
        for (size in listOf(320, 180)) {
            compose.runOnIdle { width.value = size }
            val left =
                compose
                    .onNodeWithTag("intent-section-divider-left")
                    .fetchSemanticsNode()
                    .boundsInRoot
            val right =
                compose
                    .onNodeWithTag("intent-section-divider-right")
                    .fetchSemanticsNode()
                    .boundsInRoot
            val text = compose.onNodeWithText(title)
            text.assertIsDisplayed()
            val bounds = text.fetchSemanticsNode().boundsInRoot
            assertEquals(
                "section width at $size",
                with(compose.density) { size.dp.toPx() },
                right.right - left.left,
                1f,
            )
            assertTrue(left.width > 0 && right.width > 0)
            assertTrue(left.right < bounds.left)
            assertTrue(right.left > bounds.right)
            assertEquals(left.center.y, bounds.center.y, 1f)
            assertEquals(right.center.y, bounds.center.y, 1f)
            val timestamp = compose.onNodeWithText(time)
            timestamp.assertIsDisplayed()
            assertTrue(timestamp.fetchSemanticsNode().boundsInRoot.top >= bounds.bottom)
            val layouts = mutableListOf<TextLayoutResult>()
            text.performSemanticsAction(SemanticsActions.GetTextLayoutResult) { it(layouts) }
            assertFalse(layouts.single().hasVisualOverflow)
            if (size == 180)
                assertTrue(
                    "layout=${layouts.single().size} lines=${layouts.single().lineCount} bounds=$bounds",
                    layouts.single().lineCount > 1,
                )
        }
    }
}
