package dev.yoloforge.mobile

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.width
import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.unit.dp
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class ChatCheckoutFooterComposeTest {
    @get:Rule val compose = createComposeRule()

    @Test
    fun liveSyncStatusDoesNotReplaceAgentStatusOrClaimAgentActivity() {
        val sync = mutableStateOf(ChatCheckoutBadge("Synchronisierung läuft", FactoryStyle.BLUE))
        compose.setContent {
            YoloTheme {
                Column(Modifier.width(360.dp)) {
                    ConversationActivityScreen(
                        ConversationActivityState(
                            label = "Fertig",
                            statusVisible = true,
                            details = "Model / Provider",
                            checkoutSync = sync.value,
                        )
                    )
                }
            }
        }
        for (next in
            listOf(
                ChatCheckoutBadge("Synchronisierung läuft", FactoryStyle.BLUE),
                ChatCheckoutBadge("Lokal verfügbar", FactoryStyle.GREEN),
                ChatCheckoutBadge(
                    "Synchronisierung fehlgeschlagen – Git: Zugriff verweigert",
                    FactoryStyle.RED,
                ),
            )) {
            compose.runOnIdle { sync.value = next }
            compose.onNodeWithText(next.label).assertExists()
            compose.onNodeWithText("Fertig").assertExists()
            compose.onNodeWithText("Model / Provider").assertExists()
            compose.onNodeWithContentDescription("OpenCode arbeitet").assertDoesNotExist()
        }
    }
}
