package dev.yoloforge.mobile

import java.util.Locale
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class TranscriptFooterTest {
    private fun message() =
        JSONObject(
            """
                {"model":{"id":"native-model"},"time":{"created":1000,"completed":2500}}
            """
                .trimIndent()
        )

    @Test
    fun footerRetainsModelDurationAndStreamedTokenRate() {
        val message = message()
        assertEquals("native-model · 1.5 s", TranscriptFooterProjection.footer(message))
        message.getJSONObject("model").put("name", "Display model")
        message.getJSONObject("time").put("firstToken", 1500).put("streamed", 2000)
        message.put("tokens", JSONObject().put("output", 20))
        assertEquals(
            "Display model · 1.5 s · 40.0 tok/s",
            TranscriptFooterProjection.footer(message),
        )
    }

    @Test
    fun formattingRemainsLocaleIndependent() {
        val old = Locale.getDefault()
        try {
            Locale.setDefault(Locale.GERMAN)
            assertEquals("native-model · 1.5 s", TranscriptFooterProjection.footer(message()))
        } finally {
            Locale.setDefault(old)
        }
    }

    @Test
    fun onlyStringModelNamesAreUsedAndEmptyNamesFallBackToModelIds() {
        val message = message()
        message.getJSONObject("model").put("name", 42)
        assertEquals("native-model · 1.5 s", TranscriptFooterProjection.footer(message))
        message.getJSONObject("model").put("id", false)
        assertEquals("1.5 s", TranscriptFooterProjection.footer(message))
        message.getJSONObject("model").put("name", " ")
        assertEquals("  · 1.5 s", TranscriptFooterProjection.footer(message))
    }

    @Test
    fun missingInvalidOrBackwardsCompletionTimesNeverCreateAFooter() {
        for (time in
            listOf(
                """{}""",
                """{"created":1}""",
                """{"completed":2}""",
                """{"created":2,"completed":1}""",
                """{"created":1,"completed":null}""",
                """{"created":"NaN","completed":2}""",
                """{"created":1,"completed":"Infinity"}""",
            )) {
            assertEquals(
                time,
                "",
                TranscriptFooterProjection.footer(JSONObject().put("time", JSONObject(time))),
            )
        }
        assertEquals("", TranscriptFooterProjection.footer(JSONObject()))
    }

    @Test
    fun completedToolCallsDoNotPretendToBeFinalAnswerFooters() {
        assertEquals("", TranscriptFooterProjection.footer(message().put("finish", "tool-calls")))
        assertEquals(
            "native-model · 1.5 s",
            TranscriptFooterProjection.footer(message().put("finish", "stop")),
        )
    }

    @Test
    fun tokenRateRequiresPositiveOutputAndElapsedStreamTime() {
        for (output in listOf(-1, 0)) {
            val message = message().put("tokens", JSONObject().put("output", output))
            assertEquals("native-model · 1.5 s", TranscriptFooterProjection.footer(message))
        }
        for (streamed in listOf(1500, 1000)) {
            val message = message().put("tokens", JSONObject().put("output", 5))
            message.getJSONObject("time").put("firstToken", 1500).put("streamed", streamed)
            assertEquals("native-model · 1.5 s", TranscriptFooterProjection.footer(message))
        }
    }

    @Test
    fun statusAndPublicationPreserveTheirOriginalOrderWithoutDroppingText() {
        val marked = TranscriptFooter("model · 1.5 s").mark("succeeded")
        val published = marked.append(" · Änderungen übernommen")
        assertEquals(2, marked.parts.size)
        assertEquals(3, published.parts.size)
        assertEquals("model · 1.5 s · Änderungen übernommen", published.text())
        assertEquals(
            "model · 1.5 s · Completed · Änderungen übernommen",
            published.description { "Completed" },
        )
        val laterMarker = TranscriptFooter("model").append(" · publication").mark("failed")
        assertEquals("model · publication · Failed", laterMarker.description { "Failed" })
    }

    @Test
    fun standaloneOutcomeHasReadableDescriptionAndUnknownOutcomeDoesNotChangeTheFooter() {
        val footer = TranscriptFooter("").mark("interrupted")
        assertEquals("", footer.text())
        assertEquals("Interrupted", footer.description { "Interrupted" })
        assertSame(footer, footer.mark("future"))
        assertSame(footer, footer.mark(null))
    }

    @Test
    fun nativeTurnSymbolsKeepTheirOriginalColorsAndLabels() {
        assertEquals(FactoryStyle.MUTED, TranscriptTurnOutcome.SUCCEEDED.color)
        assertEquals(FactoryStyle.RED, TranscriptTurnOutcome.FAILED.color)
        assertEquals(FactoryStyle.AMBER, TranscriptTurnOutcome.INTERRUPTED.color)
        assertEquals(R.drawable.ic_check_circle, TranscriptTurnOutcome.SUCCEEDED.icon)
        assertEquals(R.drawable.ic_warning_circle, TranscriptTurnOutcome.FAILED.icon)
        assertEquals(R.drawable.ic_pause_circle, TranscriptTurnOutcome.INTERRUPTED.icon)
    }

    @Test
    fun losslessMarkerRecognitionRejectsUnknownFieldsOrNonemptyMetadata() {
        val marker =
            JSONObject("""{"id":"end","type":"idle","outcome":"succeeded","time":{"created":2}}""")
        assertEquals("succeeded", TranscriptFooterProjection.turnOutcome(marker))
        marker.put("future", "Preserve me")
        assertNull(TranscriptFooterProjection.turnOutcome(marker))
        marker.remove("future")
        marker.getJSONObject("time").put("completed", 3)
        assertNull(TranscriptFooterProjection.turnOutcome(marker))
        marker.getJSONObject("time").remove("completed")
        marker.put("metadata", JSONObject())
        assertEquals("succeeded", TranscriptFooterProjection.turnOutcome(marker))
        marker.getJSONObject("metadata").put("extra", "Preserve me")
        assertNull(TranscriptFooterProjection.turnOutcome(marker))
    }
}
