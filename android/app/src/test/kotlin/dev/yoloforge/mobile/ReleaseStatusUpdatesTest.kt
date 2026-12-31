package dev.yoloforge.mobile

import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class ReleaseStatusUpdatesTest {
    private fun run(status: String, id: String = "release", project: String = "project") =
        JSONObject()
            .put("id", id)
            .put("project", project)
            .put("status", status)
            .put("started_unix_ms", 10)

    @Test
    fun completionUpdatesMenuAndListAndDoesNotRegressOnDelayedReads() {
        for (status in listOf("succeeded", "failed", "cancelled")) {
            val updates = ReleaseStatusUpdates()
            val stale =
                JSONObject().put("history", JSONArray().put(run("running"))).put("busy", true)
            assertTrue(updates.observe(run("running")))
            assertTrue(updates.observe(run(status).put("finished_unix_ms", 30)))
            updates.merge(stale)
            assertFalse(ProjectRelease.hasRunningRelease(stale))
            assertFalse(stale.getBoolean("busy"))
            assertEquals(status, stale.getJSONArray("history").getJSONObject(0).getString("status"))
            assertEquals(
                30,
                stale.getJSONArray("history").getJSONObject(0).getInt("finished_unix_ms"),
            )
            assertFalse(updates.observe(run("running")))
            val delayed = JSONObject().put("history", JSONArray().put(run("running")))
            updates.merge(delayed)
            assertFalse(ProjectRelease.hasRunningRelease(delayed))
        }
    }

    @Test
    fun eventsWorkBeforeOpeningListAndDoNotMixProjectsOrHistoricalPages() {
        val updates = ReleaseStatusUpdates()
        updates.observe(run("running"))
        assertTrue(updates.hasRunning("project", null))
        assertFalse(updates.hasRunning("other", null))
        val menu = JSONObject()
        updates.merge(menu, project = "project")
        assertTrue(ProjectRelease.hasRunningRelease(menu))
        val other = JSONObject()
        updates.merge(other, project = "other")
        assertFalse(ProjectRelease.hasRunningRelease(other))
        val historical = JSONObject().put("history", JSONArray().put(run("succeeded", "older")))
        updates.merge(historical, historical = true, project = "project")
        assertEquals(1, historical.getJSONArray("history").length())
        assertFalse(ProjectRelease.hasRunningRelease(historical))
        updates.observe(run("succeeded"))
        updates.merge(menu, project = "project", paused = true)
        assertTrue(menu.getBoolean("busy"))
        assertFalse(ProjectRelease.hasRunningRelease(menu))
        assertFalse(updates.hasRunning("project", menu))
        assertFalse(updates.hasRunning("project", null))
        updates.clear()
        val empty = JSONObject()
        updates.merge(empty, project = "project")
        assertFalse(ProjectRelease.hasRunningRelease(empty))
    }

    @Test
    fun terminalReadIsNotMaskedByAnEarlierStartEvent() {
        val updates = ReleaseStatusUpdates()
        updates.observe(run("running"))
        val finished = JSONObject().put("history", JSONArray().put(run("succeeded")))
        updates.merge(finished)
        assertFalse(updates.hasRunning("project", finished))
        assertFalse(updates.hasRunning("project", null))
    }
}
