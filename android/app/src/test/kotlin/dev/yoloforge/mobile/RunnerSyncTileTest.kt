package dev.yoloforge.mobile

import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class RunnerSyncTileTest {
    @Test
    fun checkoutRetainsRunnerIdentityErrorsDetailsAndBothActions() {
        var opened = false
        val repair = SyncAction("Factory-Stand übernehmen") {}
        val integrate = SyncAction("Jetzt integrieren") {}
        val base = SyncTile("Hetzner", "192.168.64.1", ProjectSync.Status.RETRYING,
            "a".repeat(40), "", messages = listOf("cache repair failed"),
            open = { opened = true }, action = repair)
        val checkout = JSONObject().put("name", "localhost-server").put("path", "/runner/project")
            .put("commit", "b".repeat(40)).put("error", "index.lock already exists").put("phase", "unavailable")
        val tile = runnerCheckoutTile(base, checkout, true, "1 Commit zurück", integrate)
        assertEquals("Hetzner", tile.title)
        assertEquals("192.168.64.1 · /runner/project", tile.subtitle)
        assertEquals(ProjectSync.Status.RETRYING, tile.status)
        assertEquals(listOf("cache repair failed", "index.lock already exists"), tile.messages)
        assertEquals("b".repeat(40), tile.commit)
        assertSame(repair, tile.action)
        assertSame(integrate, tile.secondaryAction)
        tile.open!!.invoke()
        assertTrue(opened)
    }

    @Test
    fun currentCheckoutCannotHideRunnerWorkAndPendingRequestDisablesOnlyIntegration() {
        val repair = SyncAction("Repair") {}
        val checkout = JSONObject().put("phase", "current").put("request", "pending")
        for (status in listOf(ProjectSync.Status.RUNNING, ProjectSync.Status.QUEUED, ProjectSync.Status.RETRYING)) {
            val base = SyncTile("Runner", "ip", status, "", "", action = repair)
            val tile = runnerCheckoutTile(base, checkout, true, "", SyncAction("Integrate") {})
            assertEquals(status, tile.status)
            assertSame(repair, tile.action)
            assertNull(tile.secondaryAction)
        }
        assertEquals(ProjectSync.Status.CHECKOUT_OFFLINE, runnerCheckoutTile(null, checkout, false, "", null).status)
    }
}
