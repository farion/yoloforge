package dev.yoloforge.mobile

import android.content.Intent
import android.util.Log
import android.view.View
import dev.yoloforge.mobile.AndroidNavigationState.snapshot
import dev.yoloforge.mobile.FactoryRoute.internet
import dev.yoloforge.mobile.McpObservation.watch
import dev.yoloforge.mobile.PromptDeliveryNotices.changed
import org.json.JSONObject

internal fun MainActivity.probeConnection() {
    val watch = connectionWatch
    val started = generation
    if ("Anmeldung" == screenTitle || "Willkommen bei YoloForge" == screenTitle) {
        connectionHandler.postDelayed(connectionProbe, 10000)
        return
    }
    val cached = snapshot
    val topologyOpen =
        infrastructureView != null || runnerWorkView != null || logView != null || flyout != null
    val observedRunner = runnerDetailsId
    val output = releaseOutput
    val releasePath =
        if (output != null && !output.loading() && (output.data == null || output.running())) output.path else null
    val previousRelease = if (output == null) null else output.data
    val releaseProject = projectId
    val overviewPath: String? =
        if (releaseProject != null && IntentFlow(cached).supports("project-releases-v1")) releasesPath(
            releaseProject
        ) else null
    beginConnectionAttempt()
    background(MainActivity.Work execute@{
        var reachable: Boolean
        var internet = false
        var notices: JSONObject? = null
        var release: JSONObject? = null
        var releases: JSONObject? = null
        var base = ""
        var checkedClient: Api? = null
        var clients: MutableList<JSONObject>? = null
        var failure: String? = null
        try {
            val client = api()
            checkedClient = client
            base = client.base
            val status = client.healthStatus()
            reachable = status == 200
            internet = reachable && internet(client.base)
            if (!reachable) failure = "HTTP " + status
            if (reachable && topologyOpen) try {
                if (IntentFlow(cached).supports("desktop-presence-v1")) {
                    val presence = client.request("GET", "/v1/desktop/presence", null)
                    notices =
                        Infrastructure.observePresence(client, cached, presence, observedRunner)
                    clients = records(presence.optJSONArray("clients"))
                } else {
                    notices =
                        Infrastructure.observePresence(client, cached, null, observedRunner)
                    clients = Infrastructure.readClients(client)
                }
            } catch (e: Exception) {
                Log.d("YoloForge", "Infrastructure clients unavailable", e)
            }
            if (reachable && releasePath != null) try {
                release = client.request("GET", releasePath, null)
            } catch (e: Exception) {
                Log.d("YoloForge", "Release status unavailable", e)
            }
            if (reachable && overviewPath != null) try {
                releases = client.request("GET", overviewPath, null)
            } catch (e: Exception) {
                Log.d("YoloForge", "Release history unavailable", e)
            }
        } catch (e: Exception) {
            reachable = false
            failure = connectionFailureReason(e)
        }
        val result = reachable
        val viaInternet = internet
        val notificationSnapshot = notices
        val observedRelease = release
        val observedReleases = releases
        val endpoint = base
        val observedClients = clients
        val reason = failure
        val observedClient = checkedClient
        ui(Runnable ui@{
            if (watch != connectionWatch) return@ui
            val reconciling = result && reconcileDelivery(endpoint, !online)
            if (started == generation && topologyOpen) infrastructureObservations.update(
                endpoint,
                notificationSnapshot,
                observedClients
            )
            if (started == generation && connectionHeader != null && notificationSnapshot != null) connectionHeaderSnapshot =
                notificationSnapshot
            val changed = result != online
            internetRoute = viaInternet
            setOnline(result, !result, reason)
            if (result) {
                refreshProjectSync()
                refreshProviderUsage()
            }
            if (changed) {
                if (liveConversation != null) liveConversation!!.connectionChanged()
            }
            if (started == generation) {
                if (result && logView != null) {
                    if (componentLog.observeRunners(notificationSnapshot)) logView!!.show(
                        componentLog,
                        online,
                        logLoading
                    )
                    loadLog(0, false)
                }
                if (result && snapshot == null) {
                    refresh()
                } else if (result && !reconciling && (changed || eventUpdates.dirty())) markSnapshotDirty()
                if (observedReleases != null && releaseProject == projectId) {
                    val old = releaseCache.put(endpoint + overviewPath, observedReleases)
                    renderReleaseMenu(observedReleases)
                    if (releaseHistoryBefore == null && (changed || releaseOverviewFailed || old == null || (old.toString() != observedReleases.toString()))) renderReleases(
                        observedReleases,
                        false
                    )
                } else if (result && overviewPath != null && releaseList != null && releaseProject == projectId && !releaseOverviewFailed) {
                    renderReleases(releaseCache.get(endpoint + overviewPath), true)
                }
                if (observedRelease != null && releaseOutput == output && !output!!.loading() && output!!.data === previousRelease) {
                    releaseCache.put(endpoint + releasePath, observedRelease)
                    if (changed || output!!.failed() || output!!.data == null || (output!!.data.toString() != observedRelease.toString())) {
                        output!!.observe(observedRelease)
                    }
                } else if (changed && releaseOutput != null) {
                    if (result) releaseOutput!!.load() else releaseOutput!!.render(releaseOutput!!.data)
                }
            }
            connectionHandler.postDelayed(connectionProbe, 10000)
            if (result && observedClient == activeApi) connectionModel.refreshDetails(
                requireNotNull(observedClient),
                vault
            )
        })
    })
}

