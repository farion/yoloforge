package dev.yoloforge.mobile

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
import dev.yoloforge.mobile.ProjectUsage.read
import dev.yoloforge.mobile.TranscriptAnchors.capture
import org.json.JSONObject

internal fun MainActivity.refresh() {
    if (liveConversation != null) {
        loading(false)
        liveConversation!!.request(true)
    } else refresh(null)
}

internal fun MainActivity.refresh(verified: ApiView?, fromEvent: Boolean = false) {
    if (!hasScreen) screen("Verbinden")
    if (verified == null) beginConnectionAttempt()
    if (fromEvent) eventUpdates.started()
    else contentLoading("Der Factory-Stand wird gerade geladen.")
    val started = generation
    val requestedView = viewQuery.toString()
    val read: () -> Unit = read@{
        val view: ApiView
        val viaInternet: Boolean
        val endpoint: String?
        try {
            val client = api()
            endpoint = client.base
            view =
                if (verified != null) verified else loadSnapshot(client, JSONObject(requestedView))
            view.validate()
            viaInternet = internet(endpoint)
        } catch (failure: Exception) {
            Log.w("YoloForge", "Factory refresh failed: " + failure.javaClass.getSimpleName())
            ui {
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
                if (failure is HttpFailure && !rejected) {
                    // A rejected view request does not invalidate transport.
                    // The independent health monitor owns connection state.
                    loading(false)
                    if (snapshot == null) message(factoryFailureMessage(failure))
                    toast(factoryFailureMessage(failure))
                    return@ui
                }
                setOnline(false, failure !is HttpFailure, connectionFailureReason(failure))
                if (rejected) {
                    login(activeApiBase ?: "")
                    toast("Zugang abgelehnt. Prüfe den Zugangsschlüssel.")
                    return@ui
                }
                if (connectionView != null || settingsPage != null) {
                    loading(false)
                    return@ui
                }
                if (
                    restoration.compose &&
                        restoration.editor == null &&
                        projectId != null &&
                        snapshot != null
                ) {
                    restoration.compose = false
                    compose()
                } else if (snapshot == null) {
                    message("")
                    toast(factoryFailureMessage(failure))
                } else showSection()
            }
            return@read
        }
        ui {
            if (fromEvent) eventUpdates.finished()
            if (
                generation != started ||
                    (requestedView != viewQuery.toString()) ||
                    fromEvent &&
                        (!foreground ||
                            loading != null ||
                            flyout != null ||
                            archiveImageDialog != null)
            ) {
                if (fromEvent && foreground && ("Anmeldung" != screenTitle)) markSnapshotDirty()
                return@ui
            }
            val fresh = view.snapshot
            val previousQuery = loadedView?.query
            val previousSnapshot = snapshot
            val sameOverview =
                overviewMotion != null &&
                    online &&
                    previousSnapshot != null &&
                    previousSnapshot.opt("boot_id") == fresh.opt("boot_id") &&
                    fresh.optLong("event_cursor") >= previousSnapshot.optLong("event_cursor") &&
                    IntentFlow.field(previousQuery, "project") == projectId
            val previousFlow = intentFlow()
            val previousRun =
                if (openRun == null) null else previousFlow.find("commands", openRun!!)
            val following =
                previousRun != null &&
                    openRun ==
                        IntentFlow.field(previousFlow.latestRun(IntentFlow.root(previousRun)), "id")
            if (previousSnapshot == null || previousSnapshot.opt("boot_id") != fresh.opt("boot_id"))
                overviewText.clear()
            val previewCommands: MutableSet<String> = HashSet<String>()
            for (command in records(fresh.optJSONArray("commands"))) previewCommands.add(
                command.optString("id")
            )
            overviewText.invalidate(previewCommands)
            intentStateIncompatible = false
            setView(view)
            internetRoute = viaInternet
            setOnline(true)
            updateSnapshotEvents(fresh, previousSnapshot)
            componentLog.observeRunners(fresh)
            showReleaseFailures(endpoint, fresh)
            if (projectId != null && find("projects", projectId) == null) selectProject(null)
            if (projectId == null)
                try {
                    val choice = vault.get("project-choice:" + api().base)
                    if (choice != null && find("projects", choice.optString("id")) != null)
                        selectProject(choice.optString("id"))
                } catch (ignored: Exception) {}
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
            if (restoration.compose && projectId != null && find("projects", projectId) != null) {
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
                val newest = view.flow().latestRun(IntentFlow.root(run))
                val spec = IntentFlow.spec(newest)
                if (spec != null && spec.optBoolean("manual_turn")) run = newest
            }
            if (restoration.conversation && (ticket != null || run != null)) {
                val restored = restoration.takeConversation()
                val pane = restored.pane
                val integrator = restored.integrator
                session(
                    if (run == null) view.flow().currentRun(ticket) else run,
                    ticket,
                    { if (overviewSession) overview() else showSection() },
                    -1,
                    integrator,
                    pane,
                )
                return@ui
            }
            if (overviewSession && ticket != null) {
                session(
                    if (run == null) view.flow().currentRun(ticket) else run,
                    ticket,
                    back = { this.overview() },
                )
                return@ui
            }
            if (finishedIntent(ticket)) {
                session(
                    if (run == null) view.flow().currentRun(ticket) else run,
                    ticket,
                    back = { this.showSection() },
                )
                return@ui
            }
            if (run != null) {
                session(
                    run,
                    ticket,
                    back = {
                        when {
                            ticket == null -> showSection()
                            section == Section.INTENTS -> project()
                            else -> intentDetails(ticket)
                        }
                    },
                )
                return@ui
            }
            if (ticket != null) {
                intentDetails(ticket)
                return@ui
            }
            if (section == Section.OVERVIEW && sameOverview && overviewMotion != null)
                overview(false, overviewMotion!!.capture())
            else showSection()
        }
    }
    if (fromEvent) background(read) else navigationRead(read)
}

