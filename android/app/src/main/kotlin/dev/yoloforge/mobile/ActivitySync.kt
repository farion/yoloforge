package dev.yoloforge.mobile

import android.util.Log
import android.widget.LinearLayout
import kotlin.math.max
import org.json.JSONArray
import org.json.JSONObject

internal fun MainActivity.projectSyncStatus(project: String?): ProjectSync =
    if (!separateSyncStatus()) ProjectSync(snapshot, project, online)
    else
        ProjectSync.fromStatus(
            syncStatus.status(project),
            project,
            online,
            infrastructureObservations.latest?.optJSONArray("connected_desktops"),
        )

internal fun MainActivity.refreshProjectSync() {
    if (!online || !separateSyncStatus()) return
    val compare = section == Section.SYNC
    val headerCopies = connectionHeader != null
    val revision =
        loadedView
            ?.navigation
            ?.takeIf { it.optString("project_id") == projectId && it.has("sync_revision") }
            ?.optLong("sync_revision") ?: snapshot?.optLong("event_cursor") ?: 0
    val read = syncStatus.begin(revision, compare, headerCopies) ?: return
    val loadCopies =
        (compare || headerCopies) && intentFlow().supports(ProjectSync.TARGETS_CAPABILITY)
    val cursor = if (headerCopies) "" else syncStatus.targetCursor
    val previousCopies = IntentFlow.child(syncStatus.status(read.scope.project), "copies")
    background {
        var response: JSONObject? = null
        val path = "/v1/projects/" + read.scope.project
        try {
            response = api().request("GET", "$path/sync-status?compare=$compare", null)
        } catch (failure: Exception) {
            Log.d("YoloForge", "Project sync status unavailable", failure)
        }
        if (loadCopies && response != null && !response.has("copies")) {
            try {
                val copies =
                    api()
                        .request(
                            "GET",
                            path +
                                "/local-targets" +
                                if (cursor.isEmpty()) "" else "?after=$cursor",
                            null,
                        )
                if (headerCopies) {
                    val entries = copies.getJSONArray("entries")
                    var next = IntentFlow.field(copies, "next")
                    val visited = HashSet<String>()
                    while (next.isNotEmpty() && visited.add(next)) {
                        val more = api().request("GET", "$path/local-targets?after=$next", null)
                        for (copy in records(more.optJSONArray("entries"))) entries.put(copy)
                        next = IntentFlow.field(more, "next")
                    }
                    copies.put("next", next)
                }
                val now = System.currentTimeMillis()
                for (copy in records(copies.optJSONArray("entries"))) {
                    copy.put(
                        "fresh",
                        if (copy.has("connected")) copy.optBoolean("connected")
                        else max(0, now - copy.optLong("seen_ms")) <= 30000,
                    )
                }
                response.put("copies", copies)
            } catch (failure: Exception) {
                Log.d("YoloForge", "Project local copies unavailable", failure)
                response.putOpt("copies", previousCopies).put("copies_read_failed", true)
            }
        }
        val fresh = response
        ui {
            if (!syncStatus.complete(read, fresh)) return@ui
            renderSyncIndicator()
            if (connectionHeader != null && !headerCopies) refreshProjectSync()
            if (flyout == null && screenTitle == "Synchronisierung") renderProjectSync()
        }
    }
}

internal fun MainActivity.syncBlocker(sync: ProjectSync): String? {
    if (!online) return "Keine Verbindung zur Factory."
    if (!intentFlow().supports(ProjectSync.CAPABILITY))
        return "Factory für sichere Sync-Reparaturen aktualisieren."
    if (sync.revision() < 0 || sync.head.isEmpty() && !sync.conflict)
        return "Noch kein gespeicherter Projektstand vorhanden."
    try {
        if (vault.get("pending") != null) return "Der vorherige Auftrag wird noch abgeglichen."
    } catch (failure: Exception) {
        return "Der lokale Auftragsstatus ist nicht verfügbar."
    }
    return if (sync.repairInProgress()) "Eine Sync-Reparatur läuft bereits." else null
}

