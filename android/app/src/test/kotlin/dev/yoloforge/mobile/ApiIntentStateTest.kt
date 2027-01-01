package dev.yoloforge.mobile

import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

/** Admission validation runs before a delivery may be acknowledged or rendered. */
class ApiIntentStateTest {
    @Test
    fun freshIntentEnablesKnowledgeWithoutChangingSavedDrafts() {
        assertTrue(IntentFlow.composerProjectKnowledge(null))
        val draft = JSONObject()
        assertFalse(IntentFlow.composerProjectKnowledge(draft))
        draft.put("include_project_knowledge", false)
        assertFalse(IntentFlow.composerProjectKnowledge(draft))
        draft.put("include_project_knowledge", true)
        assertTrue(IntentFlow.composerProjectKnowledge(draft))
        assertTrue(IntentFlow.composerProjectKnowledge(null))
    }

    @Test
    fun intentOutboxPreservesExplicitAndLegacyKnowledgeOptOut() {
        val path = "/v1/tasks/submit"
        val legacy = JSONObject().put("task", JSONObject())
        val upgraded = Outbox.wireBody(path, legacy)
        assertFalse(legacy.has("include_project_knowledge"))
        assertTrue(upgraded.has("include_project_knowledge"))
        assertFalse(upgraded.getBoolean("include_project_knowledge"))
        for (setting in booleanArrayOf(false, true)) {
            val body =
                JSONObject()
                    .put("submission", JSONObject().put("include_project_knowledge", setting))
            assertEquals(
                setting,
                Outbox.wireBody("/v1/tasks/submit-with-model", body)
                    .getJSONObject("submission")
                    .getBoolean("include_project_knowledge"),
            )
        }
    }

    @Test
    fun directConversionSendsOnlyTheNestedTaskRequestId() {
        val submission =
            JSONObject()
                .put("task", JSONObject().put("request_id", "request"))
                .put("draft", false)
                .put("include_project_knowledge", true)
        val pending =
            JSONObject()
                .put("request_id", "request")
                .put("submission", submission)
                .put("implementer", JSONObject.NULL)
        val wire = Outbox.wireBody("/v1/directs/direct/finish/intent/none/without-changes", pending)
        assertEquals("request", pending.getString("request_id"))
        assertFalse(wire.has("request_id"))
        assertFalse(wire.getJSONObject("submission").has("request_id"))
        assertEquals(
            "request",
            wire.getJSONObject("submission").getJSONObject("task").getString("request_id"),
        )
        assertTrue(wire.getJSONObject("submission").getBoolean("include_project_knowledge"))
    }

    @Test
    fun modelSubmissionKeepsChoicesAndOnlyTheTaskRequestId() {
        val model = JSONObject().put("access_id", "provider").put("model_id", "model")
        val submission =
            JSONObject()
                .put("request_id", "request")
                .put("task", JSONObject().put("request_id", "request"))
                .put("grill_me", true)
        val pending =
            JSONObject()
                .put("request_id", "request")
                .put("submission", submission)
                .put("implementer", model)
                .put("local_mcps", JSONArray().put("tool"))
        val wire = Outbox.wireBody("/v1/tasks/submit-with-model", pending)
        assertTrue(pending.has("request_id"))
        assertFalse(wire.has("request_id"))
        assertFalse(wire.getJSONObject("submission").has("request_id"))
        assertEquals(
            "request",
            wire.getJSONObject("submission").getJSONObject("task").getString("request_id"),
        )
        assertTrue(wire.getJSONObject("submission").getBoolean("grill_me"))
        assertEquals("model", wire.getJSONObject("implementer").getString("model_id"))
        assertEquals("tool", wire.getJSONArray("local_mcps").getString(0))
    }

