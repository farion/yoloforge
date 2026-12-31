package dev.yoloforge.mobile

import java.io.StringWriter
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import org.junit.Assert.*
import org.junit.Test

class AppCrashHandlerTest {
    @Test
    fun crashIsPersistedBeforeDelegationAndExportedAfterRestart() {
        val disk = ArrayList<ComponentLog.Entry>()
        val failure = IllegalStateException("private prompt and token")
        failure.stackTrace =
            arrayOf(
                StackTraceElement(
                    "dev.yoloforge.mobile.IntentHistoryController",
                    "renderUnifiedHistory",
                    "IntentHistoryController.kt",
                    209,
                )
            )
        val thread = Thread("main")
        val handler =
            AppCrashHandler(
                Thread.UncaughtExceptionHandler { actualThread, actualFailure ->
                    assertSame(thread, actualThread)
                    assertSame(failure, actualFailure)
                    assertEquals(1, disk.size)
                },
                disk::add,
                "YoloForge 1; Android 15 (SDK 35); example device",
            )
        handler.uncaughtException(thread, failure)
        val reopened = ComponentLog()
        reopened.restoreGui(disk)
        reopened.selected = ComponentLog.GUI
        val export = StringWriter()
        reopened.export(false).writeTo(export)
        val text = export.toString()
        assertTrue(text.contains("[App-Absturz]"))
        assertTrue(text.contains("Android 15"))
        assertTrue(text.contains("java.lang.IllegalStateException"))
        assertTrue(text.contains("IntentHistoryController.kt:209"))
        assertFalse(text.contains("private prompt"))
        assertFalse(text.contains("token"))
    }

    @Test
    fun failedPersistenceStillDelegatesTheOriginalError() {
        val original = OutOfMemoryError("private allocation")
        var delegated = false
        val handler =
            AppCrashHandler(
                Thread.UncaughtExceptionHandler { _, failure ->
                    assertSame(original, failure)
                    delegated = true
                },
                { throw IllegalStateException("disk unavailable") },
                "environment",
            )
        handler.uncaughtException(Thread("worker"), original)
        assertTrue(delegated)
    }

    @Test
    fun backgroundFailureUsesNoUiOrAsynchronousQueue() {
        val saved = CountDownLatch(1)
        var writer: Thread? = null
        val handler =
            AppCrashHandler(
                Thread.UncaughtExceptionHandler { thread, _ ->
                    assertEquals(0L, saved.count)
                    assertSame(thread, writer)
                },
                {
                    writer = Thread.currentThread()
                    saved.countDown()
                },
                "environment",
            )
        val worker = Thread {
            handler.uncaughtException(Thread.currentThread(), IllegalArgumentException())
        }
        worker.start()
        worker.join(2000)
        assertFalse(worker.isAlive)
        assertTrue(saved.await(0, TimeUnit.MILLISECONDS))
        assertSame(worker, writer)
    }

    @Test
    fun repeatedFailuresWriteOneReportButAlwaysReachAndroid() {
        var writes = 0
        var delegated = 0
        val handler =
            AppCrashHandler(
                Thread.UncaughtExceptionHandler { _, _ -> delegated++ },
                { writes++ },
                "environment",
            )
        repeat(2) { handler.uncaughtException(Thread("worker"), IllegalStateException()) }
        assertEquals(1, writes)
        assertEquals(2, delegated)
    }

    @Test
    fun causeCyclesAndLargeStacksAreBoundedAndRootCauseIsPreserved() {
        val root = IllegalArgumentException("secret-root")
        val outer = IllegalStateException("secret-outer", root)
        root.initCause(outer)
        root.addSuppressed(IllegalStateException("secret-suppressed"))
        root.stackTrace =
            Array(500) {
                StackTraceElement("dev.yoloforge.mobile.LongClassName", "layout", "Layout.kt", it)
            }
        val text = AppCrashReport.format("version", Thread("secret-thread-name"), outer)
        assertTrue(text.length <= 4096)
        assertTrue(text.contains("Ursache: java.lang.IllegalArgumentException"))
        assertTrue(text.contains("Layout.kt:0"))
        assertFalse(text.contains("secret"))
    }

    @Test
    fun anonymizedExportKeepsItsExistingNoFreeTextContract() {
        val log = ComponentLog()
        log.restoreGui(
            listOf(
                ComponentLog.Entry(
                    1,
                    ComponentLog.GUI,
                    AppCrashReport.format("device", Thread("main"), RuntimeException("private")),
                    -1,
                    "log.message",
                )
            )
        )
        val export = StringWriter()
        log.export(true).writeTo(export)
        assertEquals("[GUI]  log.message\n", export.toString())
    }
}
