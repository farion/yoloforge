package dev.yoloforge.mobile

import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

/** Real Android JsonReader contracts; no parser substitution or test database. */
class TranscriptJsonContractTest {
    @Test
    fun reviewRejectsDuplicateKeysIncludingDuplicatesWhoseFirstValueWasNull() {
        for (source in
            listOf(
                """{"action":"approve","action":"approve"}""",
                """{"action":null,"action":"approve"}""",
                """{"action":"approve","no_change_reason":null,"no_change_reason":"Preserve me"}""",
                """{"action":"approve"} {"action":"rework","followup":"Second root"}""",
            )) assertNull(source, TranscriptReviewDecision.parse(source, "", null))
    }

    @Test
    fun reviewOnlyAcceptsStringOrNullValuesAndAnExactlyConsumedObjectDocument() {
        assertNotNull(TranscriptReviewDecision.parse("""{"action":"approve"}""", "", null))
        assertNotNull(
            TranscriptReviewDecision.parse(
                """{"action":"approve","no_change_reason":null}""",
                "",
                null,
            )
        )
        for (source in
            listOf(
                """[]""",
                """null""",
                """{"action":"approve","no_change_reason":3}""",
                """{"action":"approve","no_change_reason":true}""",
                """{"action":"approve","no_change_reason":{}}""",
                """{"action":"approve"} trailing""",
                """{"action":"future"}""",
            )) assertNull(source, TranscriptReviewDecision.parse(source, "", null))
    }

    @Test
    fun textPartsRetainTheOriginalJoinAndDuplicateSuppressionRules() {
        val parts =
            JSONArray()
                .put(
                    JSONObject()
                        .put("type", "text")
                        .put("text", """{"action":"rework","problem":"Problem",""")
                )
                .put(JSONObject().put("type", "text").put("text", """"followup":"Followup"}"""))
        val decision = requireNotNull(TranscriptReviewDecision.parse("", "", parts))
        assertEquals("Problem", decision.problem)
        assertEquals("Followup", decision.followup)
        val source = """{"action":"approve"}"""
        assertNotNull(
            TranscriptReviewDecision.parse(
                source,
                source,
                JSONArray().put(JSONObject().put("type", "text").put("text", source)),
            )
        )
        assertNull(
            TranscriptReviewDecision.parse(
                "",
                source,
                JSONArray().put(JSONObject().put("type", "text").put("text", source)),
            )
        )
    }

    @Test
    fun documentRecognitionAcceptsObjectsAndArraysButNotScalarsOrTrailingDocuments() {
        for (source in listOf("{}", "[]", " \n{\"a\":[1,null,true]} \t")) assertTrue(
            source,
            TranscriptJson.isDocument(source),
        )
        for (source in listOf("", "42", "null", "\"text\"", "{} []", "{} trailing", "{broken")) {
            assertFalse(source, TranscriptJson.isDocument(source))
        }
    }

    @Test
    fun diagnosticBodiesDecodeIndependentlyAndMalformedBodiesKeepTheirLiteralText() {
        val payload =
            JSONObject()
                .put("body", """{"code":503,"message":"Full body"}""")
                .put("responseBody", """[{"message":"Second body"}]""")
                .put("malformed", JSONObject().put("body", "{broken"))
        val text = TranscriptDiagnostics.fields(payload)
        assertTrue(text.contains("body:\n    code: 503\n    message: Full body"))
        assertTrue(text.contains("responseBody:\n    1:\n      message: Second body"))
        assertTrue(text.contains("body: {broken"))
    }
}
