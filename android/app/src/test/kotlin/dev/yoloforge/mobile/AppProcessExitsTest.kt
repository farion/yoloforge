package dev.yoloforge.mobile

import android.app.ApplicationExitInfo
import java.io.ByteArrayInputStream
import java.io.StringWriter
import org.junit.Assert.*
import org.junit.Test

class AppProcessExitsTest {
    private fun exit(time: Long, reason: Int, frames: () -> List<String> = { emptyList() }) =
        AppProcessExit(time, reason, 11, 1200, 2400, frames)

    @Test
    fun nativeCrashesAnrsAndMemoryKillsSurviveWithoutTheJavaCrashHandler() {
        val records =
            listOf(
                exit(30, ApplicationExitInfo.REASON_LOW_MEMORY),
                exit(10, ApplicationExitInfo.REASON_CRASH_NATIVE) {
                    error("Do not decode native protobuf as text")
                },
                exit(20, ApplicationExitInfo.REASON_ANR) {
                    listOf(
                        "dev.yoloforge.mobile.IntentHistoryController.render(IntentHistoryController.kt:210)"
                    )
                },
            )
        val batch = AppProcessExits.prepare(0, records, "YoloForge test; Android test")
        assertEquals(30L, batch.through)
        assertEquals(listOf(10L, 20L, 30L), batch.entries.map { it.time })
        val log = ComponentLog()
        log.restoreGui(batch.entries)
        log.selected = ComponentLog.GUI
        val text = StringWriter().also { log.export(false).writeTo(it) }.toString()
        assertTrue(text.contains("[Android-Prozessende]"))
        assertTrue(text.contains("Nativer Absturz"))
        assertTrue(text.contains("App reagiert nicht (ANR)"))
        assertTrue(text.contains("Speichermangel"))
        assertTrue(text.contains("IntentHistoryController.kt:210"))
        assertTrue(text.contains("PSS 1200 KiB; RSS 2400 KiB"))
    }

    @Test
    fun checkpointSkipsOldExitsAndAdvancesEvenForNormalStops() {
        var reads = 0
        val records =
            listOf(
                exit(4, ApplicationExitInfo.REASON_CRASH) {
                    reads++
                    emptyList()
                },
                exit(5, ApplicationExitInfo.REASON_CRASH_NATIVE),
                exit(6, ApplicationExitInfo.REASON_USER_REQUESTED),
                exit(7, ApplicationExitInfo.REASON_EXIT_SELF),
                exit(8, ApplicationExitInfo.REASON_PACKAGE_UPDATED),
            )
        val batch = AppProcessExits.prepare(4, records, "environment")
        assertEquals(8L, batch.through)
        assertEquals(listOf(5L), batch.entries.map { it.time })
        assertEquals(0, reads)
        val restarted = AppProcessExits.prepare(batch.through, records, "environment")
        assertEquals(batch.through, restarted.through)
        assertTrue(restarted.entries.isEmpty())
        assertEquals(batch.through, AppProcessExits.prepare(batch.through, emptyList(), "").through)
    }

    @Test
    fun sameTimestampProcessesAreIncludedTogetherAndFutureReasonCodesRemainVisible() {
        val batch =
            AppProcessExits.prepare(
                4,
                listOf(exit(5, ApplicationExitInfo.REASON_CRASH_NATIVE), exit(5, 987)),
                "environment",
            )
        assertEquals(2, batch.entries.size)
        assertTrue(batch.entries.last().message.contains("Android-Grundcode 987"))
        assertEquals(5L, batch.through)
    }

    @Test
    fun anrTraceKeepsOnlyMainThreadCodeLocationsAndNoDescriptionsOrOtherThreads() {
        val dump =
            """
                Subject: private-prompt token=private-token
                "secret-worker-name" prio=5 tid=2
                  at secret.Worker.run(Worker.kt:10)
                "main" prio=5 tid=1 Native
                  | sysTid=123 state=S private-details
                  native: #00 pc 00000 /private/user/path/libsecret.so (private-symbol)
                  at android.os.MessageQueue.nativePollOnce(Native method)
                  at dev.yoloforge.mobile.IntentHistoryController.render(IntentHistoryController.kt:210)
                  at malformed private prompt
                "private-other-thread" prio=5 tid=3
                  at secret.Other.run(Other.kt:20)
            """
                .trimIndent()
        val frames = AppExitTrace.mainFrames(ByteArrayInputStream(dump.toByteArray()))
        assertEquals(
            listOf(
                "android.os.MessageQueue.nativePollOnce(Native method)",
                "dev.yoloforge.mobile.IntentHistoryController.render(IntentHistoryController.kt:210)",
            ),
            frames,
        )
        assertFalse(frames.joinToString().contains("private"))
        assertFalse(frames.joinToString().contains("secret"))
    }

    @Test
    fun traceBytesFramesAndExportMessagesAreBounded() {
        val frame = "  at dev.yoloforge.mobile.Layout.render(Layout.kt:1)\n"
        val frames =
            AppExitTrace.mainFrames(
                ByteArrayInputStream(("\"main\" prio=5\n" + frame.repeat(1000)).toByteArray())
            )
        assertEquals(24, frames.size)
        val tooLate = "x".repeat(64 * 1024) + "\n\"main\" prio=5\n$frame"
        assertTrue(AppExitTrace.mainFrames(ByteArrayInputStream(tooLate.toByteArray())).isEmpty())
        val batch =
            AppProcessExits.prepare(
                0,
                listOf(exit(1, ApplicationExitInfo.REASON_ANR) { frames }),
                "x".repeat(5000),
            )
        assertTrue(batch.entries.single().message.length <= 4096)
    }

    @Test
    fun anonymizedExportStillOmitsDeviceAndStackDetails() {
        val batch =
            AppProcessExits.prepare(
                0,
                listOf(exit(1, ApplicationExitInfo.REASON_CRASH_NATIVE)),
                "private-device",
            )
        val log = ComponentLog()
        log.restoreGui(batch.entries)
        val text = StringWriter().also { log.export(true).writeTo(it) }.toString()
        assertEquals("[GUI]  log.message\n", text)
    }
}
