package dev.yoloforge.mobile

import org.json.JSONObject

internal object IntentModels {
    const val CAPABILITY = "intent-model-selection-v1"

    fun editable(ticket: JSONObject): Boolean =
        IntentModelPolicy.editable(
            IntentFlow.state(ticket),
            ticket.optBoolean("draft"),
            IntentFlow.field(ticket, "execution_command").isNotEmpty(),
            IntentFlow.field(ticket, "requested_session").isNotEmpty(),
        )

    fun selectionRequest(
        requestId: String,
        revision: Long,
        model: JSONObject,
        reasoning: JSONObject,
    ): JSONObject =
        JSONObject()
            .put("request_id", requestId)
            .put("expected_revision", revision)
            .put("implementer", JSONObject(model.toString()))
            .put("reasoning", JSONObject(reasoning.toString()))
}
