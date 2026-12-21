package dev.yoloforge.mobile

import org.json.JSONArray
import org.json.JSONObject

/** Catalog labels are presentation only; selected access/model IDs never change. */
internal object ModelLabels {
    @JvmStatic
    fun label(selection: JSONObject?, providerKey: String, accesses: JSONArray?): String {
        if (selection == null) return ""
        val model = selection.optString("model_id", "")
        var provider = selection.optString(providerKey, "")
        val providerId = provider
        var named = false
        if (accesses != null && provider.isNotEmpty()) for (i in 0 until accesses.length()) {
            val access = accesses.optJSONObject(i)
            if (access != null && provider == access.optString("id")) {
                val name = access.optString("name", "")
                if (!TextPolicy.blank(name)) {
                    provider = name
                    named = true
                }
                break
            }
        }
        if (!named && providerId.startsWith("factory-")) provider = ""
        return if (model.isEmpty()) provider else if (provider.isEmpty()) model else "$model / $provider"
    }

    @JvmStatic
    fun sameSelection(first: JSONObject?, second: JSONObject?): Boolean =
        first != null && second != null &&
            first.optString("access_id") == second.optString("access_id") &&
            first.optString("model_id") == second.optString("model_id")
}
