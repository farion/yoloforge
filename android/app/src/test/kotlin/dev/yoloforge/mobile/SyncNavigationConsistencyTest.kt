package dev.yoloforge.mobile

import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class SyncNavigationConsistencyTest {
    @Test
    fun remoteCopyAndNavigationShareStatusAndColor() {
        val copy = JSONObject().put("commit", "main").put("fresh", true)
        val response =
            JSONObject()
                .put("state", JSONObject().put("head", "main"))
                .put("copies", JSONObject().put("entries", JSONArray().put(copy)))
        for ((phase, expected) in
            listOf(
                "waiting" to ProjectSync.Status.CHECKOUT_WAITING,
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
        copy.put("phase", "local_changes").put("auto_submit_at_ms", 300_000L)
        val scheduled = ProjectSync.fromStatus(response, "p", true)
        assertEquals(FactoryStyle.BLUE, scheduled.copyStatus(copy, true).color())
        assertEquals(FactoryStyle.BLUE, scheduled.summary.color())
        assertEquals(R.drawable.ic_box_arrow_up, scheduled.summary.icon())
        copy.put("phase", "waiting").put("fresh", false)
        assertEquals(
            ProjectSync.Status.CURRENT,
            ProjectSync.fromStatus(response, "p", true).summary,
        )
        assertEquals(
            ProjectSync.Status.OFFLINE,
            ProjectSync.fromStatus(response, "p", false).summary,
        )
    }

    @Test
    fun staleAggregateCannotMakeNavigationBlueWithoutABlueRow() {
        val response =
            JSONObject()
                .put(
                    "state",
                    JSONObject()
                        .put("head", "main")
                        .put("local_targets", JSONObject().put("waiting", 1)),
                )
        val summary = ProjectSync.fromStatus(response, "p", true).summary
        assertEquals(ProjectSync.Status.CURRENT, summary)
        for (status in listOf(ProjectSync.Status.QUEUED, ProjectSync.Status.CHECKOUT_WAITING)) {
            assertEquals(FactoryStyle.BLUE, status.color())
            assertEquals(R.drawable.ic_clock, status.icon())
        }
    }

    @Test
    fun unchangedGitReportUsesTransportPresenceForBothNavigationAndCopy() {
        val desktop = java.util.UUID.randomUUID().toString()
        val copy =
            JSONObject()
                .put("desktop", desktop)
                .put("commit", "main")
                .put("phase", "waiting")
                .put("seen_ms", 1)
                .put("connected", true)
        val response =
            JSONObject()
                .put(
                    "state",
                    JSONObject()
                        .put("head", "main")
                        .put(
                            "local_targets",
                            JSONObject().put("waiting", 1).put("working", true).put("blocked", true),
                        ),
                )
                .put("copies", JSONObject().put("entries", JSONArray().put(copy)))
        val sync = ProjectSync.fromStatus(response, "p", true)
        assertEquals(ProjectSync.Status.CHECKOUT_WAITING, sync.summary)
        assertEquals(sync.copyStatus(copy, true).color(), sync.summary.color())
        val disconnected = ProjectSync.fromStatus(response, "p", true, JSONArray())
        assertEquals(ProjectSync.Status.COPY_OFFLINE, disconnected.copyStatus(copy, true))
        assertEquals(ProjectSync.Status.CURRENT, disconnected.summary)
        val reconnected = ProjectSync.fromStatus(response, "p", true, JSONArray().put(desktop))
        assertEquals(ProjectSync.Status.CHECKOUT_WAITING, reconnected.summary)
        copy.put("phase", "current")
        val current = ProjectSync.fromStatus(response, "p", true)
        assertEquals(ProjectSync.Status.CURRENT, current.summary)
        assertEquals(current.copyStatus(copy, true).color(), current.summary.color())
    }

    @Test
    fun runnerCheckoutAndNavigationUseTheSameProjection() {
        val runner = java.util.UUID.randomUUID().toString()
        val checkout = JSONObject().put("runner", runner).put("commit", "main")
        val response =
            JSONObject()
                .put("state", JSONObject().put("head", "main"))
                .put(
                    "runners",
                    JSONArray()
                        .put(
                            JSONObject()
                                .put("id", runner)
                                .put("connection", "online")
                                .put(
                                    "project_sync_status",
                                    JSONObject()
                                        .put(
                                            "p",
                                            JSONObject()
                                                .put("applied", "main")
                                                .put("confirmed", true),
                                        ),
                                )
                        ),
                )
                .put("runner_checkouts", JSONArray().put(checkout))
        for (phase in listOf("waiting", "syncing", "local_changes", "unavailable", "current")) {
            checkout.put("phase", phase)
            val sync = ProjectSync.fromStatus(response, "p", true)
            val row = sync.rows.single()
            val tile =
                runnerCheckoutTile(
                    SyncTile("Runner", "", row.status, "", ""),
                    checkout,
                    row.connected,
                    "",
                    null,
                )
            assertEquals(phase, tile.status.color(), sync.summary.color())
            if (phase == "waiting") assertEquals(R.drawable.ic_clock, sync.summary.icon())
        }
    }
}
