package dev.yoloforge.mobile

import android.app.Application
import android.app.NotificationManager

class YoloApplication : Application() {
    internal val appLogs by lazy { AppLogStore(this) }

    override fun onCreate() {
        super.onCreate()
        // Local documents are imported only at the Vault boundary. Application
        // startup never strips credential fields or deletes historical preferences.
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
