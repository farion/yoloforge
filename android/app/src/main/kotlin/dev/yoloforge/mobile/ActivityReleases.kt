package dev.yoloforge.mobile

import android.content.DialogInterface
import android.util.Log
import android.widget.LinearLayout
import dev.yoloforge.mobile.IntentDraftState.Companion.key
import dev.yoloforge.mobile.PromptDelivery.actions
import dev.yoloforge.mobile.PromptDelivery.target
import java.util.Objects
import org.json.JSONObject

internal fun MainActivity.releases() {
    if (releaseList != null && releaseListProject == projectId && projectId != null) {
        loading(false)
        val before = releaseHistoryBefore
        readRelease(
            releasesPath(projectId!!) + (before?.let { "?before=$it" } ?: ""),
            { data -> if (releaseHistoryBefore == before) renderReleases(data, false) },
            { data -> if (releaseHistoryBefore == before) renderReleases(data, true) },
            showLoading = false,
        )
        return
    }
    releaseHistoryBefore = null
    if (showEmptyProjectPage()) return
    section = Section.RELEASES
    val header = sectionScreen("Releases", true, find("projects", projectId))
    if (projectId == null) {
        collectionContent(labels = listOf("Projekt auswählen")) {
            CollectionMessage("Projekt auswählen")
        }
        return
    }
    newChatHeader(header)
    newReleaseButton =
        navigationIcon(
            header,
            R.drawable.ic_plus,
            "Neues Release",
            "Die Release-Konfiguration liegt noch nicht vor.",
        ) {}
    releaseList = LinearLayout(this)
    releaseListProject = projectId
    releaseList!!.setOrientation(LinearLayout.VERTICAL)
    addControl(page, releaseList, true)
    readRelease(
        releasesPath(projectId!!),
        { data -> renderReleases(data, false) },
        { data -> renderReleases(data, true) },
    )
}

internal fun MainActivity.readRelease(
    path: String,
    render: (JSONObject) -> Unit,
    renderFailure: ((JSONObject?) -> Unit)? = null,
    showLoading: Boolean = true,
) {
    val started = generation
    try {
        val client = api()
        val key = client.base + path
        if (!online) {
            val cached = releaseCache.get(key)
            if (cached != null) render(cached)
            return
        }
        if (showLoading) contentLoading("Die Release-Daten werden gerade geladen.")
        navigationRead {
            try {
                val data = client.request("GET", path, null)
                ui {
                    if (generation == started) {
                        if (data.has("history")) {
                            val owner = path.substringAfter("/v1/projects/").substringBefore('/')
                            releaseUpdates.merge(
                                data,
                                path.contains("?before="),
                                owner,
                                find("projects", owner)?.optBoolean("paused") == true,
                            )
                        }
                        releaseCache.put(key, data)
                        if (showLoading) loading(false)
                        render(data)
                    }
                }
            } catch (failure: Exception) {
                Log.w("YoloForge", "Release data read failed", failure)
                ui {
                    if (generation == started) {
                        if (showLoading) loading(false)
                        val cached = releaseCache.get(key)
                        if (renderFailure != null) renderFailure(cached)
                        else {
                            if (cached != null) render(cached)
                            toast("Release-Daten konnten nicht geladen werden.")
                        }
                    }
                }
            }
        }
    } catch (e: Exception) {
        if (renderFailure != null) {
            Log.w("YoloForge", "Release data read failed", e)
            renderFailure(null)
        } else message("Release-Daten konnten nicht geladen werden.")
    }
}

