package dev.yoloforge.mobile

import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Test

class IntentPhaseStatusTest {
    @Test
    fun phaseRefreshReplacesReconnectingStatusAndPreservesNewerRevisions() {
        val waiting =
            JSONObject()
                .put("id", "intent")
                .put("revision", 2)
                .put("status", "execution_reconnecting")
                .put("state_changed_unix_ms", 1)
        val running =
            JSONObject(waiting.toString())
                .put("revision", 3)
                .put("status", "in_progress")
                .put("state_changed_unix_ms", 200)
        val cached = JSONObject().put("intent", waiting)
        val refreshed =
            IntentSessionContext.refreshPhases(cached, JSONObject().put("intent", running))
        val delayed =
            IntentSessionContext.refreshPhases(refreshed, JSONObject().put("intent", waiting))
        val snapshot = JSONObject().put("tickets", JSONArray().put(waiting))
        IntentSessionContext.apply(snapshot, delayed, true)
        val actual = snapshot.getJSONArray("tickets").getJSONObject(0)
        assertEquals("in_progress", actual.getString("status"))
        assertEquals(3L, actual.getLong("revision"))
        assertEquals(200L, actual.getLong("state_changed_unix_ms"))
        val newer =
            JSONObject(running.toString()).put("revision", 4).put("status", "waiting_acceptance")
        val fresh = JSONObject().put("tickets", JSONArray().put(newer))
        IntentSessionContext.apply(fresh, refreshed, true)
        assertEquals(
            "waiting_acceptance",
            fresh.getJSONArray("tickets").getJSONObject(0).getString("status"),
        )
        assertEquals("execution_reconnecting", waiting.getString("status"))
    }
}
