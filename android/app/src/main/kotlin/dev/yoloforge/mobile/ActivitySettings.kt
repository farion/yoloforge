package dev.yoloforge.mobile

import androidx.core.net.toUri

import android.Manifest
import android.content.ActivityNotFoundException
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.provider.Settings
import android.text.InputType
import android.util.Log
import dev.yoloforge.mobile.AndroidNavigationState.normalize
import dev.yoloforge.mobile.AndroidNavigationState.snapshot
import dev.yoloforge.mobile.MainActivity.Work
import dev.yoloforge.mobile.SettingsContent.app
import dev.yoloforge.mobile.SettingsContent.notifications
import dev.yoloforge.mobile.Updates.fetch
import dev.yoloforge.mobile.Updates.latest
import dev.yoloforge.mobile.Updates.verify
import java.net.URI
import org.json.JSONObject

internal fun MainActivity.connectionDetails() {
    val endpoint: String?
    try {
        endpoint = api().base
    } catch (failure: Exception) {
        login()
        return
    }
    dialogScreen(
        "Factory-Verbindung",
        Runnable { if (snapshot == null) screen("Verbinden") else showSection() },
        null
    )
    connectionView = ConnectionDetailsView(page, connectionModel)
    button("Trennen", Runnable { disconnect(endpoint) })
    renderConnectionState()
}

internal fun MainActivity.disconnect(endpoint: String?) {
    try {
        vault.put("credentials", null)
        stopService(Intent(this, EventService::class.java))
    } catch (failure: Exception) {
        Log.w("YoloForge", "Could not disconnect Factory", failure)
        toast("Factory konnte nicht getrennt werden. Bitte versuche es erneut.")
        return
    }
    connectionModel.clear()
    setSnapshot(null)
    selectProject(null)
    section = Section.OVERVIEW
    restoration.endpoint = null
    restoration.resetEditor()
    internetRoute = false
    online = false
    connecting = false
    overviewText.clear()
    releaseCache.clear()
    releaseUpdates.clear()
    sentSessionPrompts.clear()
    preparingDirectPrompts.clear()
    deliveryAuthNotice = null
    nextDeliveryAttempt = 0
    login(endpoint)
    toast("Von der Factory getrennt.")
}

internal fun MainActivity.appSettings(close: Runnable = Runnable { this.showSection() }) {
    dialogScreen("App-Einstellungen", close)
    settingsPage = SettingsPage.APP
    app(
        page,
        BuildConfig.VERSION_NAME,
        Runnable { this.notificationSettings() },
        Runnable { this.updates() },
        Runnable { this.login() })
}

internal fun MainActivity.notificationSettings() {
    screen("Android-Benachrichtigungen", Runnable { this.appSettings() })
    settingsPage = SettingsPage.NOTIFICATIONS
    notifications(
        page,
        connectionModel,
        Runnable { this.requestNotifications() },
        Runnable { stopService(Intent(this, EventService::class.java)) },
        Runnable { this.pushSettings() })
}

internal fun MainActivity.requestNotifications() {
    if (Build.VERSION.SDK_INT >= 33 && checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED) notificationPermission!!.launch(
        Manifest.permission.POST_NOTIFICATIONS
    )
    else startNotifications()
}

internal fun MainActivity.startNotifications() {
    startForegroundService(Intent(this, EventService::class.java))
}

internal fun MainActivity.pushSettings() {
    screen("Hintergrund-Push", Runnable { this.notificationSettings() })
    text("ntfy empfaengt Hinweise auch bei geschlossener YoloForge-App. Factory benoetigt --push-config mit derselben Topic-Adresse. Die Nachricht enthaelt nur einen allgemeinen Hinweis; Antworten werden erst nach Anmeldung direkt aus Factory geladen.")
    var saved = ""
    try {
        val setting = vault.get("ntfy:" + api().base)
        if (setting != null) saved = setting.optString("endpoint")
    } catch (ignored: Exception) {
    }
    val draftBase = try { api().base } catch (_: Exception) { "" }
    val endpoint = androidx.lifecycle.ViewModelProvider(this).get(PushSettingsViewModel::class.java).draft(draftBase, saved)
    collectionContent { PushSettingsInput(endpoint) }
    button("Topic in ntfy abonnieren", Runnable {
        try {
            val normalized = Api.Companion.normalize(endpoint.text.toString())
            val uri = URI(normalized)
            if (("https" != uri.getScheme()) || uri.getPath() == null || uri.getPath().length < 2) throw Exception(
                "HTTPS-Adresse mit Topic angeben"
            )
            vault.put("ntfy:" + api().base, JSONObject().put("endpoint", normalized))
            startActivity(
                Intent(
                    Intent.ACTION_VIEW,
                    ("ntfy" + normalized.substring(5)).toUri()
                )
            )
        } catch (e: ActivityNotFoundException) {
            message("Bitte zuerst die ntfy-App installieren und den Topic dort abonnieren.")
        } catch (e: Exception) {
            message(e.message)
        }
    })
    text("Zum Abschalten das Topic in ntfy abbestellen. Zustellung bei Doze und ohne Netz haengt von ntfy, dessen Cache und den Android-Energieeinstellungen ab.")
}

internal fun MainActivity.updates() {
    screen("App-Updates", Runnable { this.appSettings() })
    loading("Es wird nach App-Updates gesucht.")
    val started = generation
    background(MainActivity.Work {
        val release = latest()
        ui(Runnable ui@{
            if (generation != started) return@ui
            loading(false)
            text("Release " + release.optString("tag"))
            button("Update herunterladen und installieren", Runnable button@{
                if (!getPackageManager().canRequestPackageInstalls()) {
                    startActivity(
                        Intent(
                            Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES,
                            ("package:" + getPackageName()).toUri()
                        )
                    )
                    message("Installation erlauben und danach erneut waehlen")
                    return@button
                }
                loading("Das App-Update wird gerade heruntergeladen.")
                background(MainActivity.Work {
                    val file = fetch(this, release)
                    ui(Runnable ui@{
                        if (generation != started) return@ui
                        loading(false)
                        try {
                            verify(this, file)
                            val uri =
                                ("content://" + BuildConfig.APPLICATION_ID + ".updates/release-update.apk").toUri()
                            startActivity(
                                Intent(Intent.ACTION_VIEW).setDataAndType(
                                    uri,
                                    "application/vnd.android.package-archive"
                                ).addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
                            )
                        } catch (e: Exception) {
                            message(e.message)
                        }
                    })
                })
            })
        })
    })
}
