package dev.yoloforge.mobile

import org.json.JSONArray
import org.json.JSONObject

/** Stable selection IDs; MCP catalog loading is independent of starting a chat. */
internal class DirectOptions(
    val factorySettings: FactoryModelSettings? = null,
    val projectSettings: JSONObject? = null,
) {
    data class Model(val label: String, val value: JSONObject?)

    val models = buildList {
        add(Model("Default Modell", null))
        for (access in factorySettings?.accesses.orEmpty()) {
            for (id in access.models) {
                add(Model(access.label(id), ModelSelection(access.id, id).requestValue()))
            }
        }
    }
    val mcps = ArrayList<McpChoice>()
    var mcpsAvailable = true
    var effectiveModel =
        projectSettings?.optJSONObject("roles")?.optJSONObject("implementer")
            ?: factoryModel("implementer")

    fun factoryModel(role: String) = factorySettings?.model(role)?.requestValue()

    fun access(model: JSONObject?) =
        factorySettings?.accesses?.firstOrNull { it.id == model?.optString("access_id") }

    fun variants(model: JSONObject?): List<String> {
        val selected = model ?: effectiveModel ?: return emptyList()
        return access(selected)?.details?.get(selected.optString("model_id"))?.variants.orEmpty()
    }

    fun addMcps(grants: JSONObject, choices: JSONArray) {
        val names = HashMap<String, String>()
        for (i in 0 until choices.length()) {
            val choice = choices.getJSONObject(i)
            names[choice.getString("id")] = choice.getString("name")
        }
        val seen = HashSet<String>()
        for (key in listOf("required", "optional")) {
            val ids = grants.optJSONArray(key) ?: continue
            for (i in 0 until ids.length()) {
                val id = ids.getString(i)
                if (seen.add(id)) mcps.add(McpChoice(id, names[id] ?: id, key == "required"))
            }
        }
    }

    fun reconcile(selected: JSONArray?): JSONArray? {
        if (selected == null) return null
        return JSONArray().also { result ->
            for (mcp in mcps) if (!mcp.required && IntentFlow.contains(selected, mcp.id))
                result.put(mcp.id)
        }
    }

    fun selection(runner: String, model: Int, checked: Collection<String>): JSONObject {
        val selected = JSONArray()
        var changed = false
        for (mcp in mcps) if (!mcp.required) {
            if (mcp.id in checked) selected.put(mcp.id) else changed = true
        }
        return JSONObject()
            .put("runner_id", runner)
            .put("model", models[model].value ?: JSONObject.NULL)
            .put("optional_mcps", if (changed) selected else JSONObject.NULL)
    }

    companion object {
        const val FACTORY_ENGINEER_CAPABILITY = "factory-owned-engineer-v1"
        const val FACTORY_EXECUTOR_ID = "00000000-0000-4000-8000-000000000001"

        fun factoryEngineer(flow: IntentFlow, engineer: Boolean): Boolean =
            engineer && flow.supports(FACTORY_ENGINEER_CAPABILITY)

        fun factoryEngineerRunners(): List<JSONObject> =
            listOf(JSONObject().put("id", FACTORY_EXECUTOR_ID).put("name", "Factory"))

        fun runners(
            flow: IntentFlow,
            project: JSONObject?,
            release: JSONObject?,
        ): List<JSONObject> {
            val ready =
                IntentFlow.records(release?.optJSONArray("runners"))
                    .filter { it.optBoolean("agent_ready") }
                    .map { it.optString("id") }
                    .toSet()
            return flow.list("runners").filter {
                it.optString("connection") == "online" &&
                    IntentFlow.field(it.optJSONObject("opencode"), "status") == "ready" &&
                    IntentFlow.contains(it.optJSONArray("capabilities"), "direct-sessions-v1") &&
                    (release == null || it.optString("id") in ready)
            }
        }

        fun load(api: Api, project: String): DirectOptions {
            val setup = optional { api.request("GET", "/v1/model-settings/setup", null) }
            if (setup?.optBoolean("managed") != true) return DirectOptions()
            val settings = optional { api.modelSettings() }
            val projectSettings = optional {
                api.request("GET", "/v1/projects/$project/models", null)
            }
            return DirectOptions(settings, projectSettings ?: JSONObject())
        }

        fun loadMcps(api: Api, project: String): DirectOptions {
            val options = DirectOptions()
            val grants =
                try {
                    api.request("GET", "/v1/projects/$project/mcp/local", null)
                } catch (failure: Api.HttpFailure) {
                    if (failure.status != 404 && failure.status != 405) throw failure
                    options.mcpsAvailable = false
                    return options
                }
            if (grants.has("required") || grants.has("optional")) {
                options.addMcps(grants, api.array("/v1/mcp/local/choices"))
            }
            return options
        }

        private fun <T> optional(read: () -> T): T? =
            try {
                read()
            } catch (failure: Api.HttpFailure) {
                if (failure.status != 404 && failure.status != 405) throw failure
                null
            }

        fun mcpNames(selected: JSONArray?, choices: JSONArray?): List<String> {
            val names =
                IntentFlow.records(choices)
                    .filter { !TextPolicy.blank(it.optString("name")) }
                    .associate { it.optString("id") to it.optString("name") }
            if (selected == null) return emptyList()
            return (0 until selected.length()).map {
                names[selected.optString(it)] ?: selected.optString(it)
            }
        }
    }
}

private fun ModelSelection.requestValue() =
    JSONObject().put("access_id", accessId).put("model_id", modelId)
