package dev.yoloforge.mobile

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.IBinder
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.runInterruptible
import org.json.JSONObject

/** Optional data-sync notification; never a prerequisite for chats or delivery. */
class EventService : Service() {
    private val serviceScope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    private lateinit var notifications: NotificationManager

    override fun onCreate() {
        super.onCreate()
        notifications = getSystemService(NotificationManager::class.java)
        notifications.createNotificationChannel(
            NotificationChannel("connection", "Factory-Verbindung", NotificationManager.IMPORTANCE_LOW),
        )
        val running = activityNote("Verbindungsaufbau …")
        if (Build.VERSION.SDK_INT >= 29) {
            startForeground(1, running, ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC)
        } else {
            startForeground(1, running)
        }
        val source = AgentNotificationRepository(Vault(this))
        serviceScope.launch {
            while (isActive) {
                val observation = runInterruptible(Dispatchers.IO) { source.read() }
                if (!isActive) return@launch
                if (observation is AgentNotificationState.Stop) {
                    stopForeground(STOP_FOREGROUND_REMOVE)
                    stopSelf()
                    return@launch
                }
                notifications.notify(1, activityNote(observation.caption))
                delay(15_000)
            }
        }
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int = START_NOT_STICKY
    override fun onBind(intent: Intent?): IBinder? = null

    override fun onDestroy() {
        serviceScope.cancel()
        super.onDestroy()
    }

    override fun onTimeout(startId: Int, fgsType: Int) {
        serviceScope.cancel()
        stopForeground(STOP_FOREGROUND_REMOVE)
        stopSelf()
    }

    private fun activityNote(value: String): Notification =
        Notification.Builder(this, "connection")
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle("YoloForge · Agentenstatus")
            .setContentText(value)
            .setOnlyAlertOnce(true)
            .setVisibility(Notification.VISIBILITY_PRIVATE)
            .setOngoing(true)
            .setContentIntent(
                PendingIntent.getActivity(
                    this, 0,
                    Intent(this, MainActivity::class.java)
                        .setFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP),
                    PendingIntent.FLAG_IMMUTABLE,
                ),
            ).build()

    companion object {
        @JvmStatic
        fun agentCount(snapshot: JSONObject): Int = AgentActivity.count(snapshot)
    }
}
