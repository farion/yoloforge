package dev.yoloforge.mobile

import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Test

class NavigationCountsTest {
    private fun metadata(count: Int) =
        JSONObject().put("project_id", "one").put("working_agents", count)

    @Test
    fun activeCountComesOnlyFromTheSelectedProjectsMetadata() {
        assertEquals(4, NavigationCounts.agents(metadata(4), "one", true))
        assertEquals(0, NavigationCounts.agents(metadata(4), "other", true))
        assertEquals(0, NavigationCounts.agents(metadata(4), null, true))
    }

    @Test
    fun offlineMissingAndNegativeCountsNeverRetainAStaleBadge() {
        assertEquals(0, NavigationCounts.agents(metadata(4), "one", false))
        assertEquals(0, NavigationCounts.agents(null, "one", true))
        assertEquals(0, NavigationCounts.agents(metadata(-1), "one", true))
        assertEquals(0, NavigationCounts.agents(JSONObject().put("project_id", "one"), "one", true))
    }
}
