package dev.yoloforge.mobile

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.width
import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.assertCountEquals
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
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

/** Render-only header: no Activity backend, Factory connection or database. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class IntentHistoryHeaderTest {
    @get:Rule val compose = createComposeRule()

    @Test
    fun orderHeaderHasUserIconAndOneBlankTextLine() {
        lateinit var header: IntentHistoryActivityView
        lateinit var title: String
        compose.setContent {
            AndroidView(
                factory = { context ->
                    title = context.getString(R.string.intent_history_order)
                    IntentHistoryActivityView(
                            context,
                            title,
                            color = FactoryStyle.MUTED,
                            orderHeader = true,
                        )
                        .also { header = it }
                }
            )
        }
        compose.onNodeWithContentDescription(title).assertIsDisplayed()
        val layouts = mutableListOf<TextLayoutResult>()
        val label = compose.onNodeWithText(title)
        label.performSemanticsAction(SemanticsActions.GetTextLayoutResult) { it(layouts) }
        val icon = compose.onNodeWithContentDescription(title).fetchSemanticsNode().boundsInRoot
        assertTrue(icon.right <= label.fetchSemanticsNode().boundsInRoot.left)
        compose.runOnIdle { assertEquals(layouts.single().size.height * 2, header.height) }
    }

    @Test
    fun narrowHeaderContainsOnlyTheTitleWithoutStatusOrActions() {
        val width = mutableStateOf(320)
        compose.setContent {
            YoloTheme {
                Box(Modifier.width(width.value.dp)) {
                    AndroidView(
                        factory = { context ->
                            HeaderTitleView(context).also { it.show("A long Intent title", null) }
                        }
                    )
                }
            }
        }
        for (size in listOf(320, 180)) {
            compose.runOnIdle { width.value = size }
            compose.onNodeWithText("A long Intent title").assertIsDisplayed()
            compose.onNodeWithTag("intent-header-status").assertDoesNotExist()
            compose.onAllNodes(hasClickAction()).assertCountEquals(0)
        }
    }
}
