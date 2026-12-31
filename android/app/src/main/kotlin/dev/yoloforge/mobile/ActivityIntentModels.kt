package dev.yoloforge.mobile

import org.json.JSONObject

internal fun MainActivity.openIntentModel(ticket: JSONObject) {
    val started = generation
    val id = ticket.getString("id")
    val path = "/v1/tasks/$id/models"
    contentLoading("Session-Einstellungen werden geladen …")
    background {
        try {
            val client = api()
            val settings = client.request("GET", "/v1/tasks/$id/settings", null)
            val models = settings.getJSONObject("models")
            val options = DirectOptions.load(client, ticket.getString("project_id"))
            val current =
                JSONObject()
                    .put("model", models.getJSONObject("implementer"))
                    .put(
                        "reasoning",
                        models.optJSONObject("reasoning")?.optJSONObject("override")
                            ?: ReasoningOptions.inherit(),
                    )
            ui {
                if (generation != started) return@ui
                loading(false)
                showSessionOptions(
                    null,
                    true,
                    options,
                    path,
                    current,
                    { generation == started },
                    settings.getLong("revision"),
                )
            }
        } catch (e: Exception) {
            ui {
                if (generation == started) {
                    loading(false)
                    toast("Session-Einstellungen konnten nicht geladen werden: " + e.message)
                }
            }
        }
    }
}