    @Test
    fun releaseWaitNamesTheAutomaticGateWithoutAskingForAnAnswer() {
        val state = IntentState.parse("waiting_release")
        val ticket = JSONObject().put("status", state.code)
        val flow = IntentFlow(JSONObject().put("tickets", JSONArray().put(ticket)))
        assertEquals("Wartet auf Release", flow.status(ticket))
        assertEquals("Waiting for release", state.label(false))
        assertEquals("Orchestrator", state.column)
        assertEquals("backlog", state.lifecycle)
        assertEquals(FactoryStyle.AMBER.toLong(), IntentFlow.intentColor(ticket).toLong())
        assertFalse(state.requiresAttention())
        assertFalse(state.permits("answer"))
        Api.validateIntentResponse("POST", "/v1/tasks", ticket)
    }

    @Test
    fun snapshotTimeoutFollowsReviewAndAcceptance() {
        val run =
            JSONObject()
                .put("id", "run")
                .put("kind", "run_agent")
                .put("state", "succeeded")
                .put("agent_spec", JSONObject().put("defer_publication", true))
                .put(
                    "result",
                    JSONObject()
                        .put(
                            "agent",
                            JSONObject()
                                .put("phase", "succeeded")
                                .put(
                                    "summary",
                                    "[yoloforge:publication-blocked]\nGit add timed out",
                                ),
                        ),
                )
        val ticket = JSONObject().put("execution_command", "run")
        val flow = IntentFlow(JSONObject().put("tickets", JSONArray().put(ticket)))
        for (action in
            listOf(
                IntentState.SnapshotRetry,
                IntentState.ValidationQueued,
                IntentState.WaitingAcceptance,
            )) {
            ticket.put("status", action.code)
            assertEquals(action.label(true), flow.sessionStatus(run))
        }
    }

    @Test
    fun concreteExecutionActionIsAlsoUsedInTheSessionHeader() {
        val run =
            JSONObject()
                .put("id", "run")
                .put("kind", "run_agent")
                .put("state", "accepted")
                .put("agent_spec", JSONObject())
                .put("agent_progress", JSONObject().put("phase", "unknown"))
        val ticket = JSONObject().put("execution_command", "run")
        val flow = IntentFlow(JSONObject().put("tickets", JSONArray().put(ticket)))
        for (action in
            arrayOf<IntentState>(
                IntentState.ExecutionReconnecting,
                IntentState.ExecutionRestoringSession,
                IntentState.ExecutionDeliveringPrompt,
                IntentState.ExecutionDeliveringFollowup,
                IntentState.ExecutionModelMissing,
                IntentState.ExecutionModelMismatch,
                IntentState.ExecutionWaitingSession,
                IntentState.ExecutionWaitingPromptReceipt,
                IntentState.ExecutionWaitingRuntime,
            )) {
            ticket.put("status", action.code)
            assertEquals(action.label(true), flow.sessionStatus(run))
        }
    }

    @Test
    fun factoryHandoffIsControlTrafficAndNeverAHumanReply() {
        val q =
            JSONObject()
                .put("command_id", "run")
                .put(
                    "external",
                    JSONObject()
                        .put("kind", "permission")
                        .put("payload", JSONObject().put("action", "factory_handoff")),
                )
                .put("answer", JSONObject().put("decision", "once"))
        val run = JSONObject().put("id", "run").put("state", "accepted")
        val flow = IntentFlow(JSONObject().put("questions", JSONArray().put(q)))
        for (state in
            arrayOf<String>("pending", "answer_queued", "answered", "rejected", "unknown")) {
            q.put("state", state)
            assertTrue(IntentFlow.factoryHandoff(q))
            assertFalse(OpenCodeQuestion.isOpen(q))
            assertFalse(IntentFlow.answerQueued(q))
            assertNull(flow.promptQuestionBlocker(run))
            val expected =
                when (state) {
                    "answer_queued" -> R.string.open_code_handoff_confirming
                    "answered" -> R.string.open_code_handoff_requested
                    "rejected" -> R.string.open_code_handoff_retrying
                    "unknown" -> R.string.open_code_handoff_reconcile
                    else -> R.string.open_code_handoff_processing
                }
            assertEquals(expected.toLong(), IntentFlow.factoryHandoffStatus(q).toLong())
            assertEquals("once", q.getJSONObject("answer").getString("decision"))
        }
    }