internal fun MainActivity.projectSync() {
    if (showEmptyProjectPage()) return
    section = Section.SYNC
    if (
        !separateSyncStatus() && !scopedView("metadata", "", "", false, "active", { projectSync() })
    )
        return
    if (syncPage !== page || syncPageProject != projectId) {
        sectionScreen("Synchronisierung", true, find("projects", projectId))
        val header = AgentNavigationView(this).apply { tag = "sync-header-integrator" }
        screenHeader.addView(header, LinearLayout.LayoutParams(dp(48), -2))
        syncPage = page
        syncPageProject = projectId
    }
    loading(false)
    renderProjectSync()
    refreshProjectSync()
}

internal fun MainActivity.renderSyncIntegrator() {
    if (
        syncPage == null ||
            syncPage !== page ||
            section != Section.SYNC ||
            syncPageProject != projectId
    )
        return
    screenHeader.findViewWithTag<AgentNavigationView>("sync-header-integrator")?.apply {
        agents =
            listOf(
                NavigationAgent(
                    "Integrator",
                    R.drawable.ic_plugs_connected,
                    online &&
                        IntentFlow.field(
                            IntentFlow.child(
                                IntentFlow.child(projectSyncStatus(projectId).state, "integration"),
                                "check",
                            ),
                            "repair_state",
                        ) == "accepted",
                )
            )
        blocked = if (online) null else "Keine Verbindung zur Factory."
        open = {
            val check =
                IntentFlow.child(
                    IntentFlow.child(projectSyncStatus(projectId).state, "integration"),
                    "check",
                )
            if (check != null) projectMerger(projectId!!, check.optLong("integration", -1))
            else projectMerger(projectId!!)
        }
    }
}

