package dev.yoloforge.mobile

import android.content.Intent
import android.util.Log
import dev.yoloforge.mobile.AndroidNavigationState.snapshot
import dev.yoloforge.mobile.Api.HttpFailure
import dev.yoloforge.mobile.FactoryRoute.internet
import dev.yoloforge.mobile.IntentDraftState.Companion.key
import dev.yoloforge.mobile.IntentFlow.IncompatibleServer
import dev.yoloforge.mobile.IntentFlow.RunPhase
import dev.yoloforge.mobile.IntentSessionContext.apply
import dev.yoloforge.mobile.IntentSessionContext.read
import dev.yoloforge.mobile.IntentSessionContext.refreshIntegration
import dev.yoloforge.mobile.MainActivity.Work
import dev.yoloforge.mobile.ProjectUsage.read
import dev.yoloforge.mobile.TranscriptAnchors.capture
import org.json.JSONArray
import org.json.JSONException
import org.json.JSONObject

internal fun MainActivity.refresh() {
    if (liveConversation != null) {
        loading(false)
        liveConversation!!.request(true)
    } else refresh(null)
}

internal fun MainActivity.refresh(verified: JSONObject?, fromEvent: Boolean = false) {
    if (frame == null) screen("Verbinden")
    if (verified == null) beginConnectionAttempt()
    if (fromEvent) eventUpdates.started()
    else contentLoading("Der Factory-Stand wird gerade geladen.")
    val started = generation
    val requestedView = viewQuery.toString()
    val read = MainActivity.Work {
        val fresh: JSONObject?
        val viaInternet: Boolean
        val endpoint: String?
        try {
            val client = api()
            endpoint = client.base
            fresh = if (verified != null) verified else loadSnapshot(
                client,
                JSONObject(requestedView)
            )
            IntentFlow.validate(fresh)
            viaInternet = internet(endpoint)
        } catch (failure: Exception) {
            Log.w("YoloForge", "Factory refresh failed: " + failure.javaClass.getSimpleName())
            ui(Runnable ui@{
                if (fromEvent) eventUpdates.finished()
                if (generation != started) return@ui
                if (failure is IncompatibleServer) {
                    if (connecting) setOnline(false, true, connectionFailureReason(failure))
                    loading(false)
                    intentStateIncompatible = true
                    toast(failure.message)
                    return@ui
                }
                if (fromEvent) {
                    eventUpdates.defer()
                    return@ui
                } // The health check owns connection transitions.

                val rejected =
                    failure is HttpFailure && (failure.status == 401 || failure.status == 403)
                setOnline(false, !rejected, connectionFailureReason(failure))
                if (rejected) {
                    login(activeApiBase ?: "")
                    toast("Zugang abgelehnt. Prüfe den Zugangsschlüssel.")
                    return@ui
                }
                if (connectionView != null || settingsPage != null) {
                    loading(false)
                    return@ui
                }
                if (restoration.compose && restoration.editor == null && projectId != null && snapshot != null) {
                    restoration.compose = false
                    compose()
                } else if (snapshot == null) {
                    message("")
                    toast("Factory nicht erreichbar. Bitte Verbindung prüfen.")
                } else showSection()
            })
            return@Work
        }
        ui(Runnable ui@{
            if (fromEvent) eventUpdates.finished()
            if (generation != started || (requestedView != viewQuery.toString()) || fromEvent && (!foreground || loading != null || flyout != null || archiveImageDialog != null)) {
                if (fromEvent && foreground && ("Anmeldung" != screenTitle)) markSnapshotDirty()
                return@ui
            }
            val previousSnapshot = snapshot
            val sameOverview =
                overviewMotion != null && online && previousSnapshot != null && previousSnapshot.opt(
                    "boot_id"
                ) == fresh.opt("boot_id")
                        && fresh.optLong("event_cursor") >= previousSnapshot.optLong("event_cursor") && IntentFlow.field(
                    previousSnapshot.optJSONObject("_query"),
                    "project"
                ) == projectId
            val previousFlow = IntentFlow(previousSnapshot)
            val previousRun =
                if (openRun == null) null else previousFlow.find("commands", openRun!!)
            val following = previousRun != null && openRun == IntentFlow.field(
                previousFlow.latestRun(IntentFlow.root(previousRun)), "id"
            )
            if (previousSnapshot == null || previousSnapshot.opt("boot_id") != fresh.opt("boot_id")) overviewText.clear()
            val previewCommands: MutableSet<String> = HashSet<String>()
            for (command in records(fresh.optJSONArray("commands"))) previewCommands.add(
                command.optString(
                    "id"
                )
            )
            overviewText.invalidate(previewCommands)
            intentStateIncompatible = false
            setSnapshot(fresh)
            internetRoute = viaInternet
            setOnline(true)
            updateSnapshotEvents(fresh, previousSnapshot)
            componentLog.observeRunners(fresh)
            showReleaseFailures(endpoint, fresh)
            if (projectId != null && find("projects", projectId) == null) selectProject(null)
            if (projectId == null) try {
                val choice = vault.get("project-choice:" + api().base)
                if (choice != null && find(
                        "projects",
                        choice.optString("id")
                    ) != null
                ) selectProject(choice.optString("id"))
            } catch (ignored: Exception) {
            }
            reconcileDelivery(endpoint, verified != null)
            try {
                if (restoration.endpoint != null && restoration.endpointChanged(api().base)) {
                    selectProject(null)
                    restoration.clear()
                    archiveCommand = null
                    openTicket = null
                    openRun = null
                    openDirect = null
                    releaseDetail = null
                }
            } catch (e: Exception) {
                return@ui
            }
            restoration.endpoint = null
            if (connectionView != null || settingsPage != null) {
                loading(false)
                return@ui
            }
            if (restoration.editor != null) {
                val edit = restoration.takeEditor()
                val current = find("tickets", edit)
                if (current != null && IntentFlow.state(current) == IntentState.Draft) {
                    if (online) beginDraftEdit(current) else intentDetails(current)
                    return@ui
                }
            }
            if (restoration.compose && projectId != null && find(
                    "projects",
                    projectId
                ) != null
            ) {
                restoration.compose = false
                compose()
                return@ui
            }
            restoration.compose = false
            if (archiveCommand != null) {
                archive(archiveCommand, archiveAfter, archiveRevision)
                return@ui
            }
            val direct = if (openDirect == null) null else find("directs", openDirect)
            if (direct != null) {
                restoration.conversation = false
                directSession(direct)
                return@ui
            }
            if (releaseOutput != null && releaseList != null) {
                loading(false)
                return@ui
            }
            if (releaseDetail != null && projectId != null) {
                openRelease(releaseDetail!!, null)
                return@ui
            }
            val ticket = if (openTicket == null) null else find("tickets", openTicket)
            var run = if (openRun == null) null else find("commands", openRun)
            if (run != null && following) {
                val newest = IntentFlow(fresh).latestRun(IntentFlow.root(run))
                val spec = IntentFlow.spec(newest)
                if (spec != null && spec.optBoolean("manual_turn")) run = newest
            }
            if (restoration.conversation && (ticket != null || run != null)) {
                val restored = restoration.takeConversation()
                val pane = restored.pane
                val integrator = restored.integrator
                session(
                    if (run == null) IntentFlow(fresh).currentRun(ticket) else run,
                    ticket,
                    if (overviewSession) Runnable { this.overview() } else Runnable { this.showSection() },
                    -1,
                    integrator,
                    pane
                )
                return@ui
            }
            if (overviewSession && ticket != null) {
                session(
                    if (run == null) IntentFlow(fresh).currentRun(ticket) else run,
                    ticket,
                    Runnable { this.overview() })
                return@ui
            }
            if (finishedIntent(ticket)) {
                session(
                    if (run == null) IntentFlow(fresh).currentRun(ticket) else run,
                    ticket,
                    Runnable { this.showSection() })
                return@ui
            }
            if (run != null) {
                session(
                    run,
                    ticket,
                    if (ticket == null) Runnable { this.showSection() } else if (section == Section.INTENTS) Runnable { this.project() } else Runnable {
                        intentDetails(ticket)
                    })
                return@ui
            }
            if (ticket != null) {
                intentDetails(ticket)
                return@ui
            }
            if (section == Section.OVERVIEW && sameOverview && overviewMotion != null) overview(
                false,
                overviewMotion!!.capture()
            )
            else showSection()
        })
    }
    if (fromEvent) background(read) else navigationRead(read)
}

