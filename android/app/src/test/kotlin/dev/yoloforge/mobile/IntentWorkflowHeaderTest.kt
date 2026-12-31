package dev.yoloforge.mobile

import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Test

class IntentWorkflowHeaderTest {
    @Test
    fun finishedImplementationCannotCompleteAnActiveWorkflowHeader() {
        val work =
            JSONObject(
                """{"id":"work","kind":"run_agent","state":"succeeded","runner_id":"runner",
               "agent_spec":{"role":"implementer"},"agent_progress":{"phase":"succeeded"}}"""
            )
        val ticket =
            JSONObject("""{"id":"intent","status":"in_progress","execution_command":"work"}""")
        val snapshot =
            JSONObject()
                .put("commands", JSONArray().put(work))
                .put(
                    "runners",
                    JSONArray().put(JSONObject("""{"id":"runner","connection":"online"}""")),
                )
        val flow = IntentFlow(snapshot)
        for (status in
            listOf(
                "in_progress",
                "validating",
                "integration_agent_merge",
                "integration_retry",
                "target_main_pending",
            )) {
            ticket.put("status", status)
            assertEquals(
                status,
                IntentFlow.PhaseStatus.WORKING,
                flow.headerActivity(ticket, true, { false }),
            )
            assertEquals(
                status,
                IntentFlow.PhaseStatus.IDLE,
                flow.headerActivity(ticket, false, { false }),
            )
        }
        snapshot.put("commands", JSONArray())
        assertEquals(IntentFlow.PhaseStatus.WORKING, flow.headerActivity(ticket, true, { false }))
    }

    @Test
    fun approvedReviewerCannotCompleteAnActiveWorkflowHeader() {
        val ticket =
            JSONObject(
                """{"id":"intent","status":"integration_agent_merge","execution_command":"review"}"""
            )
        val snapshot = JSONObject()
        IntentSessionContext.apply(
            snapshot,
            JSONObject(
                """{"intent":{"id":"intent"},"review_outcomes":{"review":"approved"},"commands":[
               {"id":"review","kind":"run_agent","state":"succeeded",
                "agent_spec":{"role":"reviewer","review_of":"intent"}}]}"""
            ),
            false,
        )
        val flow = IntentFlow(snapshot)
        val review = requireNotNull(flow.currentRun(ticket))
        val tab = flow.phaseTabs(ticket).first { it.phase == IntentFlow.RunPhase.REVIEW }
        assertEquals(
            IntentFlow.PhaseStatus.APPROVED,
            flow.phaseStatus(ticket, tab, review, true, { false }),
        )
        assertEquals(IntentFlow.PhaseStatus.WORKING, flow.headerActivity(ticket, true, { false }))
    }
}