    @Test
    fun reviewQueueAndRecoveryAreNotRenderedAsRunningValidationOrRedErrors() {
        val states =
            arrayOf<IntentState>(
                IntentState.ValidationQueued,
                IntentState.ValidationStarting,
                IntentState.ValidationRecovering,
                IntentState.ValidationFinalizing,
            )
        val labels =
            arrayOf<String?>(
                "Wartet auf Review",
                "Reviewer wird gestartet",
                "Automatische Reparatur läuft",
                "Review wird gespeichert",
            )
        for (i in states.indices) {
            val state = states[i]
            assertEquals(state, IntentState.parse(state.code))
            assertEquals("validating", state.lifecycle)
            assertEquals("Validation", state.column)
            assertEquals(labels[i], state.label(true))
            assertFalse(state.requiresAttention())
            assertNotEquals("error", state.tone())
            assertNotEquals(IntentState.Validating.label(true), state.label(true))
            Api.validateIntentResponse("POST", "/v1/tasks", JSONObject().put("status", state.code))
        }
    }

    @Test
    fun allTicketAndEditReceiptsRejectUnknownMissingOrNonObjectStates() {
        val routes =
            arrayOf<String?>(
                "/v1/tasks",
                "/v1/tasks/submit",
                "/v1/tasks/intent/action",
                "/v1/tasks/intent/retry",
                "/v1/tasks/intent/discussion",
                "/v1/tasks/intent/discussion-prompt",
                "/v1/tasks/intent/accept-solution",
                "/v1/tasks/intent/skip-blocked-mcp",
                "/v1/tickets/intent/cancel",
            )
        for (route in routes) {
            for (result in
                arrayOf<Any>(
                    JSONObject.NULL,
                    JSONArray(),
                    JSONObject(),
                    JSONObject().put("status", "future_state"),
                )) {
                ApiIntentStateTest.assertIncompatible("POST", requireNotNull(route), result)
            }
            Api.validateIntentResponse(
                "POST",
                requireNotNull(route),
                JSONObject().put("status", "backlog"),
            )
        }
        for (result in
            arrayOf<Any>(
                JSONObject.NULL,
                JSONObject(),
                JSONObject().put("ticket", JSONObject()),
                JSONObject().put("ticket", JSONObject().put("status", "future_state")),
            )) {
            ApiIntentStateTest.assertIncompatible("POST", "/v1/tasks/intent/edit", result)
        }
        Api.validateIntentResponse(
            "POST",
            "/v1/tasks/intent/edit",
            JSONObject().put("ticket", JSONObject().put("status", "draft")),
        )
        ApiIntentStateTest.assertIncompatible("GET", "/v1/tasks/intent", JSONObject())
        ApiIntentStateTest.assertIncompatible(
            "PATCH",
            "/v1/tickets/intent",
            JSONObject().put("status", "future_state"),
        )
    }

    @Test
    fun embeddedTicketsAreValidatedButUnrelatedDomainStatusesAreNotIntents() {
        ApiIntentStateTest.assertIncompatible(
            "GET",
            "/v1/commands/run/execution-context",
            JSONObject().put("tickets", JSONArray().put(JSONObject().put("status", "future_state"))),
        )
        Api.validateIntentResponse(
            "GET",
            "/v1/projects/project/releases/release",
            JSONObject().put("status", "running"),
        )
        Api.validateIntentResponse(
            "POST",
            "/v1/tasks/intent/return-to-draft",
            JSONObject().put("state", "requested"),
        )
        Api.validateIntentResponse(
            "POST",
            "/v1/commands/run/manual-prompt",
            JSONObject().put("command", JSONObject().put("state", "accepted")),
        )
    }

    companion object {
        private fun assertIncompatible(method: String, path: String, result: Any?) {
            try {
                Api.validateIntentResponse(method, path, result)
                fail("Invalid ticket receipt accepted: " + path)
            } catch (expected: IntentFlow.IncompatibleServer) {
                assertTrue(requireNotNull(expected.message).contains(IntentState.CAPABILITY))
            }
        }
    }
}
