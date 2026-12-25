package dev.yoloforge.mobile

import android.app.Instrumentation
import android.content.Context
import android.widget.LinearLayout
import androidx.test.platform.app.InstrumentationRegistry
import java.util.HashSet
import org.json.JSONException
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test


class OpenCodeHandoffTest {
    @Test
    fun showsStatusAndNoteWithoutInternalDetails() {
        val question = JSONObject(
            """
            {"state":"answered","orchestration_note":"Runner sichert den Review-Snapshot.",
             "external":{"kind":"permission","payload":{"action":"factory_handoff",
               "resources":["call_native"],"source":{"id":"call_native","type":"tool"}}},
             "answer":{"decision":"once"}}
            
            """.trimIndent()
        )
        val instrumentation = InstrumentationRegistry.getInstrumentation()
        instrumentation.runOnMainSync(Runnable {
            val context = instrumentation.getTargetContext()
            val transcript = LinearLayout(context)
            val expanded = HashSet<String>()
            OpenCodeTranscript(transcript, null, expanded).factoryControl("handoff", question)

            var block = transcript.getChildAt(0) as TranscriptHandoffView
            assertEquals(2, block.textBlocks().size.toLong())
            assertEquals(
                context.getString(R.string.open_code_handoff_requested),
                block.textBlocks().get(0)
            )
            assertEquals(FactoryStyle.PETROL.toLong(), block.previewLines().get(0).color().toLong())
            assertEquals("Runner sichert den Review-Snapshot.", block.textBlocks().get(1))
            assertTrue(expanded.isEmpty())

            transcript.removeAllViews()
            val command = JSONObject()
            try {
                command.put("state", "succeeded")
                command.put("agent_spec", JSONObject().put("role", "implementer"))
            } catch (e: JSONException) {
                throw AssertionError(e)
            }
            OpenCodeTranscript(transcript, null, expanded).factoryControl(
                "handoff",
                question,
                command,
                true
            )
            block = transcript.getChildAt(0) as TranscriptHandoffView
            assertEquals(1, block.textBlocks().size.toLong())
            assertTrue(block.textBlocks().get(0).contains("Reviewer"))

        })
    }
}

