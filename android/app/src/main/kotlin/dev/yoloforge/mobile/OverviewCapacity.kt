package dev.yoloforge.mobile

import org.json.JSONObject

/** Scheduler projection, never inferred from the current page's cards. */
internal data class OverviewCapacity(val occupied: Int, val limit: Int, val waiting: Int) {
    companion object {
        fun from(snapshot: JSONObject?, project: String?): OverviewCapacity? {
            if (project == null) return null
            val value =
                snapshot?.optJSONObject("project_capacity")?.optJSONObject(project) ?: return null
            return OverviewCapacity(
                value.getInt("occupied"),
                value.getInt("limit"),
                value.getInt("waiting"),
            )
        }
    }
}
