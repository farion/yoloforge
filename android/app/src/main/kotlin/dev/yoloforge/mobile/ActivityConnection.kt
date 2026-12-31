package dev.yoloforge.mobile

import android.util.Log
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
    val observedRunner = runnerDetailsId
    val output = releaseOutput
    val releasePath =
        if (output != null && !output.loading && (output.data == null || output.running()))
            output.path
        else null
    val previousRelease = if (output == null) null else output.data
    beginConnectionAttempt()
    background(
        execute@{
            var reachable: Boolean
            var internet = false
            var notices: JSONObject? = null
            var release: JSONObject? = null
            var base = ""
            var checkedClient: Api? = null
            var clients: MutableList<JSONObject>? = null
            var usage: ProviderUsage.Read? = null
            var failure: String? = null
            try {
                val client = api()
                checkedClient = client
                base = client.base
                val status = client.healthStatus()
                reachable = status == 200
                internet = reachable && internet(client.base)
                if (!reachable) failure = "HTTP " + status
                if (reachable)
                    try {
                        val presence = client.request("GET", "/v1/desktop/presence", null)
                        notices = Infrastructure.observePresence(cached, presence, observedRunner)
                        clients = records(presence.optJSONArray("clients"))
                    } catch (e: Exception) {
                        Log.d("YoloForge", "Infrastructure clients unavailable", e)
                    }
                if (reachable)
                    usage = ProviderUsage.read { path -> client.requestJson("GET", path, null) }
                if (reachable && releasePath != null)
                    try {
                        release = client.request("GET", releasePath, null)
                    } catch (e: Exception) {
                        Log.d("YoloForge", "Release status unavailable", e)
                    }
            } catch (e: Exception) {
                reachable = false
                failure = connectionFailureReason(e)
            }
            val result = reachable
            val viaInternet = internet
            val notificationSnapshot = notices
            val observedRelease = release
            val endpoint = base
            val observedClients = clients
            val observedUsage = usage
            val reason = failure
            val observedClient = checkedClient
            ui {
                if (watch != connectionWatch) return@ui
                val reconciling = result && reconcileDelivery(endpoint, !online)
                if (notificationSnapshot != null)
                    infrastructureObservations.update(
                        endpoint,
                        notificationSnapshot,
                        observedClients,
                    )
                val changed = result != online
                internetRoute = viaInternet
                setOnline(result, !result && reason?.startsWith("HTTP ") != true, reason)
                if (result) {
                    refreshProjectSync()
                    renderSyncIndicator()
                    if (flyout == null && screenTitle == "Synchronisierung") renderProjectSync()
                    if (observedUsage != null) observeProviderUsage(observedUsage)
                }
                if (changed) {
                    if (liveConversation != null) liveConversation!!.connectionChanged()
                }
                if (started == generation) {
                    if (result && logView != null) {
                        if (componentLog.observeRunners(notificationSnapshot))
                            logView!!.show(componentLog, online, logLoading)
                        loadLog(0, false)
                    }
                    if (result && snapshot == null) {
                        refresh()
                    } else if (result && !reconciling && (changed || eventUpdates.dirty))
                        markSnapshotDirty()
                    if (
                        observedRelease != null &&
                            releaseOutput == output &&
                            !output!!.loading &&
                            output.data === previousRelease
                    ) {
                        releaseCache.put(endpoint + releasePath, observedRelease)
                        if (
                            changed ||
                                output.failed ||
                                output.data == null ||
                                (output.data.toString() != observedRelease.toString())
                        ) {
                            output.observe(observedRelease)
                        }
                    } else if (changed && releaseOutput != null) {
                        if (result) releaseOutput!!.load()
                        else releaseOutput!!.render(releaseOutput!!.data)
                    }
                }
                connectionHandler.postDelayed(connectionProbe, 10000)
                if (result && observedClient == activeApi)
                    connectionModel.refreshDetails(requireNotNull(observedClient), vault)
            }
        }
    )
}

internal fun MainActivity.showReleaseFailures(endpoint: String, fresh: JSONObject) {
    for (failure in releaseNotices.observe(endpoint, fresh)) {
        val project = IntentFlow.field(failure, "project")
        var name = ""
        for (item in records(fresh.optJSONArray("projects"))) if (project == item.optString("id")) {
            name = IntentFlow.field(item, "name")
            break
        }
        toast(
            (if (name.isEmpty()) "" else name + ": ") +
                "Release fehlgeschlagen. Details stehen im Release-Log."
        )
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
            if (wasConnected) "Factory-Verbindung wiederhergestellt."
            else "Verbindung zur Factory hergestellt."
        wasConnected = true
    } else if (!connected && (online || lastConnectionFailure != reason)) {
        entry = factoryConnectionFailureLog(online, reason)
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
    return if (online) "Verbunden" else factoryOfflineCaption(connecting, lastConnectionFailure)
}

internal fun MainActivity.nodeStatus(): String {
    return if (viaInternet()) "Online über Internet"
    else if (online) "Online"
    else if (lastConnectionFailure?.startsWith("HTTP ") == true)
        factoryOfflineCaption(connecting, lastConnectionFailure)
    else if (connecting) "Verbindung wird aufgebaut …" else "Nicht verbunden"
}

internal fun MainActivity.connectionColor(): Int {
    return if (online) FactoryStyle.GREEN
    else if (connecting) FactoryStyle.BLUE else FactoryStyle.MUTED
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
        snapshot,
    )
    if (releasesMenuRow != null) {
        var data: JSONObject? = null
        if (online && projectId != null)
            try {
                data = releaseCache.get(api().base + releasesPath(projectId!!))
            } catch (ignored: Exception) {}
        renderReleaseMenu(data)
    }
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
            menu.state =
                ProjectFactoryMenuState(
                    project != null,
                    project?.optBoolean("paused") == true,
                    online,
                )
        }
    }
}
