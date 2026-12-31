package dev.yoloforge.mobile

import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class TranscriptPanelTest {
    @Test
    fun knownCompactionStatusesRetainTitleReasonAndErrorColors() {
        val states =
            mapOf(
                "running" to R.string.open_code_compacting,
                "completed" to R.string.open_code_compacted,
                "failed" to R.string.open_code_compaction_failed,
            )
        for ((status, title) in states) {
            val message =
                JSONObject()
                    .put("status", status)
                    .put("reason", "auto")
                    .put("summary", "Original summary")
                    .put("error", "Original error")
            val state = TranscriptCompaction.project(message)
            assertEquals(title, state.title)
            assertEquals(R.string.open_code_compaction_auto, state.reason)
            assertEquals(
                if (status == "failed") FactoryStyle.RED else FactoryStyle.MUTED,
                state.color,
            )
            assertEquals("Original summary", state.summary)
            assertEquals("Original error", state.detail)
            assertNull(state.raw)
        }
    }

    @Test
    fun unknownStatusReasonOrSummaryShapeKeepsTheEntireOriginalJson() {
        for (raw in
            listOf(
                """{"status":"future","reason":"auto","summary":{"text":"Preserve me"},"extra":[1,2]}""",
                """{"status":"completed","reason":"future","summary":"Preserve me"}""",
                """{"status":"running","reason":"manual","summary":42}""",
                """{"status":"completed","reason":"auto"}""",
                """{"status":"failed","reason":"auto","error":null}""",
            )) {
            val message = JSONObject(raw)
            val state = TranscriptCompaction.project(message)
            assertEquals(message.toString(), state.raw)
            assertNull(state.summary)
            assertNull(state.detail)
        }
    }

    @Test
    fun structuredErrorsKeepTheirMessageOrTheirFullFallbackIncludingUnknownFields() {
        val message =
            JSONObject()
                .put("status", "failed")
                .put("reason", "manual")
                .put("error", JSONObject().put("message", "Readable error").put("extra", "details"))
        assertEquals("Readable error", TranscriptCompaction.project(message).detail)
        message.getJSONObject("error").put("message", "\t ")
        assertEquals(
            message.getJSONObject("error").toString(),
            TranscriptCompaction.project(message).detail,
        )
        message.put("error", 503)
        assertEquals("503", TranscriptCompaction.project(message).detail)
    }

    @Test
    fun summaryAndErrorBlankChecksRetainJavaTrimRatherThanKotlinWhitespaceRules() {
        val message =
            JSONObject()
                .put("status", "completed")
                .put("reason", "auto")
                .put("summary", "\u2003")
                .put("error", "\u2003")
        val state = TranscriptCompaction.project(message)
        assertEquals("\u2003", state.summary)
        assertEquals("\u2003", state.detail)
        message.put("summary", " \t\r\n")
        assertNull(TranscriptCompaction.project(message).summary)
    }

    @Test
    fun projectionNeverChangesTheSnapshotOrItsPrivateIdentifiers() {
        val message =
            JSONObject(
                """{"status":"running","reason":"manual","summary":"Full summary","metadata":{"id":"native-id"}}"""
            )
        val before = message.toString()
        TranscriptCompaction.project(message)
        assertEquals(before, message.toString())
    }

    @Test
    fun oneShotActionClaimsBeforeCallingAndCannotBeClaimedTwiceOrReentered() {
        val claim = TranscriptActionClaim(false)
        assertFalse(claim.executed)
        assertTrue(claim.claim())
        assertTrue(claim.executed)
        repeat(5) { assertFalse(claim.claim()) }
    }

    @Test
    fun alreadyExecutedActionsNeverBecomeInteractiveAgain() {
        val claim = TranscriptActionClaim(true)
        assertTrue(claim.executed)
        assertFalse(claim.claim())
    }
}