internal fun MainActivity.renderProjectSync() {
    if (
        syncPage == null ||
            syncPage !== page ||
            section != Section.SYNC ||
            syncPageProject != projectId
    )
        return
    updateHeaderProject(find("projects", projectId))
    renderSyncIntegrator()
    val content =
        page.findViewWithTag<CollectionContent>("sync-content")
            ?: collectionContent {}.apply { tag = "sync-content" }
    val project = projectId
    if (project == null) {
        content.show(listOf("Wähle im Menü ein Projekt aus.")) {
            CollectionMessage("Wähle im Menü ein Projekt aus.")
        }
        return
    }
    if (online && separateSyncStatus() && syncStatus.status(project) == null) {
        val message =
            if (syncStatus.failed(project))
                "Sync-Status konnte nicht geladen werden. Der Abruf wird wiederholt."
            else "Sync-Status wird geladen …"
        content.show(listOf(message)) { CollectionMessage(message) }
        return
    }
    val sync = projectSyncStatus(project)
    val common = syncBlocker(sync)
    val targets = sync.targets()
    val allBlocker =
        common
            ?: if (
                sync.rows.any {
                    it.connected && it.status != ProjectSync.Status.CURRENT && !it.supported
                }
            )
                "Nicht alle betroffenen Runner unterstützen sichere Sync-Reparaturen. Bitte aktualisiere die betroffenen Runner."
            else if (targets.isEmpty() && !sync.conflict) "Keine weiteren Syncprobleme behebbar."
            else null
    val factory =
        SyncTile(
            "Projektstand",
            "",
            sync.factoryStatus(online),
            sync.head,
            "Referenzstand",
            messages = sync.validationMessages(),
            messageColor = FactoryStyle.RED,
        )
    val copies =
        sync.orderedCopies.map { copy ->
            val os = IntentFlow.field(copy, "operating_system")
            val commit = IntentFlow.field(copy, "commit")
            val status = sync.copyStatus(copy, online)
            SyncTile(
                copy.optString("name", "Client") + " (" + os.ifEmpty { "OS nicht gemeldet" } + ")",
                IntentFlow.field(copy, "path"),
                status,
                commit,
                sync.distance(commit, IntentFlow.child(sync.copies, "comparison")).orEmpty(),
                messages =
                    buildList {
                        when (status) {
                            ProjectSync.Status.LOCAL_BEHIND ->
                                add("Die GUI hat den neuen Factory-Stand noch nicht bestätigt.")
                            ProjectSync.Status.CHECKOUT_WAITING ->
                                add(
                                    when {
                                        sync.head.isEmpty() ->
                                            "Wartet auf den ersten Factory-Referenzstand."
                                        commit.isNotEmpty() ->
                                            "Warte auf Bestätigung des Commits durch die Factory."
                                        else -> "Warte auf Git-Rückmeldung der GUI."
                                    }
                                )
                            ProjectSync.Status.LOCAL_CHANGES ->
                                if (!copy.has("auto_submit_at_ms"))
                                    add(
                                        "Die zugehörige GUI reicht lokale Änderungen automatisch bei der Factory ein."
                                    )
                            ProjectSync.Status.CURRENT -> Unit
                            ProjectSync.Status.UNAVAILABLE ->
                                add(IntentFlow.field(copy, "error").ifEmpty { status.label })
                            else -> add(status.label)
                        }
                        if (
                            status in
                                listOf(
                                    ProjectSync.Status.RUNNING,
                                    ProjectSync.Status.CHECKOUT_WAITING,
                                    ProjectSync.Status.UNAVAILABLE,
                                    ProjectSync.Status.LOCAL_BEHIND,
                                )
                        )
                            gitReportTime(copy)?.let { add(it) }
                    },
                messageColor = status.color(),
                open = { localCopyDetails(project, copy) },
                autoSubmitAtMs =
                    if (copy.isNull("auto_submit_at_ms")) null
                    else copy.optLong("auto_submit_at_ms"),
            )
        }
    val runners =
        sync.rows
            .associate { row ->
                val messages = mutableListOf<String>()
                val error = IntentFlow.field(IntentFlow.child(sync.state, "blocked"), row.id)
                if (row.connected && error.isNotEmpty()) messages.add(error)
                else if (row.connected && row.status == ProjectSync.Status.RETRYING)
                    messages.add("Der Sync wird automatisch wiederholt. Details stehen im Log.")
                val repairBlocker =
                    common
                        ?: if (!row.supported)
                            "Dieser Runner unterstützt keine bestätigte Sync-Reparatur. Bitte aktualisiere diesen Runner."
                        else if (row.pending)
                            "Für diesen Runner ist bereits eine Reparatur eingereiht."
                        else null
                row.id to
                    SyncTile(
                        row.name,
                        IntentFlow.field(row.runner, "ip").ifEmpty { "IP nicht gemeldet" },
                        row.status,
                        row.applied,
                        if (row.connected) sync.distance(row.applied, sync.comparison) else "",
                        row.status.runnerLabel(),
                        messages,
                        open = {
                            val runner =
                                row.runner
                                    ?: JSONObject()
                                        .put("name", row.name)
                                        .put("connection", "unreachable")
                            openInfrastructureNode(
                                Infrastructure.runner(runner, online, System.currentTimeMillis()),
                                { projectSync() },
                            )
                        },
                        action =
                            if (
                                online &&
                                    repairBlocker == null &&
                                    row.status == ProjectSync.Status.RETRYING
                            )
                                SyncAction("Factory-Stand übernehmen") {
                                    confirmSyncRepair(project, sync, listOf(row), false)
                                }
                            else null,
                    )
            }
            .toMutableMap()
    for (checkout in records(syncStatus.status(project)?.optJSONArray("runner_checkouts"))) {
        val id = checkout.getString("runner")
        val row = sync.rows.find { it.id == id }
        val pending = IntentFlow.field(checkout, "request").isNotEmpty()
        val connected = row?.connected == true
        val commit = IntentFlow.field(checkout, "commit")
        runners[id] =
            runnerCheckoutTile(
                runners[id],
                checkout,
                connected,
                sync.distance(commit, sync.comparison).orEmpty(),
                if (online && !pending)
                    SyncAction(runnerCheckoutTakeoverLabel(checkout)) {
                        write(ProjectSync.runnerCheckoutPath(project, id), newRequest())
                    }
                else null,
                sync.head.isNotEmpty(),
            )
    }
    val hasCopies = intentFlow().supports(ProjectSync.TARGETS_CAPABILITY)
    val confirmations =
        syncConfirmations(sync.head, if (hasCopies) copies else emptyList(), runners.values)
    val copiesMessage =
        if (sync.copiesReadFailed)
            "Lokale Kopien konnten nicht geladen werden. Der Abruf wird wiederholt."
        else if (sync.copies == null) {
            if (online) "Lokale Kopien werden geladen …" else "Keine Verbindung zur Factory."
        } else if (copies.isEmpty()) "Keine lokale Kopie registriert." else ""
    val next = IntentFlow.field(sync.copies, "next")
    val earlier = syncStatus.targetCursor.isNotEmpty()
    content.show(
        listOf(factory.title) + copies.map { it.title } + runners.values.map { it.title }
    ) {
        if (sync.conflict)
            CollectionMessage(
                "Widersprüchliche Projektstände. Eine Reparatur übernimmt den Factory-Stand."
            )
        if (sync.repairInProgress())
            CollectionMessage("Sync-Reparatur läuft oder wartet auf einen Runner.")
        if (online && allBlocker == null)
            CollectionAction("Alle Syncprobleme beheben") {
                confirmSyncRepair(project, sync, targets, true)
            }
        SyncHeading("Factory")
        SyncTileScreen(factory)
        if (online && !sync.conflict && confirmations != null) CollectionMessage(confirmations)
        if (hasCopies) {
            SyncHeading("Lokale Kopien")
            if (copiesMessage.isNotEmpty()) CollectionMessage(copiesMessage)
            for (copy in copies) SyncTileScreen(copy)
            if (online && earlier)
                CollectionAction("Erste lokale Kopien") { showSyncCopiesAfter("") }
            if (online && next.isNotEmpty())
                CollectionAction("Weitere lokale Kopien") { showSyncCopiesAfter(next) }
        }
        SyncHeading("Runner")
        if (runners.isEmpty()) CollectionMessage("Noch kein Runner für dieses Projekt bekannt.")
        for (runner in runners.values) SyncTileScreen(runner)
    }
}

