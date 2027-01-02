package dev.yoloforge.mobile

import org.json.JSONObject

internal fun MainActivity.loadSessionOptions(
    live: ActivityConversation?,
    model: Boolean,
    project: String,
    root: String,
    active: () -> Boolean,
) {
    val path = "/v1/commands/" + root + "/session-options"
    contentLoading("Session-Einstellungen werden geladen …")
    background {
        try {
            val client = api()
            val current = client.request("GET", path, null)
            val options =
                if (model) DirectOptions.load(client, project)
                else if (current.optBoolean("mcp_editable")) DirectOptions() else null
            ui {
                if (!active()) return@ui
                loading(false)
                if (options != null) showSessionOptions(live, model, options, path, current, active)
                else
                    OptionMessageDialog(
                            this,
                            "MCPs ändern",
                            "Diese Session erlaubt keine MCP-Tools.",
                        )
                        .show()
            }
        } catch (e: Exception) {
            ui {
                if (active()) {
                    loading(false)
                    toast("Session-Einstellungen konnten nicht geladen werden: " + e.message)
                }
            }
        }
    }
}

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

internal fun MainActivity.openIntentMcps(ticket: JSONObject) {
    val started = generation
    val path = IntentMcps.path(ticket.getString("id"))
    contentLoading("Session-Einstellungen werden geladen …")
    background {
        try {
            val client = api()
            val current = client.request("GET", path, null)
            val options = DirectOptions.loadMcps(client, ticket.getString("project_id"))
            ui {
                if (generation != started) return@ui
                loading(false)
                showSessionOptions(
                    null,
                    false,
                    options,
                    path,
                    current,
                    { generation == started },
                    current.getLong("revision"),
                    ticket.getString("project_id"),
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