internal fun MainActivity.reportReadFailure(failure: Exception?, fallback: String?) {
    if (failure is IncompatibleServer) intentStateIncompatible = true
    toast(if (failure is IncompatibleServer) failure.message else fallback)
}

internal fun MainActivity.compatibleIntentSnapshot(notice: Boolean): Boolean {
    try {
        IntentFlow.validate(snapshot)
        return !intentStateIncompatible
    } catch (failure: IncompatibleServer) {
        val first = !intentStateIncompatible
        intentStateIncompatible = true
        if (notice && first) toast(failure.message)
        return false
    }
}

@Throws(Exception::class)
internal fun MainActivity.loadSnapshot(client: Api, query: JSONObject): JSONObject {
    return loadSnapshot(client, query, true)
}

@Throws(Exception::class)
internal fun MainActivity.loadSnapshot(
    client: Api,
    query: JSONObject = JSONObject(viewQuery.toString()),
    fullIntent: Boolean = false
): JSONObject {
    if (!query.has("view")) query.put("view", "metadata")
    val fresh = client.view(query)
    val intent = query.optString("intent", "")
    if (!intent.isEmpty()) {
        val ticket = IntentFlow(fresh).find("tickets", intent)
        var context =
            if (snapshot == null) null else snapshot!!.optJSONObject("_intent_context")
        val described = IntentFlow.child(context, "intent")
        var cached = described != null && ticket != null && intent == described.optString("id")
                && described.optLong("revision") == ticket.optLong("revision")
        var selected = IntentFlow(fresh).latestRun(query.optString("session"))
        if (selected == null && snapshot != null) selected =
            IntentFlow(snapshot).latestRun(query.optString("session"))
        val integrator = selected != null && RunPhase.of(selected) == RunPhase.MERGER
        val integration = IntentFlow.child(IntentFlow.child(context, "integration"), "progress")
        try {
            if (!cached) context = read(client, intent)
            else if (integrator || integration != null && integration.optBoolean("working")) context =
                refreshIntegration(client, intent, requireNotNull(context))
        } catch (cancelled: InterruptedException) {
            throw cancelled
        } catch (failure: Exception) {
            Log.w("YoloForge", "Intent phase history could not be refreshed", failure)
            if (intent != IntentFlow.field(described, "id")) context = null
            else cached = true
        }
        apply(fresh, context, cached)
        if (fullIntent && query.isNull("session")) fresh.put(
            "tickets",
            JSONArray().put(client.request("GET", "/v1/tasks/" + intent, null))
        )
    }
    return fresh
}

