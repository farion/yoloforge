package dev.yoloforge.mobile

import org.json.JSONArray
import org.json.JSONException
import org.json.JSONObject

/** Stable selection IDs; MCP catalog loading is independent of starting a chat. */
internal class DirectOptions {
    data class Model(private val label: String, private val value: JSONObject?) {
        fun label(): String = label
        fun value(): JSONObject? = value
    }

    data class Mcp(private val id: String, private val name: String, private val required: Boolean) {
        fun id(): String = id
        fun name(): String = name
        fun required(): Boolean = required
    }

    @JvmField val models = ArrayList<Model>().apply { add(Model("Default Modell", null)) }
    @JvmField val mcps = ArrayList<Mcp>()
    @JvmField var mcpsAvailable = true
    @JvmField val accesses = JSONArray()
    @JvmField var effectiveModel: JSONObject? = null
    @JvmField var factorySettings: JSONObject? = null
    @JvmField var projectSettings: JSONObject? = null

    fun variants(model: JSONObject?): List<String> = ReasoningOptions.variants(accesses, model ?: effectiveModel)

    @Throws(JSONException::class)
    fun addModels(access: JSONObject) {
        accesses.put(access)
        val id = access.getString("id")
        val name = access.optString("name", id)
        val items = access.getJSONArray("models")
        for (i in 0 until items.length()) {
            val model = items.getString(i)
            val title = access.optJSONObject("details")?.optJSONObject(model)?.optString("name", model) ?: model
            models.add(Model("$title / $name", JSONObject().put("access_id", id).put("model_id", model)))
        }
    }

    @Throws(JSONException::class)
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
                if (seen.add(id)) mcps.add(Mcp(id, names[id] ?: id, key == "required"))
            }
        }
    }

    @Throws(JSONException::class)
    fun reconcile(selected: JSONArray?): JSONArray? {
        if (selected == null) return null
        return JSONArray().also { result ->
            for (mcp in mcps) if (!mcp.required() && IntentFlow.contains(selected, mcp.id())) result.put(mcp.id())
        }
    }

    @Throws(JSONException::class)
    fun selection(runner: String, model: Int, checked: Collection<String>): JSONObject {
        val selected = JSONArray()
        var changed = false
        for (mcp in mcps) if (!mcp.required()) {
            if (mcp.id() in checked) selected.put(mcp.id()) else changed = true
        }
        return JSONObject().put("runner_id", runner).put("model", models[model].value() ?: JSONObject.NULL)
            .put("optional_mcps", if (changed) selected else JSONObject.NULL)
    }

    companion object {
        const val FACTORY_ENGINEER_CAPABILITY = "factory-owned-engineer-v1"
        const val FACTORY_EXECUTOR_ID = "00000000-0000-4000-8000-000000000001"

        @JvmStatic
        fun factoryEngineer(flow: IntentFlow, engineer: Boolean): Boolean = engineer && flow.supports(FACTORY_ENGINEER_CAPABILITY)

        @JvmStatic
        fun factoryEngineerRunners(): List<JSONObject> = listOf(JSONObject().put("id", FACTORY_EXECUTOR_ID).put("name", "Factory"))

        @JvmStatic
        fun runners(flow: IntentFlow, project: JSONObject?, release: JSONObject?): List<JSONObject> {
            val ready = IntentFlow.records(release?.optJSONArray("runners"))
                .filter { it.optBoolean("agent_ready") }.map { it.optString("id") }.toSet()
            return flow.list("runners").filter {
                it.optString("connection") == "online" && IntentFlow.field(it.optJSONObject("opencode"), "status") == "ready" &&
                    IntentFlow.contains(it.optJSONArray("capabilities"), "direct-sessions-v1") &&
                    (release == null || it.optString("id") in ready)
            }
        }

        @JvmStatic
        @Throws(Exception::class)
        fun load(api: Api, project: String): DirectOptions {
            val options = DirectOptions()
            if (optionalObject(api, "/v1/model-settings/setup").optBoolean("managed")) {
                val settings = optionalObject(api, "/v1/model-settings")
                options.factorySettings = settings
                val projectSettings = optionalObject(api, "/v1/projects/$project/models")
                options.projectSettings = projectSettings
                options.effectiveModel = projectSettings.optJSONObject("roles")?.optJSONObject("implementer")
                    ?: settings.optJSONObject("roles")?.optJSONObject("implementer") ?: settings.optJSONObject("default_model")
                for (access in IntentFlow.records(settings.optJSONArray("accesses"))) {
                    options.addModels(access)
                }
            }
            // Catalog observation runs in its own lifecycle coroutine after controls are usable.
            // Even a hanging/unreachable optional MCP route cannot delay chat creation.
            return options
        }

        @JvmStatic
        @Throws(Exception::class)
        fun loadMcps(api: Api, project: String): DirectOptions {
            val options = DirectOptions()
            val grants = try {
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

        private fun optionalObject(api: Api, path: String): JSONObject = try {
            api.request("GET", path, null)
        } catch (failure: Api.HttpFailure) {
            if (failure.status != 404 && failure.status != 405) throw failure
            JSONObject()
        }

        @JvmStatic
        fun mcpNames(selected: JSONArray?, choices: JSONArray?): List<String> {
            val names = IntentFlow.records(choices).filter { !TextPolicy.blank(it.optString("name")) }
                .associate { it.optString("id") to it.optString("name") }
            if (selected == null) return emptyList()
            return (0 until selected.length()).map { names[selected.optString(it)] ?: selected.optString(it) }
        }
    }
}
