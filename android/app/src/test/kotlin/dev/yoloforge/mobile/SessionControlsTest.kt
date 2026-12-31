package dev.yoloforge.mobile

import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class SessionControlsTest {
    private fun flow(run: JSONObject? = null, vararg capabilities: String): IntentFlow =
        IntentFlow(
            JSONObject()
                .put("server_capabilities", JSONArray(capabilities.toList()))
                .put("commands", JSONArray().apply { if (run != null) put(run) })
                .put("manual_sessions", JSONArray().put("run"))
        )

    private fun ticket(state: IntentState) =
        JSONObject().put("id", "intent").put("status", state.code)

    private fun controls(
        flow: IntentFlow,
        run: JSONObject?,
        ticket: JSONObject?,
        online: Boolean = true,
        incompatible: Boolean = false,
    ) = sessionControls(flow, run, ticket, online, incompatible) { false }

    @Test
    fun ordinaryManualSessionWithoutBlockerCanBeOpened() {
        val run = JSONObject().put("id", "run").put("state", "succeeded").put("kind", "run_agent")
        val state = controls(flow(run), run, null)
        assertEquals("/v1/commands/run/manual-prompt", state.path)
        assertNull(state.blocked)
        assertTrue(state.handoff)
    }

    @Test
    fun activeIntentSessionWithoutBlockerCanBeOpenedFromOverview() {
        val run = JSONObject().put("id", "run").put("state", "succeeded").put("kind", "run_agent")
        val ticket = ticket(IntentState.InProgress).put("execution_command", "run")
        val state = controls(flow(run), run, ticket)
        assertEquals("/v1/commands/run/manual-prompt", state.path)
        assertNull(state.blocked)
    }

    @Test
    fun completedDiscussionCanBeOpenedAndContinuedWithoutBlocker() {
        val ticket = ticket(IntentState.DiscussionClosed)
        val flow = flow(null, "intent-discussion-prompt-v1")
        val state = controls(flow, null, ticket)
        assertEquals(discussionPromptPath(ticket), state.path)
        assertNull(state.blocked)
        assertEquals(
            "Keine Verbindung zur Factory.",
            controls(flow, null, ticket, online = false).blocked,
        )
        assertEquals(
            IntentFlow.IncompatibleServer().message,
            controls(flow, null, ticket, incompatible = true).blocked,
        )
    }

    @Test
    fun everyRestartableImplementationCanBeOpenedWithoutBlocker() {
        val run =
            JSONObject()
                .put("id", "run")
                .put("state", "succeeded")
                .put("kind", "run_agent")
                .put("agent_spec", JSONObject().put("role", "implementer"))
        val flow = flow(run, "intent-implementation-prompt-v1")
        val restartable = IntentState.entries.filter { it.permits("implementation_prompt") }
        assertTrue(restartable.isNotEmpty())
        for (intentState in restartable) {
            val ticket = ticket(intentState)
            assertTrue(intentState.code, IntentFlow.canRestartImplementation(ticket, run))
            val state = controls(flow, run, ticket)
            assertEquals(intentState.code, implementationPromptPath(ticket), state.path)
            assertNull(intentState.code, state.blocked)
            assertEquals(
                "Keine Verbindung zur Factory.",
                controls(flow, run, ticket, online = false).blocked,
            )
        }
    }

    @Test
    fun concreteBlockersRemainVisibleForOrdinarySessions() {
        val run = JSONObject().put("id", "run").put("state", "succeeded").put("kind", "run_agent")
        val flow = flow(run)
        assertEquals(
            "Keine Verbindung zur Factory.",
            controls(flow, run, null, online = false).blocked,
        )
        assertEquals(
            IntentFlow.IncompatibleServer().message,
            controls(flow, run, null, incompatible = true).blocked,
        )
        assertNotNull(completedPromptBlocker(flow, "intent-discussion-prompt-v1", true, false))
    }

    @Test
    fun intentWithoutExecutionHasNoPromptControls() {
        val state = controls(flow(), null, ticket(IntentState.Backlog))
        assertNull(state.path)
        assertNull(state.blocked)
        assertFalse(state.handoff)
    }

    @Test
    fun legacyManualIntentNeverRequiresUserHandoff() {
        val run =
            JSONObject()
                .put("id", "run")
                .put("state", "succeeded")
                .put("kind", "run_agent")
                .put(
                    "result",
                    JSONObject()
                        .put("kind", "agent")
                        .put(
                            "agent",
                            JSONObject()
                                .put("phase", "succeeded")
                                .put("summary", IntentFlow.PUBLICATION_PREPARED + "\nReady"),
                        ),
                )
        val ticket = ticket(IntentState.ManualHeld).put("execution_command", "run")
        val flow = flow(run)
        val ready = controls(flow, run, ticket)
        assertFalse(ready.handoff)
        assertFalse(ready.takeOver)
        assertFalse(ready.showHandoffLink(null))
        assertFalse(ready.showHandoffLink("Der vorherige Auftrag wird gerade übermittelt."))
        assertFalse(controls(flow, run, ticket, online = false).showHandoffLink(null))
        run.put("state", "accepted")
        assertFalse(controls(flow, run, ticket).showHandoffLink(null))
        run.put("state", "failed")
        assertFalse(controls(flow, run, ticket).showHandoffLink(null))
        run.put("state", "succeeded")
        assertFalse(controls(flow, run, ticket).showHandoffLink(null))
        ticket.put("status", IntentState.HandoffPending.code)
        assertFalse(controls(flow, run, ticket).showHandoffLink(null))
    }

    @Test
    fun savedFactoryTurnContinuesWithoutManualTakeoverOrHandoff() {
        val agent =
            JSONObject()
                .put("phase", "succeeded")
                .put("summary", IntentFlow.PUBLICATION_PREPARED + "\nReady")
        val run =
            JSONObject()
                .put("id", "run")
                .put("stream_id", "stream")
                .put("state", "succeeded")
                .put("kind", "run_agent")
                .put(
                    "agent_spec",
                    JSONObject().put("role", "implementer").put("defer_publication", true),
                )
                .put("result", JSONObject().put("kind", "agent").put("agent", agent))
        val flow =
            IntentFlow(
                JSONObject()
                    .put("commands", JSONArray().put(run))
                    .put(
                        "server_capabilities",
                        JSONArray().put("session-chat-v1").put("manual-session-v1"),
                    )
            )
        for (intentState in
            listOf(
                IntentState.InProgress,
                IntentState.ValidationBlocked,
                IntentState.ValidationExhausted,
            )) {
            val ticket = ticket(intentState).put("execution_command", "run")
            val state = controls(flow, run, ticket)
            assertFalse(intentState.code, state.handoff)
            assertNull(intentState.code, state.handoffBlocked)
            assertFalse(state.showHandoffLink(null))
            run.put("state", "accepted")
            assertNotNull(controls(flow, run, ticket).handoffBlocked)
            run.put("state", "succeeded")
        }
        assertFalse(
            controls(flow, run, ticket(IntentState.Validating).put("execution_command", "run"))
                .handoff
        )
        agent.put(
            "summary",
            IntentFlow.PUBLICATION_PREPARED + "\n[yoloforge:session-stopped]\nPartial work",
        )
        assertFalse(IntentFlow.hasReviewSnapshot(run))
        agent.put("summary", IntentFlow.PUBLICATION_PREPARED + "\nReady").put("phase", "failed")
        assertFalse(IntentFlow.hasReviewSnapshot(run))
    }
}
