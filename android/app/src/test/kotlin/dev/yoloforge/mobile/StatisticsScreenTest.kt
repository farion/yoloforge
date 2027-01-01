package dev.yoloforge.mobile

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.width
import androidx.compose.material3.Text
import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.unit.dp
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], qualifiers = "en-rUS-mdpi")
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class StatisticsScreenTest {
    @get:Rule val compose = createComposeRule()

    @Test
    fun narrowTableShowsValuesWithoutExpandingAndRefreshReplacesThem() {
        val result = mutableStateOf<StatisticsData?>(null)
        fun report(value: String) =
            StatisticsData.decode(
                """{"rows":[
                    {"section":"tokens","metric":"input","value":"$value"},
                    {"section":"time","metric":"llm_sum_ms","value":"90061000"},
                    {"section":"files","metric":"net_added","value":"342"},
                    {"section":"files","metric":"volume_added","value":"999999"}
                ]}"""
            )
        compose.setContent {
            YoloTheme {
                Box(Modifier.width(280.dp)) {
                    StatisticsScreen(result.value, null, { Text("Loading") })
                }
            }
        }
        compose.onNodeWithText("Loading").assertExists()
        compose.runOnIdle { result.value = report("123") }
        compose.onNodeWithText("Loading").assertDoesNotExist()
        compose.onNodeWithText("123").assertExists()
        compose.onNodeWithText("25:01:01").assertExists()
        compose.onNodeWithText("+342").assertExists()
        compose.onNodeWithText("999999").assertDoesNotExist()
        compose.onNodeWithText("25:01:01").performClick()
        compose.onNodeWithText("Summed observed duration", substring = true).assertExists()
        compose.onNodeWithText("Close").performClick()
        compose.runOnIdle { result.value = report("456") }
        compose.onNodeWithText("123").assertDoesNotExist()
        compose.onNodeWithText("456").assertExists()
    }

    @Test
    @Config(qualifiers = "de-rDE-mdpi")
    fun germanTableLocalizesNumbersAndExplainsMissingTotalTimeOnTap() {
        val result =
            StatisticsData.decode(
                """{"rows":[
                {"section":"tokens","metric":"total","value":"2202613"},
                {"section":"tools","metric":"failed","value":"0"},
                {"section":"time","metric":"active_elapsed_ms","value":"10000"},
                {"section":"time","metric":"user_wait_ms","value":"10000"}
            ]}"""
            )
        compose.setContent {
            YoloTheme { Box(Modifier.width(280.dp)) { StatisticsScreen(result, null, {}) } }
        }
        compose.onNodeWithText("Tokens gesamt").assertIsDisplayed()
        compose.onNodeWithText("2.202.613").assertIsDisplayed()
        compose.onNodeWithText("0").assertExists()
        compose.onNodeWithText("00:00:20").assertDoesNotExist()
        compose.onNodeWithText("Zeit gesamt").performClick()
        compose
            .onNodeWithText("Eine überschneidungsfreie Gesamtzeit", substring = true)
            .assertIsDisplayed()
        compose.onNodeWithText("Schließen").performClick()
    }
}
