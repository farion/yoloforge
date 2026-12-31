package dev.yoloforge.mobile

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertTrue

class StatisticsDataTest {
    @Test
    fun decimalsAndMissingValuesRemainDistinctAcrossTheWire() {
        val statistics =
            StatisticsData.decode(
                """{"version":1,"rows":[
                {"section":"tokens","metric":"total","dimension":"","value":"18446744073709551615"},
                {"section":"tokens","metric":"input","dimension":"","value":"0"},
                {"section":"tokens","metric":"output","dimension":"","value":null},
                {"section":"cost","metric":"reported_usd","dimension":"","value":"0.0000000123"}
            ]}"""
            )
        assertEquals("18446744073709551615", statistics.value("tokens", "total"))
        assertEquals("0", statistics.value("tokens", "input"))
        assertEquals("Nicht erfasst", statistics.value("tokens", "output"))
        assertEquals("Nicht erfasst", statistics.value("tokens", "reasoning"))
        assertEquals("0.0000000123", statistics.value("cost", "reported_usd"))
    }

    @Test
    fun groupsKeepWireOrderAndNeverReplaceOrAddToTheTotal() {
        val statistics =
            StatisticsData.decode(
                """{"rows":[
                {"section":"tokens","metric":"total","dimension":"[\"reviewer\",\"provider\",\"model\"]","value":"5"},
                {"section":"tokens","metric":"total","dimension":"","value":"17"},
                {"section":"tokens","metric":"total","dimension":"[unknown","value":"12"},
                {"section":"tools","metric":"calls","dimension":"shell","value":"1"}
            ]}"""
            )
        assertEquals("17", statistics.value("tokens", "total"))
        assertEquals(
            listOf("reviewer · model / provider", "[unknown"),
            statistics.groups("tokens").map { it.dimension },
        )
        assertEquals("Shell", statistics.groups("tools").single().dimension)
        assertEquals("Nicht erfasst", statistics.value("tools", "calls"))
    }

    @Test
    fun eachSectionHasOneLeadingSummaryEvenWithNoMeasurements() {
        val sections = StatisticsData.sections
        assertEquals(
            listOf(
                "total",
                "executions",
                "net_files",
                "calls",
                "active_elapsed_ms",
                "reported_usd",
                "accepted",
                "messages_missing_tokens",
            ),
            sections.map { it.metrics.first() },
        )
        assertTrue("volume_added" in sections.single { it.key == "files" }.metrics)
        assertTrue("tool_sum_ms" in sections.single { it.key == "time" }.metrics)
    }
}
