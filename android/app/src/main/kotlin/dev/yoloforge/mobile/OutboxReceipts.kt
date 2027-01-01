package dev.yoloforge.mobile

import org.json.JSONObject

/** Receipt decisions are independent of storage and directly regression-tested. */
internal object OutboxReceipts {
    fun validate(method: String, path: String, body: JSONObject, result: Any) {
        intentDeletionTarget(method, path)?.let { id ->
            check(
                result is JSONObject &&
                    result.optString("id") == id &&
                    result.optString("status") == IntentState.Cancelled.code
            ) {
                "Unexpected intent deletion receipt"
            }
        }
        if (method != "POST") return
        if (path.startsWith("/v1/commands/") && path.endsWith("/prompt-delivery")) {
            check(result == true) { "Unexpected prompt delivery receipt" }
        }
        if (path.startsWith("/v1/commands/") && path.endsWith("/queued-prompt")) {
            check(
                result is JSONObject &&
                    body.getString("request_id") == result.optString("request_id") &&
                    path == "/v1/commands/${result.optString("root")}/queued-prompt" &&
                    result.optString("command_id").isNotEmpty()
            ) {
                "Unexpected prompt queue receipt"
            }
        }
        if (path.startsWith("/v1/projects/") && path.endsWith("/releases")) {
            check(result is JSONObject && body.getString("request_id") == result.optString("id")) {
                "Unexpected release receipt"
            }
        }
        if (path.startsWith("/v1/tasks/") && path.endsWith("/edit")) {
            val token = body.optString("edit_token", body.getString("request_id"))
            check(result is JSONObject && token == result.optString("edit_token")) {
                "Unexpected edit receipt"
            }
            val ticket = result.getJSONObject("ticket")
            check(
                path == "/v1/tasks/${ticket.getString("id")}/edit" &&
                    ((IntentFlow.state(ticket) == IntentState.Draft) !=
                        body.optBoolean("keep_queued"))
            ) {
                "Unexpected edit ticket"
            }
        }
    }
}
