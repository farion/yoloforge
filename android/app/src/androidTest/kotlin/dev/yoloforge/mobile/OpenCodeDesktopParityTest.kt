package dev.yoloforge.mobile

import android.graphics.Bitmap
import android.graphics.Canvas
import android.text.Spanned
import android.text.style.ImageSpan
import android.view.View
import android.widget.LinearLayout
import androidx.test.platform.app.InstrumentationRegistry
import org.json.JSONException
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

/** Native geometry/interaction checks for the desktop transcript contract. */
class OpenCodeDesktopParityTest {
    @Test
    fun factoryPromptsAndHandoffsUsePetrolOnOppositeEdges() {
        val question =
            OpenCodeDesktopParityTest.json(
                """
                {"id":"handoff","state":"answered","answer":{"decision":"once"},
                 "orchestration_note":"Runner secures snapshot",
                 "external":{"kind":"permission","payload":{"action":"factory_handoff"}}}
                
                """
                    .trimIndent()
            )
        val command =
            OpenCodeDesktopParityTest.json(
                """
                {"state":"accepted","agent_spec":{"role":"implementer"}}
                
                """
                    .trimIndent()
            )
        val instrumentation = InstrumentationRegistry.getInstrumentation()
        instrumentation.runOnMainSync({
            val context = instrumentation.getTargetContext()
            val rows = LinearLayout(context)
            rows.setOrientation(LinearLayout.VERTICAL)
            val transcript = OpenCodeTranscript(rows)
            transcript.factoryControl("handoff", question, command)
            val handoff = rows.getChildAt(rows.getChildCount() - 1) as TranscriptHandoffView
            assertEquals(
                context.getString(R.string.open_code_handoff_preparing, "Reviewer"),
                handoff.textBlocks().get(0),
            )
            assertEquals(FactoryStyle.PETROL.toLong(), handoff.previewLines().get(0).color.toLong())
            assertNotEquals(FactoryStyle.PURPLE.toLong(), FactoryStyle.PETROL.toLong())
            val block = LinearLayout(context)
            for (right in booleanArrayOf(false, true)) {
                if (right) FactoryStyle.markFactoryHandoff(block)
                else FactoryStyle.markFactoryOrder(block)
                val bitmap = Bitmap.createBitmap(200, 40, Bitmap.Config.ARGB_8888)
                block.getBackground().setBounds(0, 0, 200, 40)
                block.getBackground().draw(Canvas(bitmap))
                assertEquals(
                    FactoryStyle.PETROL.toLong(),
                    bitmap.getPixel(if (right) 199 else 0, 20).toLong(),
                )
                assertEquals(
                    FactoryStyle.FACTORY_BACKGROUND.toLong(),
                    bitmap.getPixel(if (right) 0 else 199, 20).toLong(),
                )
            }
            try {
                command.put("state", "succeeded")
            } catch (e: JSONException) {
                throw AssertionError(e)
            }
            assertEquals(
                context.getString(R.string.open_code_handoff_to, "Reviewer"),
                IntentFlow.factoryHandoffReceipt(context, question, command, true),
            )
        })
    }

    @Test
    fun outcomesUseFooterIconsAndUnknownEventsRemainVisible() {
        val reply =
            JSONObject(
                """
                {"id":"reply","type":"assistant","text":"Original answer",
                 "model":{"id":"native-model"},"time":{"created":1000,"completed":2000}}
                
                """
                    .trimIndent()
            )
        for (outcome in arrayOf<String>("succeeded", "failed", "interrupted")) {
            val marker =
                JSONObject()
                    .put("id", "end")
                    .put("type", "idle")
                    .put("outcome", outcome)
                    .put("time", JSONObject().put("created", 2001))
            val instrumentation = InstrumentationRegistry.getInstrumentation()
            instrumentation.runOnMainSync({
                val rows = LinearLayout(instrumentation.getTargetContext())
                rows.setOrientation(LinearLayout.VERTICAL)
                val transcript = OpenCodeTranscript(rows)
                transcript.append(reply)
                val before = rows.getChildCount()
                transcript.append(marker)
                assertEquals(
                    "No second status message",
                    before.toLong(),
                    rows.getChildCount().toLong(),
                )
                val footer = rows.getChildAt(before - 1) as TranscriptFooterView
                assertTrue(footer.state().text().startsWith("native-model"))
                assertEquals(1, OpenCodeDesktopParityTest.spansInLastRow(rows).toLong())
                assertTrue(
                    footer
                        .state()
                        .description { id: Int? ->
                            instrumentation.getTargetContext().getString(requireNotNull(id))
                        }
                        .contains(
                            instrumentation
                                .getTargetContext()
                                .getString(
                                    when (outcome) {
                                        "succeeded" -> R.string.open_code_turn_completed
                                        "failed" -> R.string.open_code_turn_failed
                                        else -> R.string.open_code_turn_interrupted
                                    }
                                )
                        )
                )
                transcript.append(
                    OpenCodeDesktopParityTest.json(
                        """
                        {"type":"factory_publication","publication":{"outcome":"local"}}
                        
                        """
                            .trimIndent()
                    )
                )
                assertEquals(
                    "Publication still belongs to the answer footer",
                    before.toLong(),
                    rows.getChildCount().toLong(),
                )
                assertTrue(footer.state().text().contains("Änderungen übernommen"))
                // A user prompt starts a new turn; never attach to an older answer.
                transcript.append(
                    OpenCodeDesktopParityTest.json(
                        "{\"id\":\"next\",\"type\":\"user\",\"text\":\"Next\"}"
                    )
                )
                transcript.append(marker)
                assertEquals(1, OpenCodeDesktopParityTest.spansInLastRow(rows).toLong())
                transcript.append(
                    OpenCodeDesktopParityTest.json(
                        """
                        {"id":"future","type":"idle","outcome":"succeeded","time":{"created":2002},"future":"Preserve me"}
                        
                        """
                            .trimIndent()
                    )
                )
                assertTrue(
                    (rows.getChildAt(rows.getChildCount() - 1) as TranscriptPanelView)
                        .textBlocks()
                        .get(0)
                        .contains("Preserve me")
                )
            })
        }
    }

