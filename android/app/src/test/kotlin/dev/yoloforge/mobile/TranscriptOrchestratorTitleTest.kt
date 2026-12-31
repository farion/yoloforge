package dev.yoloforge.mobile

import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
class TranscriptOrchestratorTitleTest {
    @Test
    fun requiredIdsUseNamesFromTheRunOrTheCatalogForCompactCommands() {
        val context =
            androidx.test.core.app.ApplicationProvider.getApplicationContext<
                android.content.Context
            >()
        val body = """{"intent_title":"Test","required_mcps":["mcp-b","mcp-a","unknown"]}"""
        val message =
            org.json.JSONObject().put("type", "assistant").put("finish", "stop").put("text", body)
        val choices =
            org.json.JSONArray(
                """[{"id":"mcp-b","name":"New name"},{"id":"mcp-a","name":"Docs"}]"""
            )
        val prompt = """Optional MCPs (ID → display name): {"mcp-a":"Docs","mcp-b":"OpenArt"}"""
        for ((text, expected) in listOf(prompt to "OpenArt", "" to "New name")) {
            val rows = android.widget.LinearLayout(context)
            val spec = org.json.JSONObject().put("role", "orchestrator").put("prompt", text)
            OpenCodeTranscript(rows, spec, mcpChoices = choices).append(message)
            val panel = rows.getChildAt(0) as TranscriptPanelView
            assertEquals(
                context.getString(R.string.orchestrator_required_mcps) +
                    ": $expected, Docs, unknown",
                panel.textBlocks().last(),
            )
            assertEquals(body, message.getString("text"))
        }
    }

    @Test
    fun nativeOrchestratorReplyRendersTitleAndMcpsInsteadOfCompactJson() {
        val context =
            androidx.test.core.app.ApplicationProvider.getApplicationContext<
                android.content.Context
            >()
        val rows = android.widget.LinearLayout(context)
        val body = """{"intent_title":"Abwärtskompatibilität","required_mcps":[]}"""
        val message =
            org.json.JSONObject().put("type", "assistant").put("finish", "stop").put("text", body)
        val original = message.toString()
        OpenCodeTranscript(rows, org.json.JSONObject().put("role", "orchestrator")).append(message)
        val panel = rows.getChildAt(0) as TranscriptPanelView
        assertEquals(
            listOf(
                context.getString(R.string.orchestrator_result_title) + ": Abwärtskompatibilität",
                context.getString(R.string.orchestrator_required_mcps) +
                    ": " +
                    context.getString(R.string.orchestrator_no_mcps),
            ),
            panel.textBlocks(),
        )
        assertEquals(original, message.toString())
    }

    @Test
    fun exactTitleResponseKeepsLiteralTitleAndAllMcpNames() {
        val result =
            TranscriptOrchestratorTitle.parse(
                """{"intent_title":"Abwärtskompatibilität **literal**","required_mcps":["OpenArtAi"]}"""
            )!!
        assertEquals("Abwärtskompatibilität **literal**", result.title)
        assertEquals(listOf("OpenArtAi"), result.mcps)
        assertEquals(
            emptyList<String>(),
            TranscriptOrchestratorTitle.parse("""{"intent_title":"Title","required_mcps":[]}""")!!
                .mcps,
        )
    }

    @Test
    fun unknownFieldsWrongTypesAndIncompleteResponsesKeepTheLiteralFallback() {
        for (raw in
            listOf(
                """{"intent_title":"Title","required_mcps":[],"extra":true}""",
                """{"intent_title":"Title","required_mcps":[3]}""",
                """{"intent_title":"Title"}""",
                """{"intent_title":"Title","required_mcps":[]} trailing""",
            )) assertNull(raw, TranscriptOrchestratorTitle.parse(raw))
    }
}
