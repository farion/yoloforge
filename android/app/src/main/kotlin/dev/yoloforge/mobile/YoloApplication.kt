package dev.yoloforge.mobile

import android.app.Application
import android.app.NotificationManager
import android.os.Build
import android.os.Process
import kotlin.system.exitProcess

class YoloApplication : Application() {
    internal val appLogs by lazy { AppLogStore(this) }

    override fun onCreate() {
        super.onCreate()
        val previous = Thread.getDefaultUncaughtExceptionHandler()
            ?: Thread.UncaughtExceptionHandler { _, _ ->
                Process.killProcess(Process.myPid())
                exitProcess(10)
            }
        if (previous !is AppCrashHandler) {
            Thread.setDefaultUncaughtExceptionHandler(AppCrashHandler(previous, { appLogs.append(it) },
                "YoloForge ${BuildConfig.VERSION_NAME}; Android ${Build.VERSION.RELEASE} (SDK ${Build.VERSION.SDK_INT}); " +
                    "${Build.MANUFACTURER} ${Build.MODEL}"))
        }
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
