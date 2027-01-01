package dev.yoloforge.mobile

import android.view.View
import android.widget.LinearLayout
import androidx.activity.ComponentActivity
import androidx.core.view.descendants
import androidx.lifecycle.SavedStateHandle
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
class TranscriptListTest {
    @Test
    fun completeHistoryKeepsOnlyTheViewportAttachedAndUpdatesTheTailInPlace() {
        val controller = Robolectric.buildActivity(ComponentActivity::class.java).setup()
        try {
            val activity = controller.get()
            val viewport = ConversationViewport(activity)
            activity.setContentView(viewport)
            val page = LinearLayout(activity)
            val header = LinearLayout(activity)
            page.addView(header)
            viewport.scroll.addView(page)
            val list = viewport.installHistory(page, header)
            val rows = TranscriptRows(activity)
            val messages =
                List(2000) { i ->
                    JSONObject().put("id", "m$i").put("type", "user").put("text", "Prompt $i")
                }
            fun layout() {
                viewport.measure(
                    View.MeasureSpec.makeMeasureSpec(480, View.MeasureSpec.EXACTLY),
                    View.MeasureSpec.makeMeasureSpec(640, View.MeasureSpec.EXACTLY),
                )
                viewport.layout(0, 0, 480, 640)
                viewport.viewTreeObserver.dispatchOnPreDraw()
            }
            fun publish(revision: Int) {
                rows.begin()
                val renderer = OpenCodeTranscript(rows)
                messages.forEach { renderer.append(it) }
                renderer.append(
                    JSONObject().put("id", "tail").put("type", "user").put("text", "Live $revision")
                )
                renderer.finish()
                list.publish(rows)
            }
            fun prompts() = list.descendants.filterIsInstance<TranscriptPromptView>().toList()
            publish(0)
            viewport.showPreparedHistory()
            assertEquals(View.INVISIBLE, list.visibility)
            assertEquals(2001, list.keys().size)
            layout()
            assertEquals(View.VISIBLE, list.visibility)
            assertTrue(prompts().size in 2..40)
            assertTrue(prompts().last().textBlocks().contains("Live 0"))
            val unchanged = prompts().first()
            repeat(10) {
                publish(it + 1)
                layout()
                assertSame(unchanged, prompts().first())
                assertTrue(prompts().last().textBlocks().contains("Live ${it+1}"))
            }
            list.restore(TranscriptAnchors.Anchor("message/m0/0", 0), { true }) { assertTrue(it) }
            layout()
            assertTrue(prompts().first().textBlocks().contains("Prompt 0"))
            publish(11)
            layout()
            assertTrue(prompts().first().textBlocks().contains("Prompt 0"))
            list.jumpToEnd()
            layout()
            assertTrue(prompts().last().textBlocks().contains("Live 11"))
        } finally {
            controller.pause().stop().destroy()
        }
    }

    @Test
    fun inlineDataIsReferencedUntilRequestedAndStoredFilesStillRequireIntegrity() {
        val data = "data:image/png;base64,SGFsbG8="
        val message =
            JSONObject()
                .put(
                    "parts",
                    JSONArray().put(JSONObject().put("uri", data).put("mime", "image/png")),
                )
        val file = ArchiveContent.files(message).single()
        assertSame(data, (file as ArchiveContent.Inline).source)
        assertArrayEquals("Hallo".toByteArray(), ArchiveContent.bytes(file))
        assertTrue(ArchiveContent.literal(message, emptyList()).contains("SGFsbG8="))
        assertFalse(ArchiveContent.literal(message, listOf(file)).contains("SGFsbG8="))
        val documents =
            JSONObject()
                .put(
                    "parts",
                    JSONArray(
                        List(40) {
                            JSONObject()
                                .put("mime", "application/pdf")
                                .put("data", "SGFsbG8=")
                                .put("name", "a$it")
                        }
                    ),
                )
        val files = transcriptFiles(documents)
        assertEquals(40, files.size)
        val literal = ArchiveContent.literal(documents, files)
        assertFalse(literal.contains("SGFsbG8="))
        assertTrue(literal.contains("a39"))
        assertArrayEquals("Hallo".toByteArray(), ArchiveContent.bytes(files.last()))
        val stored =
            JSONObject()
                .put("status", "captured")
                .put("data", "SGFsbG8=")
                .put("sha256", "wrong")
                .put("inlineSource", data)
                .put("offset", 22)
        assertThrows(Exception::class.java) { ArchiveContent.bytes(stored) }
    }

    @Test
    fun closingReleasesArchivedDataWithoutForgettingTheReadingPosition() {
        val model = ConversationViewModel(SavedStateHandle())
        val chat = model.history("chat")
        val intent = model.intentHistory("intent")
        model.remember("intent", ChatViewportState("row", -10, false, 430, emptySet()))
        model.release(chat, null)
        model.release(intent.reader, intent)
        assertNotSame(chat, model.history("chat"))
        assertNotSame(intent, model.intentHistory("intent"))
        assertEquals("row", model.activate("intent").anchor)
    }
}
