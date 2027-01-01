package dev.yoloforge.mobile

import org.json.JSONObject

/** Recovery actions for the selected intent, recalculated on each snapshot. */
internal data class IntentRecovery(
    val problem: JSONObject,
    val command: JSONObject?,
    val revision: Long,
    val active: Boolean,
    val retry: Boolean,
    val done: Boolean,
    val cancel: Boolean,
    val draft: Boolean,
) {
    // Keep record-style accessors while the Activity is still Java.

    fun renderKey(): String =
        "$problem\n${IntentFlow.field(command, "id")}\n$revision/$active/$retry/$done/$cancel/$draft"

    companion object {
        fun resolve(
            flow: IntentFlow,
            ticket: JSONObject?,
            online: Boolean,
            isOpen: (JSONObject) -> Boolean,
        ): IntentRecovery? {
            if (ticket == null) return null
            val problem =
                flow.list("intent_problems").firstOrNull {
                    ticket.optString("id") == it.optString("ticket_id") && isOpen(it)
                } ?: return null
            val command = flow.command(ticket)
            val done =
                online &&
                    flow.supports("manual-intent-acceptance-v1") &&
                    IntentFlow.state(ticket) == IntentState.MergerExhausted &&
                    IntentFlow.role(command) == "merger" &&
                    IntentFlow.field(command, "state") == "failed" &&
                    flow.list("commands").none {
                        IntentFlow.field(command, "stream_id") == it.optString("stream_id") &&
                            IntentFlow.live(it)
                    }
            return IntentRecovery(
                problem,
                command,
                ticket.optLong("revision"),
                online,
                online && IntentFlow.retryable(ticket, command),
                done,
                online && IntentFlow.permits(ticket, "cancel") && flow.supports("cancel-intent-v1"),
                online && flow.canReturnToDraft(ticket, problem, command),
            )
        }
    }
}
