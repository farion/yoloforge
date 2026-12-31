package dev.yoloforge.mobile

import android.content.Context
import android.view.View
import android.view.ViewGroup
import android.widget.LinearLayout
import androidx.test.core.app.ApplicationProvider
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
class TranscriptSubagentRenderTest {
    @Test
    fun startShowsDecodedFieldsWithoutJsonEnvelopeAndKeepsUnknownFields() {
        val context = ApplicationProvider.getApplicationContext<Context>()
        val input =
            JSONObject()
                .put("agent", "general")
                .put("description", "Check \"build\"")
                .put("prompt", "First line\nSecond line\twith \"quotes\" and \\path")
                .put("model", "provider/model")
                .put("custom", JSONObject().put("enabled", true))
                .put("empty", "")
                .put("flag", false)
        for (encoded in listOf(false, true)) {
            val part =
                JSONObject()
                    .put("type", "tool")
                    .put("name", "subagent")
                    .put(
                        "state",
                        JSONObject()
                            .put("status", "completed")
                            .put("input", if (encoded) input.toString() else input)
                            .put("output", "Started ses_one"),
                    )
            val original = part.toString()
            val activity = OpenCodeTranscript.Activity("tool", part, "", null, "spawn", null)
            val blocks = TranscriptPanelView.subagentStart(context, activity).textBlocks()
            assertEquals(
                "Subagent \"Check \"build\"\" ses_one " +
                    context.getString(R.string.open_code_subagent_start),
                blocks.first(),
            )
            for (key in input.keys()) {
                if (key == "description") continue
                val value = input.get(key)
                val expected = if (value is JSONObject) value.toString(2) else value.toString()
                assertTrue(
                    "$key: $blocks",
                    blocks.contains(if (key == "prompt") expected else "$key: $expected"),
                )
            }
            assertTrue(blocks.contains("Started ses_one"))
            assertFalse(blocks.any { it.contains("\"prompt\":") })
            assertEquals(original, part.toString())
        }
        for (text in listOf("{\"prompt\":\"partial", "native input", "\"quoted text\"")) {
            val part = JSONObject().put("name", "subagent").put("input", text)
            val activity = OpenCodeTranscript.Activity("tool", part, "", null, "spawn", null)
            assertTrue(
                TranscriptPanelView.subagentStart(context, activity).textBlocks().contains(text)
            )
        }
    }

    private fun descendants(view: View): List<View> =
        listOf(view) +
            if (view is ViewGroup)
                (0 until view.childCount).flatMap { descendants(view.getChildAt(it)) }
            else emptyList()

    @Test
    fun failedStartKeepsErrorDetailsWithoutPretendingTheAgentFinished() {
        val context = ApplicationProvider.getApplicationContext<Context>()
        val part =
            JSONObject(
                """{"type":"tool","name":"subagent","state":{"status":"failed",
            "input":{"description":"Check build"},"error":"Start rejected"}}"""
            )
        val original = part.toString()
        val activity = OpenCodeTranscript.Activity("tool", part, "", null, "spawn", null)
        val blocks = TranscriptPanelView.subagentStart(context, activity).textBlocks()
        assertEquals(
            "Subagent \"Check build\" " + context.getString(R.string.open_code_subagent_start),
            blocks.first(),
        )
        assertTrue(blocks.contains(context.getString(R.string.open_code_tool_error)))
        assertTrue(blocks.any { it.contains("Start rejected") })
        assertFalse(blocks.contains(context.getString(R.string.open_code_subagent_result)))
        assertEquals(original, part.toString())
    }

    @Test
    fun spawnIsOutsideCollapsedToolGroupsAndResultsUseMarkdownNotPromptXml() {
        val context = ApplicationProvider.getApplicationContext<Context>()
        val rows = LinearLayout(context)
        val transcript = OpenCodeTranscript(rows)
        transcript.append(
            JSONObject(
                """{"type":"assistant","parts":[
            {"type":"tool","name":"read","state":{"status":"running"}},
            {"type":"tool","name":"subagent","state":{"status":"completed","input":{"description":"Check build"}}},
            {"type":"tool","name":"shell","state":{"status":"running"}}
        ]}"""
            )
        )
        // The read group is collapsed; the subagent is immediately visible outside it.
        assertTrue(rows.getChildAt(0) is TranscriptDisclosure)
        val spawn = rows.getChildAt(1) // The box owns its outside spacing; no extra blank-text row.
        val start = descendants(spawn).filterIsInstance<TranscriptPanelView>().single()
        assertEquals(
            "Subagent \"Check build\" " + context.getString(R.string.open_code_subagent_start),
            start.textBlocks().first(),
        )
        assertTrue(start.textBlocks().any { it.contains("Check build") })
        assertFalse(descendants(spawn).any { it is ToolCardView })
        assertFalse(descendants(spawn).any { it is TranscriptDisclosure })
        transcript.append(
            JSONObject()
                .put("type", "user")
                .put(
                    "text",
                    "<background-result kind=\"subagent\" sessionID=\"ses_one\" state=\"completed\" description=\"Check build\">\n**Seven tests passed**\n</background-result>",
                )
        )
        assertEquals(2, descendants(rows).count { it is TranscriptDisclosure })
        assertTrue((rows.getChildAt(0) as TranscriptDisclosure).state().active)
        val preview =
            TranscriptPreviewCollector.lines(rows).joinToString("\n") { it.text.toString() }
        assertTrue(preview.contains("Seven tests passed"))
        assertFalse(preview.contains("<background-result"))
        assertFalse(preview.contains("**Seven"))
        val result =
            descendants(rows).filterIsInstance<TranscriptPanelView>().single {
                it.textBlocks().any { text -> text.contains("ses_one") }
            }
        assertTrue(result.textBlocks().any { it.contains("Seven tests passed") })
        assertEquals(
            "Subagent \"Check build\" ses_one " +
                context.getString(R.string.open_code_subagent_result) +
                ": completed",
            result.textBlocks().first(),
        )
        transcript.append(JSONObject().put("type", "assistant").put("text", "Parent reply outside"))
        assertFalse(result.textBlocks().any { it.contains("Parent reply outside") })
    }
}