internal fun MainActivity.reportReadFailure(failure: Exception?, fallback: String?) {
    if (failure is IncompatibleServer) intentStateIncompatible = true
    toast(if (failure is IncompatibleServer) failure.message else fallback)
}

internal fun MainActivity.compatibleIntentSnapshot(notice: Boolean): Boolean {
    try {
        loadedView?.validate() ?: throw IncompatibleServer()
        return !intentStateIncompatible
    } catch (failure: IncompatibleServer) {
        val first = !intentStateIncompatible
        intentStateIncompatible = true
        if (notice && first) toast(failure.message)
        return false
    }
}

internal fun MainActivity.loadSnapshot(client: Api, query: JSONObject): ApiView {
    return loadSnapshot(client, query, true)
}

internal fun MainActivity.loadSnapshot(
    client: Api,
    query: JSONObject = JSONObject(viewQuery.toString()),
    fullIntent: Boolean = false,
): ApiView {
    if (!query.has("view")) query.put("view", "metadata")
    val view = client.view(query)
    val fresh = view.snapshot
    val intent = query.optString("intent", "")
    if (!intent.isEmpty()) {
        val ticket = view.flow().find("tickets", intent)
        var context = if (snapshot == null) null else snapshot!!.optJSONObject("_intent_context")
        val described = IntentFlow.child(context, "intent")
        var cached =
            described != null &&
                ticket != null &&
                intent == described.optString("id") &&
                described.optLong("revision") == ticket.optLong("revision")
        var selected = view.flow().latestRun(query.optString("session"))
        if (selected == null && snapshot != null)
            selected = intentFlow().latestRun(query.optString("session"))
        val integrator = selected != null && RunPhase.of(selected) == RunPhase.MERGER
        val integration = IntentFlow.child(IntentFlow.child(context, "integration"), "progress")
        try {
            if (!cached) context = read(client, intent)
            else if (integrator || integration != null && integration.optBoolean("working"))
                context = refreshIntegration(client, intent, requireNotNull(context))
        } catch (cancelled: InterruptedException) {
            throw cancelled
        } catch (failure: Exception) {
            Log.w("YoloForge", "Intent phase history could not be refreshed", failure)
            if (intent != IntentFlow.field(described, "id")) context = null else cached = true
        }
        apply(fresh, context, cached)
        if (fullIntent && query.isNull("session"))
            view.fullIntent = client.request("GET", "/v1/tasks/" + intent, null)
    }
    return view
}

internal fun MainActivity.addNavigationScope(query: JSONObject) {
    if (projectId != null) {
        query.put("navigation_project", projectId)
        query.put("overview_project", projectId)
    }
}

