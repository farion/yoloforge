package dev.yoloforge.mobile

import android.os.SystemClock
import android.util.Log
import android.widget.LinearLayout
import org.json.JSONArray
import org.json.JSONObject
import java.util.function.Consumer

internal fun MainActivity.refreshProviderUsage() {
    var interval = 30000L
    for (row in records(providerUsageRows)) if (row.isNull("issue") && row.isNull("checked_unix_ms") ||
        row.optString("issue") in listOf("request_failed", "authentication_required")) {
        interval = 2000L
        break
    }
    if (providerUsageError != null || providerUsageRows.length() == 0) interval = 2000L
    if (!online || providerUsageLoading || SystemClock.elapsedRealtime() - providerUsagePolled < interval && providerUsagePolled != 0L) return
    providerUsageLoading = true
    if (providerUsageRows.length() == 0) renderProviderUsage()
    val request = ++providerUsageRequest
    val watch = connectionWatch
    background(MainActivity.Work {
        val observed = ProviderUsage.read(ProviderUsage.Reader { path -> api().requestJson("GET", path, null) })
        ui(Runnable ui@{
            if (request != providerUsageRequest) return@ui
            providerUsageLoading = false
            if (watch != connectionWatch) return@ui
            providerUsagePolled = SystemClock.elapsedRealtime()
            providerUsageError = observed.error()
            val rows = observed.rows
            if (rows != null) providerUsageRows = rows
            else for (row in records(providerUsageRows)) try {
                row.put("windows", JSONArray()).put("issue", "request_failed")
            } catch (ignored: Exception) { }
            renderProviderUsage()
        })
    })
}

internal fun MainActivity.renderProviderUsage() {
    val target = providerUsageMenuRows ?: return
    val renderKey = listOf(providerUsageRows.toString(), online, providerUsageError,
        if (providerUsageRows.length() == 0) providerUsageLoading else false,
        providerUsagePolled != 0L, System.currentTimeMillis() / 30000L)
    if (target.tag == renderKey) return
    target.tag = renderKey
    target.removeAllViews()
    for (row in records(providerUsageRows)) target.addView(
        ProviderUsageView.row(this, row, online, providerUsageError), LinearLayout.LayoutParams(-1, -2))
    if (providerUsageRows.length() == 0) {
        val message = if (!online) "Keine Verbindung zur Factory."
            else if (providerUsageLoading || providerUsagePolled == 0L) "Provider werden geladen …"
            else if (providerUsageError != null) "Provider konnten nicht geladen werden. Wird automatisch erneut versucht."
            else "Keine aktiven Provider"
        val detail = providerUsageError ?: message
        collectionContent(target, listOf(message)) { ActionHelp(detail, null) { CollectionMessage(message) } }
    }
}

internal fun MainActivity.renderIntentsMenu(navigation: JSONObject?) {
    val row = intentsMenuRow ?: return
    val drafts = IntentFlow(snapshot).intentMenuDraftCount(projectId, online, navigation)
    row.item = row.item.copy(count = drafts, countColor = FactoryStyle.MUTED,
        hint = if (drafts == 0) "" else if (drafts == 1) "1 Entwurf" else "$drafts Entwürfe")
}

internal fun MainActivity.renderAgentsMenu(buttons: AgentNavigationView, project: String?, agents: JSONObject?) {
    val roles = listOf("engineer", "merger", "orchestrator", "memorizer", "supervisor")
    val sessions = records(agents?.optJSONArray("sessions"))
    buttons.agents = buttons.agents.mapIndexed { index, agent ->
        agent.copy(working = online && project == projectId &&
            sessions.any { it.optString("role") == roles[index] && it.optString("state") in listOf("accepted", "finalizing") })
    }
    buttons.blocked = if (online) null else "Keine Verbindung zur Factory."
}

