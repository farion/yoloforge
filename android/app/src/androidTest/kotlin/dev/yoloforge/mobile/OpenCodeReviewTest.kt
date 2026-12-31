package dev.yoloforge.mobile

import android.view.View
import android.view.ViewGroup
import android.widget.LinearLayout
import android.widget.TextView
import androidx.test.platform.app.InstrumentationRegistry
import java.util.ArrayList
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class OpenCodeReviewTest {
    @Test
    fun showsRecognizedDecisionsOnceAndKeepsOtherReplies() {
        val approval = "{\"action\":\"approve\"}"
        val approve = OpenCodeReviewTest.reply(approval)
        val rework =
            OpenCodeReviewTest.reply(
                "{\"action\":\"rework\",\"problem\":\"Draft lost\",",
                "\"evidence\":\"Closing clears it\",\"followup\":\"Keep the draft\"}",
            )
        val invalid =
            JSONObject()
                .put("type", "assistant")
                .put("finish", "stop")
                .put("text", "{\"action\":\"approve\",\"extra\":\"Keep this\"}")
        val interrupted = JSONObject(approve.toString()).put("finish", "length")
        val reviewer = JSONObject().put("role", "reviewer")
        val implementer = JSONObject().put("role", "implementer")
        val instrumentation = InstrumentationRegistry.getInstrumentation()
        instrumentation.runOnMainSync({
            val context = instrumentation.getTargetContext()
            val rows = LinearLayout(context)
            val transcript = OpenCodeTranscript(rows, reviewer)
            transcript.append(approve)
            transcript.append(rework)
            val text = ArrayList<String>()
            OpenCodeReviewTest.collect(rows, text)
            assertEquals(
                mutableListOf<String>(
                    context.getString(R.string.phase_approved),
                    context.getString(R.string.open_code_review_rework),
                    "Draft lost",
                    context.getString(R.string.open_code_review_evidence, "Closing clears it"),
                    context.getString(R.string.open_code_review_followup, "Keep the draft"),
                ),
                text,
            )

            rows.removeAllViews()
            transcript.append(invalid)
            transcript.append(interrupted)
            OpenCodeTranscript(rows, implementer).append(approve)
            text.clear()
            OpenCodeReviewTest.collect(rows, text)
            assertEquals(mutableListOf<String>(invalid.optString("text"), approval, approval), text)
        })
    }

    companion object {
        private fun reply(vararg texts: String?): JSONObject {
            val content = JSONArray()
            for (text in texts) content.put(JSONObject().put("type", "text").put("text", text))
            return JSONObject()
                .put("type", "assistant")
                .put("finish", "stop")
                .put("content", content)
        }

        private fun collect(view: View?, text: MutableList<String>) {
            if (view is TranscriptPanelView) {
                view
                    .textBlocks()
                    .stream()
                    .filter { value: String? -> !requireNotNull(value).isBlank() }
                    .forEach { e: String? -> text.add(requireNotNull(e)) }
                return
            }
            if (view is TranscriptRichTextView) {
                view
                    .textBlocks()
                    .stream()
                    .filter { value: String? -> !requireNotNull(value).isBlank() }
                    .forEach { e: String? -> text.add(requireNotNull(e)) }
                return
            }
            if (view is TextView && !view.getText().toString().isBlank())
                text.add(view.getText().toString())
            if (view is ViewGroup)
                for (i in 0..<view.getChildCount()) OpenCodeReviewTest.collect(
                    view.getChildAt(i),
                    text,
                )
        }
    }
}
