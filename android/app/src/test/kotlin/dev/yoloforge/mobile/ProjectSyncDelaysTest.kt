package dev.yoloforge.mobile

import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class ProjectSyncDelaysTest {
    @Test
    fun sourceKeepsSubmissionCommandCauseAndRetryOnTheCorrectTarget() {
        val response =
            JSONObject(
                """{
            "delays":[
                {"source":"desktop/d1","integration":41,"command":"c1",
                 "blocker":"Konflikt in src/app.rs auf Runner Linux","retry_at_ms":13000},
                {"source":"personal/r1","integration":42,"command":null,
                 "blocker":"git fetch: Verbindung zurückgesetzt","retry_at_ms":null}
            ]
        }"""
            )
        val sync = ProjectSync.fromStatus(response, "p", true)
        val desktop = sync.delaysForDesktop("d1").single()
        assertEquals(
            "desktop/d1 · Einreichung 41 · Auftrag c1: Konflikt in src/app.rs auf Runner Linux",
            desktop.message(),
        )
        assertEquals(13000L, desktop.retryAtMs)
        assertEquals(
            "git fetch: Verbindung zurückgesetzt",
            sync.delaysForRunner("r1").single().blocker,
        )
        assertNull(sync.delaysForRunner("r1").single().command)
        assertNull(sync.delaysForRunner("r1").single().retryAtMs)
        assertTrue(sync.delaysForDesktop("other").isEmpty())
        val base =
            SyncTile("Runner", "", SyncStatus.RUNNING, "", "", delays = sync.delaysForRunner("r1"))
        val tile = runnerCheckoutTile(base, JSONObject().put("phase", "waiting"), true, "", null)
        assertEquals(base.delays, tile.delays)
    }

    @Test
    fun resolvedDependenciesDisappearAndOlderServersRemainCompatible() {
        val response =
            JSONObject()
                .put(
                    "delays",
                    JSONArray()
                        .put(
                            JSONObject()
                                .put("source", "desktop/d1")
                                .put("integration", 41)
                                .put("blocker", "Index wird geschrieben")
                        ),
                )
        assertEquals(1, ProjectSync.fromStatus(response, "p", true).delaysForDesktop("d1").size)
        response.put("delays", JSONArray())
        assertTrue(ProjectSync.fromStatus(response, "p", true).delays.isEmpty())
        response.remove("delays")
        assertTrue(ProjectSync.fromStatus(response, "p", true).delays.isEmpty())
    }
}