internal fun MainActivity.showSyncCopiesAfter(cursor: String) {
    syncStatus.showTargetsAfter(cursor)
    refreshProjectSync()
    renderProjectSync()
}

internal fun MainActivity.localCopyDetails(project: String?, copy: JSONObject) {
    val desktop = IntentFlow.field(copy, "desktop")
    val os = IntentFlow.field(copy, "operating_system")
    val supported = intentFlow().supports(ProjectSync.REMOVE_TARGET_CAPABILITY)
    var message =
        copy.optString("name", "Client") +
            " (" +
            os.ifEmpty { "OS nicht gemeldet" } +
            ")\n" +
            IntentFlow.field(copy, "path") +
            "\n\nEntfernt nur die Registrierung dieser lokalen Kopie aus diesem Projekt. Dateien bleiben erhalten. Eine aktive GUI kann die Kopie erneut registrieren."
    if (!supported) message += "\n\nFactory für das Entfernen lokaler Kopien aktualisieren."
    if (!online) message += "\n\nKeine Verbindung zur Factory."
    val dialog =
        compactConfirmation(
            "Lokale Kopie",
            message,
            "Entfernen",
            confirm@{
                if (!online || !intentFlow().supports(ProjectSync.REMOVE_TARGET_CAPABILITY))
                    return@confirm
                try {
                    write(
                        "DELETE",
                        ProjectSync.targetRemovalPath(requireNotNull(project), desktop),
                        newRequest(),
                    )
                } catch (failure: Exception) {
                    Log.w("YoloForge", "Local copy registration removal failed", failure)
                    toast("Registrierung konnte nicht entfernt werden.")
                }
            },
        )
    dialog.setActionEnabled(online && supported)
}

internal fun MainActivity.confirmSyncRepair(
    project: String,
    sync: ProjectSync,
    targets: List<ProjectSync.Row?>,
    all: Boolean,
) {
    val ids = targets.map { it!!.id }
    val names = targets.joinToString(", ") { it!!.name }
    compactConfirmation(
        if (all) "Alle Syncprobleme beheben" else "Factory-Stand übernehmen",
        (if (names.isEmpty()) "Projektkonflikt beheben." else "Betroffene Runner: $names.") +
            " Lokale Abweichungen können überschrieben werden. Die Runner sichern sie vorher zur Wiederherstellung.",
        "Reparatur einreihen",
        confirm@{
            val latest = projectSyncStatus(project)
            val blocker = syncBlocker(latest)
            if (blocker != null) {
                toast(blocker)
                return@confirm
            }
            if (
                project != projectId ||
                    sync.revision() != latest.revision() ||
                    !latest.targets().map { it.id }.containsAll(ids)
            ) {
                toast("Der Sync-Status hat sich geändert. Prüfe ihn vor einer neuen Bestätigung.")
                return@confirm
            }
            try {
                write(
                    syncPath(project),
                    newRequest().put("revision", sync.revision()).put("runners", JSONArray(ids)),
                )
            } catch (failure: Exception) {
                Log.w("YoloForge", "Sync repair could not be saved", failure)
                toast("Sync-Reparatur konnte nicht gespeichert werden.")
            }
        },
    )
}
