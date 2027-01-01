package dev.yoloforge.mobile

import org.json.JSONObject

/** Validation precedes Outbox receipt clearing and any UI delivery. */
internal object ApiIntentResponses {
    fun validate(method: String, path: String, result: Any?) {
        val ticketResponse =
            method == "GET" && path.matches(Regex("/v1/tasks/[^/?]+")) ||
                method in listOf("GET", "PATCH") && path.matches(Regex("/v1/tickets/[^/?]+")) ||
                method == "POST" && path.matches(Regex("/v1/tickets/[^/?]+/cancel")) ||
                method == "POST" &&
                    (path == "/v1/tasks" ||
                        path == "/v1/tasks/submit" ||
                        path.matches(
                            Regex(
                                "/v1/tasks/[^/?]+/(action|retry|discussion|discussion-prompt|accept-solution|skip-blocked-mcp)"
                            )
                        ))
        val editResponse = method == "POST" && path.matches(Regex("/v1/tasks/[^/?]+/edit"))
        if (ticketResponse) {
            if (result !is JSONObject) throw IntentFlow.IncompatibleServer()
            IntentFlow.state(result)
        }
        if (result is JSONObject) {
            if (editResponse || result.has("ticket")) {
                val ticket = result.optJSONObject("ticket") ?: throw IntentFlow.IncompatibleServer()
                IntentFlow.state(ticket)
            }
            val tickets = result.optJSONArray("tickets")
            if (tickets != null) {
                for (i in 0 until tickets.length()) {
                    val ticket = tickets.optJSONObject(i) ?: throw IntentFlow.IncompatibleServer()
                    IntentFlow.state(ticket)
                }
            }
        } else if (editResponse) {
            throw IntentFlow.IncompatibleServer()
        }
    }
}
