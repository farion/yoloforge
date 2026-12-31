package dev.yoloforge.mobile

import android.util.Base64
import android.widget.TextView
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith

@RunWith(AndroidJUnit4::class)
class MigratedViewsTest {
    @Test
    fun spinnerIsAnIndependentDrawableAndNeverModifiesCopiedText() {
        val instrumentation = InstrumentationRegistry.getInstrumentation()
        instrumentation.runOnMainSync {
            val host =
                TextView(instrumentation.targetContext).apply {
                    text = "tool command\nsecond line"
                    setTextIsSelectable(true)
                }
            OpenCodeRowActivity.set(host, true)
            assertTrue(OpenCodeRowActivity.active(host))
            assertEquals("tool command\nsecond line", host.text.toString())
            assertTrue(host.compoundDrawablesRelative[0].bounds.width() > 0)
            OpenCodeRowActivity.set(host, false)
            assertFalse(OpenCodeRowActivity.active(host))
            assertNull(host.compoundDrawablesRelative[0])
            assertEquals(0, host.compoundDrawablePadding)
            assertTrue(host.isTextSelectable)
        }
    }

    @Test
    fun phaseSelectionClearsVisibilityWhenThereAreNoEntries() {
        val instrumentation = InstrumentationRegistry.getInstrumentation()
        instrumentation.runOnMainSync {
            val context = instrumentation.targetContext
            val status = PhaseStatusState().apply { show("Bereit", FactoryStyle.GREEN) }
            val phase = PhaseSelectorView(context, status)
            phase.render(
                listOf(
                    PhaseSelectorView.Entry(
                        "Intent",
                        R.drawable.ic_lightbulb,
                        FactoryStyle.BLUE,
                        true,
                        {},
                        emptyList(),
                    )
                )
            )
            assertTrue(phase.textBlocks().contains("Ansicht auswählen: Intent"))
            phase.render(emptyList())
            assertEquals(listOf("Bereit"), phase.textBlocks())
        }
    }

    @Test
    fun archiveInlineBytesAndRedactionKeepTheSameWireContracts() {
        val data = Base64.encodeToString(byteArrayOf(0, 1, 2, -1), Base64.NO_WRAP)
        val message =
            JSONObject()
                .put(
                    "parts",
                    JSONArray()
                        .put(
                            JSONObject()
                                .put("name", "../a.bin")
                                .put("mime", "application/octet-stream")
                                .put("uri", "data:application/octet-stream;base64,$data")
                        ),
                )
        val files = ArchiveContent.files(message)
        assertEquals(1, files.size)
        assertArrayEquals(byteArrayOf(0, 1, 2, -1), ArchiveContent.bytes(files.single()))
        assertTrue(ArchiveContent.render(message).contains("[Binaeranhang separat speichern]"))
        assertFalse(ArchiveContent.render(message).contains("base64,"))
        assertEquals("attachment.bin", ArchiveContent.safeName(".."))
        assertFalse(ArchiveContent.safeName("../a.bin").contains('/'))
        files.single().put("data", Base64.encodeToString(byteArrayOf(9), Base64.NO_WRAP))
        assertThrows(Exception::class.java) { ArchiveContent.bytes(files.single()) }
    }
}
