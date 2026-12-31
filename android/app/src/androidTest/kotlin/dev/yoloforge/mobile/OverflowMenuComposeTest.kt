package dev.yoloforge.mobile

import android.widget.TextView
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.assertIsOn
import androidx.compose.ui.test.click
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.viewinterop.AndroidView
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test

class OverflowMenuComposeTest {
    @get:Rule val compose = createComposeRule()

    @Test
    fun popupKeepsToggleLocalShowsDisabledHelpAndReturnsFromSubmenus() {
        lateinit var anchor: TextView
        val changes = mutableListOf<Boolean>()
        var actions = 0
        val populate =
            object : (OverflowMenu) -> Unit {
                override fun invoke(menu: OverflowMenu) {
                    menu.toggle("Option", false, null, changes::add)
                    menu.action("Blocked", 0, "Offline") { actions++ }
                    menu.submenu("More", this) { child -> child.action("Execute") { actions++ } }
                }
            }
        compose.setContent {
            AndroidView(
                factory = {
                    TextView(it).apply {
                        text = "Menu anchor"
                        anchor = this
                    }
                }
            )
        }
        compose.runOnIdle { OverflowMenu.open(anchor, populate) }
        compose.onNodeWithText("Blocked").assertIsNotEnabled()
        compose.onNodeWithText("Blocked").performTouchInput { click() }
        compose.onNodeWithText("Offline").assertExists()
        compose.onNodeWithText("Option").performClick().assertIsOn()
        compose.runOnIdle {
            assertEquals(listOf(true), changes)
            assertEquals(0, actions)
        }
        compose.onNodeWithText("More").performClick()
        compose.onNodeWithText("Zurück").performClick()
        compose.onNodeWithText("Option").assertExists()
        compose.onNodeWithText("More").performClick()
        compose.onNodeWithText("Execute").performClick()
        compose.onNodeWithText("Execute").assertDoesNotExist()
        compose.runOnIdle { assertEquals(1, actions) }
    }

    @Test
    fun detachedAnchorDismissesThePopupAndPreventsOldCallbacks() {
        var attached by mutableStateOf(true)
        lateinit var anchor: TextView
        var actions = 0
        compose.setContent {
            if (attached)
                AndroidView(
                    factory = {
                        TextView(it).apply {
                            text = "Anchor"
                            anchor = this
                        }
                    }
                )
        }
        compose.runOnIdle { OverflowMenu.open(anchor) { it.action("Execute") { actions++ } } }
        val click =
            compose
                .onNodeWithText("Execute")
                .fetchSemanticsNode()
                .config[androidx.compose.ui.semantics.SemanticsActions.OnClick]
                .action!!
        compose.runOnIdle { attached = false }
        compose.waitForIdle()
        compose.onNodeWithText("Execute").assertDoesNotExist()
        compose.runOnIdle {
            click()
            assertEquals(0, actions)
        }
    }
}
