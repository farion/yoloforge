package dev.yoloforge.mobile

import android.app.ActivityManager
import android.app.ApplicationExitInfo
import android.content.Context
import android.os.Build
import java.io.InputStream

internal data class AppProcessExit(
    val time: Long,
    val reason: Int,
    val status: Int,
    val pssKb: Long,
    val rssKb: Long,
    val mainFrames: () -> List<String> = { emptyList() },
)

internal data class AppExitImport(val through: Long, val entries: List<ComponentLog.Entry>)

/** Recover Android's own termination records, including deaths that cannot run a Java handler. */
internal object AppProcessExits {
    fun read(context: Context, after: Long, environment: String): AppExitImport {
        if (Build.VERSION.SDK_INT < 30) return AppExitImport(after, emptyList())
        val manager = context.getSystemService(ActivityManager::class.java)
        val records =
            manager.getHistoricalProcessExitReasons(context.packageName, 0, 32).map { exit ->
                AppProcessExit(exit.timestamp, exit.reason, exit.status, exit.pss, exit.rss) {
                    // Native crash streams are protobuf tombstones, not ANR text.
                    if (exit.reason != ApplicationExitInfo.REASON_ANR) emptyList()
                    else
                        try {
                            exit.traceInputStream?.use(AppExitTrace::mainFrames).orEmpty()
                        } catch (_: java.io.IOException) {
                            emptyList()
                        } catch (_: SecurityException) {
                            emptyList()
                        }
                }
            }
        return prepare(after, records, environment)
    }

    fun prepare(after: Long, records: List<AppProcessExit>, environment: String): AppExitImport {
        val fresh = records.filter { it.time > after }.sortedBy { it.time }
        val entries =
            fresh.mapNotNull { exit ->
                val reason =
                    when (exit.reason) {
                        ApplicationExitInfo.REASON_EXIT_SELF,
                        ApplicationExitInfo.REASON_USER_REQUESTED,
                        ApplicationExitInfo.REASON_USER_STOPPED,
                        ApplicationExitInfo.REASON_PERMISSION_CHANGE,
                        ApplicationExitInfo.REASON_PACKAGE_STATE_CHANGE,
                        ApplicationExitInfo.REASON_PACKAGE_UPDATED -> return@mapNotNull null
                        ApplicationExitInfo.REASON_CRASH -> "Java-/Kotlin-Absturz"
                        ApplicationExitInfo.REASON_CRASH_NATIVE -> "Nativer Absturz"
                        ApplicationExitInfo.REASON_ANR -> "App reagiert nicht (ANR)"
                        ApplicationExitInfo.REASON_LOW_MEMORY ->
                            "Von Android wegen Speichermangel beendet"
                        ApplicationExitInfo.REASON_EXCESSIVE_RESOURCE_USAGE ->
                            "Übermäßiger Ressourcenverbrauch"
                        ApplicationExitInfo.REASON_INITIALIZATION_FAILURE ->
                            "Initialisierung fehlgeschlagen"
                        ApplicationExitInfo.REASON_DEPENDENCY_DIED -> "Abhängiger Prozess beendet"
                        ApplicationExitInfo.REASON_SIGNALED -> "Durch Signal beendet"
                        else -> "Android-Grundcode ${exit.reason}"
                    }
                val text = buildString {
                    append("[Android-Prozessende]\nErfasst mit ").append(environment)
                    append("\nGrund: ").append(reason).append(" (").append(exit.reason).append(')')
                    append("\nExitstatus: ").append(exit.status)
                    append("\nSpeicher beim Prozessende: PSS ").append(exit.pssKb)
                    append(" KiB; RSS ").append(exit.rssKb).append(" KiB")
                    if (exit.reason == ApplicationExitInfo.REASON_ANR) {
                        for (frame in exit.mainFrames().take(24)) append("\n  at ").append(frame)
                    }
                }
                ComponentLog.Entry(
                    exit.time,
                    ComponentLog.GUI,
                    AppLogPrivacy.clean(text),
                    0,
                    "log.message",
                )
            }
        return AppExitImport(fresh.lastOrNull()?.time ?: after, entries)
    }
}

/**
 * ANR dumps contain private thread names, descriptions and messages: retain main-thread code
 * locations only.
 */
internal object AppExitTrace {
    private const val BYTES = 64 * 1024
    private val frame =
        Regex(
            """^\s*at ([A-Za-z_$][A-Za-z0-9_$.]*\.[A-Za-z_$<>][A-Za-z0-9_$<>]*\((?:[A-Za-z0-9_$.-]+\.(?:java|kt):[0-9]+|Native [Mm]ethod|Unknown Source)\))(?:\s+.*)?$"""
        )

    fun mainFrames(input: InputStream): List<String> {
        val bytes = ByteArray(BYTES)
        var length = 0
        while (length < bytes.size) {
            val read = input.read(bytes, length, bytes.size - length)
            if (read <= 0) break
            length += read
        }
        val result = ArrayList<String>()
        var main = false
        for (line in String(bytes, 0, length, Charsets.UTF_8).lineSequence()) {
            if (line.startsWith('"')) {
                if (main) break
                main = line == "\"main\"" || line.startsWith("\"main\" ")
            } else if (main) {
                frame.matchEntire(line)?.let { result.add(it.groupValues[1]) }
                if (result.size == 24) break
            }
        }
        return result
    }
}
