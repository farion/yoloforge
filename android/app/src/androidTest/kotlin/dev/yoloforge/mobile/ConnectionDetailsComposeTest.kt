package dev.yoloforge.mobile

import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.assertCountEquals
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.text.TextLayoutResult
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test

class ConnectionDetailsComposeTest {
    @get:Rule val compose = createComposeRule()
    private val context = InstrumentationRegistry.getInstrumentation().targetContext

    @Test
    fun neutralTextInheritsTheDarkSurfaceForegroundWithoutAnOuterSurface() {
        compose.setContent {
            YoloTheme {
                AndroidConnectionDetails(
                    ConnectionUiState(
                        endpoint = "https://factory.example",
                        serverVersion = "1.2.3",
                        pendingCount = 1,
                        role = "operator",
                    )
                )
            }
        }
        for (text in
            listOf(
                "Dieses Gerät",
                "Factory-Server",
                "https://factory.example",
                "1.2.3",
                "operator",
            )) {
            val layouts = mutableListOf<TextLayoutResult>()
            compose.onNodeWithText(text).performSemanticsAction(
                SemanticsActions.GetTextLayoutResult
            ) {
                it(layouts)
            }
            assertTrue("Missing text layout for $text", layouts.isNotEmpty())
            assertEquals(
                "Surface foreground for $text",
                Color(FactoryStyle.TEXT),
                layouts.single().layoutInput.style.color,
            )
        }
    }

    @Test
    fun rendersCachedDetailsAndUpdatesWithoutARepositoryOrNetwork() {
        val state =
            mutableStateOf(
                ConnectionUiState(
                    endpoint = "https://factory.example",
                    caption = "Verbunden",
                    color = FactoryStyle.GREEN,
                    active = true,
                    internet = true,
                    serverVersion = "1.2.3",
                    pendingCount = 1,
                    role = "operator",
                )
            )
        compose.setContent { YoloTheme { AndroidConnectionDetails(state.value) } }
        compose.onNodeWithText("Dieses Gerät").assertIsDisplayed()
        compose.onNodeWithText("Factory-Server").assertIsDisplayed()
        compose.onNodeWithText("https://factory.example").assertIsDisplayed()
        compose.onNodeWithText("1.2.3").assertIsDisplayed()
        compose.onNodeWithText(context.getString(R.string.count_value, 1)).assertIsDisplayed()
        compose.onNodeWithText("operator").assertIsDisplayed()
        compose.onNodeWithContentDescription("Verbindung übers Internet").assertIsDisplayed()

        compose.runOnIdle {
            state.value =
                state.value.copy(
                    caption = "Nicht verbunden",
                    color = FactoryStyle.MUTED,
                    active = false,
                    internet = false,
                    pendingCount = 0,
                )
        }
        compose.onNodeWithText("Nicht verbunden").assertIsDisplayed()
        compose.onNodeWithText(context.getString(R.string.count_value, 0)).assertIsDisplayed()
        compose.onNodeWithText("1.2.3").assertIsDisplayed()
        compose.onNodeWithText("operator").assertIsDisplayed()
        compose.onNodeWithContentDescription("Verbindung übers Internet").assertDoesNotExist()
    }

    @Test
    fun unavailableOptionalAccessIsNotRenderedAsAnErrorOrRequiredAction() {
        compose.setContent {
            YoloTheme {
                AndroidConnectionDetails(
                    ConnectionUiState(endpoint = "https://factory.example", caption = "Verbunden")
                )
            }
        }
        compose.onNodeWithText("Verbunden").assertIsDisplayed()
        compose.onNodeWithText("Zugriff").assertDoesNotExist()
        compose.onNodeWithText("Offene Zustellungen").assertIsDisplayed()
        compose.onAllNodesWithText(context.getString(R.string.value_unknown)).assertCountEquals(2)
    }
}
