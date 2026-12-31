package dev.yoloforge.mobile

import org.json.JSONObject

/** Match the server's guarded deletion policy; never infer emptiness from history reads. */
internal object UnusedChat {
    const val CAPABILITY = "direct-delete-empty-v1"

    fun unused(direct: JSONObject?): Boolean =
        direct != null &&
            !direct.optBoolean("release_agent") &&
            direct.optString("state") == "open" &&
            listOf("selection", "stream_id", "root_command_id", "current_command_id", "queue_wait")
                .all { direct.isNull(it) } &&
            !direct.optBoolean("decision_pending") &&
            !direct.optBoolean("preparation_failed")

    fun discard(direct: JSONObject?, text: String, images: Int, files: Int): Boolean =
        unused(direct) && text.isEmpty() && images == 0 && files == 0

    fun deleted(receipt: JSONObject, onlyIfEmpty: Boolean): Boolean =
        !onlyIfEmpty || unused(receipt)
}

internal fun MainActivity.leaveUnusedChat(live: ActivityConversation) {
    val editor = live.editor
    if (
        !UnusedChat.discard(
            live.direct,
            editor?.normalText().orEmpty(),
            editor?.images?.size ?: 0,
            editor?.files?.size ?: 0,
        ) || !intentFlow().supports(UnusedChat.CAPABILITY)
    )
        return
    try {
        // A pending prompt is already user activity, even before its receipt arrives.
        if (vault.get("pending") != null) return
        val saved = vault.get(sessionDraftKey(api().base, "/v1/directs/${live.directId}/prompt"))
        if (
            saved != null &&
                (saved.optString("prompt").isNotEmpty() ||
                    (saved.optJSONArray("images")?.length() ?: 0) > 0 ||
                    (saved.optJSONArray("files")?.length() ?: 0) > 0)
        )
            return
        Outbox(vault)
            .prepare(
                api(),
                "DELETE",
                "/v1/directs/${live.directId}",
                newRequest().put("only_if_empty", true),
            )
        nextDeliveryAttempt = 0
        retry(null)
    } catch (failure: Exception) {
        toast("Leerer Chat konnte nicht gelöscht werden: ${failure.message}")
    }
}
