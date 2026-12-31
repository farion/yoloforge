package dev.yoloforge.mobile

import java.util.ArrayList
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class StatisticsDataTest {
    @Test
    fun zeroMissingAndLargeDecimalsAreDistinct() {
        assertEquals("Nicht erfasst", StatisticsData.value(null))
        assertEquals("Nicht erfasst", StatisticsData.value(JSONObject("{\"value\":null}")))
        assertEquals("0", StatisticsData.value(JSONObject("{\"value\":\"0\"}")))
        assertEquals(
            "18446744073709551615",
            StatisticsData.value(JSONObject("{\"value\":\"18446744073709551615\"}")),
        )
        assertEquals(
            "0.0000000123",
            StatisticsData.value(JSONObject("{\"value\":\"0.0000000123\"}")),
        )
    }

    @Test
    fun summaryLookupNeverAddsModelGroupsToTheTotal() {
        val rows =
            JSONArray(
                """
                [{"section":"tokens","metric":"total","dimension":"","value":"17"},
                 {"section":"tokens","metric":"total","dimension":"[\${'"'}work\${'"'},\${'"'}p\${'"'},\${'"'}m\${'"'}]","value":"17"}]
                
                """
                    .trimIndent()
            )
        assertEquals("17", StatisticsData.value(StatisticsData.find(rows, "tokens", "total")))
        assertNull(StatisticsData.find(rows, "tokens", "reasoning"))
        assertEquals(
            "reviewer · model / provider",
            StatisticsData.dimension("[\"reviewer\",\"provider\",\"model\"]"),
        )
    }

    @Test
    fun everySectionHasItsSummaryAndMissingDetails() {
        for (section in StatisticsData.SECTIONS) assertTrue(
            StatisticsData.metrics(section[0]).contains(section[2])
        )
        assertTrue(StatisticsData.metrics("files").contains("volume_added"))
        assertTrue(StatisticsData.metrics("time").contains("tool_sum_ms"))
        assertTrue(StatisticsData.metrics("time").contains("active_elapsed_ms"))
    }

    @Test
    fun automationMessagesAreChronologicalWithoutReorderingTheCache() {
        val later =
            ConversationHistory.Message("a", JSONObject("{\"time\":{\"created\":20}}"), 1, 1, 1)
        val earlier =
            ConversationHistory.Message("b", JSONObject("{\"time\":{\"created\":10}}"), 2, 2, 2)
        val input =
            ArrayList<ConversationHistory.Message>(
                mutableListOf<ConversationHistory.Message>(later, earlier)
            )
        assertEquals(
            mutableListOf<ConversationHistory.Message>(earlier, later),
            ProjectAutomation.chronological(input),
        )
        assertEquals(mutableListOf<ConversationHistory.Message>(later, earlier), input)
    }
}
