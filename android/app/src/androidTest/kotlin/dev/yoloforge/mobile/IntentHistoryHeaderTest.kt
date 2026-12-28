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
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test

/** Render-only header: no Activity backend, Factory connection or database. */
class IntentHistoryHeaderTest {
    @get:Rule val compose = createComposeRule()

    @Test fun orderHeaderHasUserIconAndOneBlankTextLine() {
        lateinit var header: IntentHistoryActivityView
        lateinit var title: String
        compose.setContent {
            AndroidView(factory = { context ->
                title = context.getString(R.string.intent_history_order)
                IntentHistoryActivityView(context, title, color = FactoryStyle.MUTED, orderHeader = true)
                    .also { header = it }
            })
        }
        compose.onNodeWithContentDescription(title).assertIsDisplayed()
        val layouts = mutableListOf<TextLayoutResult>()
        val label = compose.onNodeWithText(title)
        label.performSemanticsAction(SemanticsActions.GetTextLayoutResult) { it(layouts) }
        val icon = compose.onNodeWithContentDescription(title).fetchSemanticsNode().boundsInRoot
        assertTrue(icon.right <= label.fetchSemanticsNode().boundsInRoot.left)
        compose.runOnIdle { assertEquals(layouts.single().size.height * 2, header.height) }
    }

    @Test fun narrowHeaderKeepsOnlySectionNavigationAfterTheStatus() {
        val width = mutableStateOf(320)
        var jumps = 0
        compose.setContent {
            YoloTheme {
                Box(Modifier.width(width.value.dp)) {
                    IntentHeaderTitleScreen("A long Intent title", null,
                        PhasePill("Waiting for acceptance", FactoryStyle.PURPLE, visible = true),
                        { jumps++ })
                }
            }
        }
        for (size in listOf(320, 180)) {
            compose.runOnIdle { width.value = size }
            val status = compose.onNodeWithTag("intent-header-status").fetchSemanticsNode().boundsInRoot
            val jump = compose.onNodeWithTag("intent-header-action/${R.string.intent_jump_section}")
            val jumpBounds = jump.fetchSemanticsNode().boundsInRoot
            assertTrue(status.right <= jumpBounds.left)
            jump.performClick()
        }
        compose.runOnIdle { assertEquals(2, jumps) }
    }
}
