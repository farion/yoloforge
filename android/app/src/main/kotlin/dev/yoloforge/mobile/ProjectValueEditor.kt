package dev.yoloforge.mobile

import org.json.JSONArray
import org.json.JSONObject

internal data class ValueGrant(
    val label: String,
    val ids: List<String>,
    val activeIds: List<String>,
) {
    val selected: Boolean
        get() = activeIds.isNotEmpty()

    fun toggle(checked: Boolean): ValueGrant = copy(activeIds = if (checked) ids else emptyList())
}

internal object ValueGrantChoices {
    fun from(options: JSONArray?, active: JSONArray?, agents: Boolean): List<ValueGrant> {
        val selected = (0 until (active?.length() ?: 0)).map { active!!.optString(it) }.toSet()
        val groups = LinkedHashMap<String, MutableList<String>>()
        for (index in 0 until (options?.length() ?: 0)) {
            val id = options!!.optString(index)
            groups
                .getOrPut(if (agents) IntentFlow.valueAgentName(id) else id) { ArrayList() }
                .add(id)
        }
        return groups.map { (label, ids) ->
            ValueGrant(label, ids.toList(), ids.filter(selected::contains))
        }
    }

    fun selected(choices: List<ValueGrant>): JSONArray =
        JSONArray().also { out -> choices.forEach { choice -> choice.activeIds.forEach(out::put) } }
}

/** Volatile dialog state: neither values nor secrets enter saved instance state or the outbox. */
internal class ProjectValueEditor(data: JSONObject, entry: JSONObject?, val kind: String) {
    val create = entry == null
    val secret = kind == "secret"
    val oldKey = entry?.optString("key") ?: ""
    var key = oldKey
    var description = entry?.optString("description") ?: ""
    var value = if (secret) "" else entry?.optString("value") ?: ""
    var replace = false
    var agents =
        ValueGrantChoices.from(
            data.optJSONArray("agents"),
            entry?.optJSONObject("grants")?.optJSONArray("agents"),
            true,
        )
    var workflows =
        ValueGrantChoices.from(
            data.optJSONArray("workflows"),
            entry?.optJSONObject("grants")?.optJSONArray("workflows"),
            false,
        )
    val sendValue: Boolean
        get() = !secret || create || replace

    fun validate(): Map<String, String> = buildMap {
        if (!key.matches(Regex("[A-Z][A-Z0-9_]{0,63}")))
            put("key", "Mit A–Z beginnen; nur Großbuchstaben, Ziffern und _ (max. 64 Zeichen).")
        if (TextPolicy.trim(description).isEmpty()) put("description", "Beschreibung fehlt.")
        if (secret && sendValue && value.isEmpty()) put("value", "Secret fehlt.")
    }

    fun body(): JSONObject =
        JSONObject()
            .put("key", key)
            .put("kind", kind)
            .put("description", description)
            .put(
                "grants",
                JSONObject()
                    .put("agents", ValueGrantChoices.selected(agents))
                    .put("workflows", ValueGrantChoices.selected(workflows)),
            )
            .also { if (sendValue) it.put("value", value) }
}
