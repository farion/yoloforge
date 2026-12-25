package dev.yoloforge.mobile

import java.util.UUID
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test


class ProjectSyncTest {
    @Test
    fun remoteRunnerIntegrationIsProjectScopedAndUsesStoredCheckoutState() {
        val project = UUID.randomUUID().toString()
        val runner = UUID.randomUUID().toString()
        assertEquals(
            "/v1/projects/" + project + "/runner-checkouts/" + runner + "/integrate",
            ProjectSync.runnerCheckoutPath(project, runner)
        )
        val checkout = JSONObject().put("runner", runner).put("phase", "local_changes")
        assertEquals(
            ProjectSync.Status.CHECKOUT_CHANGES,
            ProjectSync.runnerCheckoutStatus(checkout)
        )
        assertEquals(
            FactoryStyle.AMBER.toLong(),
            ProjectSync.runnerCheckoutStatus(checkout).color().toLong()
        )
        checkout.put("phase", "waiting").put("request", UUID.randomUUID().toString())
        assertEquals(
            ProjectSync.Status.CHECKOUT_WAITING,
            ProjectSync.runnerCheckoutStatus(checkout)
        )
        assertEquals(
            R.drawable.ic_clock.toLong(),
            ProjectSync.runnerCheckoutStatus(checkout).icon().toLong()
        )
        checkout.put("error", "Git index is locked")
        assertEquals(ProjectSync.Status.UNAVAILABLE, ProjectSync.runnerCheckoutStatus(checkout))
    }