internal fun MainActivity.renderReleases(data: JSONObject?, failed: Boolean) {
    renderReleaseMenu(data)
    if (releaseList == null) return
    releaseOverviewFailed = failed
    val list = releaseList
    val renderKey = listOf(data?.toString(), failed, online, projectId, releaseHistoryBefore)
    if (list!!.tag == renderKey) return
    list.tag = renderKey
    list.removeAllViews()
    if (failed)
        releaseText(list, "Release-Übersicht konnte nicht geladen werden. Öffne Releases erneut.")
    if (data == null) {
        newReleaseButton?.blocked =
            if (failed) "Release-Übersicht konnte nicht geladen werden. Öffne Releases erneut."
            else "Die Release-Konfiguration liegt noch nicht vor."
        return
    }
    val project = projectId
    val runners: MutableList<JSONObject> = records(data.optJSONArray("runners"))
    val definition =
        runners
            .stream()
            .map<JSONObject> { runner -> ProjectRelease.definition(runner) }
            .filter { obj -> Objects.nonNull(obj) }
            .findFirst()
            .orElse(null)
    if (newReleaseButton != null) {
        val blocked =
            if (!online) "Keine Verbindung zur Factory."
            else if (failed)
                "Release-Übersicht konnte nicht aktualisiert werden. Die App versucht es erneut."
            else if (data.optBoolean("busy")) ProjectRelease.busyReason(data)
            else if (definition == null)
                "Das Release-Skript kann in einem neuen Chat eingerichtet werden."
            else null
        newReleaseButton!!.blocked = blocked
        newReleaseButton!!.action = {
            if (blocked == null) releaseEditor(project!!, definition!!, runners)
        }
    }
    if (!failed) {
        if (online && definition == null)
            releaseText(list, "Das Release-Skript kann in einem neuen Chat eingerichtet werden.")
    }
    sectionLabel(list, "Release-Verlauf")
    val history: MutableList<JSONObject> = records(data.optJSONArray("history"))
    if (history.isEmpty()) {
        emptyList(list, "Noch keine Releases.")
        val hint = "Bitte einen Chat, einen Release-Ablauf zu erstellen."
        collectionContent(list, listOf(hint)) {
            androidx.compose.material3.Text(
                hint,
                fontWeight = androidx.compose.ui.text.font.FontWeight.Bold,
                color = androidx.compose.ui.graphics.Color(FactoryStyle.TEXT),
            )
        }
    }
    for (release in history) {
        val status = ProjectRelease.status(release)
        val color = IntentFlow.pillColor(status)
        val title = ProjectRelease.title(release)
        val metadata =
            listOfNotNull(
                    date(release.optLong("started_unix_ms")),
                    ProjectRelease.duration(release),
                )
                .joinToString(" · ")
        collectionContent(list, listOf(title, status, metadata)) {
                ReleaseCard(
                    title,
                    status,
                    color,
                    metadata,
                    canFix = release.optString("status") == "failed",
                    fixBlocked = if (online) null else "Keine Verbindung zur Factory.",
                    open = { openRelease(release.optString("id"), release) },
                    fix = { fixReleaseInChat(project!!, release.optString("id")) },
                )
            }
            .layoutParams = LinearLayout.LayoutParams(-1, -2).apply { bottomMargin = dp(8) }
    }
    if (releaseHistoryBefore != null)
        collectionAction(list, "Neueste Releases") {
            releaseHistoryBefore = null
            readRelease(
                releasesPath(project!!),
                { page -> if (releaseHistoryBefore == null) renderReleaseHistory(page) },
            )
        }
    val before = data.optString("next_before", "")
    if (!before.isEmpty() && !data.isNull("next_before"))
        collectionAction(list, "Ältere Releases") {
            releaseHistoryBefore = before
            readRelease(
                releasesPath(project!!) + "?before=" + before,
                { page -> if (releaseHistoryBefore == before) renderReleaseHistory(page) },
            )
        }
}

internal fun MainActivity.renderReleaseHistory(data: JSONObject?) {
    renderReleases(data, false)
}