internal fun MainActivity.showReleaseFailures(endpoint: String, fresh: JSONObject) {
    for (failure in releaseNotices.observe(endpoint, fresh)) {
        val project = IntentFlow.field(failure, "project")
        var name = ""
        for (item in records(fresh.optJSONArray("projects"))) if (project == item.optString("id")) {
            name = IntentFlow.field(item, "name")
            break
        }
        toast((if (name.isEmpty()) "" else name + ": ") + "Release fehlgeschlagen. Details stehen im Release-Log.")
    }
}

internal fun MainActivity.beginConnectionAttempt() {
    if (online || connecting) return
    connecting = true
    recordGuiLog(componentLog, "Verbindung zur Factory wird aufgebaut …")
    renderConnectionState()
}

internal fun MainActivity.setOnline(connected: Boolean) {
    setOnline(connected, false, null)
}

internal fun MainActivity.setOnline(connected: Boolean, retrying: Boolean, reason: String?) {
    var entry: String? = null
    if (connected && !online) {
        entry =
            if (wasConnected) "Factory-Verbindung wiederhergestellt." else "Verbindung zur Factory hergestellt."
        wasConnected = true
    } else if (!connected && (online || lastConnectionFailure != reason)) {
        entry =
            ((if (online) "Factory-Verbindung unterbrochen" else "Factory-Verbindungsaufbau fehlgeschlagen")
                    + (if (reason == null) "." else ": " + reason))
    }
    lastConnectionFailure = if (connected) null else reason
    // A scheduled retry is still part of the same connection attempt.
    online = connected
    connecting = retrying
    renderConnectionState()
    renderSyncIndicator()
    if (entry != null) recordGuiLog(componentLog, entry)
}

internal fun MainActivity.viaInternet(): Boolean {
    return online && internetRoute
}

internal fun MainActivity.connectionStatus(): String {
    return if (online) "Verbunden" else if (connecting) "Verbinde..." else "Nicht verbunden"
}

internal fun MainActivity.nodeStatus(): String {
    return if (viaInternet()) "Online über Internet" else if (online) "Online" else if (connecting) "Verbindung wird aufgebaut …" else "Nicht verbunden"
}

internal fun MainActivity.connectionColor(): Int {
    return if (online) FactoryStyle.GREEN else if (connecting) FactoryStyle.BLUE else FactoryStyle.MUTED
}

internal fun MainActivity.renderConnectionState() {
    renderProviderUsage()
    renderConnectionHeader()
    connectionModel.present(
        activeApiBase ?: "",
        connectionStatus(),
        connectionColor(),
        online || connecting,
        viaInternet(),
        snapshot
    )
    if (releasesMenuRow != null) {
        var data: JSONObject? = null
        if (online && projectId != null) try {
            data = releaseCache.get(api().base + releasesPath(projectId!!))
        } catch (ignored: Exception) {
        }
        renderReleaseMenu(data)
    }
    if (!online && agentsMenuActions != null) renderAgentsMenu(
        agentsMenuActions!!,
        projectId,
        null
    )
    if (!online) {
        renderDirectsMenu(null)
        renderIntentsMenu(null)
    }
    renderInfrastructure()
    if (logView != null) logView!!.availability(componentLog, online, logLoading)
    if (flyout != null) {
        val menu = flyout!!.findViewWithTag<ProjectFactoryMenuView?>("project-factory-menu")
        if (menu != null) {
            val project = find("projects", projectId)
            menu.state = ProjectFactoryMenuState(project != null, project?.optBoolean("paused") == true, online)
        }
    }
}
