package dev.yoloforge.mobile

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.width
import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performClick
import androidx.compose.ui.unit.dp
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test

/** Render-only header: no Activity backend, Factory connection or database. */
class IntentHistoryHeaderTest {
    @get:Rule val compose = createComposeRule()

    @Test fun narrowHeaderKeepsBothActionsImmediatelyAfterTheStatus() {
        val width = mutableStateOf(320)
        var jumps = 0
        var current = 0
        compose.setContent {
            YoloTheme {
                Box(Modifier.width(width.value.dp)) {
                    IntentHeaderTitleScreen("A long Intent title", null,
                        PhasePill("Waiting for acceptance", FactoryStyle.PURPLE, visible = true),
                        { jumps++ }, { current++ })
                }
            }
        }
        for (size in listOf(320, 180)) {
            compose.runOnIdle { width.value = size }
            val status = compose.onNodeWithTag("intent-header-status").fetchSemanticsNode().boundsInRoot
            val jump = compose.onNodeWithTag("intent-header-action/${R.string.intent_jump_section}")
            val next = compose.onNodeWithTag("intent-header-action/${R.string.intent_current_step}")
            val jumpBounds = jump.fetchSemanticsNode().boundsInRoot
            val nextBounds = next.fetchSemanticsNode().boundsInRoot
            assertTrue(status.right <= jumpBounds.left)
            assertTrue(jumpBounds.right <= nextBounds.left)
            assertEquals(jumpBounds.center.y, nextBounds.center.y, 1f)
            jump.performClick()
            next.performClick()
        }
        compose.runOnIdle { assertEquals(2, jumps); assertEquals(2, current) }
    }
}
