package dev.yoloforge.mobile

import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class SyncTargetFactsTest {
    @Test
    fun runnerCacheCommitCannotBeReportedAsTheLocalCheckoutCommit() {
        val base = SyncTile("Runner", "", SyncStatus.CURRENT, "cache123", "")
        val report = JSONObject().put("path", "/runner/main").put("phase", "waiting")
        val tile = runnerCheckoutTile(base, report, true, "", null, "main123")
        assertEquals("", tile.commit)
        assertEquals(
            "Kein lokaler Commit für /runner/main gemeldet · Factory-Commit main123",
            tile.runnerStatus,
        )
    }

    @Test
    fun missingReportNamesTheActualPathAndAvailableFactoryCommit() {
        val report = JSONObject().put("path", "/runner/project")
        assertEquals(
            "Noch keine Git-Meldung für /runner/project · Factory-Commit main123",
            gitTargetStand(report, "", "main123"),
        )
        report.put("seen_ms", 1234)
        assertEquals(
            "Kein lokaler Commit für /runner/project gemeldet · noch kein Factory-Commit gespeichert",
            gitTargetStand(report, "", ""),
        )
    }

    @Test
    fun reportedCommitsAreShownWithoutInferringWhyTheyDifferOrWhichCommandRuns() {
        val report =
            JSONObject()
                .put("path", "/runner/project")
                .put("phase", "syncing")
                .put("commit", "local123")
        val tile = runnerCheckoutTile(null, report, true, "", null, "main123")
        assertEquals(SyncStatus.RUNNING, tile.status)
        assertEquals("Lokaler Commit local123 · Factory-Commit main123", tile.runnerStatus)
        assertTrue(tile.messages.isEmpty())
        assertEquals(
            "Lokaler Commit same123 · Factory-Commit same123",
            gitTargetStand(report, "same123", "same123"),
        )
    }

    @Test
    fun dependencyReplacesGenericPendingAndRunningTextButRetainsIndependentFacts() {
        val detail =
            SyncDelay("personal/r1", "41", "c1", "git fetch: Verbindung zurückgesetzt", 13000)
        val report =
            JSONObject()
                .put("phase", "waiting")
                .put("request", "request123")
                .put("path", "/runner/project")
                .put("commit", "local123")
                .put("error", "git fetch: Verbindung zurückgesetzt")
                .put("seen_ms", 1234)
        val base = SyncTile("Runner", "", SyncStatus.RUNNING, "", "", delays = listOf(detail))
        val tile = runnerCheckoutTile(base, report, true, "", null, "main123")
        assertNull(tile.runnerStatus)
        assertEquals(listOf(detail), tile.delays)
        assertEquals(
            listOf("Letzte Git-Meldung: ${IntentHistoryProjection.time(1234)}"),
            tile.messages,
        )
        // Desktop reports use the same facts, without any extra status request.
        assertEquals(tile.messages, gitTargetMessages(report, true, listOf(detail)))
        report.put("error", "index.lock besteht bereits")
        assertEquals(
            listOf(
                "index.lock besteht bereits",
                "Letzte Git-Meldung: ${IntentHistoryProjection.time(1234)}",
            ),
            gitTargetMessages(report, true, listOf(detail)),
        )
    }

    @Test
    fun missingDependencyOnlyShowsTheReportedTakeoverRequestNotAnAssumedBlocker() {
        val report =
            JSONObject()
                .put("phase", "waiting")
                .put("request", "request123")
                .put("path", "/runner/project")
        assertEquals(
            listOf("Übernahmeauftrag request123 für /runner/project eingereiht."),
            gitTargetMessages(report, true, emptyList()),
        )
    }

    @Test
    fun factoryQueueNamesItsReportedCountAndDoesNotInventAnIntegrationWaitReason() {
        val integration = JSONObject().put("waiting", 2)
        val response =
            JSONObject()
                .put("state", JSONObject().put("head", "main123").put("integration", integration))
        assertEquals(
            "2 Sync-Einreichungen bei der Factory eingereiht.",
            ProjectSync.fromStatus(response, "p", true).factoryStand(),
        )
        integration.put("working", true)
        assertEquals(
            "Factory meldet aktive Sync-Verarbeitung.",
            ProjectSync.fromStatus(response, "p", true).factoryStand(),
        )
        integration.put("working", false).put("waiting", 0)
        assertEquals(
            "Factory-Commit main123",
            ProjectSync.fromStatus(response, "p", true).factoryStand(),
        )
    }
}
