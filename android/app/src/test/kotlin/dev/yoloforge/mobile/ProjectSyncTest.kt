package dev.yoloforge.mobile

import java.util.UUID
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class ProjectSyncTest {
    @Test
    fun observationsPreferCacheWithoutReplacingLiveRunnerReceipts() {
        val offline = UUID.randomUUID().toString()
        val live = UUID.randomUUID().toString()
        val observed =
            JSONObject()
                .put("$offline/main", "old")
                .put("$offline/cache", "cached")
                .put("$live/cache", "stale")
                .put("invalid/cache", "invalid")
        val runner =
            JSONObject()
                .put("id", live)
                .put("connection", "online")
                .put(
                    "project_sync_status",
                    JSONObject().put("p", JSONObject().put("applied", "new")),
                )
        val response =
            JSONObject()
                .put("state", JSONObject().put("observed", observed))
                .put("runners", JSONArray().put(runner))
        val rows = ProjectSync.fromStatus(response, "p", true).rows
        assertEquals(
            mapOf(offline to "cached", live to "new"),
            rows.associate { it.id to it.applied },
        )
    }

    @Test
    fun targetsSortByNameThenIdentity() {
        val entries = JSONArray()
        val runners = JSONArray()
        for ((id, name) in listOf("3" to "Desktop", "2" to "beatricewin", "1" to "BEATRICEWIN")) {
            entries.put(JSONObject().put("desktop", id).put("name", name))
            runners.put(JSONObject().put("id", id).put("name", name))
        }
        val sync =
            ProjectSync.fromStatus(
                JSONObject()
                    .put("copies", JSONObject().put("entries", entries))
                    .put("runners", runners),
                "p",
                true,
            )
        assertEquals(listOf("1", "2", "3"), sync.orderedCopies.map { it.getString("desktop") })
        assertEquals(listOf("1", "2", "3"), sync.rows.map { it.id })
    }

    @Test
    fun remoteRunnerIntegrationIsProjectScopedAndUsesStoredCheckoutState() {
        val project = UUID.randomUUID().toString()
        val runner = UUID.randomUUID().toString()
        assertEquals(
            "/v1/projects/" + project + "/runner-checkouts/" + runner + "/integrate",
            ProjectSync.runnerCheckoutPath(project, runner),
        )
        val checkout = JSONObject().put("runner", runner).put("phase", "local_changes")
        assertEquals(SyncStatus.CHECKOUT_CHANGES, checkout.checkoutReport().checkoutStatus)
        assertEquals(
            FactoryStyle.AMBER.toLong(),
            checkout.checkoutReport().checkoutStatus.color().toLong(),
        )
        checkout.put("phase", "waiting").put("request", UUID.randomUUID().toString())
        assertEquals(SyncStatus.CHECKOUT_WAITING, checkout.checkoutReport().checkoutStatus)
        assertEquals(
            R.drawable.ic_clock.toLong(),
            checkout.checkoutReport().checkoutStatus.icon().toLong(),
        )
        checkout.put("phase", "unavailable").put("error", "Git index is locked")
        assertEquals(SyncStatus.UNAVAILABLE, checkout.checkoutReport().checkoutStatus)
    }

    @Test
    fun temporaryConnectionWaitIsBlueAndOfflineCheckoutNeverLooksRunning() {
        val checkout = JSONObject().put("phase", "waiting").put("error", "Factory transport failed")
        val status = checkout.checkoutReport().status(SyncStatus.CURRENT, true)
        assertEquals(SyncStatus.CONNECTION_WAITING, status)
        assertEquals(FactoryStyle.BLUE, status.color())
        assertEquals(R.drawable.ic_clock, status.icon())
        checkout.put("phase", "syncing").remove("error")
        assertEquals(
            SyncStatus.CHECKOUT_OFFLINE,
            checkout.checkoutReport().status(SyncStatus.RUNNING, false),
        )
    }

    @Test
    fun generalIntegratorWorkNeverAnimatesCurrentProjectOrFactory() {
        val project = "p"
        val runner = UUID.randomUUID().toString()
        val head = "a".repeat(40)
        val integration = JSONObject()
        val general = JSONObject().put("waiting", 1).put("working", true)
        val copies = JSONObject().put("waiting", 0).put("working", false)
        val state =
            JSONObject()
                .put("head", head)
                .put("integration", integration)
                .put("integrator", general)
                .put("local_targets", copies)
        val response =
            JSONObject()
                .put("state", state)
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
                                            project,
                                            JSONObject().put("applied", head).put("confirmed", true),
                                        ),
                                )
                        ),
                )
        for (working in booleanArrayOf(true, false)) for (blocked in booleanArrayOf(false, true)) {
            general.put("working", working).put("blocked", blocked)
            val sync = ProjectSync.fromStatus(response, project, true)
            assertEquals(SyncStatus.CURRENT, sync.summary)
            assertEquals(SyncStatus.CURRENT, sync.factoryStatus(true))
            assertEquals(FactoryStyle.GREEN.toLong(), sync.summary.color().toLong())
        }
        integration.put("waiting", 1)
        var sync = ProjectSync.fromStatus(response, project, true)
        assertEquals(SyncStatus.INTEGRATION_WAITING, sync.summary)
        assertEquals(SyncStatus.INTEGRATION_WAITING, sync.factoryStatus(true))
        integration.put("working", true)
        sync = ProjectSync.fromStatus(response, project, true)
        assertEquals(SyncStatus.RUNNING, sync.summary)
        assertEquals(SyncStatus.RUNNING, sync.factoryStatus(true))
        integration.put("working", false).put("blocked", true)
        assertEquals(SyncStatus.RETRYING, ProjectSync.fromStatus(response, project, true).summary)
        integration.remove("waiting")
        integration.remove("blocked")
        copies.put("working", true)
        assertEquals(SyncStatus.CURRENT, ProjectSync.fromStatus(response, project, true).summary)
    }

    @Test
    fun localCopyRemovalTargetsOnlyOneProjectAndDesktop() {
        val project = UUID.randomUUID().toString()
        val desktop = UUID.randomUUID().toString()
        val path = ProjectSync.targetRemovalPath(project, desktop)
        assertEquals("/v1/projects/" + project + "/local-targets/" + desktop, path)
        assertTrue(ProjectSync.targetRemoval("DELETE", path))
        assertFalse(ProjectSync.targetRemoval("GET", path))
        assertFalse(ProjectSync.targetRemoval("DELETE", path + "/extra"))
        assertFalse(
            ProjectSync.targetRemoval("DELETE", "/v1/projects/" + project + "/local-targets")
        )
        assertFalse(
            ProjectSync.targetRemoval("DELETE", "/v1/projects/invalid/local-targets/" + desktop)
        )
        assertFalse(
            ProjectSync.targetRemoval(
                "DELETE",
                "/v1/projects/" + project + "/local-targets/invalid",
            )
        )
    }

    @Test
    fun mergerInputDoesNotHideActualTransfersOrSyncErrors() {
        val id = UUID.randomUUID().toString()
        val head = "a".repeat(40)
        val evidence = JSONObject().put("applied", head).put("confirmed", true)
        val copies = JSONObject()
        val state =
            JSONObject()
                .put("head", head)
                .put("local_targets", copies)
                .put(
                    "integration",
                    JSONObject().put("waiting", 1).put("working", true).put("blocked", true),
                )
        val response =
            JSONObject()
                .put("state", state)
                .put("requires_input", true)
                .put(
                    "runners",
                    JSONArray()
                        .put(
                            JSONObject()
                                .put("id", id)
                                .put("connection", "online")
                                .put("project_sync_status", JSONObject().put("p", evidence))
                        ),
                )
        assertEquals(SyncStatus.RUNNING, ProjectSync.fromStatus(response, "p", true).summary)
        state
            .getJSONObject("integration")
            .put("working", false)
            .put("blocked", false)
            .put("waiting", 0)
        evidence.put("syncing", true)
        assertEquals(SyncStatus.RUNNING, ProjectSync.fromStatus(response, "p", true).summary)
        evidence.put("syncing", false)
        state.put("blocked", JSONObject().put(id, "Git fetch failed"))
        assertEquals(SyncStatus.RETRYING, ProjectSync.fromStatus(response, "p", true).summary)
        state.remove("blocked")
        copies.put("working", true)
        assertEquals(SyncStatus.CURRENT, ProjectSync.fromStatus(response, "p", true).summary)
        copies.put("working", false).put("blocked", true)
        assertEquals(SyncStatus.CURRENT, ProjectSync.fromStatus(response, "p", true).summary)
        copies.put("blocked", false)
        state.put("head", "b".repeat(40))
        assertEquals(SyncStatus.UNKNOWN, ProjectSync.fromStatus(response, "p", true).summary)
    }

    @Test
    fun offlineRunnerNamesConnectionWaitAndUsesNeutralColor() {
        assertEquals("Offline", SyncStatus.OFFLINE.runnerLabel())
        assertEquals(FactoryStyle.MUTED.toLong(), SyncStatus.OFFLINE.color().toLong())
    }

    @Test
    fun offlineCopiesAreNeutralRegardlessOfLastReportedPhase() {
        val sync =
            ProjectSync.fromStatus(
                JSONObject().put("state", JSONObject().put("head", "main")),
                "p",
                true,
            )
        for (phase in
            arrayOf<String>("current", "syncing", "local_changes", "waiting", "unavailable")) {
            for (online in booleanArrayOf(false, true)) for (fresh in booleanArrayOf(false, true)) {
                if (online && fresh) continue
                val copy =
                    JSONObject().put("phase", phase).put("fresh", fresh).put("commit", "main")
                val status = sync.copyStatus(copy, online)
                assertEquals(phase + "/" + online + "/" + fresh, SyncStatus.COPY_OFFLINE, status)
                assertEquals(FactoryStyle.MUTED.toLong(), status.color().toLong())
                assertEquals("Warte auf Sync · GUI offline", status.label)
                assertEquals(R.drawable.ic_minus.toLong(), status.icon().toLong())
            }
        }
    }

    @Test
    fun connectedCopiesKeepTheirActualStatusColors() {
        val sync =
            ProjectSync.fromStatus(
                JSONObject().put("state", JSONObject().put("head", "main")),
                "p",
                true,
            )
        val phases =
            arrayOf<String?>("current", "syncing", "local_changes", "waiting", "unavailable")
        val statuses =
            arrayOf<SyncStatus?>(
                SyncStatus.CURRENT,
                SyncStatus.RUNNING,
                SyncStatus.LOCAL_CHANGES,
                SyncStatus.CHECKOUT_WAITING,
                SyncStatus.UNAVAILABLE,
            )
        val colors =
            intArrayOf(
                FactoryStyle.GREEN,
                FactoryStyle.BLUE,
                FactoryStyle.AMBER,
                FactoryStyle.BLUE,
                FactoryStyle.RED,
            )
        for (i in phases.indices) {
            val copy = JSONObject().put("phase", phases[i]).put("fresh", true).put("commit", "main")
            val status = sync.copyStatus(copy, true)
            assertEquals(phases[i], statuses[i], status)
            assertEquals(phases[i], colors[i].toLong(), status.color().toLong())
        }
    }

    @Test
    fun legacyValidationDoesNotOverrideActualSyncIntegration() {
        val check =
            JSONObject()
                .put("integration", 380)
                .put("state", "failed")
                .put("exit_code", 1)
                .put("repair_role", "engineer")
                .put("repair_state", "accepted")
        val state =
            JSONObject()
                .put("head", "a".repeat(40))
                .put(
                    "integration",
                    JSONObject()
                        .put("waiting", 7)
                        .put("working", true)
                        .put("blocked", true)
                        .put("check", check),
                )
        val response = JSONObject().put("state", state).put("runners", JSONArray())
        for (phase in
            arrayOf<String>(
                "queued",
                "running",
                "failed",
                "script_error",
                "interrupted",
                "succeeded",
            )) {
            for (repair in arrayOf<String>("pending", "accepted", "failed", "succeeded", "")) {
                for (input in booleanArrayOf(false, true)) {
                    check.put("state", phase).put("repair_state", repair)
                    response.put("requires_input", input)
                    val sync = ProjectSync.fromStatus(response, "p", true)
                    assertEquals(phase + "/" + repair, SyncStatus.RUNNING, sync.factoryStatus(true))
                    assertEquals(phase + "/" + repair, SyncStatus.RUNNING, sync.summary)
                    assertEquals(SyncStatus.OFFLINE, sync.factoryStatus(false))
                }
            }
        }
    }

    @Test
    fun showsDistanceOnlyForTheMatchingFactoryHeadAndCopy() {
        val comparison =
            JSONObject()
                .put("head", "main")
                .put(
                    "distances",
                    JSONObject()
                        .put("old", JSONObject().put("ahead", 0).put("behind", 3))
                        .put("fork", JSONObject().put("ahead", 2).put("behind", 1))
                        .put("ahead", JSONObject().put("ahead", 4).put("behind", 0)),
                )
        val response =
            JSONObject()
                .put("state", JSONObject().put("head", "main"))
                .put("comparison", comparison)
        val sync = ProjectSync.fromStatus(response, "p", true)
        assertEquals("3 Commits zurück", sync.distance("old", sync.comparison))
        assertEquals("Abgezweigt: +2 / −1", sync.distance("fork", sync.comparison))
        assertEquals("Voraus: 4", sync.distance("ahead", sync.comparison))
        assertEquals("Aktuell", sync.distance("main", null))
        assertEquals("Kein Git-Abstand vorhanden", sync.distance("unreported", sync.comparison))
        comparison.put("head", "different")
        assertEquals("Kein Git-Abstand vorhanden", sync.distance("old", sync.comparison))
    }

    @Test
    fun distanceShowsOnlyActualWorkAndTheConcreteGitError() {
        val comparison = JSONObject().put("head", "main").put("distances", JSONObject())
        val observations = JSONObject()
        comparison.put("observations", observations)
        val sync =
            ProjectSync.fromStatus(
                JSONObject()
                    .put("state", JSONObject().put("head", "main"))
                    .put("comparison", comparison),
                "p",
                true,
            )
        assertEquals("Kein Git-Abstand vorhanden", sync.distance("copy", comparison))
        observations.put("copy", "pending")
        assertEquals("Kein Git-Abstand vorhanden", sync.distance("copy", comparison))
        observations.put("copy", "running")
        assertEquals("Berechne Git-Abstand", sync.distance("copy", comparison))
        observations.put("copy", "failed")
        comparison.put("errors", JSONObject().put("copy", "fatal: bad object copy"))
        assertEquals("fatal: bad object copy", sync.distance("copy", comparison))
        comparison.put("head", "old")
        assertEquals("Kein Git-Abstand vorhanden", sync.distance("copy", comparison))
        assertEquals(FactoryStyle.MUTED.toLong(), SyncStatus.UNKNOWN.color().toLong())
        assertEquals(FactoryStyle.RED.toLong(), SyncStatus.RETRYING.color().toLong())
    }

    @Test
    fun queuedRepairIsNotRunningWork() {
        val runner = UUID.randomUUID().toString()
        val evidence = JSONObject().put("applied", "main").put("confirmed", true)
        val response =
            JSONObject()
                .put(
                    "state",
                    JSONObject()
                        .put("head", "main")
                        .put("repairs", JSONObject().put(runner, UUID.randomUUID().toString())),
                )
                .put(
                    "runners",
                    JSONArray()
                        .put(
                            JSONObject()
                                .put("id", runner)
                                .put("connection", "online")
                                .put("project_sync_status", JSONObject().put("p", evidence))
                        ),
                )
        assertEquals(SyncStatus.QUEUED, ProjectSync.fromStatus(response, "p", true).summary)
        evidence.put("syncing", true)
        assertEquals(SyncStatus.RUNNING, ProjectSync.fromStatus(response, "p", true).summary)
    }

    @Test
    fun pendingUploadOutranksPassiveCheckoutWait() {
        val copies = JSONObject().put("waiting", 1).put("local_changes", true)
        val state = JSONObject().put("head", "a".repeat(40)).put("local_targets", copies)
        val upload =
            JSONObject()
                .put("phase", "local_changes")
                .put("commit", "a".repeat(40))
                .put("connected", true)
        val behind =
            JSONObject()
                .put("phase", "current")
                .put("commit", "b".repeat(40))
                .put("connected", true)
        val response =
            JSONObject()
                .put("state", state)
                .put("runners", JSONArray())
                .put("copies", JSONObject().put("entries", JSONArray().put(upload).put(behind)))
        val sync = ProjectSync.fromStatus(response, "p", true)
        assertEquals(SyncStatus.LOCAL_CHANGES, sync.summary)
        assertEquals("Lokale Änderungen vorhanden", sync.summary.label)
        assertEquals(FactoryStyle.AMBER.toLong(), sync.summary.color().toLong())
        assertEquals(R.drawable.ic_box_arrow_up.toLong(), sync.summary.icon().toLong())
        copies.put("local_changes", false)
        upload.put("phase", "current")
        assertEquals(SyncStatus.LOCAL_BEHIND, ProjectSync.fromStatus(response, "p", true).summary)
        copies.put("local_changes", true)
        copies.put("waiting", 0)
        upload.put("phase", "local_changes")
        assertEquals(SyncStatus.LOCAL_CHANGES, ProjectSync.fromStatus(response, "p", true).summary)
    }

    @Test
    fun manualErrorsRetryAndSyncAllTakePriorityOverUpload() {
        val copies = JSONObject().put("local_changes", true)
        val integration = JSONObject()
        val state =
            JSONObject()
                .put("head", "a".repeat(40))
                .put("local_targets", copies)
                .put("integration", integration)
        val copy =
            JSONObject()
                .put("phase", "local_changes")
                .put("commit", "b".repeat(40))
                .put("connected", true)
        val response =
            JSONObject()
                .put("state", state)
                .put("runners", JSONArray())
                .put("copies", JSONObject().put("entries", JSONArray().put(copy)))
        assertEquals(SyncStatus.LOCAL_CHANGES, ProjectSync.fromStatus(response, "p", true).summary)
        integration.put("waiting", 1)
        assertEquals(
            SyncStatus.INTEGRATION_WAITING,
            ProjectSync.fromStatus(response, "p", true).summary,
        )
        integration.put("working", true)
        assertEquals(SyncStatus.RUNNING, ProjectSync.fromStatus(response, "p", true).summary)
        integration.put("blocked", true)
        assertEquals(SyncStatus.RUNNING, ProjectSync.fromStatus(response, "p", true).summary)
        response.put("requires_input", true)
        assertEquals(SyncStatus.RUNNING, ProjectSync.fromStatus(response, "p", true).summary)
        response.put("requires_input", false)
        copies.put("blocked", true)
        assertEquals(SyncStatus.RUNNING, ProjectSync.fromStatus(response, "p", true).summary)
        copies.remove("blocked")
        state.put("conflict", JSONArray().put("b".repeat(40)))
        assertEquals(SyncStatus.RUNNING, ProjectSync.fromStatus(response, "p", true).summary)
        integration.put("working", false)
        assertEquals(SyncStatus.RETRYING, ProjectSync.fromStatus(response, "p", true).summary)
        assertEquals(
            SyncStatus.RETRYING,
            ProjectSync.fromStatus(response, "p", true).factoryStatus(true),
        )
        val check = JSONObject().put("state", "running")
        integration.put("check", check)
        assertEquals(SyncStatus.RETRYING, ProjectSync.fromStatus(response, "p", true).summary)
        check.put("state", "failed").put("repair_state", "accepted")
        assertEquals(SyncStatus.RETRYING, ProjectSync.fromStatus(response, "p", true).summary)
        assertEquals(
            SyncStatus.RETRYING,
            ProjectSync.fromStatus(response, "p", true).factoryStatus(true),
        )
        response.put("requires_input", true)
        assertEquals(SyncStatus.RETRYING, ProjectSync.fromStatus(response, "p", true).summary)
        copies.put("working", true)
        copy.put("phase", "syncing")
        assertEquals(SyncStatus.RUNNING, ProjectSync.fromStatus(response, "p", true).summary)
    }

    @Test
    fun candidateValidationDoesNotOverrideActualCopySynchronization() {
        val check = JSONObject().put("integration", 1714).put("state", "failed").put("exit_code", 1)
        val state =
            JSONObject()
                .put("head", "main")
                .put("local_targets", JSONObject().put("working", true))
                .put("integration", JSONObject().put("check", check))
        val copy = JSONObject().put("phase", "syncing").put("commit", "main").put("connected", true)
        val response =
            JSONObject()
                .put("state", state)
                .put("runners", JSONArray())
                .put("copies", JSONObject().put("entries", JSONArray().put(copy)))
        val sync = ProjectSync.fromStatus(response, "p", true)
        assertEquals(SyncStatus.RUNNING, sync.summary)
        assertEquals(FactoryStyle.BLUE.toLong(), sync.summary.color().toLong())
        check.put("repair_state", "pending")
        assertEquals(SyncStatus.RUNNING, ProjectSync.fromStatus(response, "p", true).summary)
        check.put("repair_state", "accepted")
        assertEquals(SyncStatus.RUNNING, ProjectSync.fromStatus(response, "p", true).summary)
        check.put("state", "succeeded")
        state.put("local_targets", JSONObject())
        copy.put("phase", "current")
        assertEquals(SyncStatus.CURRENT, ProjectSync.fromStatus(response, "p", true).summary)
    }

    @Test
    fun menuChecksTheConfirmedHeadAndActiveCheckouts() {
        val head = "a".repeat(40)
        val offline = UUID.randomUUID().toString()
        val evidence = JSONObject().put("confirmed", true).put("applied", head)
        val runner =
            JSONObject()
                .put("id", UUID.randomUUID().toString())
                .put("connection", "online")
                .put("project_sync_status", JSONObject().put("p", evidence))
        val copies = JSONObject()
        val state =
            JSONObject()
                .put("head", head)
                .put("local_targets", copies)
                .put("blocked", JSONObject().put(offline, "Earlier Git attempt"))
                .put("repairs", JSONObject().put(offline, "Queued repair"))
        val status = JSONObject().put("runners", JSONArray().put(runner)).put("state", state)
        val sync = ProjectSync.fromStatus(status, "p", true)
        assertEquals(SyncStatus.CURRENT, sync.summary)
        assertTrue(
            sync.rows.stream().anyMatch { row: ProjectSync.Row? ->
                requireNotNull(row).pending && requireNotNull(row).status == SyncStatus.OFFLINE
            }
        )
        assertEquals(SyncStatus.OFFLINE, ProjectSync.fromStatus(status, "p", false).summary)
        copies.put("waiting", 1)
        assertEquals(SyncStatus.CURRENT, ProjectSync.fromStatus(status, "p", true).summary)
        copies.remove("waiting")
        evidence.put("applied", "b".repeat(40))
        assertEquals(SyncStatus.UNKNOWN, ProjectSync.fromStatus(status, "p", true).summary)
        copies.put("local_changes", true)
        status.put(
            "copies",
            JSONObject()
                .put(
                    "entries",
                    JSONArray()
                        .put(
                            JSONObject()
                                .put("phase", "local_changes")
                                .put("commit", head)
                                .put("connected", true)
                        ),
                ),
        )
        assertEquals(SyncStatus.LOCAL_CHANGES, ProjectSync.fromStatus(status, "p", true).summary)
        assertEquals(
            R.drawable.ic_box_arrow_up.toLong(),
            ProjectSync.fromStatus(status, "p", true).summary.icon().toLong(),
        )
        copies.remove("local_changes")
        status.remove("copies")
        state.remove("head")
        runner.put("connection", "unreachable")
        assertEquals(SyncStatus.UNKNOWN, ProjectSync.fromStatus(status, "p", true).summary)
    }

    @Test
    fun retriesAreNotTerminalFailuresAndLiveWorkTakesPriority() {
        val id = "1832c095-eb6c-4699-a3a3-88de0741f48a"
        val evidence = JSONObject().put("syncing", false)
        val runner =
            JSONObject()
                .put("id", id)
                .put("name", "Laptop")
                .put("connection", "online")
                .put("project_sync_status", JSONObject().put("p", evidence))
        val state =
            JSONObject()
                .put("head", "a".repeat(40))
                .put("blocked", JSONObject().put(id, "Earlier Git attempt"))
        val snapshot =
            JSONObject()
                .put("runners", JSONArray().put(runner))
                .put("project_sync", JSONObject().put("p", state))
        assertEquals(SyncStatus.RETRYING, ProjectSync(snapshot, "p", true).rows.get(0).status)
        evidence.put("syncing", true)
        assertEquals(SyncStatus.RUNNING, ProjectSync(snapshot, "p", true).rows.get(0).status)
        runner.put("connection", "offline")
        assertEquals(SyncStatus.OFFLINE, ProjectSync(snapshot, "p", true).rows.get(0).status)
    }
}
