package dev.yoloforge.mobile

import android.app.ActivityManager
import android.app.Application
import android.app.ApplicationExitInfo
import android.content.Context
import androidx.test.core.app.ApplicationProvider
import java.io.ByteArrayInputStream
import java.io.IOException
import java.io.InputStream
import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.shadows.ShadowActivityManager.ApplicationExitInfoBuilder

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [30, 35], application = Application::class)
class AndroidProcessExitsTest {
    private val context
        get() = ApplicationProvider.getApplicationContext<Context>()

    @Test
    fun androidRecoversNativeExitMetadataWithoutReadingItsProtobufOrPrivateDescription() {
        val record =
            ApplicationExitInfoBuilder.newBuilder()
                .setTimestamp(1234)
                .setProcessName(context.packageName)
                .setPid(42)
                .setReason(ApplicationExitInfo.REASON_CRASH_NATIVE)
                .setStatus(11)
                .setPss(300)
                .setRss(600)
                .setDescription("private prompt and credentials")
                .setProcessStateSummary("private-state".toByteArray())
                .setTraceInputStream(
                    object : InputStream() {
                        override fun read(): Int =
                            error("Native tombstones must not be decoded as text")
                    }
                )
                .build()
        shadowOf(context.getSystemService(ActivityManager::class.java))
            .addApplicationExitInfo(record)
        val batch = AppProcessExits.read(context, 0, "test-environment")
        val entry = batch.entries.single()
        assertEquals(1234L, batch.through)
        assertEquals(1234L, entry.time)
        assertTrue(entry.message.contains("Nativer Absturz"))
        assertTrue(entry.message.contains("Exitstatus: 11"))
        assertTrue(entry.message.contains("PSS 300 KiB; RSS 600 KiB"))
        assertFalse(entry.message.contains("private"))
        assertTrue(AppProcessExits.read(context, batch.through, "").entries.isEmpty())
    }

    @Test
    fun androidAnrTraceIsClosedAndOnlyTheMainThreadStackIsPersisted() {
        var closed = false
        val trace =
            object :
                ByteArrayInputStream(
                    ("""
                         Subject: private-subject
                         "main" prio=5 tid=1
                           at dev.yoloforge.mobile.IntentHistoryController.render(IntentHistoryController.kt:210)
                         "private-worker" prio=5 tid=2
                           at private.Worker.work(Worker.kt:1)
                     """
                         .trimIndent())
                        .toByteArray()
                ) {
                override fun close() {
                    closed = true
                    super.close()
                }
            }
        val record =
            ApplicationExitInfoBuilder.newBuilder()
                .setTimestamp(12)
                .setProcessName(context.packageName)
                .setReason(ApplicationExitInfo.REASON_ANR)
                .setTraceInputStream(trace)
                .build()
        shadowOf(context.getSystemService(ActivityManager::class.java))
            .addApplicationExitInfo(record)
        val message = AppProcessExits.read(context, 0, "test").entries.single().message
        assertTrue(closed)
        assertTrue(message.contains("IntentHistoryController.kt:210"))
        assertFalse(message.contains("private"))
    }

    @Test
    fun missingOrUnreadableAnrTraceDoesNotDiscardTheAndroidTerminationReason() {
        for ((index, failure) in
            listOf(IOException("private-io"), SecurityException("private-permission"))
                .withIndex()) {
            val trace =
                object : InputStream() {
                    override fun read(): Int = throw failure
                }
            val record =
                ApplicationExitInfoBuilder.newBuilder()
                    .setTimestamp(index + 1L)
                    .setProcessName(context.packageName)
                    .setReason(ApplicationExitInfo.REASON_ANR)
                    .setTraceInputStream(trace)
                    .build()
            shadowOf(context.getSystemService(ActivityManager::class.java))
                .addApplicationExitInfo(record)
        }
        val entries = AppProcessExits.read(context, 0, "test").entries
        assertEquals(2, entries.size)
        assertTrue(entries.all { it.message.contains("App reagiert nicht (ANR)") })
        assertTrue(entries.none { it.message.contains("private") })
    }

    @Test
    @Config(sdk = [29])
    fun androidBeforeApi30DoesNotCallTheUnavailableHistoryApi() {
        val batch = AppProcessExits.read(context, 42, "test")
        assertEquals(42L, batch.through)
        assertTrue(batch.entries.isEmpty())
    }
}