internal fun MainActivity.releaseEditor(
    project: String,
    definition: JSONObject,
    runners: MutableList<JSONObject>,
    back: (() -> Unit)? = { this.releases() },
    preferredRunner: String? = null,
) {
    var changed: () -> Boolean = { false }
    val close: () -> Unit = {
        val leave = back ?: { releases() }
        if (changed())
            compactConfirmation(
                "Änderungen verwerfen?",
                "Die ungespeicherten Release-Eingaben werden verworfen.",
                "Verwerfen",
                leave,
            )
        else leave()
    }
    dialogScreen("Release starten", close)
    val hint = "Das bestätigte Skript startet sofort auf dem Runner. Es gibt keine Warteschlange."
    val version = "Skriptversion: " + IntentFlow.field(definition, "script")
    collectionContent(labels = listOf(hint, version)) {
        CollectionMessage(hint)
        CollectionMessage(version)
    }
    val manifest = definition.optJSONObject("manifest")
    if (manifest == null || runners.isEmpty()) return
    val attributes: MutableList<JSONObject> = records(manifest.optJSONArray("attributes"))
    val form =
        ReleaseFormState(
            attributes,
            runners,
            manifest.optBoolean("runner_selection"),
            preferredRunner,
        )
    changed = form::hasChanges
    collectionContent(labels = attributes.map { it.optString("label", it.optString("key")) }) {
        ReleaseFormScreen(form)
    }
    val submit: () -> Unit = submit@{
        try {
            val values = form.values() ?: return@submit
            val selectedRunner = form.runnerId()
            val body: JSONObject =
                newRequest()
                    .put("script", definition.getString("script"))
                    .put(
                        "manifest_blob",
                        if (definition.opt("manifest_blob") == null) JSONObject.NULL
                        else definition.opt("manifest_blob"),
                    )
                    .put("runner", selectedRunner ?: JSONObject.NULL)
                    .put("attributes", values)
            readRelease(
                releasesPath(project),
                readRelease@{ fresh ->
                    val current: MutableList<JSONObject> = records(fresh.optJSONArray("runners"))
                    if (
                        !current.isEmpty() &&
                            current.none {
                                ProjectRelease.sameDefinition(
                                    definition,
                                    ProjectRelease.definition(it),
                                )
                            }
                    ) {
                        val updated =
                            current
                                .stream()
                                .map<JSONObject> { runner -> ProjectRelease.definition(runner) }
                                .filter { obj -> Objects.nonNull(obj) }
                                .findFirst()
                                .orElse(null)
                        if (updated == null) {
                            toast(
                                "Das bestätigte Release-Skript oder Manifest fehlt oder ist ungültig."
                            )
                            return@readRelease
                        }
                        try {
                            val form = ProjectRelease.refreshedForm(definition, updated, values)
                            releaseEditor(project, form, current, back, selectedRunner)
                            toast(
                                "Release-Konfiguration aktualisiert. Bitte die erhaltenen Eingaben prüfen und erneut starten."
                            )
                        } catch (invalid: Exception) {
                            toast("Release-Manifest konnte nicht aktualisiert werden.")
                        }
                        return@readRelease
                    }
                    compactConfirmation(
                        "Release starten",
                        "Das Skript wird sofort ausgeführt. Möchtest du das Release starten?",
                        "Starten",
                        { releaseWrite("POST", "/v1/projects/" + project + "/releases", body) },
                    )
                },
                { cached ->
                    toast(
                        "Release-Konfiguration konnte nicht aktualisiert werden. Die Eingaben bleiben erhalten."
                    )
                },
            )
        } catch (failure: Exception) {
            toast("Release konnte nicht vorbereitet werden.")
        }
    }
    val actions =
        CollectionContent(this).apply {
            show(listOf("Release starten")) { CollectionAction("Release starten", submit) }
        }
    surface.addView(actions, LinearLayout.LayoutParams(-1, -2))
}

internal fun MainActivity.releaseText(target: LinearLayout, value: String?): CollectionContent {
    return collectionContent(target, listOf(value.orEmpty())) { CollectionMessage(value.orEmpty()) }
}

