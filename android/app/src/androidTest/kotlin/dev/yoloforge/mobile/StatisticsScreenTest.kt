package dev.yoloforge.mobile

import androidx.compose.material3.Text
import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import org.junit.Rule
import org.junit.Test

class StatisticsScreenTest {
    @get:Rule val compose = createComposeRule()

    @Test
    fun refreshedMeasurementsKeepTheOpenGroupAndReplaceOldValues() {
        val result = mutableStateOf<StatisticsData?>(null)
        val expanded = mutableStateOf(emptySet<String>())
        fun report(value: String) =
            StatisticsData.decode(
                """{"rows":[{"section":"tokens","metric":"input","value":"$value"}]}"""
            )
        compose.setContent {
            YoloTheme {
                StatisticsScreen(
                    result.value,
                    null,
                    expanded.value,
                    "Close",
                    "Open",
                    { it + " details" },
                    { Text("Loading") },
                ) {
                    expanded.value = if (it in expanded.value) emptySet() else setOf(it)
                }
            }
        }
        compose.onNodeWithText("Loading").assertExists()
        compose.runOnIdle { result.value = report("123") }
        compose.onNodeWithText("Loading").assertDoesNotExist()
        compose.onNodeWithText("123").assertDoesNotExist()
        val tokens = compose.onNodeWithContentDescription("Tokens details")
        tokens.performClick()
        compose.onNodeWithText("123").assertExists()
        compose.runOnIdle { result.value = report("456") }
        compose.onNodeWithText("123").assertDoesNotExist()
        compose.onNodeWithText("456").assertExists()
        tokens.performClick()
        compose.onNodeWithText("456").assertDoesNotExist()
    }
}
