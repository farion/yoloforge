package dev.yoloforge.mobile

import android.app.Application
import android.app.NotificationManager
import android.os.Build
import android.os.Process
import kotlin.system.exitProcess

class YoloApplication : Application() {
    internal val appLogs by lazy { AppLogStore(this) }
    private var exitsRead = false
    private val diagnosticsEnvironment: String
        get() =
            "YoloForge ${BuildConfig.VERSION_NAME}; Android ${Build.VERSION.RELEASE} (SDK ${Build.VERSION.SDK_INT}); " +
                "${Build.MANUFACTURER} ${Build.MODEL}"

    /**
     * Called on the existing serial log queue, once per process, independently of any open screen.
     */
    internal fun loadAppLogs(): List<ComponentLog.Entry> {
        if (!exitsRead) {
            exitsRead = true
            try {
                appLogs.importProcessExits { after ->
                    AppProcessExits.read(this, after, diagnosticsEnvironment)
                }
            } catch (failure: Exception) {
                appLogs.append(
                    ComponentLog.Entry(
                        System.currentTimeMillis(),
                        ComponentLog.GUI,
                        "Android-Prozessberichte konnten nicht gelesen werden (${failure.javaClass.simpleName}).",
                        0,
                        "log.message",
                    )
                )
            }
        }
        return appLogs.load()
    }

    override fun onCreate() {
        super.onCreate()
        val previous =
            Thread.getDefaultUncaughtExceptionHandler()
                ?: Thread.UncaughtExceptionHandler { _, _ ->
                    Process.killProcess(Process.myPid())
                    exitProcess(10)
                }
        if (previous !is AppCrashHandler) {
            Thread.setDefaultUncaughtExceptionHandler(
                AppCrashHandler(previous, { appLogs.append(it) }, diagnosticsEnvironment)
            )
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
