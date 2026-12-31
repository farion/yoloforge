package dev.yoloforge.mobile

import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class OverviewCapacityTest {
    @Test
    fun capacityIsIndependentOfCardsAndNeverClamped() {
        val snapshot =
            JSONObject()
                .put(
                    "project_capacity",
                    JSONObject()
                        .put("p", JSONObject().put("occupied", 3).put("limit", 3).put("waiting", 1)),
                )
                .put("tickets", JSONArray(List(40) { JSONObject().put("status", "manual_held") }))
        assertEquals(OverviewCapacity(3, 3, 1), OverviewCapacity.from(snapshot, "p"))
        snapshot.getJSONObject("project_capacity").getJSONObject("p").put("limit", 2)
        assertEquals(OverviewCapacity(3, 2, 1), OverviewCapacity.from(snapshot, "p"))
        assertNull(OverviewCapacity.from(snapshot, "other"))
        assertNull(OverviewCapacity.from(JSONObject(), "p"))
    }
}
