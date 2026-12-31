package dev.yoloforge.mobile

import org.json.JSONObject

/** Next-turn selection is not the immutable profile of an earlier response. */
internal object SessionModels {
    fun selected(snapshot: JSONObject?, command: JSONObject?): JSONObject? =
        snapshot?.optJSONObject("session_models")?.optJSONObject(IntentFlow.root(command))

    fun accept(snapshot: JSONObject?, path: String, body: JSONObject, result: JSONObject): Boolean {
        if (
            snapshot == null ||
                !result.optBoolean("saved") ||
                !path.startsWith("/v1/commands/") ||
                !path.endsWith("/session-options")
        )
            return false
        val change = body.optJSONObject("change") ?: return false
        val selection = change.optJSONObject("selection")
        val model =
            selection?.optJSONObject("model") ?: change.optJSONObject("model") ?: return false
        val root = path.split('/').getOrNull(3)?.takeIf { it.isNotEmpty() } ?: return false
        val models =
            snapshot.optJSONObject("session_models")
                ?: JSONObject().also { snapshot.put("session_models", it) }
        models.put(root, JSONObject(model.toString()))
        selection?.optJSONObject("reasoning")?.let { reasoning ->
            val preferences =
                snapshot.optJSONObject("session_reasoning")
                    ?: JSONObject().also { snapshot.put("session_reasoning", it) }
            preferences.put(root, JSONObject(reasoning.toString()))
        }
        return true
    }

    fun details(
        snapshot: JSONObject?,
        command: JSONObject?,
        modelDefault: String = "Modellstandard",
    ): String {
        val profile = IntentFlow.child(IntentFlow.spec(command), "profile")
        val selected = selected(snapshot, command)
        val preference =
            snapshot?.optJSONObject("session_reasoning")?.optJSONObject(IntentFlow.root(command))
        val variant =
            when (preference?.optString("mode")) {
                "variant" -> preference.optString("id")
                "model_default" -> null
                else ->
                    profile?.optString("reasoning_variant")?.takeIf {
                        it.isNotEmpty() && it != "null"
                    }
            }
        val model = selected ?: profile ?: return ""
        val key = if (selected == null) "provider_id" else "access_id"
        val identity = model.optString(key)
        val provider =
            IntentFlow.records(snapshot?.optJSONArray("_model_accesses"))
                .firstOrNull { it.optString("id") == identity }
                ?.optString("name", identity)
        return ModelLabels.execution(model, key, provider, variant, modelDefault)
    }

    fun initialDetails(
        options: DirectOptions,
        index: Int,
        preference: JSONObject,
        modelDefault: String,
    ): String {
        val selected = options.models.getOrNull(index)?.value ?: options.effectiveModel
        val reasoning =
            ReasoningOptions.normalize(
                ReasoningOptions.effective(
                    preference,
                    options.projectSettings,
                    options.factorySettings,
                ),
                options.variants(selected),
            )
        return ModelLabels.execution(
            selected,
            "access_id",
            options.access(selected)?.name,
            reasoning.takeIf { it.optString("mode") == "variant" }?.optString("id"),
            modelDefault,
        )
    }
}
