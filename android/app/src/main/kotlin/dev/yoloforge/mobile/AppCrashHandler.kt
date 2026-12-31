package dev.yoloforge.mobile

import java.util.Collections
import java.util.IdentityHashMap
import java.util.concurrent.atomic.AtomicBoolean

/** Synchronous last-chance write to the existing app log, not to an Activity or its queue. */
internal class AppCrashHandler(
    private val previous: Thread.UncaughtExceptionHandler,
    private val persist: (ComponentLog.Entry) -> Unit,
    private val environment: String,
) : Thread.UncaughtExceptionHandler {
    private val recording = AtomicBoolean()

    override fun uncaughtException(thread: Thread, failure: Throwable) {
        try {
            if (recording.compareAndSet(false, true)) {
                persist(
                    ComponentLog.Entry(
                        System.currentTimeMillis(),
                        ComponentLog.GUI,
                        AppCrashReport.format(environment, thread, failure),
                        0,
                        "log.message",
                    )
                )
            }
        } catch (_: Throwable) {
            // A full disk, unavailable database or exhausted heap must never replace
            // the original crash or prevent Android's normal crash handling.
        } finally {
            previous.uncaughtException(thread, failure)
        }
    }
}

/**
 * Exception messages and thread names can contain credentials or prompt text. Keep technical
 * identities and source locations instead, before persistence/export.
 */
internal object AppCrashReport {
    private const val LIMIT = 4096
    private const val EXCEPTIONS = 8
    private const val FRAMES = 24

    fun format(environment: String, thread: Thread, failure: Throwable): String {
        val seen = Collections.newSetFromMap(IdentityHashMap<Throwable, Boolean>())
        val causes = ArrayList<Throwable>()
        var current: Throwable? = failure
        while (current != null && causes.size < EXCEPTIONS && seen.add(current)) {
            causes.add(current)
            current = current.cause
        }
        val text = StringBuilder("[App-Absturz]\n")
        text.append(environment).append('\n')
        text.append("Thread: ").append(if (thread.name == "main") "main" else "worker").append('\n')
        text.append("Ausnahme: ").append(failure.javaClass.name).append('\n')
        // Put the deepest cause first so a long outer stack cannot evict it.
        for (cause in causes.asReversed()) {
            if (text.length >= LIMIT) break
            text.append("Ursache: ").append(cause.javaClass.name).append('\n')
            for (frame in cause.stackTrace.take(FRAMES)) {
                text.append("  at ").append(frame).append('\n')
                if (text.length >= LIMIT) break
            }
            if (cause.stackTrace.size > FRAMES) text.append("  … weitere Frames\n")
            if (cause.suppressed.isNotEmpty()) {
                text
                    .append("Unterdrückte Ausnahmen: ")
                    .append(cause.suppressed.take(EXCEPTIONS).joinToString { it.javaClass.name })
                    .append('\n')
            }
        }
        val report =
            if (text.length <= LIMIT) text.toString()
            else text.substring(0, LIMIT - 20) + "\n… Bericht gekürzt."
        return AppLogPrivacy.clean(report)
    }
}
