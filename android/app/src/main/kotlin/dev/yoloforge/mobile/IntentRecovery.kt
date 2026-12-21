package dev.yoloforge.mobile

import java.util.function.Predicate
import org.json.JSONObject

/** Recovery actions for the selected intent, recalculated on each snapshot. */
internal data class IntentRecovery(
    private val problem: JSONObject,
    private val command: JSONObject?,
    private val revision: Long,
    private val active: Boolean,
    private val retry: Boolean,
    private val done: Boolean,
    private val cancel: Boolean,
    private val draft: Boolean,
) {
    // Keep record-style accessors while the Activity is still Java.
    fun problem(): JSONObject = problem
    fun command(): JSONObject? = command
    fun revision(): Long = revision
    fun active(): Boolean = active
    fun retry(): Boolean = retry
    fun done(): Boolean = done
    fun cancel(): Boolean = cancel
    fun draft(): Boolean = draft

    fun renderKey(): String =
        "$problem\n${IntentFlow.field(command, "id")}\n$revision/$active/$retry/$done/$cancel/$draft"

    companion object {
        @JvmStatic
        fun resolve(flow: IntentFlow, ticket: JSONObject?, online: Boolean, isOpen: Predicate<JSONObject>): IntentRecovery? {
            if (ticket == null) return null
            val problem = flow.list("intent_problems").firstOrNull {
                ticket.optString("id") == it.optString("ticket_id") && isOpen.test(it)
            } ?: return null
            val command = flow.command(ticket)
            val done = online && IntentFlow.permits(ticket, "approve") &&
                IntentFlow.role(command) == "merger" && IntentFlow.field(command, "state") == "failed" &&
                flow.list("commands").none {
                    IntentFlow.field(command, "stream_id") == it.optString("stream_id") && IntentFlow.live(it)
                }
            return IntentRecovery(
                problem, command, ticket.optLong("revision"), online,
                online && IntentFlow.retryable(ticket, command), done,
                online && IntentFlow.permits(ticket, "cancel") && flow.supports("cancel-intent-v1"),
                online && flow.canReturnToDraft(ticket, problem, command),
            )
        }
    }
}
