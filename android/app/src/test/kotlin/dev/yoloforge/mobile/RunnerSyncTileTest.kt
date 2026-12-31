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
        val base =
            SyncTile(
                "Hetzner",
                "192.168.64.1",
                ProjectSync.Status.RETRYING,
                "a".repeat(40),
                "",
                messages = listOf("cache repair failed"),
                open = { opened = true },
                action = repair,
            )
        val checkout =
            JSONObject()
                .put("name", "localhost-server")
                .put("path", "/runner/project")
                .put("commit", "b".repeat(40))
                .put("error", "index.lock already exists")
                .put("phase", "unavailable")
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
    fun synchronousRunnerHasNoTakeoverAndMissingComparisonDoesNotInventChanges() {
        val checkout = JSONObject().put("phase", "current").put("commit", "a")
        val base = SyncTile("Runner", "ip", ProjectSync.Status.CURRENT, "a", "")
        val tile = runnerCheckoutTile(base, checkout, true, "Aktuell", SyncAction("Integrate") {})
        assertEquals(ProjectSync.Status.CURRENT, tile.status)
        assertNull(tile.secondaryAction)
        assertNull(tile.autoSubmitAtMs)
        val sync =
            ProjectSync(
                JSONObject()
                    .put("project_sync", JSONObject().put("p", JSONObject().put("head", "head"))),
                "p",
                true,
            )
        assertEquals("Kein Git-Abstand vorhanden", sync.distance("other", null))
        assertEquals("Aktuell", sync.distance("head", null))
    }

    @Test
    fun localChangesUseReportedDeadlineAndSameTakeoverAction() {
        val checkout = JSONObject().put("phase", "local_changes").put("auto_submit_at_ms", 301000L)
        val action = SyncAction(runnerCheckoutTakeoverLabel(checkout)) {}
        val tile = runnerCheckoutTile(null, checkout, true, "Kein Git-Abstand vorhanden", action)
        assertEquals(ProjectSync.Status.AUTO_SUBMIT, tile.status)
        assertEquals(FactoryStyle.BLUE, tile.status.color())
        assertEquals(R.drawable.ic_box_arrow_up, tile.icon())
        assertEquals(301000L, tile.autoSubmitAtMs)
        assertEquals("Jetzt direkt übernehmen", tile.secondaryAction?.title)
        checkout.put("request", "queued")
        val queued = runnerCheckoutTile(null, checkout, true, "", action)
        assertEquals(ProjectSync.Status.QUEUED, queued.status)
        assertNull(queued.secondaryAction)
        assertNull(queued.autoSubmitAtMs)
        assertEquals(
            listOf("Übernahme eingereiht; wartet auf den Hintergrund-Sync des Runners."),
            queued.messages,
        )
        checkout.put("phase", "syncing")
        val running = runnerCheckoutTile(null, checkout, true, "", action)
        assertEquals(ProjectSync.Status.RUNNING, running.status)
        assertTrue(running.messages.isEmpty())
    }

    @Test
    fun waitingOfflineAndErrorsNameTheActualBlocker() {
        val checkout = JSONObject().put("phase", "waiting")
        val action = SyncAction("Integrate") {}
        val waiting = runnerCheckoutTile(null, checkout, true, "", action)
        assertEquals(listOf("Warte auf Git-Rückmeldung des Runners."), waiting.messages)
        assertEquals("Warte auf Git-Rückmeldung", waiting.status.runnerLabel())
        assertNull(waiting.secondaryAction)
        assertEquals(
            listOf("Wartet auf den ersten Factory-Referenzstand."),
            runnerCheckoutTile(null, checkout, true, "", action, false).messages,
        )
        checkout.put("request", "queued")
        val offline = runnerCheckoutTile(null, checkout, false, "", action)
        assertEquals(ProjectSync.Status.CHECKOUT_OFFLINE, offline.status)
        assertTrue(offline.messages.isEmpty())
        checkout.remove("request")
        checkout.put("phase", "unavailable").put("error", "fatal: index.lock")
        assertEquals(
            ProjectSync.Status.RETRYING,
            runnerCheckoutTile(null, checkout, true, "", action).status,
        )
        assertEquals(
            listOf("fatal: index.lock"),
            runnerCheckoutTile(null, checkout, true, "", action).messages,
        )
        assertEquals("Übernahme erneut versuchen", runnerCheckoutTakeoverLabel(checkout))
        val last = "a".repeat(40)
        val stale =
            SyncTile(
                "Runner",
                "ip",
                ProjectSync.Status.RETRYING,
                last,
                "",
                messages = listOf("earlier failure"),
                action = action,
            )
        val disconnected = runnerCheckoutTile(stale, checkout, false, "10 Commits zurück", action)
        assertEquals(ProjectSync.Status.CHECKOUT_OFFLINE, disconnected.status)
        assertEquals(FactoryStyle.MUTED, disconnected.status.color())
        assertEquals("Offline", disconnected.runnerStatus)
        assertEquals(last, disconnected.commit)
        assertTrue(disconnected.messages.isEmpty())
        assertEquals("", disconnected.distance)
        assertNull(disconnected.action)
        assertNull(disconnected.secondaryAction)
        assertEquals("fatal: index.lock", checkout.getString("error"))
    }

    @Test
    fun currentCheckoutCannotHideRunnerWorkAndPendingRequestDisablesOnlyIntegration() {
        val repair = SyncAction("Repair") {}
        val checkout = JSONObject().put("phase", "current").put("request", "pending")
        for (status in
            listOf(
                ProjectSync.Status.RUNNING,
                ProjectSync.Status.QUEUED,
                ProjectSync.Status.RETRYING,
            )) {
            val base = SyncTile("Runner", "ip", status, "", "", action = repair)
            val tile = runnerCheckoutTile(base, checkout, true, "", SyncAction("Integrate") {})
            assertEquals(status, tile.status)
            assertSame(repair, tile.action)
            assertNull(tile.secondaryAction)
        }
        assertEquals(
            ProjectSync.Status.CHECKOUT_OFFLINE,
            runnerCheckoutTile(null, checkout, false, "", null).status,
        )
    }
}
