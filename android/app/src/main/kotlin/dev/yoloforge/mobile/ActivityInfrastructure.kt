package dev.yoloforge.mobile

import androidx.core.view.isGone

import android.util.Log
import android.view.View
import android.widget.LinearLayout
import dev.yoloforge.mobile.AndroidNavigationState.snapshot
import dev.yoloforge.mobile.ModelLabels.label
import java.util.function.Consumer

internal fun MainActivity.infrastructure() {
    section = Section.INFRASTRUCTURE
    if (!scopedView(
            "infrastructure",
            "",
            "",
            false,
            "active",
            Runnable { this.infrastructure() })
    ) return
    section = Section.INFRASTRUCTURE
    sectionScreen("Infrastructure")
    var client: Api?
    try {
        client = api()
    } catch (e: Exception) {
        client = null
    }
    infrastructureObservations.open(if (client == null) "" else client.base, snapshot)
    infrastructureView = InfrastructureView(this)
    page!!.addView(infrastructureView, LinearLayout.LayoutParams(-1, -2))
    renderInfrastructure()
    pageNavigation(Runnable { this.infrastructure() })
    if (online && client != null) loadInfrastructureClients(client)
}

internal fun MainActivity.renderInfrastructure() {
    renderRunnerWork()
    if (infrastructureView == null) return
    infrastructureView!!.show(
        infrastructureObservations.nodes(
            nodeStatus(), connectionColor(), online,
            viaInternet(), System.currentTimeMillis()
        ), Consumer { node -> this.openInfrastructureNode(node!!) })
}

internal fun MainActivity.renderRunnerWork() {
    if (runnerWorkView == null) return
    val node = infrastructureObservations.runnerNode(
        runnerDetailsId!!,
        online,
        System.currentTimeMillis()
    )
    if (runnerDetailsStatus != null && node != null) {
        runnerDetailsStatus!!.show(listOf(node.status())) { IntentLiteralScreen(node.status(), node.color()) }
    }
    val work = infrastructureObservations.runnerWork(
        runnerDetailsId!!,
        online,
        System.currentTimeMillis()
    )
    if (work == displayedRunnerWork) return
    displayedRunnerWork = work
    runnerWorkView!!.removeAllViews()
    val lines = work.lines().map { RunnerWorkLine.from(it, work.deliveryFailures(), work.readFailures()) }
    collectionContent(runnerWorkView!!, work.lines()) { RunnerWorkScreen(lines) }
}

internal fun MainActivity.loadInfrastructureClients(client: Api) {
    val started = generation
    val cached = snapshot
    val observedRunner = runnerDetailsId
    background(MainActivity.Work execute@{
        try {
            val presence =
                if (IntentFlow(cached).supports("desktop-presence-v1")) client.request(
                    "GET",
                    "/v1/desktop/presence",
                    null
                ) else null
            val state = Infrastructure.observePresence(client, cached, presence, observedRunner)
            val clients = if (presence == null) Infrastructure.readClients(client) else records(
                presence.getJSONArray("clients")
            )
            ui(Runnable ui@{
                if (generation != started) return@ui
                infrastructureObservations.update(client.base, state, clients)
                renderInfrastructure()
                if (connectionHeader != null && state != null) {
                    connectionHeaderSnapshot = state
                    renderConnectionHeader()
                }
            })
        } catch (e: Exception) {
            Log.w("YoloForge", "Infrastructure client observations unavailable", e)
            ui(Runnable ui@{ if (generation == started && online) toast("Client-Informationen konnten nicht aktualisiert werden.") })
        }
    })
}

internal fun MainActivity.openInfrastructureNode(
    node: Infrastructure.Node,
    back: Runnable? = Runnable { this.infrastructure() }
) {
    if (node.kind() == Infrastructure.Kind.SERVER) {
        showLog()
        return
    }
    if (node.kind() == Infrastructure.Kind.THIS_DEVICE) {
        appSettings(back ?: Runnable { showSection() })
        return
    }
    if (node.kind() == Infrastructure.Kind.RUNNER) {
        dialogScreen("Runner", back ?: Runnable { showSection() })
    } else screen("Client", back)
    sectionLabel(page!!, node.title())
    if (node.kind() == Infrastructure.Kind.RUNNER) {
        runnerDetailsStatus = collectionContent(labels = listOf(node.status())) { IntentLiteralScreen(node.status(), node.color()) }
    } else text(node.status())
    val facts = node.facts()
    val factCount =
        if (node.kind() == Infrastructure.Kind.RUNNER) facts.size - 1 else facts.size // Activity is shown live below.
    for (i in 0..<factCount) text(facts.get(i))
    if (node.observed() > 0) text("Letzter Kontakt: " + date(node.observed()))
    if (node.kind() == Infrastructure.Kind.RUNNER) {
        runnerDetailsId = node.runnerId()
        sectionLabel(page!!, "Laufende Tätigkeiten")
        runnerWorkView = LinearLayout(this)
        runnerWorkView!!.setOrientation(LinearLayout.VERTICAL)
        page!!.addView(runnerWorkView, LinearLayout.LayoutParams(-1, -2))
        try {
            val client = api()
            infrastructureObservations.open(client.base, snapshot)
            if (online) loadInfrastructureClients(client)
        } catch (ignored: Exception) {
        }
        renderRunnerWork()
    }
}

internal fun MainActivity.showLog() {
    section = Section.LOG
    val header = sectionScreen("Log", false, null)
    val actions = iconButton(header, R.drawable.ic_dots_three, "Log-Aktionen", null)
    OverflowMenu.bind(actions, java.util.function.Consumer { menu ->
        val blocked = if (!online) "Keine Verbindung zur Factory."
            else if (logLoading) "Logeinträge werden gerade geladen." else null
        menu.action("Aktualisieren", R.drawable.ic_arrow_clockwise, blocked,
            Runnable { loadLog(0, true) })
        if (componentLog.before() != 0L && componentLog.selected != ComponentLog.GUI) {
            menu.action("Ältere Einträge laden", 0, blocked,
                Runnable { loadLog(componentLog.before(), true) })
        }
        menu.action(getString(R.string.component_log_export), Runnable { chooseLogExport() })
    })
    logView = ComponentLogView(this, componentLog)
    page!!.addView(logView!!.root, LinearLayout.LayoutParams(-1, -1))
    componentLog.observeRunners(snapshot)
    logView!!.show(componentLog, online, false)
    if (online) loadLog(0, true)
}

internal fun MainActivity.chooseLogExport() {
    documents.chooseLogExport(componentLog)
}

internal fun MainActivity.loadLog(before: Long, feedback: Boolean) {
    if (logView == null || logLoading) return
    if (!online) {
        if (feedback) toast("Keine Verbindung zur Factory.")
        return
    }
    val log = componentLog
    val path = if (before == 0L) log.latestPath() else "/v1/events/history?before=" + before
    val history = path.startsWith("/v1/events/history")
    val started = generation
    logLoading = true
    logView!!.availability(log, online, true)
    background(MainActivity.Work execute@{
        try {
            val result = api().request("GET", path, null)
            ui(Runnable ui@{
                if (generation != started) return@ui
                logLoading = false
                if (log.accept(result, history)) logView!!.show(log, online, false)
                else logView!!.availability(log, online, false)
            })
        } catch (failure: Exception) {
            ui(Runnable ui@{
                if (generation != started) return@ui
                logLoading = false
                logView!!.availability(log, online, false)
                if (feedback) toast("Logeinträge konnten nicht geladen werden.")
            })
        }
    })
}
