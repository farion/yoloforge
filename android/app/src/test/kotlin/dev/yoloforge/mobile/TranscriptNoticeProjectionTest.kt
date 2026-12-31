package dev.yoloforge.mobile

import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class TranscriptNoticeProjectionTest {
    @Test
    fun onlySuccessfulAssistantOutputResolvesTransientNotices() {
        for (raw in
            listOf(
                """{"type":"user","text":"Continue"}""",
                """{"type":"assistant","content":[]}""",
                """{"type":"idle","outcome":"failed"}""",
                """{"type":"assistant","text":"Partial","error":{"message":"Lost"}}""",
                """{"type":"assistant","text":"Partial","retry":{"attempt":2}}""",
            )) assertFalse(raw, TranscriptNoticeProjection.recovered(JSONObject(raw)))
        for (raw in
            listOf(
                """{"type":"assistant","text":"Working again"}""",
                """{"type":"assistant","content":"Working again"}""",
                """{"type":"assistant","content":[{"type":"text","text":"Working again"}]}""",
                """{"type":"assistant","content":[{"type":"tool","state":{"status":"completed"}}]}""",
                """{"type":"assistant","parts":[{"type":"tool-call","status":"running"}]}""",
            )) assertTrue(raw, TranscriptNoticeProjection.recovered(JSONObject(raw)))
    }

    private fun retry(
        attempt: Any = 2,
        at: Any = 1796677127832L,
        detail: String = "native message",
    ) =
        JSONObject()
            .put(
                "retry",
                JSONObject()
                    .put("attempt", attempt)
                    .put("at", at)
                    .put(
                        "error",
                        JSONObject()
                            .put("message", detail)
                            .put("type", "provider.transport")
                            .put("status", 200),
                    ),
            )

    @Test
    fun validRetryKeepsNativePayloadIdentityNumbersTypeAndStatusWithoutMutatingIt() {
        val message = retry()
        val original = message.toString()
        val notice = requireNotNull(TranscriptNoticeProjection.retry(message))
        assertEquals(R.string.open_code_retry_scheduled, notice.title)
        assertEquals(listOf(2L), notice.titleArguments)
        assertEquals(1796677127832L, notice.retryAt)
        assertEquals("provider.transport", notice.errorType)
        assertEquals("200", notice.status)
        assertEquals(FactoryStyle.AMBER, notice.color)
        assertSame(message, notice.payload)
        assertEquals(original, message.toString())
    }

    @Test
    fun malformedRetriesUseTheOriginalRawFallbackInsteadOfInventingARetryState() {
        for (attempt in listOf("2", 0, -1, 1.5, 9_007_199_254_740_992L)) assertNull(
            attempt.toString(),
            TranscriptNoticeProjection.retry(retry(attempt)),
        )
        assertNull(TranscriptNoticeProjection.retry(retry(at = "1796677127832")))
        assertNull(TranscriptNoticeProjection.retry(retry(detail = "\u2003")))
        assertNull(TranscriptNoticeProjection.retry(JSONObject()))
    }

    @Test
    fun onlyTheExactNativeStepInterruptedMessageUsesInterruptionPresentation() {
        val title = R.string.open_code_model_request_failed
        val exact =
            TranscriptNoticeProjection.failure(
                JSONObject().put("message", "Step interrupted"),
                title,
            )
        assertEquals(R.string.open_code_turn_interrupted, exact.title)
        assertEquals(FactoryStyle.MUTED, exact.color)
        assertTrue(exact.interrupted)
        assertEquals("Step interrupted", exact.detail)
        for (value in
            listOf(
                JSONObject().put("message", "Connection interrupted: ECONNRESET"),
                JSONObject().put("data", JSONObject().put("message", "Step interrupted")),
                "Step interrupted",
            )) {
            val notice = TranscriptNoticeProjection.failure(value, title)
            assertEquals(title, notice.title)
            assertEquals(FactoryStyle.RED, notice.color)
            assertFalse(notice.interrupted)
        }
    }

    @Test
    fun nestedNativeDataAndLegacyNameAreRetainedWhileUnknownPayloadRemainsAvailable() {
        val error =
            JSONObject()
                .put("message", " ")
                .put("name", "LegacyError")
                .put(
                    "data",
                    JSONObject().put("message", "Nested native message").put("statusCode", 429),
                )
                .put("new_field", JSONObject().put("preserve", true))
        val notice = TranscriptNoticeProjection.failure(error, R.string.open_code_turn_failed)
        assertEquals("Nested native message", notice.detail)
        assertEquals("LegacyError", notice.errorType)
        assertEquals("429", notice.status)
        assertSame(error, notice.payload)
        assertTrue((notice.payload as JSONObject).getJSONObject("new_field").getBoolean("preserve"))
    }
}
