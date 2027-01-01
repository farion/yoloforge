package dev.yoloforge.mobile

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.core.content.edit
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.compose.currentStateAsState
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.runInterruptible

@Composable
internal fun MainActivity.ProjectSyncCli(project: String) {
    val preferences = remember { getSharedPreferences("sync-display", Context.MODE_PRIVATE) }
    var enabled by remember { mutableStateOf(preferences.getBoolean("live-cli", false)) }
    val client = api()
    val boot = IntentFlow.field(syncStatus.status(project), "boot_id")
    var feed by remember(project, client.base, boot) { mutableStateOf(SyncCliFeed()) }
    var message by remember(project, client.base, boot) { mutableStateOf("") }
    val lifecycleState by LocalLifecycleOwner.current.lifecycle.currentStateAsState()
    if (enabled && online && lifecycleState.isAtLeast(Lifecycle.State.STARTED)) {
        LaunchedEffect(project, client.base, boot) {
            message = "Warte auf Git-Ausgabe."
            SyncCliPolling(
                    read = { cursor ->
                        runInterruptible(Dispatchers.IO) { client.syncCli(project, cursor) }
                    },
                    receive = {
                        feed = feed.append(it)
                        message =
                            if (feed.lines.isEmpty()) "Noch keine Git-Ausgabe vorhanden." else ""
                    },
                    failed = { message = it },
                )
                .run(feed.cursor)
        }
    }
    SyncCliContent(
        enabled,
        {
            enabled = it
            preferences.edit { putBoolean("live-cli", it) }
        },
        feed,
        if (online) message
        else "Keine Verbindung zur Factory. Ausgabe folgt nach Wiederverbindung.",
        copyOutput = { text ->
            getSystemService(ClipboardManager::class.java)
                .setPrimaryClip(ClipData.newPlainText("Sync-CLI", text))
        },
    )
}
