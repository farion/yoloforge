package dev.yoloforge.mobile

import dev.yoloforge.mobile.AndroidNavigationState.snapshot
import java.util.Objects
import java.util.function.Consumer
import org.json.JSONObject

internal fun MainActivity.directReleaseBlocked(): String? {
    return if (!online) "Keine Verbindung zur Factory." else if (!intentFlow().supports(
            "project-releases-v1"
        )
    ) "Factory aktualisieren." else null
}

internal fun MainActivity.directRelease(direct: JSONObject, context: String = "") {
    val blocked = directReleaseBlocked()
    if (blocked != null) {
        toast(blocked)
        return
    }
    val project = direct.optString("project_id")
    readRelease(
        releasesPath(project),
        Consumer readRelease@{ data ->
            if (data!!.optBoolean("busy")) {
                toast(ProjectRelease.busyReason(data))
                return@readRelease
            }
            val runners: MutableList<JSONObject> = records(data.optJSONArray("runners"))
            val definition = runners.stream()
                .map<JSONObject> { runner ->
                    ProjectRelease.definition(runner)
                }.filter { obj -> Objects.nonNull(obj) }.findFirst()
                .orElse(null)
            if (definition == null) {
                toast("Kein erreichbarer Runner meldet eine gültige Release-Konfiguration.")
                return@readRelease
            }
            releaseEditor(
                project,
                ReleaseContext.definition(definition, context, records(data.optJSONArray("history"))),
                runners,
                Runnable { directSession(direct) })
        },
        Consumer { ignored -> message("Release-Daten konnten nicht geladen werden.") })
}

internal fun MainActivity.openDirectFollowUp(direct: JSONObject, message: String, brief: String) {
    selectProject(direct.optString("project_id"))
    compose(null, null, direct, "none/without-changes", brief)
    composeDirectAction = message
}

internal fun MainActivity.setManual(root: String?, manual: Boolean) {
    try {
        write("/v1/commands/" + root + "/manual", newRequest().put("manual", manual))
    } catch (e: Exception) {
        toast("Übergabe konnte nicht angefordert werden.")
    }
}
