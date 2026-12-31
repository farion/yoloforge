package dev.yoloforge.mobile

import org.json.JSONArray
import org.json.JSONObject

/** Catalog labels are presentation only; selected access/model IDs never change. */
internal object ModelLabels {
    fun execution(
        selection: JSONObject?,
        providerKey: String,
        accesses: JSONArray?,
        reasoning: String?,
        modelDefault: String = "Modellstandard",
    ): String {
        if (selection == null) return ""
        val id = selection.optString("model_id", "")
        val identity = selection.optString(providerKey)
        val provider =
            IntentFlow.records(accesses)
                .firstOrNull { it.optString("id") == identity }
                ?.optString("name", identity)
                ?: identity.takeUnless { it.startsWith("factory-") }.orEmpty()
        return listOf(id, reasoning ?: modelDefault, provider)
            .filter { it.isNotEmpty() }
            .joinToString(" / ")
    }

    fun label(selection: JSONObject?, providerKey: String, accesses: JSONArray?): String {
        if (selection == null) return ""
        var model = selection.optString("model_id", "")
        var provider = selection.optString(providerKey, "")
        val providerId = provider
        var named = false
        if (accesses != null && provider.isNotEmpty())
            for (i in 0 until accesses.length()) {
                val access = accesses.optJSONObject(i)
                if (access != null && provider == access.optString("id")) {
                    val name = access.optString("name", "")
                    model =
                        access
                            .optJSONObject("details")
                            ?.optJSONObject(model)
                            ?.optString("name", model) ?: model
                    if (!TextPolicy.blank(name)) {
                        provider = name
                        named = true
                    }
                    break
                }
            }
        if (!named && providerId.startsWith("factory-")) provider = ""
        return if (model.isEmpty()) provider
        else if (provider.isEmpty()) model else "$model / $provider"
    }

    fun sameSelection(first: JSONObject?, second: JSONObject?): Boolean =
        first != null &&
            second != null &&
            first.optString("access_id") == second.optString("access_id") &&
            first.optString("model_id") == second.optString("model_id")
}
