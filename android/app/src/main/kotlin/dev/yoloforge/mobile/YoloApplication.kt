package dev.yoloforge.mobile

import android.app.Application
import android.app.NotificationManager
import android.util.Log

class YoloApplication : Application() {
    override fun onCreate() {
        super.onCreate()
        // Retire only old notification state; credentials, outbox and drafts remain intact.
        try {
            val vault = Vault(this)
            val credentials = vault.get("credentials")
            if (credentials != null && credentials.has("push_login")) {
                credentials.remove("push_login")
                vault.put("credentials", credentials)
            }
            vault.put("inbox-push-enabled", null)
            vault.put("inbox-push-binding", null)
        } catch (failure: Exception) {
            Log.w("YoloForge", "Could not clear retired push settings", failure)
        }
        deleteSharedPreferences("events")
        val notifications = getSystemService(NotificationManager::class.java)
        for (entry in notifications.activeNotifications) {
            if (entry.tag != null && (entry.tag.startsWith("inbox-push:") || entry.id == 2)) {
                notifications.cancel(entry.tag, entry.id)
            }
        }
        notifications.deleteNotificationChannel("questions")
        notifications.deleteNotificationChannel("inbox")
    }
}