@Throws(JSONException::class)
internal fun MainActivity.addNavigationScope(query: JSONObject) {
    if (projectId != null) {
        query.put("navigation_project", projectId)
        query.put("overview_project", projectId)
    }
}

/** A navigation/filter change reads one page. Never accumulate a history in memory.  */
internal fun MainActivity.scopedView(
    view: String?,
    query: String?,
    role: String?,
    closed: Boolean,
    bucket: String?,
    render: Runnable
): Boolean {
    try {
        val previousSection = displayedSection
        val previousQuery =
            if (snapshot == null) JSONObject() else snapshot!!.optJSONObject("_query")
        val back = Runnable {
            section = previousSection
            viewKey = ""
            viewQuery = if (previousQuery == null) JSONObject() else previousQuery
            intentQuery = viewQuery.optString("q")
            intentBucket = when (viewQuery.optString("bucket")) {
                "draft" -> 1
                "archive" -> 2
                else -> 0
            }
            sessionArchive = viewQuery.optBoolean("closed")
            showSection()
        }
        val wanted = JSONObject().put("view", view).put("q", query).put("role", role)
            .put("closed", closed).put("bucket", bucket).put("page_size", 25)
        if (projectId != null) wanted.put("project", projectId)
        addNavigationScope(wanted)
        val key = wanted.toString()
        if (key != viewKey) {
            viewKey = key
            viewQuery = wanted
        }
        val loaded = if (snapshot == null) null else snapshot!!.optJSONObject("_query")
        if (loaded != null && loaded.toString() == viewQuery.toString() && compatibleIntentSnapshot(
                true
            )
        ) return true
        val overview = "overview" == view
        val title = when (view) {
            "tasks" -> "Intents"
            "sessions" -> "Chats"
            "metadata" -> "Synchronisierung"
            "infrastructure" -> "Infrastructure"
            else -> "Overview"
        }
        screen(title, !overview, back, find("projects", projectId))
        displayedSection = previousSection
        pageBody!!.setBackground(sectionBackground.drawable(getAssets(), section.artwork))
        contentLoading("Die Ansicht wird gerade geladen.")
        val started = generation
        val request = JSONObject(viewQuery.toString())
        navigationRead(MainActivity.Work {
            try {
                val fresh = api().view(request)
                ui(Runnable ui@{
                    if (generation != started || request.toString() != viewQuery.toString()) return@ui
                    intentStateIncompatible = false
                    val previous = snapshot
                    setSnapshot(fresh)
                    updateSnapshotEvents(fresh, previous)
                    render.run()
                })
            } catch (failure: Exception) {
                ui(Runnable ui@{
                    if (generation != started || request.toString() != viewQuery.toString()) return@ui
                    loading(false)
                    val fallback =
                        "Ansicht konnte nicht geladen werden. Server und App müssen aktuell sein."
                    if (overview) {
                        page!!.removeAllViews()
                        text(if (failure is IncompatibleServer) failure.message else "Overview konnte nicht geladen werden.")
                    }
                    reportReadFailure(failure, if (overview) "" else fallback)
                    button("Erneut versuchen", render)
                })
            }
        })
    } catch (failure: Exception) {
        toast("Ansicht konnte nicht geladen werden.")
    }
    return false
}

