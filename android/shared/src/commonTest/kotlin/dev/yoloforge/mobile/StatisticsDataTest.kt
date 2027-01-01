package dev.yoloforge.mobile

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNull

class StatisticsDataTest {
    @Test
    fun formatsLargeNumbersMissingAndMeasuredZeroWithoutLosingPrecision() {
        val statistics =
            StatisticsData.decode(
                """{"rows":[
                {"section":"tokens","metric":"total","value":"18446744073709551616"},
                {"section":"tokens","metric":"input","value":"0"},
                {"section":"tokens","metric":"output","value":null},
                {"section":"tokens","metric":"cache_read","dimension":"group","value":"123"}
            ]}"""
            )
        assertEquals("18.446.744.073.709.551.616", statistics.formatted("tokens", "total", true))
        assertEquals("18,446,744,073,709,551,616", statistics.formatted("tokens", "total", false))
        assertEquals("0", statistics.formatted("tokens", "input", true))
        assertEquals("–", statistics.formatted("tokens", "output", true))
        assertEquals("–", statistics.formatted("tokens", "cache_read", true))
        assertNull(statistics.value("tokens", "reasoning"))
    }

    @Test
    fun durationsDoNotWrapAt24HoursAndChangesUseSignedNetMeasurements() {
        val statistics =
            StatisticsData.decode(
                """{"rows":[
                {"section":"time","metric":"llm_sum_ms","value":"90061000"},
                {"section":"time","metric":"tool_sum_ms","value":"360000000"},
                {"section":"time","metric":"user_wait_ms","value":"0"},
                {"section":"time","metric":"infrastructure_wait_ms","value":"999"},
                {"section":"files","metric":"net_added","value":"1234"},
                {"section":"files","metric":"net_removed","value":"0"},
                {"section":"files","metric":"volume_added","value":"999999"}
            ]}"""
            )
        assertEquals("25:01:01", statistics.formatted("time", "llm_sum_ms", true))
        assertEquals("100:00:00", statistics.formatted("time", "tool_sum_ms", true))
        assertEquals("00:00:00", statistics.formatted("time", "user_wait_ms", true))
        assertEquals("00:00:00", statistics.formatted("time", "infrastructure_wait_ms", true))
        assertEquals("+1.234", statistics.formatted("files", "net_added", true))
        assertEquals("−0", statistics.formatted("files", "net_removed", true))
        assertEquals("–", statistics.formatted("time", "", true))
    }

    @Test
    fun onlyRequestedMetricsAreListedInTheAgreedOrder() {
        assertEquals(
            listOf(
                "tokens/total",
                "tokens/input",
                "tokens/output",
                "tokens/cache_read",
                "time/",
                "time/llm_sum_ms",
                "time/tool_sum_ms",
                "time/user_wait_ms",
                "time/infrastructure_wait_ms",
                "files/",
                "files/net_added",
                "files/net_removed",
                "tools/calls",
                "tools/succeeded",
                "tools/failed",
                "workflow/",
                "workflow/implementation_rounds",
                "workflow/review_steps",
                "workflow/",
                "workflow/user_prompts",
                "workflow/factory_prompts",
            ),
            statisticsTableRows.map { "${it.section}/${it.metric}" },
        )
        assertEquals(6, statisticsTableRows.count { it.heading })
    }
}
