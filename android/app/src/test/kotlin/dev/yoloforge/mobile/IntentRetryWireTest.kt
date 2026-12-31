package dev.yoloforge.mobile

import org.json.JSONObject
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class IntentRetryWireTest {
    @Test
    fun detailsAndRecoveryUseTheAssignedCommandAndItsNestedRole() {
        val snapshot =
            JSONObject(
                """{
                "tickets":[{"id":"intent","status":"recovery_queued","execution_command":"current"}],
                "intent_problems":[{"ticket_id":"intent","command_id":"current"}],
                "commands":[
                    {"id":"current","kind":"run_agent","state":"failed",
                     "agent_spec":{"role":"merger","prompt":"factory_direct_merge=main"}},
                    {"id":"other","kind":"prepare_workspace","state":"failed"}
                ]
            }"""
            )
        val flow = IntentFlow(snapshot)
        val ticket = snapshot.getJSONArray("tickets").getJSONObject(0)
        fun recovery() = requireNotNull(IntentRecovery.resolve(flow, ticket, true) { true })

        assertFalse(IntentFlow.retryable(ticket, flow.command(ticket)))
        assertFalse(recovery().retry)
        ticket.put("execution_command", "other")
        snapshot.getJSONArray("intent_problems").getJSONObject(0).put("command_id", "other")
        assertTrue(IntentFlow.retryable(ticket, flow.command(ticket)))
        assertTrue(recovery().retry)
        assertFalse(IntentFlow.retryable(ticket, null))
    }
}
