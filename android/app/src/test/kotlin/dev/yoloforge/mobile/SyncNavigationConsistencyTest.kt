package dev.yoloforge.mobile

import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class SyncNavigationConsistencyTest {
    @Test fun remoteCopyAndNavigationShareStatusAndColor() {
        val copy = JSONObject().put("commit", "main").put("fresh", true)
        val response = JSONObject().put("state", JSONObject().put("head", "main"))
            .put("copies", JSONObject().put("entries", JSONArray().put(copy)))
        for ((phase, expected) in listOf(
            "waiting" to ProjectSync.Status.INTEGRATION_WAITING,
            "syncing" to ProjectSync.Status.RUNNING,
            "local_changes" to ProjectSync.Status.LOCAL_CHANGES,
            "unavailable" to ProjectSync.Status.RETRYING,
            "current" to ProjectSync.Status.CURRENT,
        )) {
            copy.put("phase", phase)
            val sync = ProjectSync.fromStatus(response, "p", true)
            assertEquals(phase, expected, sync.summary)
            assertEquals(phase, sync.copyStatus(copy, true).color(), sync.summary.color())
            if (phase == "waiting") {
                assertEquals(FactoryStyle.BLUE, sync.summary.color())
                assertEquals(R.drawable.ic_clock, sync.summary.icon())
                assertNotEquals(ProjectSync.Status.RUNNING, sync.summary)
            }
        }
        copy.put("phase", "waiting").put("fresh", false)
        assertEquals(ProjectSync.Status.CURRENT, ProjectSync.fromStatus(response, "p", true).summary)
        assertEquals(ProjectSync.Status.OFFLINE, ProjectSync.fromStatus(response, "p", false).summary)
    }

    @Test fun aggregateWaitAndQueuedCheckoutUseBlueClocks() {
        val response = JSONObject().put("state", JSONObject().put("head", "main")
            .put("local_targets", JSONObject().put("waiting", 1)))
        val summary = ProjectSync.fromStatus(response, "p", true).summary
        assertEquals(ProjectSync.Status.LOCAL_BEHIND, summary)
        for (status in listOf(summary, ProjectSync.Status.QUEUED, ProjectSync.Status.CHECKOUT_WAITING)) {
            assertEquals(FactoryStyle.BLUE, status.color())
            assertEquals(R.drawable.ic_clock, status.icon())
        }
    }

    @Test fun runnerCheckoutAndNavigationUseTheSameProjection() {
        val runner = java.util.UUID.randomUUID().toString()
        val checkout = JSONObject().put("runner", runner).put("commit", "main")
        val response = JSONObject().put("state", JSONObject().put("head", "main"))
            .put("runners", JSONArray().put(JSONObject().put("id", runner).put("connection", "online")
                .put("project_sync_status", JSONObject().put("p", JSONObject()
                    .put("applied", "main").put("confirmed", true)))))
            .put("runner_checkouts", JSONArray().put(checkout))
        for (phase in listOf("waiting", "syncing", "local_changes", "unavailable", "current")) {
            checkout.put("phase", phase)
            val sync = ProjectSync.fromStatus(response, "p", true)
            val row = sync.rows.single()
            val tile = runnerCheckoutTile(SyncTile("Runner", "", row.status, "", ""),
                checkout, row.connected, "", null)
            assertEquals(phase, tile.status.color(), sync.summary.color())
            if (phase == "waiting") assertEquals(R.drawable.ic_clock, sync.summary.icon())
        }
    }
}
