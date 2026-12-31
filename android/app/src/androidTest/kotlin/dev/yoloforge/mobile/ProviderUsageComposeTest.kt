package dev.yoloforge.mobile

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test

class ProviderUsageComposeTest {
    @get:Rule val compose = createComposeRule()

    @Test
    fun snapshotChangesDoNotOpenDetailsUntilAnExplicitClick() {
        var state by
            mutableStateOf(
                ProviderUsageRow(
                    "Zugang",
                    "Provider",
                    "25 %",
                    "30m",
                    25.0,
                    0.5,
                    InfoTooltip("Zugang", "Provider"),
                )
            )
        var opened = 0
        compose.setContent { YoloTheme { ProviderUsageScreen(state) { opened++ } } }
        compose.onNodeWithText("25 %", useUnmergedTree = true).assertExists()
        compose.onNodeWithText("30m", useUnmergedTree = true).assertExists()
        compose.runOnIdle {
            state =
                state.copy(percent = "—", countdown = null, remaining = null, timeRemaining = null)
        }
        compose.onNodeWithText("—", useUnmergedTree = true).assertExists()
        compose.onNodeWithText("30m", useUnmergedTree = true).assertDoesNotExist()
        compose.runOnIdle { assertEquals(0, opened) }
        compose.onNodeWithText("Zugang", useUnmergedTree = true).performClick()
        compose.runOnIdle { assertEquals(1, opened) }
    }
}