    @Test
    fun failedTurnRetainsItsReadableErrorDetails() {
        val marker =
            OpenCodeDesktopParityTest.json(
                """
                {"id":"failure","type":"idle","outcome":"failed","time":{"created":2001},
                 "error":{"message":"Original failure message","status":503}}
                
                """
                    .trimIndent()
            )
        val instrumentation = InstrumentationRegistry.getInstrumentation()
        instrumentation.runOnMainSync({
            val rows = LinearLayout(instrumentation.getTargetContext())
            rows.setOrientation(LinearLayout.VERTICAL)
            OpenCodeTranscript(rows).append(marker)
            val footer = rows.getChildAt(0) as TranscriptFooterView
            val preview = footer.previewText() as Spanned
            assertEquals(
                1,
                preview.getSpans<ImageSpan>(0, preview.length, ImageSpan::class.java).size.toLong(),
            )
            val error = rows.getChildAt(rows.getChildCount() - 1) as TranscriptNoticeView
            assertTrue(error.textBlocks().contains("Original failure message"))
        })
    }

    @Test
    fun activityDisclosuresArePlainCliLinesAndToolsUseFullWidth() {
        val shell =
            OpenCodeDesktopParityTest.json(
                "{\"id\":\"shell\",\"type\":\"shell\",\"command\":\"check\",\"output\":{\"output\":\"Original output\"}}"
            )
        val tool =
            OpenCodeDesktopParityTest.json(
                """
                {"id":"tool-step","type":"assistant","parts":[
                  {"id":"read","type":"tool","name":"read","state":{"status":"completed","input":{"path":"file.txt"},"output":"Contents"}}]}
                
                """
                    .trimIndent()
            )
        val instrumentation = InstrumentationRegistry.getInstrumentation()
        instrumentation.runOnMainSync({
            val context = instrumentation.getTargetContext()
            val rows = LinearLayout(context)
            rows.setOrientation(LinearLayout.VERTICAL)
            val transcript = OpenCodeTranscript(rows)
            transcript.append(shell)
            transcript.append(tool)
            transcript.finish(false)
            val group = rows.getChildAt(0) as TranscriptDisclosure
            val toggle = group.getChildAt(0) as TranscriptDisclosureView
            assertNull("No card, button fill or hover fill", toggle.getBackground())
            assertEquals(0, toggle.getMinimumHeight().toLong())
            assertEquals(0, toggle.getPaddingTop().toLong())
            assertEquals(0, toggle.getPaddingBottom().toLong())
            assertEquals(
                context.getResources().getQuantityString(R.plurals.open_code_commands, 1, 1) +
                    ", " +
                    context.getResources().getQuantityString(R.plurals.open_code_tools, 1, 1),
                group.state().caption.text,
            )
            group.toggle()
            val details = group.getChildAt(1) as LinearLayout
            assertEquals(View.VISIBLE.toLong(), details.getVisibility().toLong())
            assertEquals(2, details.getChildCount().toLong())
            for (i in 0..1) {
                val block = details.getChildAt(i)
                assertTrue(block is ToolCardView)
                assertEquals(-1, block.getLayoutParams().width.toLong())
            }
            group.toggle()
            assertEquals(View.GONE.toLong(), details.getVisibility().toLong())
        })
    }

    companion object {
        private fun spansInLastRow(rows: LinearLayout): Int {
            val text =
                (rows.getChildAt(rows.getChildCount() - 1) as TranscriptFooterView).previewText()
            return (text as Spanned).getSpans<ImageSpan>(0, text.length, ImageSpan::class.java).size
        }

        private fun json(text: String): JSONObject {
            try {
                return JSONObject(text)
            } catch (error: JSONException) {
                throw AssertionError(error)
            }
        }
    }
}
