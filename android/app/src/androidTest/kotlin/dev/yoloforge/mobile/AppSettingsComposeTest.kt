package dev.yoloforge.mobile

import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test

class AppSettingsComposeTest {
    @get:Rule val compose = createComposeRule()

    @Test
    fun allAppSettingsRemainReachableWithoutAnyNetworkDependency() {
        val actions = mutableListOf<SettingsAction>()
        compose.setContent { YoloTheme { AppSettingsScreen("1.2.3", actions::add) } }
        compose.onNodeWithText("Installierte Version: 1.2.3").assertIsDisplayed()
        compose.onNodeWithText("Android-Benachrichtigungen").performClick()
        compose.onNodeWithText("App-Updates").performClick()
        compose.onNodeWithText("Anmeldung wechseln").performClick()
        assertEquals(
            listOf(SettingsAction.NOTIFICATIONS, SettingsAction.UPDATES, SettingsAction.LOGIN),
            actions,
        )
    }

    @Test
    fun optionalNotificationsAndPushRemainExplicitUserActions() {
        val actions = mutableListOf<SettingsAction>()
        compose.setContent {
            YoloTheme { NotificationSettingsScreen("factory.example", actions::add) }
        }
        assertTrue(actions.isEmpty())
        compose.onNodeWithText("Factory: factory.example").assertIsDisplayed()
        compose.onNodeWithText("Agentenstatus anzeigen").performClick()
        compose.onNodeWithText("Agentenstatus ausblenden").performClick()
        compose.onNodeWithText("Hintergrund-Push (ntfy)").performClick()
        assertEquals(
            listOf(
                SettingsAction.ENABLE_NOTIFICATIONS,
                SettingsAction.DISABLE_NOTIFICATIONS,
                SettingsAction.PUSH,
            ),
            actions,
        )
    }
}
