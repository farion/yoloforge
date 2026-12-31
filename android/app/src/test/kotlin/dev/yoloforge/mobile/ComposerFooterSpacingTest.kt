package dev.yoloforge.mobile

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.width
import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.unit.dp
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class ComposerFooterSpacingTest {
    @get:Rule val compose = createComposeRule()

    @Test
    fun statusHasBreathingRoomAndBothSendModesKeepActionsCompact() {
        val split = mutableStateOf(false)
        val calls = mutableListOf<String>()
        compose.setContent {
            YoloTheme {
                Column(Modifier.width(360.dp)) {
                    ConversationActivityScreen(
                        ConversationActivityState(
                            "Wartet auf Abnahme",
                            FactoryStyle.PURPLE,
                            "Laptop",
                            true,
                            true,
                        )
                    )
                    ComposerActions(
                        AndroidComposerPlatform,
                        ComposerUiState(sendLabel = "Request rework", deliveryMenu = split.value),
                        send = { calls.add(it) },
                        attach = { calls.add("attach") },
                        navigation = {
                            SessionNavigationContent(SessionFamilyNavigation(), {}, {}, {})
                        },
                    )
                }
            }
        }
        for (splitSend in listOf(false, true)) {
            compose.runOnIdle { split.value = splitSend }
            val statusRow =
                compose.onNodeWithTag("conversation-activity").getUnclippedBoundsInRoot()
            val status = compose.onNodeWithText("Wartet auf Abnahme").getUnclippedBoundsInRoot()
            val actions = compose.onNodeWithTag("prompt-actions").getUnclippedBoundsInRoot()
            val group = compose.onNodeWithTag("prompt-send-group").getUnclippedBoundsInRoot()
            val send = compose.onNodeWithText("Request rework").getUnclippedBoundsInRoot()
            assertEquals(6.dp, status.top - statusRow.top)
            assertEquals(6.dp, statusRow.bottom - status.bottom)
            assertEquals(statusRow.bottom, actions.top)
            assertEquals(40.dp, actions.bottom - actions.top)
            assertEquals(40.dp, group.bottom - group.top)
            assertEquals(group.top + group.bottom, send.top + send.bottom)
            for (tag in listOf("session-navigation-agents", "session-navigation-shells")) {
                val control = compose.onNodeWithTag(tag).getUnclippedBoundsInRoot()
                assertEquals(40.dp, control.bottom - control.top)
                assertEquals(group.top + group.bottom, control.top + control.bottom)
            }
            compose.onNodeWithText("Request rework").performClick()
        }
        compose.onNodeWithContentDescription("Bilder und Dateien hinzufügen").performClick()
        compose.runOnIdle { assertEquals(listOf("queue", "queue", "attach"), calls) }
    }
}
