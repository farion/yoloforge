package dev.yoloforge.mobile

import androidx.compose.foundation.ScrollState
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.Text
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.click
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.longClick
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.swipeUp
import androidx.compose.ui.unit.dp
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test

class ActionHelpComposeTest {
    @get:Rule val compose = createComposeRule()

    @Test fun shortTapExplainsADisabledButtonWithoutExecutingIt() {
        var actions = 0
        compose.setContent {
            YoloTheme {
                ActionHelp("Execute", "Offline") {
                    Button(enabled = false, onClick = { actions++ }) { Text("Execute") }
                }
            }
        }
        compose.onNodeWithText("Execute").assertIsNotEnabled()
        compose.onNodeWithText("Execute").performTouchInput { click() }
        compose.onNodeWithText("Offline").assertExists()
        compose.runOnIdle { assertEquals(0, actions) }
    }

    @Test fun enabledButtonStillExecutesOnShortTapWithoutShowingHelp() {
        var actions = 0
        compose.setContent {
            YoloTheme {
                ActionHelp("Execution help", null) {
                    Button(onClick = { actions++ }) { Text("Execute") }
                }
            }
        }
        compose.onNodeWithText("Execute").performTouchInput { click() }
        compose.onNodeWithText("Execution help").assertDoesNotExist()
        compose.runOnIdle { assertEquals(1, actions) }
    }

    @Test fun disabledButtonStillShowsHelpOnLongPressWithoutExecutingIt() {
        var actions = 0
        compose.setContent {
            YoloTheme {
                ActionHelp("Execute", "Offline") {
                    Button(enabled = false, onClick = { actions++ }) { Text("Execute") }
                }
            }
        }
        compose.onNodeWithText("Execute").performTouchInput { longClick() }
        compose.onNodeWithText("Offline").assertExists()
        compose.runOnIdle { assertEquals(0, actions) }
    }

    @Test fun draggingDisabledActionsScrollsWithoutShowingHelpOrExecutingThem() {
        val scroll = ScrollState(0)
        var actions = 0
        compose.setContent {
            YoloTheme {
                Column(Modifier.height(180.dp).testTag("scroll-help").verticalScroll(scroll)) {
                    repeat(20) { index ->
                        ActionHelp("Action $index", "Offline") {
                            Button(enabled = false, onClick = { actions++ }) { Text("Action $index") }
                        }
                    }
                }
            }
        }
        compose.onNodeWithTag("scroll-help").performTouchInput { swipeUp() }
        compose.onNodeWithText("Offline").assertDoesNotExist()
        compose.runOnIdle {
            assertTrue("The help handler must not intercept scrolling", scroll.value > 0)
            assertEquals(0, actions)
        }
    }
}
