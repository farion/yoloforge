package dev.yoloforge.mobile

import org.json.JSONArray
import org.json.JSONObject

/** Existing encrypted-draft payload. No IDs are generated and no transport is started here. */
internal data class IntentDraftState(
    val text: String,
    val images: List<JSONObject>,
    val files: List<JSONObject>,
    val projectKnowledge: Boolean,
    val grillMe: Boolean?,
    val runner: String,
    val optionsChanged: Boolean,
    val model: JSONObject?,
    val mcps: JSONArray?,
    val ticket: JSONObject?,
    val editToken: String?,
    val dependencies: List<String>? = null,
) {
    fun toJson(): JSONObject =
        JSONObject()
            .put("prompt", text)
            .put("images", JSONArray(images))
            .put("files", JSONArray(files))
            .put("include_project_knowledge", projectKnowledge)
            .also { out ->
                dependencies?.let { out.put("depends_on", JSONArray(it)) }
                if (grillMe != null) out.put("grill_me", grillMe)
                out.put("requested_runner", runner.ifEmpty { null } ?: JSONObject.NULL)
                if (optionsChanged)
                    out.put("implementer", model ?: JSONObject.NULL)
                        .put("local_mcps", mcps ?: JSONObject.NULL)
                if (ticket != null) out.put("ticket", ticket).put("edit_token", editToken)
            }

    companion object {
        fun key(
            endpoint: String,
            project: String?,
            convertingDirect: String?,
            ticket: JSONObject?,
            proposal: String? = null,
        ): String =
            when {
                convertingDirect != null ->
                    "direct-intent-draft:$endpoint:$convertingDirect" +
                        (proposal?.let { ":$it" } ?: "")
                ticket != null -> editKey(endpoint, ticket.optString("id"))
                else -> "draft:$endpoint:$project"
            }

        fun editKey(endpoint: String, id: String): String = "intent-edit:$endpoint:$id"
    }
}
