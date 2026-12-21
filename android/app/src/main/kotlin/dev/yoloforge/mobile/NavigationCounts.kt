package dev.yoloforge.mobile

import org.json.JSONObject

/** Project-scoped metadata only; rendering must never trigger a count request. */
internal object NavigationCounts {
    fun agents(navigation: JSONObject?, project: String?, online: Boolean): Int {
        if (!online || project == null || navigation?.optString("project_id") != project) return 0
        return (navigation?.optInt("working_agents", 0) ?: 0).coerceAtLeast(0)
    }
}
