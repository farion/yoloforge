package dev.yoloforge.mobile

import android.content.Context
import android.widget.LinearLayout
import androidx.test.core.app.ApplicationProvider
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
class TranscriptReasoningRenderTest {
    private fun message(vararg parts: JSONObject) =
        JSONObject().put("type", "assistant").put("content", JSONArray(parts))

    private fun reasoning(text: String = "**Checking median wording**") =
        JSONObject()
            .put("type", "reasoning")
            .put("text", text)
            .put("native", JSONObject().put("reasoningEncryptedContent", "synthetic-ciphertext"))
            .put("time", JSONObject().put("created", 10).put("completed", 12))

    @Test
    fun onlyReadableReasoningAtTheTailIsRenderedWithoutChangingTheArchive() {
        val context = ApplicationProvider.getApplicationContext<Context>()
        val answer = JSONObject().put("type", "text").put("text", "Antwort")
        val tool = JSONObject().put("type", "tool").put("name", "read")
        val cases =
            listOf(
                listOf(message(reasoning())) to true,
                listOf(message(reasoning(""))) to false,
                listOf(message(reasoning("   "))) to false,
                listOf(message(reasoning(), answer)) to false,
                listOf(message(answer, reasoning())) to true,
                listOf(message(reasoning(), tool)) to false,
                listOf(message(tool, reasoning())) to true,
                listOf(message(reasoning()), message(answer)) to false,
                listOf(message(reasoning()), message(reasoning())) to true,
                listOf(message(reasoning(), reasoning(""))) to true,
                listOf(message(reasoning()), message(reasoning(""))) to true,
                listOf(message(reasoning()).put("error", JSONObject().put("message", "Failed"))) to
                    false,
            )
        for ((messages, visible) in cases) {
            val originals = messages.map { it.toString() }
            val rows = LinearLayout(context)
            val renderer = OpenCodeTranscript(rows)
            messages.forEach { renderer.append(it) }
            renderer.finish()
            val text =
                TranscriptPreviewCollector.lines(rows, Int.MAX_VALUE).joinToString("\n") { it.text }
            assertEquals(text, visible, text.contains("Checking median wording"))
            for (hidden in
                listOf(
                    "synthetic-ciphertext",
                    "reasoningEncryptedContent",
                    "Überlege",
                    "\"type\"",
                )) assertFalse(text, text.contains(hidden))
            assertEquals(originals, messages.map { it.toString() })
        }
    }

    @Test
    fun hiddenReasoningDoesNotSplitToolGroups() {
        val context = ApplicationProvider.getApplicationContext<Context>()
        val rows = LinearLayout(context)
        val renderer = OpenCodeTranscript(rows)
        renderer.append(message(JSONObject().put("type", "tool").put("name", "read")))
        renderer.append(message(reasoning()))
        renderer.append(message(JSONObject().put("type", "tool").put("name", "grep")))
        renderer.finish()
        assertEquals(1, rows.childCount)
        val group = rows.getChildAt(0) as TranscriptDisclosure
        assertTrue(group.state().caption.text.contains("2"))
    }
}