internal fun MainActivity.pageNavigation(render: Runnable) {
    if (snapshot == null) return
    val next = snapshot!!.optJSONObject("_page")
    val sequence = !snapshot!!.isNull("_sequence")
    if (viewQuery.has("before_id") || viewQuery.has("before_sequence")) collectionAction(page,
        "Erste Seite",
        Runnable {
            viewQuery.remove("before_key")
            viewQuery.remove("before_id")
            viewQuery.remove("before_sequence")
            render.run()
        })
    if (next != null || sequence) collectionAction(page, "Nächste Seite", Runnable {
        try {
            if (next != null) {
                viewQuery.put("before_key", next.getLong("sort_key"))
                viewQuery.put("before_id", next.getString("id"))
            } else viewQuery.put("before_sequence", snapshot!!.getLong("_sequence"))
            render.run()
        } catch (failure: Exception) {
            toast("Seite konnte nicht geladen werden.")
        }
    })
}

internal fun MainActivity.selectedContext(
    intent: String?,
    session: String?,
    render: Runnable
): Boolean {
    return selectedContext(
        intent,
        session,
        if (intent == null) "OpenCode" else "Intent",
        Runnable { this.showSection() },
        render
    )
}

internal fun MainActivity.selectedContext(
    intent: String?,
    session: String?,
    title: String,
    back: Runnable?,
    render: Runnable
): Boolean {
    try {
        val query = intentSessionQuery(intent, session)
        val loaded = if (snapshot == null) null else snapshot!!.optJSONObject("_query")
        if (loaded != null && loaded.toString() == query.toString() && compatibleIntentSnapshot(
                true
            )
        ) return true
        viewQuery = query
        viewKey = ""
        val ticket = if (intent == null) null else find("tickets", intent)
        val project = if (ticket == null) find("projects", projectId) else find(
            "projects",
            ticket.optString("project_id")
        )
        screen(title, back, project)
        if (ticket != null && "Intent" == title) bindIntentTitle(screenHeading!!, ticket, true)
        contentLoading("Die Details werden gerade geladen.")
        val started = generation
        navigationRead(MainActivity.Work {
            try {
                val fresh = loadSnapshot(api(), query)
                ui(Runnable ui@{
                    if (generation != started) return@ui
                    intentStateIncompatible = false
                    val previous = snapshot
                    setSnapshot(fresh)
                    updateSnapshotEvents(fresh, previous)
                    render.run()
                })
            } catch (failure: Exception) {
                ui(Runnable ui@{
                    if (generation != started) return@ui
                    loading(false)
                    reportReadFailure(failure, "Details konnten nicht geladen werden.")
                    button("Erneut versuchen", render)
                })
            }
        })
    } catch (failure: Exception) {
        toast("Details konnten nicht geladen werden.")
    }
    return false
}

@Throws(JSONException::class)
internal fun MainActivity.intentSessionQuery(intent: String?, session: String?): JSONObject {
    val query = JSONObject().put("view", "intent").put("page_size", 25)
    addNavigationScope(query)
    return query.putOpt("intent", intent).putOpt("session", session)
}
