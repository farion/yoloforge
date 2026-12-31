package dev.yoloforge.mobile

import android.view.View
import android.view.ViewGroup
import android.widget.Button
import android.widget.LinearLayout
import android.widget.TextView
import androidx.test.platform.app.InstrumentationRegistry
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class OpenCodeFileReadTest {
    @Test
    fun marksOnlyNativeFileReadAndKeepsItsSourceText() {
        val file =
            "Read file project_sync.rs, lines 25-26\n25:         }\n26:         assert!(ready);"
        val directory = "Read directory crates, entries 1-2\nfactory-core/"
        val patch = "Success. Updated the following files:\nM project_sync.rs"
        val message =
            JSONObject()
                .put("type", "assistant")
                .put(
                    "content",
                    JSONArray()
                        .put(OpenCodeFileReadTest.tool("read", file))
                        .put(OpenCodeFileReadTest.tool("read", directory))
                        .put(OpenCodeFileReadTest.tool("patch", patch))
                        .put(OpenCodeFileReadTest.tool("shell", file)),
                )
        val instrumentation = InstrumentationRegistry.getInstrumentation()
        instrumentation.runOnMainSync({
            val context = instrumentation.getTargetContext()
            val transcript = LinearLayout(context)
            val renderer = OpenCodeTranscript(transcript)
            renderer.append(message, "reads")
            renderer.finish()
            ((transcript.getChildAt(0) as LinearLayout).getChildAt(0) as Button).performClick()

            assertEquals(
                1,
                OpenCodeFileReadTest.countText(
                        transcript,
                        context.getString(R.string.open_code_file_read),
                    )
                    .toLong(),
            )
            assertEquals(2, OpenCodeFileReadTest.countText(transcript, file).toLong())
            assertEquals(1, OpenCodeFileReadTest.countText(transcript, directory).toLong())
            assertEquals(1, OpenCodeFileReadTest.countText(transcript, patch).toLong())
        })
    }

    companion object {
        private fun tool(name: String?, text: String?): JSONObject {
            return JSONObject()
                .put("type", "tool")
                .put("name", name)
                .put(
                    "state",
                    JSONObject()
                        .put("status", "completed")
                        .put(
                            "content",
                            JSONArray().put(JSONObject().put("type", "text").put("text", text)),
                        ),
                )
        }

        private fun countText(view: View?, text: String): Int {
            if (view is ToolCardView)
                return view.textBlocks().stream().filter { value -> text == value }.count().toInt()
            if (view is TextView) return if (text.contentEquals(view.getText())) 1 else 0
            var count = 0
            if (view is ViewGroup)
                for (i in 0..<view.getChildCount()) count +=
                    OpenCodeFileReadTest.countText(view.getChildAt(i), text)
            return count
        }
    }
}
