package dev.yoloforge.mobile

import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class RunnerSyncTileTest {
    @Test
    fun disconnectedTargetKeepsLastReportedErrorWithoutClaimingOngoingWork() {
        val checkout =
            JSONObject()
                .put("phase", "syncing")
                .put("error", "git fetch: connection reset")
                .put("seen_ms", 123456L)
        val tile = runnerCheckoutTile(null, checkout, false, "", null)
        assertEquals(SyncStatus.CHECKOUT_OFFLINE, tile.status)
        assertEquals(
            listOf(
                "Letzte Git-Meldung: ${IntentHistoryProjection.time(123456L)}",
                "Zuletzt gemeldeter Git-Fehler: git fetch: connection reset",
            ),
            tile.messages,
        )
        assertNull(tile.action)
        assertNull(tile.secondaryAction)
    }

    @Test
    fun checkoutRetainsRunnerIdentityErrorsDetailsAndBothActions() {
        var opened = false
        val repair = SyncAction("Factory-Stand übernehmen") {}
        val integrate = SyncAction("Jetzt integrieren") {}
        val base =
            SyncTile(
                "Hetzner",
                "192.168.64.1",
                SyncStatus.RETRYING,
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
        assertEquals(SyncStatus.RETRYING, tile.status)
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
        val base = SyncTile("Runner", "ip", SyncStatus.CURRENT, "a", "")
        val tile = runnerCheckoutTile(base, checkout, true, "Aktuell", SyncAction("Integrate") {})
        assertEquals(SyncStatus.CURRENT, tile.status)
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
        assertEquals(SyncStatus.AUTO_SUBMIT, tile.status)
        assertEquals(FactoryStyle.BLUE, tile.status.color())
        assertEquals(R.drawable.ic_box_arrow_up, tile.status.icon())
        assertEquals(301000L, tile.autoSubmitAtMs)
        assertEquals("Jetzt direkt übernehmen", tile.secondaryAction?.title)
        checkout.put("request", "queued")
        val queued = runnerCheckoutTile(null, checkout, true, "", action)
        assertEquals(SyncStatus.QUEUED, queued.status)
        assertNull(queued.secondaryAction)
        assertNull(queued.autoSubmitAtMs)
        assertEquals(
            listOf("Übernahmeauftrag queued für diesen Checkout eingereiht."),
            queued.messages,
        )
        checkout.put("phase", "syncing")
        val running = runnerCheckoutTile(null, checkout, true, "", action)
        assertEquals(SyncStatus.RUNNING, running.status)
        assertTrue(running.messages.isEmpty())
    }

    @Test
    fun waitingOfflineAndErrorsNameTheActualBlocker() {
        val checkout = JSONObject().put("phase", "waiting")
        val action = SyncAction("Integrate") {}
        val waiting = runnerCheckoutTile(null, checkout, true, "", action)
        assertTrue(waiting.messages.isEmpty())
        assertEquals(
            "Kein lokaler Commit für diesen Checkout gemeldet · noch kein Factory-Commit gespeichert",
            waiting.runnerStatus,
        )
        assertNull(waiting.secondaryAction)
        assertEquals(
            "Kein lokaler Commit für diesen Checkout gemeldet · Factory-Commit factory-head",
            runnerCheckoutTile(null, checkout, true, "", action, "factory-head").runnerStatus,
        )
        checkout.put("request", "queued")
        val offline = runnerCheckoutTile(null, checkout, false, "", action)
        assertEquals(SyncStatus.CHECKOUT_OFFLINE, offline.status)
        assertTrue(offline.messages.isEmpty())
        checkout.remove("request")
        checkout.put("phase", "unavailable").put("error", "fatal: index.lock")
        assertEquals(
            SyncStatus.RETRYING,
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
                SyncStatus.RETRYING,
                last,
                "",
                messages = listOf("earlier failure"),
                action = action,
            )
        val disconnected = runnerCheckoutTile(stale, checkout, false, "10 Commits zurück", action)
        assertEquals(SyncStatus.CHECKOUT_OFFLINE, disconnected.status)
        assertEquals(FactoryStyle.MUTED, disconnected.status.color())
        assertEquals("Offline", disconnected.runnerStatus)
        assertEquals("", disconnected.commit)
        assertEquals(
            listOf("Zuletzt gemeldeter Git-Fehler: fatal: index.lock"),
            disconnected.messages,
        )
        assertEquals("", disconnected.distance)
        assertNull(disconnected.action)
        assertNull(disconnected.secondaryAction)
        assertEquals("fatal: index.lock", checkout.getString("error"))
    }

    @Test
    fun currentCheckoutCannotHideRunnerWorkAndPendingRequestDisablesOnlyIntegration() {
        val repair = SyncAction("Repair") {}
        val checkout = JSONObject().put("phase", "current").put("request", "pending")
        for (status in listOf(SyncStatus.RUNNING, SyncStatus.QUEUED, SyncStatus.RETRYING)) {
            val base = SyncTile("Runner", "ip", status, "", "", action = repair)
            val tile = runnerCheckoutTile(base, checkout, true, "", SyncAction("Integrate") {})
            assertEquals(status, tile.status)
            assertSame(repair, tile.action)
            assertNull(tile.secondaryAction)
        }
        assertEquals(
            SyncStatus.CHECKOUT_OFFLINE,
            runnerCheckoutTile(null, checkout, false, "", null).status,
        )
    }
}
