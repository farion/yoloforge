package dev.yoloforge.mobile

import org.json.JSONArray
import org.json.JSONObject

/** Project identity, never an AgentSession row, selects the Engineer entry. */
internal object ProjectEngineer {
    fun isEngineer(role: String?) = role == "engineer"

    fun openRequest(method: String?, path: String) =
        method == "POST" &&
            path.matches(Regex("/v1/projects/[^/?]+/(project-engineer|release-agent)"))

    fun direct(directs: JSONArray?, project: String?): JSONObject? {
        if (directs == null) return null
        for (i in 0 until directs.length()) {
            val direct = directs.optJSONObject(i)
            if (
                direct != null &&
                    direct.optBoolean("release_agent") &&
                    requireNotNull(project) == direct.optString("project_id")
            )
                return direct
        }
        return null
    }
}
