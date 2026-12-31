package dev.yoloforge.mobile

import android.os.SystemClock
import android.util.Log
import android.widget.LinearLayout
import org.json.JSONObject

internal fun MainActivity.observeProviderUsage(observed: ProviderUsage.Read) {
    providerUsagePolled = SystemClock.elapsedRealtime()
    providerUsageError = observed.error
    providerUsageRows = observed.rowsOr(providerUsageRows)
    renderProviderUsage()
}

internal fun MainActivity.renderProviderUsage() {
    val target = providerUsageMenuRows ?: return
    val renderKey =
        listOf(
            providerUsageRows.toString(),
            online,
            providerUsageError,
            providerUsagePolled != 0L,
            System.currentTimeMillis() / 30000L,
        )
    if (target.tag == renderKey) return
    target.tag = renderKey
    target.removeAllViews()
    for (row in records(providerUsageRows)) target.addView(
        ProviderUsageView.row(this, row, online, providerUsageError),
        LinearLayout.LayoutParams(-1, -2),
    )
    if (providerUsageRows.length() == 0) {
        val message =
            if (!online) "Keine Verbindung zur Factory."
            else if (providerUsagePolled == 0L) "Provider werden geladen …"
            else if (providerUsageError != null)
                "Provider konnten nicht geladen werden. Wird automatisch erneut versucht."
            else "Keine aktiven Provider"
        val detail = providerUsageError ?: message
        collectionContent(target, listOf(message)) {
            ActionHelp(detail, null) { CollectionMessage(message) }
        }
    }
}

internal fun MainActivity.renderIntentsMenu(navigation: JSONObject?) {
    val row = intentsMenuRow ?: return
    val drafts = intentFlow().intentMenuDraftCount(projectId, online, navigation)
    row.item =
        row.item.copy(
            count = drafts,
            countColor = FactoryStyle.MUTED,
            hint = if (drafts == 0) "" else if (drafts == 1) "1 Entwurf" else "$drafts Entwürfe",
        )
}

internal fun MainActivity.renderDirectsMenu(navigation: JSONObject?) {
    renderAgentCount(navigation)
    val row = directsMenuRow ?: return
    val flow = intentFlow()
    val attention = flow.directsAttention(projectId, online, navigation)
    val visible = online && projectId != null && attention.icon != 0
    val count = flow.directsMenuCount(projectId, online, navigation)
    row.item =
        row.item.copy(
            count = count,
            countColor = FactoryStyle.MUTED,
            indicator = if (visible) attention.icon else 0,
            indicatorColor = attention.color,
            hint =
                if (visible) attention.hint
                else if (count > 0) getString(R.string.count_value, count) else "",
            working =
                visible &&
                    attention in
                        listOf(
                            IntentFlow.DirectsAttention.WORKING,
                            IntentFlow.DirectsAttention.WORKING_NEEDS_INPUT,
                        ),
        )
}

internal fun MainActivity.renderAgentCount(navigation: JSONObject?) {
    val row = agentsMenuRow ?: return
    val count = NavigationCounts.agents(navigation, projectId, online)
    row.item = row.item.copy(count = count, countColor = FactoryStyle.MUTED)
}

internal fun MainActivity.refreshProjectMenu(badge: NavigationRowView, project: String?) {
    if (agentsMenuRow !== badge || project != projectId || isDestroyed) return
    if (!foreground || !online) {
        connectionHandler.postDelayed({ refreshProjectMenu(badge, project) }, 5000)
        return
    }
    background {
        var navigation: JSONObject? = null
        try {
            navigation =
                api()
                    .request(
                        "POST",
                        Api.VIEW_PATH,
                        JSONObject().put("view", "metadata").put("navigation_project", project),
                    )
                    .optJSONObject("navigation")
        } catch (failure: Exception) {
            Log.d("YoloForge", "Project navigation unavailable", failure)
        }
        val result = navigation
        ui {
            if (agentsMenuRow !== badge || project != projectId) return@ui
            if (result != null) {
                renderDirectsMenu(result)
                renderIntentsMenu(result)
            }
            connectionHandler.postDelayed({ refreshProjectMenu(badge, project) }, 5000)
        }
    }
}

internal fun MainActivity.renderSyncIndicator() {
    renderConnectionHeader()
    val row = syncMenuRow ?: return
    val status = projectSyncStatus(projectId).summary
    row.item =
        row.item.copy(
            indicator = status.icon(),
            indicatorColor = status.color(),
            hint = status.label,
            working = status == ProjectSync.Status.RUNNING,
        )
}

internal fun MainActivity.renderReleaseMenu(data: JSONObject?) {
    val row = releasesMenuRow ?: return
    val running = online && releaseUpdates.hasRunning(projectId, data)
    releaseMenuRunning = running
    row.item =
        row.item.withReleaseActivity(
            running,
            if (projectId == null) "Wähle zuerst ein Projekt aus."
            else if (!online) "Keine Verbindung zur Factory." else null,
        )
}

internal fun MainActivity.renderConnectionHeader() {
    val header = connectionHeader ?: return
    val presence = infrastructureObservations.latest ?: snapshot
    val items =
        ConnectionHeader.items(
            snapshot,
            presence,
            projectSyncStatus(projectId),
            projectId,
            online,
            connectionStatus(),
            connectionColor(),
            System.currentTimeMillis(),
        )
    header.render(
        items,
        { key ->
            if (key == "factory") connectionDetails()
            else if (key.startsWith("runner:")) {
                Infrastructure.nodes(
                        presence,
                        mutableListOf(),
                        "",
                        nodeStatus(),
                        connectionColor(),
                        online,
                        viaInternet(),
                        System.currentTimeMillis(),
                    )
                    .firstOrNull {
                        it.kind == Infrastructure.Kind.RUNNER && key == "runner:" + it.runnerId
                    }
                    ?.let { openInfrastructureNode(it, { showSection() }) }
            } else projectSync()
        },
    )
}

internal fun MainActivity.projectLabel(project: JSONObject): String {
    val key = project.optString("key")
    return if (key.isEmpty()) project.optString("name") else key + " · " + project.optString("name")
}