internal fun MainActivity.openRelease(id: String, summary: JSONObject?) {
    if (projectId == null || id.isEmpty()) return
    if (releaseList == null) releases()
    showReleaseOutput(projectId, id, summary)
}

internal fun MainActivity.showReleaseOutput(project: String?, id: String, summary: JSONObject?) {
    if (project == null || id.isEmpty()) return
    if (releaseOutput != null) releaseOutput!!.dismiss()
    releaseDetail = id
    val output =
        ReleaseOutputDialog(
            this,
            project,
            id,
            summary,
            releaseCache,
            ReleaseOutputDialog.Client { this.api() },
            { online },
            object : ReleaseOutputDialog.Host {
                override fun runnerName(id: String): String {
                    val runner = find("runners", id)
                    return if (runner == null) id else runner.optString("name")
                }

                override fun date(unixMs: Long): String {
                    return this@showReleaseOutput.date(unixMs)
                }

                override fun cancel(path: String) {
                    compactConfirmation(
                        "Release abbrechen",
                        "Bereits ausgeführte Schritte werden nicht rückgängig gemacht.",
                        "Abbrechen",
                        { releaseWrite("DELETE", path, null) },
                    )
                }
            },
        )
    releaseOutput = output
    output.setOnDismissListener(
        DialogInterface.OnDismissListener { d ->
            if (releaseOutput == output) {
                releaseOutput = null
                releaseDetail = null
            }
        }
    )
    output.show()
    output.load()
}

internal fun MainActivity.compactConfirmation(
    title: String,
    message: String,
    action: String,
    confirm: () -> Unit,
): ConfirmationDialog {
    val dialog = ConfirmationDialog(this, title, message, action, confirm)
    dialog.show()
    return dialog
}

internal fun MainActivity.releaseWrite(method: String, path: String, body: JSONObject?) {
    try {
        write(method, path, if (body == null) newRequest() else body)
    } catch (e: Exception) {
        toast("Release-Aktion konnte nicht ausgeführt werden.")
    }
}

internal fun MainActivity.directSession(
    direct: JSONObject,
    agentActions: ((LinearLayout?) -> Unit)? = null,
) {
    val id = direct.optString("id")
    val agent = direct.optBoolean("release_agent")
    val loaded = loadedView?.query
    if (loaded == null || id != loaded.optString("direct")) {
        loadDirectSession(id, direct.optString("project_id"), agentActions)
        return
    }
    val flow = intentFlow()
    val header =
        conversationScreen(
            flow.directTitle(direct),
            { this.showSection() },
            find("projects", direct.optString("project_id")),
            nextDirect = id,
        )
    openDirect = id
    val run: JSONObject? = directConversationRun(flow, direct)
    val transcript = conversationTranscript()
    val live: ActivityConversation =
        ActivityConversation(this@directSession, null, id, { this.showSection() }, transcript, true)
    if (agentActions != null) agentActions(header)
    if (!agent)
        live.directTrash =
            iconButton(header, R.drawable.ic_trash, "Chat löschen") {
                if (live.direct != null)
                    compactConfirmation(
                        "Chat löschen",
                        "Diesen Chat löschen? Der OpenCode-Verlauf und die Arbeitsdateien bleiben erhalten.",
                        "Löschen",
                        {
                            try {
                                write("DELETE", "/v1/directs/" + id, newRequest())
                            } catch (e: Exception) {
                                toast("Chat konnte nicht gelöscht werden.")
                            }
                        },
                    )
            }
    if (!agent)
        live.directArchive =
            iconButton(header, R.drawable.ic_book, "Chat archivieren") {
                if (IntentFlow.directOpen(live.direct)) confirmChatArchive(id)
            }
    bindSessionMenu(header, live)
    liveConversation = live
    live.bindState()
    live.update(flow, run, null, direct)
    live.requestSnapshot()
    if (!online || !IntentFlow.directOpen(direct) || !direct.isNull("selection")) return
    directRunnerPicker(live, direct)
}