    @Test
    fun generalIntegratorWorkNeverAnimatesCurrentProjectOrFactory() {
        val project = "p"
        val runner = UUID.randomUUID().toString()
        val head = "a".repeat(40)
        val integration = JSONObject()
        val general = JSONObject().put("waiting", 1).put("working", true)
        val copies = JSONObject().put("waiting", 0).put("working", false)
        val state = JSONObject().put("head", head).put("integration", integration)
            .put("integrator", general).put("local_targets", copies)
        val response = JSONObject().put("state", state).put(
            "runners", JSONArray().put(
                JSONObject().put("id", runner).put("connection", "online")
                    .put(
                        "project_sync_status", JSONObject().put(
                            project,
                            JSONObject().put("applied", head).put("confirmed", true)
                        )
                    )
            )
        )
        for (working in booleanArrayOf(true, false)) for (blocked in booleanArrayOf(false, true)) {
            general.put("working", working).put("blocked", blocked)
            val sync = ProjectSync.fromStatus(response, project, true)
            assertEquals(ProjectSync.Status.CURRENT, sync.summary)
            assertEquals(ProjectSync.Status.CURRENT, sync.factoryStatus(true))
            assertEquals(FactoryStyle.GREEN.toLong(), sync.summary.color().toLong())
        }
        integration.put("waiting", 1)
        var sync = ProjectSync.fromStatus(response, project, true)
        assertEquals(ProjectSync.Status.CURRENT, sync.summary)
        assertEquals(ProjectSync.Status.CURRENT, sync.factoryStatus(true))
        integration.put("working", true)
        sync = ProjectSync.fromStatus(response, project, true)
        assertEquals(ProjectSync.Status.CURRENT, sync.summary)
        assertEquals(ProjectSync.Status.CURRENT, sync.factoryStatus(true))
        integration.put("working", false).put("blocked", true)
        assertEquals(
            ProjectSync.Status.CURRENT,
            ProjectSync.fromStatus(response, project, true).summary
        )
        integration.remove("waiting")
        integration.remove("blocked")
        copies.put("working", true)
        assertEquals(
            ProjectSync.Status.RUNNING,
            ProjectSync.fromStatus(response, project, true).summary
        )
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
            ProjectSync.targetRemoval(
                "DELETE",
                "/v1/projects/" + project + "/local-targets"
            )
        )
        assertFalse(
            ProjectSync.targetRemoval(
                "DELETE",
                "/v1/projects/invalid/local-targets/" + desktop
            )
        )
        assertFalse(
            ProjectSync.targetRemoval(
                "DELETE",
                "/v1/projects/" + project + "/local-targets/invalid"
            )
        )
    }

    @Test
    fun mergerInputDoesNotHideActualTransfersOrSyncErrors() {
        val id = UUID.randomUUID().toString()
        val head = "a".repeat(40)
        val evidence = JSONObject().put("applied", head).put("confirmed", true)
        val copies = JSONObject()
        val state = JSONObject().put("head", head).put("local_targets", copies)
            .put(
                "integration",
                JSONObject().put("waiting", 1).put("working", true).put("blocked", true)
            )
        val response = JSONObject().put("state", state).put("requires_input", true)
            .put(
                "runners", JSONArray().put(
                    JSONObject().put("id", id).put("connection", "online")
                        .put("project_sync_status", JSONObject().put("p", evidence))
                )
            )
        assertEquals(
            ProjectSync.Status.CURRENT,
            ProjectSync.fromStatus(response, "p", true).summary
        )
        evidence.put("syncing", true)
        assertEquals(
            ProjectSync.Status.RUNNING,
            ProjectSync.fromStatus(response, "p", true).summary
        )
        evidence.put("syncing", false)
        state.put("blocked", JSONObject().put(id, "Git fetch failed"))
        assertEquals(
            ProjectSync.Status.RETRYING,
            ProjectSync.fromStatus(response, "p", true).summary
        )
        state.remove("blocked")
        copies.put("working", true)
        assertEquals(
            ProjectSync.Status.RUNNING,
            ProjectSync.fromStatus(response, "p", true).summary
        )
        copies.put("working", false).put("blocked", true)
        assertEquals(
            ProjectSync.Status.NEEDS_INPUT,
            ProjectSync.fromStatus(response, "p", true).summary
        )
        copies.put("blocked", false)
        state.put("head", "b".repeat(40))
        assertEquals(
            ProjectSync.Status.UNKNOWN,
            ProjectSync.fromStatus(response, "p", true).summary
        )
    }

    @Test
    fun offlineRunnerNamesConnectionWaitAndUsesNeutralColor() {
        assertEquals(
            "Synchronisation wartet auf Runner-Verbindung",
            ProjectSync.Status.OFFLINE.runnerLabel()
        )
        assertEquals(FactoryStyle.MUTED.toLong(), ProjectSync.Status.OFFLINE.color().toLong())
    }

    @Test
    fun offlineCopiesAreNeutralRegardlessOfLastReportedPhase() {
        val sync = ProjectSync.fromStatus(
            JSONObject()
                .put("state", JSONObject().put("head", "main")), "p", true
        )
        for (phase in arrayOf<String>(
            "current",
            "syncing",
            "local_changes",
            "waiting",
            "unavailable"
        )) {
            for (online in booleanArrayOf(false, true)) for (fresh in booleanArrayOf(false, true)) {
                if (online && fresh) continue
                val copy =
                    JSONObject().put("phase", phase).put("fresh", fresh).put("commit", "main")
                val status = sync.copyStatus(copy, online)
                assertEquals(
                    phase + "/" + online + "/" + fresh,
                    ProjectSync.Status.COPY_OFFLINE,
                    status
                )
                assertEquals(FactoryStyle.MUTED.toLong(), status.color().toLong())
                assertEquals("Warte auf Sync · GUI offline", status.label)
                assertEquals(R.drawable.ic_minus.toLong(), status.icon().toLong())
            }
        }
    }

    @Test
    fun connectedCopiesKeepTheirActualStatusColors() {
        val sync = ProjectSync.fromStatus(
            JSONObject()
                .put("state", JSONObject().put("head", "main")), "p", true
        )
        val phases =
            arrayOf<String?>("current", "syncing", "local_changes", "waiting", "unavailable")
        val statuses = arrayOf<ProjectSync.Status?>(
            ProjectSync.Status.CURRENT,
            ProjectSync.Status.RUNNING,
            ProjectSync.Status.LOCAL_CHANGES,
            ProjectSync.Status.INTEGRATION_WAITING,
            ProjectSync.Status.UNAVAILABLE
        )
        val colors = intArrayOf(
            FactoryStyle.GREEN,
            FactoryStyle.BLUE,
            FactoryStyle.AMBER,
            FactoryStyle.AMBER,
            FactoryStyle.RED
        )
        for (i in phases.indices) {
            val copy = JSONObject().put("phase", phases[i]).put("fresh", true).put("commit", "main")
            val status = sync.copyStatus(copy, true)
            assertEquals(phases[i], statuses[i], status)
            assertEquals(phases[i], colors[i].toLong(), status.color().toLong())
        }
    }

    @Test
    fun validationAndRepairsReportWorkWaitAndFailureWithoutChangingFactoryReference() {
        val check = JSONObject().put("integration", 380).put("state", "failed").put("exit_code", 1)
            .put("repair_role", "engineer").put("repair_state", "accepted")
        val state = JSONObject().put("head", "a".repeat(40)).put(
            "integration",
            JSONObject().put("waiting", 7).put("working", true).put("blocked", true)
                .put("check", check)
        )
        val response = JSONObject().put("state", state).put("runners", JSONArray())
        for (phase in arrayOf<String>(
            "queued",
            "running",
            "failed",
            "script_error",
            "interrupted",
            "succeeded"
        )) {
            for (repair in arrayOf<String>("pending", "accepted", "failed", "succeeded", "")) {
                for (input in booleanArrayOf(false, true)) {
                    check.put("state", phase).put("repair_state", repair)
                    response.put("requires_input", input)
                    val sync = ProjectSync.fromStatus(response, "p", true)
                    assertEquals(
                        phase + "/" + repair,
                        ProjectSync.Status.CURRENT,
                        sync.factoryStatus(true)
                    )
                    var expected = ProjectSync.Status.CURRENT
                    if (phase == "running" || ((phase == "failed" || phase == "script_error") && repair == "accepted")) expected =
                        ProjectSync.Status.RUNNING
                    else if (phase == "queued" || ((phase == "failed" || phase == "script_error") && repair == "pending")) expected =
                        ProjectSync.Status.INTEGRATION_WAITING
                    else if (phase == "failed" || phase == "script_error") expected =
                        ProjectSync.Status.CHECK_FAILED
                    if (input && expected != ProjectSync.Status.CURRENT) expected =
                        ProjectSync.Status.NEEDS_INPUT
                    assertEquals(phase + "/" + repair, expected, sync.summary)
                    assertEquals(ProjectSync.Status.OFFLINE, sync.factoryStatus(false))
                }
            }
        }
    }

    @Test
    fun showsDistanceOnlyForTheMatchingFactoryHeadAndCopy() {
        val comparison = JSONObject().put("head", "main").put(
            "distances", JSONObject()
                .put("old", JSONObject().put("ahead", 0).put("behind", 3))
                .put("fork", JSONObject().put("ahead", 2).put("behind", 1))
                .put("ahead", JSONObject().put("ahead", 4).put("behind", 0))
        )
        val response = JSONObject().put("state", JSONObject().put("head", "main"))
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
        val sync = ProjectSync.fromStatus(
            JSONObject()
                .put("state", JSONObject().put("head", "main")).put("comparison", comparison),
            "p",
            true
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
        assertEquals(FactoryStyle.MUTED.toLong(), ProjectSync.Status.UNKNOWN.color().toLong())
        assertEquals(FactoryStyle.RED.toLong(), ProjectSync.Status.RETRYING.color().toLong())
    }

    @Test
    fun queuedRepairIsNotRunningWork() {
        val runner = UUID.randomUUID().toString()
        val evidence = JSONObject().put("applied", "main").put("confirmed", true)
        val response = JSONObject().put(
            "state", JSONObject().put("head", "main")
                .put("repairs", JSONObject().put(runner, UUID.randomUUID().toString()))
        )
            .put(
                "runners", JSONArray().put(
                    JSONObject().put("id", runner).put("connection", "online")
                        .put("project_sync_status", JSONObject().put("p", evidence))
                )
            )
        assertEquals(ProjectSync.Status.QUEUED, ProjectSync.fromStatus(response, "p", true).summary)
        evidence.put("syncing", true)
        assertEquals(
            ProjectSync.Status.RUNNING,
            ProjectSync.fromStatus(response, "p", true).summary
        )
    }

    @Test
    fun pendingUploadOutranksPassiveCheckoutWait() {
        val copies = JSONObject().put("waiting", 1).put("local_changes", true)
        val state = JSONObject().put("head", "a".repeat(40)).put("local_targets", copies)
        val response = JSONObject().put("state", state).put("runners", JSONArray())
        val sync = ProjectSync.fromStatus(response, "p", true)
        assertEquals(ProjectSync.Status.LOCAL_CHANGES, sync.summary)
        assertEquals("Lokale Änderungen vorhanden", sync.summary.label)
        assertEquals(FactoryStyle.AMBER.toLong(), sync.summary.color().toLong())
        assertEquals(R.drawable.ic_box_arrow_up.toLong(), sync.summary.icon().toLong())
        copies.put("local_changes", false)
        assertEquals(
            ProjectSync.Status.LOCAL_BEHIND,
            ProjectSync.fromStatus(response, "p", true).summary
        )
        copies.put("local_changes", true)
        copies.put("waiting", 0)
        assertEquals(
            ProjectSync.Status.LOCAL_CHANGES,
            ProjectSync.fromStatus(response, "p", true).summary
        )
    }

    @Test
    fun manualErrorsRetryAndSyncAllTakePriorityOverUpload() {
        val copies = JSONObject().put("local_changes", true)
        val integration = JSONObject()
        val state = JSONObject().put("head", "a".repeat(40))
            .put("local_targets", copies).put("integration", integration)
        val response = JSONObject().put("state", state).put("runners", JSONArray())
        assertEquals(
            ProjectSync.Status.LOCAL_CHANGES,
            ProjectSync.fromStatus(response, "p", true).summary
        )
        integration.put("waiting", 1)
        assertEquals(
            ProjectSync.Status.LOCAL_CHANGES,
            ProjectSync.fromStatus(response, "p", true).summary
        )
        integration.put("working", true)
        assertEquals(
            ProjectSync.Status.LOCAL_CHANGES,
            ProjectSync.fromStatus(response, "p", true).summary
        )
        integration.put("blocked", true)
        assertEquals(
            ProjectSync.Status.LOCAL_CHANGES,
            ProjectSync.fromStatus(response, "p", true).summary
        )
        response.put("requires_input", true)
        assertEquals(
            ProjectSync.Status.LOCAL_CHANGES,
            ProjectSync.fromStatus(response, "p", true).summary
        )
        response.put("requires_input", false)
        copies.put("blocked", true)
        assertEquals(
            ProjectSync.Status.NEEDS_INPUT,
            ProjectSync.fromStatus(response, "p", true).summary
        )
        copies.remove("blocked")
        state.put("conflict", JSONArray().put("b".repeat(40)))
        assertEquals(
            ProjectSync.Status.RETRYING,
            ProjectSync.fromStatus(response, "p", true).summary
        )
        integration.put("working", false)
        assertEquals(
            ProjectSync.Status.RETRYING,
            ProjectSync.fromStatus(response, "p", true).summary
        )
        assertEquals(
            ProjectSync.Status.RETRYING,
            ProjectSync.fromStatus(response, "p", true).factoryStatus(true)
        )
        val check = JSONObject().put("state", "running")
        integration.put("check", check)
        assertEquals(
            ProjectSync.Status.RETRYING,
            ProjectSync.fromStatus(response, "p", true).summary
        )
        check.put("state", "failed").put("repair_state", "accepted")
        assertEquals(
            ProjectSync.Status.RETRYING,
            ProjectSync.fromStatus(response, "p", true).summary
        )
        assertEquals(
            ProjectSync.Status.RETRYING,
            ProjectSync.fromStatus(response, "p", true).factoryStatus(true)
        )
        response.put("requires_input", true)
        assertEquals(
            ProjectSync.Status.RETRYING,
            ProjectSync.fromStatus(response, "p", true).summary
        )
        copies.put("working", true)
        assertEquals(
            ProjectSync.Status.RUNNING,
            ProjectSync.fromStatus(response, "p", true).summary
        )
    }

    @Test
    fun failedCandidateOverridesAStaleBusyCopyUntilRepairActuallyStarts() {
        val check = JSONObject().put("integration", 1714).put("state", "failed").put("exit_code", 1)
        val state = JSONObject().put("head", "main")
            .put("local_targets", JSONObject().put("working", true))
            .put("integration", JSONObject().put("check", check))
        val response = JSONObject().put("state", state).put("runners", JSONArray())
        val sync = ProjectSync.fromStatus(response, "p", true)
        assertEquals(ProjectSync.Status.CHECK_FAILED, sync.summary)
        assertEquals(FactoryStyle.RED.toLong(), sync.summary.color().toLong())
        assertTrue(sync.validationMessages().get(0).contains("#1714"))
        check.put("repair_state", "pending")
        assertEquals(
            ProjectSync.Status.INTEGRATION_WAITING,
            ProjectSync.fromStatus(response, "p", true).summary
        )
        check.put("repair_state", "accepted")
        assertEquals(
            ProjectSync.Status.RUNNING,
            ProjectSync.fromStatus(response, "p", true).summary
        )
        check.put("state", "succeeded")
        state.put("local_targets", JSONObject())
        assertEquals(
            ProjectSync.Status.CURRENT,
            ProjectSync.fromStatus(response, "p", true).summary
        )
    }

    @Test
    fun menuChecksTheConfirmedHeadAndActiveCheckouts() {
        val head = "a".repeat(40)
        val offline = UUID.randomUUID().toString()
        val evidence = JSONObject().put("confirmed", true).put("applied", head)
        val runner =
            JSONObject().put("id", UUID.randomUUID().toString()).put("connection", "online")
                .put("project_sync_status", JSONObject().put("p", evidence))
        val copies = JSONObject()
        val state = JSONObject().put("head", head).put("local_targets", copies)
            .put("blocked", JSONObject().put(offline, "Earlier Git attempt"))
            .put("repairs", JSONObject().put(offline, "Queued repair"))
        val status = JSONObject().put("runners", JSONArray().put(runner)).put("state", state)
        val sync = ProjectSync.fromStatus(status, "p", true)
        assertEquals(ProjectSync.Status.CURRENT, sync.summary)
        assertTrue(
            sync.rows.stream()
                .anyMatch { row: ProjectSync.Row? -> requireNotNull(row).pending() && requireNotNull(row).status() == ProjectSync.Status.OFFLINE })
        assertEquals(ProjectSync.Status.OFFLINE, ProjectSync.fromStatus(status, "p", false).summary)
        copies.put("waiting", 1)
        assertEquals(
            ProjectSync.Status.LOCAL_BEHIND,
            ProjectSync.fromStatus(status, "p", true).summary
        )
        copies.remove("waiting")
        evidence.put("applied", "b".repeat(40))
        assertEquals(ProjectSync.Status.UNKNOWN, ProjectSync.fromStatus(status, "p", true).summary)
        copies.put("local_changes", true)
        assertEquals(
            ProjectSync.Status.LOCAL_CHANGES,
            ProjectSync.fromStatus(status, "p", true).summary
        )
        assertEquals(
            R.drawable.ic_box_arrow_up.toLong(),
            ProjectSync.fromStatus(status, "p", true).summary.icon().toLong()
        )
        copies.remove("local_changes")
        state.remove("head")
        runner.put("connection", "unreachable")
        assertEquals(ProjectSync.Status.UNKNOWN, ProjectSync.fromStatus(status, "p", true).summary)
    }

    @Test
    fun retriesAreNotTerminalFailuresAndLiveWorkTakesPriority() {
        val id = "1832c095-eb6c-4699-a3a3-88de0741f48a"
        val evidence = JSONObject().put("syncing", false)
        val runner = JSONObject().put("id", id).put("name", "Laptop").put("connection", "online")
            .put("project_sync_status", JSONObject().put("p", evidence))
        val state = JSONObject().put("head", "a".repeat(40))
            .put("blocked", JSONObject().put(id, "Earlier Git attempt"))
        val snapshot = JSONObject().put("runners", JSONArray().put(runner))
            .put("project_sync", JSONObject().put("p", state))
        assertEquals(
            ProjectSync.Status.RETRYING,
            ProjectSync(snapshot, "p", true).rows.get(0).status()
        )
        evidence.put("syncing", true)
        assertEquals(
            ProjectSync.Status.RUNNING,
            ProjectSync(snapshot, "p", true).rows.get(0).status()
        )
        runner.put("connection", "offline")
        assertEquals(
            ProjectSync.Status.OFFLINE,
            ProjectSync(snapshot, "p", true).rows.get(0).status()
        )
    }
}

