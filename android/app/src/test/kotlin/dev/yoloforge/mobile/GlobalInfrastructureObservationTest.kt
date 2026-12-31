package dev.yoloforge.mobile

import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class GlobalInfrastructureObservationTest {
    @Test
    fun changingViewsDoesNotReplaceNewerGlobalRunnerObservations() {
        val observations = Infrastructure.Observations()
        val old = JSONObject("""{"runners":[{"id":"runner","connection":"unreachable"}]}""")
        val global =
            JSONObject(
                """{"runners":[{"id":"runner","connection":"online"}],
            "runner_activity":{"runner":{"running":1}},
            "runner_work":{"runner":[{"kind":"run_agent","title":"Current work"}]}}"""
            )
        observations.open("factory", old)
        observations.update("factory", Infrastructure.withPresence(old, global), emptyList())
        val anotherView = JSONObject(old.toString()).put("commands", JSONArray())
        observations.open("factory", anotherView)
        assertEquals(
            "online",
            observations.latest!!.getJSONArray("runners").getJSONObject(0).getString("connection"),
        )
        assertEquals(
            1,
            observations.latest!!
                .getJSONObject("runner_activity")
                .getJSONObject("runner")
                .getInt("running"),
        )
        assertEquals(
            "Current work",
            observations.latest!!
                .getJSONObject("runner_work")
                .getJSONArray("runner")
                .getJSONObject(0)
                .getString("title"),
        )
        assertNotNull(observations.latest!!.optJSONArray("commands"))
        assertEquals(
            "unreachable",
            anotherView.getJSONArray("runners").getJSONObject(0).getString("connection"),
        )
        observations.open("other-factory", old)
        assertEquals(
            "unreachable",
            observations.latest!!.getJSONArray("runners").getJSONObject(0).getString("connection"),
        )
        assertNull(observations.latest!!.optJSONObject("runner_work"))
    }

    @Test
    fun globalPresenceCanArriveBeforeTheFirstNavigationResponse() {
        val presence = JSONObject("""{"runners":[],"clients":[],"runner_work":{}}""")
        val state = Infrastructure.observePresence(null, presence, null)
        assertNotNull(state)
        val observations = Infrastructure.Observations()
        observations.update("factory", state, emptyList())
        observations.open("factory", JSONObject().put("projects", JSONArray()))
        assertNotNull(observations.latest!!.optJSONArray("runners"))
        assertNotNull(observations.latest!!.optJSONArray("projects"))
        assertNotNull(observations.latest!!.optJSONObject("runner_work"))
    }
}
