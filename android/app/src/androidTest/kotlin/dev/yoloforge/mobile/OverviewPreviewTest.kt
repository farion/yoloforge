package dev.yoloforge.mobile

import android.text.Spanned
import android.text.style.StyleSpan
import android.widget.LinearLayout
import androidx.test.platform.app.InstrumentationRegistry
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class OverviewPreviewTest {
    @Test
    fun showsRunningToolsInTheCollapsedGroupAndPreviewButNotAfterCompletion() {
        val reply =
            JSONObject(
                """
                {"type":"assistant","parts":[{"type":"tool","name":"bash",
                    "state":{"status":"running","input":{"command":"bash .factory/validate.sh"}}}]}
                
                """
                    .trimIndent()
            )
        val instrumentation = InstrumentationRegistry.getInstrumentation()
        instrumentation.runOnMainSync({
            val transcript = LinearLayout(instrumentation.getTargetContext())
            val renderer = OpenCodeTranscript(transcript)
            renderer.append(reply, "reply")
            renderer.finish()
            val group = transcript.getChildAt(0) as TranscriptDisclosure
            assertTrue(group.state().working)
            assertTrue(TranscriptPreviewCollector.lines(transcript).get(0).active)
            group.toggle()
            val details = group.getChildAt(1) as LinearLayout
            val tool = details.getChildAt(0) as ToolCardView
            assertTrue(tool.previewLines().get(0).active)
        })
        reply
            .getJSONArray("parts")
            .getJSONObject(0)
            .getJSONObject("state")
            .put("status", "completed")
        instrumentation.runOnMainSync({
            val transcript = LinearLayout(instrumentation.getTargetContext())
            val renderer = OpenCodeTranscript(transcript)
            renderer.append(reply, "reply")
            renderer.finish()
            assertFalse(TranscriptPreviewCollector.lines(transcript).get(0).active)
        })
    }

    @Test
    fun takesOnlyVisibleRenderedLinesAndKeepsFormatting() {
        val prompt = JSONObject().put("type", "user").put("text", "Older prompt")
        val reply =
            JSONObject(
                """
                {"type":"assistant","parts":[
                    {"type":"tool","name":"shell","state":{"output":"Hidden tool output"}},
                    {"type":"text","text":"**Rendered emphasis**\n\nLast line"}]}
                
                """
                    .trimIndent()
            )
        val instrumentation = InstrumentationRegistry.getInstrumentation()
        instrumentation.runOnMainSync({
            val transcript = LinearLayout(instrumentation.getTargetContext())
            val renderer = OpenCodeTranscript(transcript)
            renderer.append(prompt, "prompt")
            renderer.append(reply, "reply")
            renderer.finish()

            val lines = TranscriptPreviewCollector.lines(transcript)
            assertEquals(3, lines.size.toLong())
            assertEquals("1 Befehl", lines.get(0).text.toString())
            assertEquals("Rendered emphasis", lines.get(1).text.toString())
            assertEquals("Last line", lines.get(2).text.toString())
            assertEquals(
                1,
                (lines.get(1).text as Spanned)
                    .getSpans<StyleSpan>(0, 17, StyleSpan::class.java)
                    .size
                    .toLong(),
            )
        })
    }
}