/** Read the complete Overview or one list page; never accumulate a history in memory. */
internal fun MainActivity.scopedView(
    view: String?,
    query: String?,
    role: String?,
    closed: Boolean,
    bucket: String?,
    render: () -> Unit,
    retainedRows: android.widget.LinearLayout? = null,
): Boolean {
    try {
        val wanted =
            JSONObject()
                .put("view", view)
                .put("q", query)
                .put("role", role)
                .put("closed", closed)
                .put("bucket", bucket)
        if (view != "overview") wanted.put("page_size", 25)
        if (projectId != null) wanted.put("project", projectId)
        addNavigationScope(wanted)
        val key = wanted.toString()
        if (key != viewKey) {
            viewKey = key
            viewQuery = wanted
        }
        val loaded = loadedView?.query
        if (
            loaded != null &&
                loaded.toString() == viewQuery.toString() &&
                compatibleIntentSnapshot(true)
        )
            return true
        val overview = "overview" == view
        val title =
            when (view) {
                "tasks" -> "Intents"
                "sessions" -> "Chats"
                "metadata" -> "Synchronisierung"
                "infrastructure" -> "Infrastructure"
                else -> "Overview"
            }
        if (retainedRows == null) {
            sectionScreen(title, !overview, find("projects", projectId))
            contentLoading("Die Ansicht wird gerade geladen.")
        }
        val started = generation
        val request = JSONObject(viewQuery.toString())
        navigationRead {
            try {
                val fresh = api().view(request)
                ui {
                    if (generation != started || request.toString() != viewQuery.toString())
                        return@ui
                    intentStateIncompatible = false
                    val previous = snapshot
                    setView(fresh)
                    updateSnapshotEvents(fresh.snapshot, previous)
                    render()
                }
            } catch (failure: Exception) {
                ui {
                    if (generation != started || request.toString() != viewQuery.toString())
                        return@ui
                    loading(false)
                    retainedRows?.removeAllViews()
                    val fallback =
                        "Ansicht konnte nicht geladen werden. Server und App müssen aktuell sein."
                    if (overview) {
                        page.removeAllViews()
                        text(
                            if (failure is IncompatibleServer) failure.message
                            else "Overview konnte nicht geladen werden."
                        )
                    }
                    reportReadFailure(failure, if (overview) "" else fallback)
                    if (retainedRows != null)
                        collectionAction(retainedRows, "Erneut versuchen", render)
                    else button("Erneut versuchen", render)
                }
            }
        }
    } catch (failure: Exception) {
        toast("Ansicht konnte nicht geladen werden.")
    }
    return false
}

internal fun MainActivity.pageNavigation(
    render: () -> Unit,
    target: android.widget.LinearLayout = page,
) {
    if (snapshot == null) return
    val next = loadedView?.next
    val sequence = loadedView?.nextSequence
    if (viewQuery.has("before_id") || viewQuery.has("before_sequence"))
        collectionAction(target, "Erste Seite") {
            viewQuery.remove("before_key")
            viewQuery.remove("before_id")
            viewQuery.remove("before_sequence")
            render()
        }
    if (next != null || sequence != null)
        collectionAction(target, "Nächste Seite") {
            try {
                if (next != null) {
                    viewQuery.put("before_key", next.getLong("sort_key"))
                    viewQuery.put("before_id", next.getString("id"))
                } else viewQuery.put("before_sequence", sequence)
                render()
            } catch (failure: Exception) {
                toast("Seite konnte nicht geladen werden.")
            }
        }
}

internal fun MainActivity.selectedContext(
    intent: String?,
    session: String?,
    render: () -> Unit,
): Boolean {
    return selectedContext(
        intent,
        session,
        if (intent == null) "OpenCode" else "Intent",
        { this.showSection() },
        render,
    )
}

internal fun MainActivity.selectedContext(
    intent: String?,
    session: String?,
    title: String,
    back: (() -> Unit)?,
    render: () -> Unit,
): Boolean {
    try {
        val query = intentSessionQuery(intent, session)
        val loaded = loadedView?.query
        if (
            loaded != null &&
                loaded.toString() == query.toString() &&
                compatibleIntentSnapshot(true)
        )
            return true
        viewQuery = query
        viewKey = ""
        val ticket = if (intent == null) null else find("tickets", intent)
        val project =
            if (ticket == null) find("projects", projectId)
            else find("projects", ticket.optString("project_id"))
        screen(title, back, project)
        if (ticket != null && "Intent" == title) bindIntentTitle(screenHeading, ticket, true)
        contentLoading("Die Details werden gerade geladen.")
        val started = generation
        navigationRead {
            try {
                val fresh = loadSnapshot(api(), query)
                ui {
                    if (generation != started) return@ui
                    intentStateIncompatible = false
                    val previous = snapshot
                    setView(fresh)
                    updateSnapshotEvents(fresh.snapshot, previous)
                    render()
                }
            } catch (failure: Exception) {
                ui {
                    if (generation != started) return@ui
                    loading(false)
                    reportReadFailure(failure, "Details konnten nicht geladen werden.")
                    button("Erneut versuchen", render)
                }
            }
        }
    } catch (failure: Exception) {
        toast("Details konnten nicht geladen werden.")
    }
    return false
}

internal fun MainActivity.intentSessionQuery(intent: String?, session: String?): JSONObject {
    val query = JSONObject().put("view", "intent").put("page_size", 25)
    addNavigationScope(query)
    return query.putOpt("intent", intent).putOpt("session", session)
}
