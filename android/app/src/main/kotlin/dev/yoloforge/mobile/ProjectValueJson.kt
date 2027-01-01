package dev.yoloforge.mobile

import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.json.JSONArray
import org.json.JSONObject

internal suspend fun readProjectValues(read: () -> JSONObject): ProjectValuesData =
    withContext(Dispatchers.IO) { read().toProjectValuesData() }

private fun JSONObject.toProjectValuesData(): ProjectValuesData =
    ProjectValuesData(
        records(optJSONArray("entries")).mapNotNull { entry ->
            val kind =
                ProjectValueKind.entries.firstOrNull { it.wireName == entry.optString("kind") }
                    ?: return@mapNotNull null
            ProjectValueEntry(
                kind,
                entry.optString("key"),
                entry.optString("description"),
                if (kind == ProjectValueKind.VALUE) entry.optString("value") else "",
                entry.optJSONObject("grants").toProjectValueGrants(),
                entry.optBoolean("shadows_factory"),
            )
        },
        toProjectValueGrants(),
    )

private fun JSONObject?.toProjectValueGrants() =
    ProjectValueGrants(optStrings("agents"), optStrings("workflows"))

private fun JSONObject?.optStrings(name: String): List<String> {
    val array = this?.optJSONArray(name) ?: return emptyList()
    return List(array.length(), array::optString)
}

internal fun ProjectValueSubmission.toJson(): JSONObject =
    JSONObject()
        .put("key", key)
        .put("kind", kind.wireName)
        .put("description", description)
        .put(
            "grants",
            JSONObject()
                .put("agents", JSONArray(grants.agents))
                .put("workflows", JSONArray(grants.workflows))
                .put("projects", JSONArray(grants.projects)),
        )
        .put("value", value)