internal fun MainActivity.renderDirectsMenu(navigation: JSONObject?) {
    renderAgentCount(navigation)
    val row = directsMenuRow ?: return
    val flow = IntentFlow(snapshot)
    val attention = flow.directsAttention(projectId, online, navigation)
    val visible = online && projectId != null && attention.icon != 0
    val count = flow.directsMenuCount(projectId, online, navigation)
    row.item = row.item.copy(count = count, countColor = FactoryStyle.MUTED,
        indicator = if (visible) attention.icon else 0, indicatorColor = attention.color,
        hint = if (visible) attention.hint else if (count > 0) getString(R.string.count_value, count) else "",
        working = visible && attention in listOf(IntentFlow.DirectsAttention.WORKING, IntentFlow.DirectsAttention.WORKING_NEEDS_INPUT))
}

internal fun MainActivity.renderAgentCount(navigation: JSONObject?) {
    val row = agentsMenuRow ?: return
    val count = NavigationCounts.agents(navigation, projectId, online)
    row.item = row.item.copy(count = count, countColor = FactoryStyle.MUTED)
}

internal fun MainActivity.refreshProjectMenu(badge: AgentNavigationView, project: String?) {
    if (agentsMenuActions !== badge || project != projectId || isDestroyed) return
    if (!foreground || !online) {
        connectionHandler.postDelayed({ refreshProjectMenu(badge, project) }, 5000)
        return
    }
    background(MainActivity.Work {
        var navigation: JSONObject? = null
        var agents: JSONObject? = null
        try {
            navigation = api().request("POST", Api.VIEW_PATH,
                JSONObject().put("view", "metadata").put("navigation_project", project)).optJSONObject("navigation")
        } catch (failure: Exception) { Log.d("YoloForge", "Project navigation unavailable", failure) }
        try { agents = api().request("GET", "/v1/projects/$project/agents", null) }
        catch (failure: Exception) { Log.d("YoloForge", "Project agents unavailable", failure) }
        val result = navigation
        val agentResult = agents
        ui(Runnable ui@{
            if (agentsMenuActions !== badge || project != projectId) return@ui
            renderAgentsMenu(badge, project, agentResult)
            if (result != null) { renderDirectsMenu(result); renderIntentsMenu(result) }
            connectionHandler.postDelayed({ refreshProjectMenu(badge, project) }, 5000)
        })
    })
}

internal fun MainActivity.renderSyncIndicator() {
    renderConnectionHeader()
    val row = syncMenuRow ?: return
    val status = projectSyncStatus(projectId).summary
    row.item = row.item.copy(indicator = status.icon(), indicatorColor = status.color(), hint = status.label,
        working = status == ProjectSync.Status.RUNNING)
}

internal fun MainActivity.renderReleaseMenu(data: JSONObject?) {
    val row = releasesMenuRow ?: return
    val running = online && ProjectRelease.hasRunningRelease(data)
    releaseMenuRunning = running
    row.item = row.item.copy(icon = if (running) R.drawable.ic_gear_six else R.drawable.ic_play,
        blocked = if (projectId == null) "Wähle zuerst ein Projekt aus." else if (!online) "Keine Verbindung zur Factory." else null,
        hint = if (running) "Release läuft" else "", working = running)
}

internal fun MainActivity.renderConnectionHeader() {
    val header = connectionHeader ?: return
    val presence = connectionHeaderSnapshot ?: snapshot
    val items = ConnectionHeader.items(snapshot, presence, projectSyncStatus(projectId), projectId,
        online, connectionStatus(), connectionColor(), System.currentTimeMillis())
    header.render(items, Consumer { key ->
        if (key == "factory") connectionDetails()
        else if (key!!.startsWith("runner:")) {
            Infrastructure.nodes(presence, mutableListOf(), "", nodeStatus(), connectionColor(), online,
                viaInternet(), System.currentTimeMillis()).firstOrNull {
                it.kind() == Infrastructure.Kind.RUNNER && key == "runner:" + it.runnerId()
            }?.let { openInfrastructureNode(it, Runnable { showSection() }) }
        } else projectSync()
    })
}

internal fun MainActivity.projectLabel(project: JSONObject): String {
    val key = project.optString("key")
    return if (key.isEmpty()) project.optString("name") else key + " · " + project.optString("name")
}
