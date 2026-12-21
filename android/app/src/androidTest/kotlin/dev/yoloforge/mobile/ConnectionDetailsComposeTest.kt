package dev.yoloforge.mobile

import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import org.junit.Rule
import org.junit.Test

class ConnectionDetailsComposeTest {
    @get:Rule
    val compose = createComposeRule()

    @Test
    fun rendersCachedDetailsAndUpdatesWithoutARepositoryOrNetwork() {
        val state = mutableStateOf(
            ConnectionUiState(
                endpoint = "https://factory.example",
                caption = "Verbunden",
                color = FactoryStyle.GREEN,
                active = true,
                internet = true,
                serverVersion = "1.2.3",
                pendingCount = 1,
                role = "operator",
            ),
        )
        compose.setContent { YoloTheme { ConnectionDetailsScreen(state.value) } }
        compose.onNodeWithText("Dieses Gerät").assertIsDisplayed()
        compose.onNodeWithText("Factory-Server").assertIsDisplayed()
        compose.onNodeWithText("https://factory.example").assertIsDisplayed()
        compose.onNodeWithText("1.2.3").assertIsDisplayed()
        compose.onNodeWithText("operator").assertIsDisplayed()
        compose.onNodeWithContentDescription("Verbindung übers Internet").assertIsDisplayed()

        compose.runOnIdle {
            state.value = state.value.copy(
                caption = "Nicht verbunden",
                color = FactoryStyle.MUTED,
                active = false,
                internet = false,
            )
        }
        compose.onNodeWithText("Nicht verbunden").assertIsDisplayed()
        compose.onNodeWithText("1.2.3").assertIsDisplayed()
        compose.onNodeWithText("operator").assertIsDisplayed()
        compose.onNodeWithContentDescription("Verbindung übers Internet").assertDoesNotExist()
    }

    @Test
    fun unavailableOptionalAccessIsNotRenderedAsAnErrorOrRequiredAction() {
        compose.setContent {
            YoloTheme {
                ConnectionDetailsScreen(
                    ConnectionUiState(endpoint = "https://factory.example", caption = "Verbunden"),
                )
            }
        }
        compose.onNodeWithText("Verbunden").assertIsDisplayed()
        compose.onNodeWithText("Zugriff").assertDoesNotExist()
        compose.onNodeWithText("Offene Zustellungen").assertIsDisplayed()
    }
}
