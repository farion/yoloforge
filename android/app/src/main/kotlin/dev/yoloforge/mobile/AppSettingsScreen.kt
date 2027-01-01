package dev.yoloforge.mobile

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.unit.dp

internal enum class SettingsAction {
    NOTIFICATIONS,
    UPDATES,
    LOGIN,
    LANGUAGE,
    ENABLE_NOTIFICATIONS,
    DISABLE_NOTIFICATIONS,
    PUSH,
}

internal enum class SettingsPage {
    APP,
    NOTIFICATIONS,
    LANGUAGE,
}

@Composable
internal fun AppSettingsScreen(version: String, onAction: (SettingsAction) -> Unit) {
    Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(4.dp)) {
        SettingsRow(R.drawable.ic_globe, settingsLabel("Sprache")) {
            onAction(SettingsAction.LANGUAGE)
        }
        SettingsRow(R.drawable.ic_bell, settingsLabel("Android-Benachrichtigungen")) {
            onAction(SettingsAction.NOTIFICATIONS)
        }
        SettingsRow(R.drawable.ic_download_simple, settingsLabel("App-Updates")) {
            onAction(SettingsAction.UPDATES)
        }
        SettingsRow(R.drawable.ic_sign_out, settingsLabel("Anmeldung wechseln")) {
            onAction(SettingsAction.LOGIN)
        }
        Text(
            settingsMessage(SettingsMessage.InstalledVersion, version),
            Modifier.padding(vertical = 12.dp),
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
    }
}

@Composable
internal fun NotificationSettingsScreen(endpoint: String, onAction: (SettingsAction) -> Unit) {
    Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(4.dp)) {
        if (endpoint.isNotEmpty()) Text("Factory: $endpoint", Modifier.padding(vertical = 8.dp))
        SettingsRow(R.drawable.ic_bell, "Agentenstatus anzeigen") {
            onAction(SettingsAction.ENABLE_NOTIFICATIONS)
        }
        SettingsRow(R.drawable.ic_bell, "Agentenstatus ausblenden") {
            onAction(SettingsAction.DISABLE_NOTIFICATIONS)
        }
        SettingsRow(R.drawable.ic_globe, "Hintergrund-Push (ntfy)") {
            onAction(SettingsAction.PUSH)
        }
    }
}

@Composable
private fun SettingsRow(icon: Int, caption: String, action: () -> Unit) {
    TextButton(onClick = action, modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp)) {
        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
            Icon(painterResource(icon), null, Modifier.padding(end = 12.dp))
            Text(caption, Modifier.weight(1f), color = MaterialTheme.colorScheme.onSurface)
        }
    }
}
