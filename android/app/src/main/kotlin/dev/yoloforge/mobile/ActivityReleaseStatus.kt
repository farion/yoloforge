package dev.yoloforge.mobile

import org.json.JSONObject

internal fun MainActivity.observeReleaseStatus(run: JSONObject) {
    if (!releaseUpdates.observe(run)) return
    val project = run.optString("project")
    val base = activeApiBase ?: return
    val path = base + releasesPath(project)
    val paused =
        records(snapshot?.optJSONArray("projects"))
            .firstOrNull { it.optString("id") == project }
            ?.optBoolean("paused") == true
    for ((key, data) in releaseCache) {
        if (key == path || key.startsWith("$path?before=")) {
            releaseUpdates.merge(data, key != path, project, paused)
        }
    }
    if (projectId != project) return
    val overview = releaseCache[path]
    val menu = overview ?: JSONObject()
    releaseUpdates.merge(menu, project = project, paused = paused)
    renderReleaseMenu(menu)
    if (section == Section.RELEASES && releaseListProject == project) {
        val key = path + (releaseHistoryBefore?.let { "?before=$it" } ?: "")
        releaseCache[key]?.let { renderReleases(it, releaseOverviewFailed) }
    }
}
