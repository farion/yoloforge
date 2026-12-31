package dev.yoloforge.mobile

import org.json.JSONObject

internal object ReleaseFixChat {
    fun prompt(detail: JSONObject): String {
        val release = detail.getJSONObject("release")
        require(release.getString("status") == "failed")
        return "Behebe die Ursache dieses fehlgeschlagenen Releases und ergänze passende Regressionstests. " +
            "Kein Release, Deployment, Push oder Ändern von Tags.\n\n" +
            "Release: ${ProjectRelease.title(release)}\nRelease-ID: ${release.getString("id")}\n\n" +
            "Release-Log:\n${detail.getString("log")}"
    }
}

internal fun MainActivity.fixReleaseInChat(project: String, id: String) {
    if (!online) return
    readRelease(
        "/v1/projects/$project/releases/$id",
        { detail ->
            try {
                val release = detail.getJSONObject("release")
                require(release.getString("id") == id && release.getString("project") == project)
                createDirect(project, ReleaseFixChat.prompt(detail))
            } catch (_: Exception) {
                toast("Release-Log konnte nicht geladen werden.")
            }
        },
        { toast("Release-Log konnte nicht geladen werden.") },
    )
}
