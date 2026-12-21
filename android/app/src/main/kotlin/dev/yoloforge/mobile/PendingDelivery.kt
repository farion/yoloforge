package dev.yoloforge.mobile

import org.json.JSONObject

/** Immutable local request snapshot. Re-parsing yields a private body for each attempt. */
internal data class PendingDelivery(
    val endpoint: String,
    val method: String,
    val path: String,
    val bodyJson: String,
    val draftPath: String? = null,
    val nextIntent: Boolean = false,
    val directAction: String? = null,
) {
    val requestId: String get() = body().getString("request_id")
    fun body(): JSONObject = JSONObject(bodyJson)

    fun toJson(): JSONObject = JSONObject()
        .put("base", endpoint)
        .put("method", method)
        .put("path", path)
        .put("body", body())
        .put("draft_path", draftPath)
        .also { if (nextIntent) it.put("next_intent", true) }
        .also { if (directAction != null) it.put("direct_action", directAction) }

    companion object {
        fun fromJson(value: JSONObject): PendingDelivery = PendingDelivery(
            endpoint = value.getString("base"),
            method = value.optString("method", "POST"),
            path = value.getString("path"),
            bodyJson = value.getJSONObject("body").toString(),
            draftPath = if (value.isNull("draft_path")) null else value.getString("draft_path"),
            nextIntent = value.optBoolean("next_intent"),
            directAction = if (value.isNull("direct_action")) null else value.getString("direct_action"),
        )
    }
}
