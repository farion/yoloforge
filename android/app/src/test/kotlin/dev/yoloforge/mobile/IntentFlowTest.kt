package dev.yoloforge.mobile

import dev.yoloforge.mobile.FactoryStyle.AMBER
import dev.yoloforge.mobile.FactoryStyle.BLUE
import dev.yoloforge.mobile.FactoryStyle.GREEN
import dev.yoloforge.mobile.FactoryStyle.MUTED
import dev.yoloforge.mobile.FactoryStyle.PURPLE
import dev.yoloforge.mobile.FactoryStyle.RED
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class IntentFlowTest {
    @Test
    fun validationFooterUsesItsOwnRunnerNotTheImplementerOrRequestedRunner() {
        val ticket =
            JSONObject()
                .put("id", "intent")
                .put("status", "integration_check_running")
                .put("requested_runner", "old")
        val activity = JSONObject().put("runner", "check")
        val snapshot =
            JSONObject()
                .put("runner_names", JSONObject().put("check", "Laptop").put("old", "Old Runner"))
                .put("intent_integration_activity", JSONObject().put("intent", activity))
        val flow = IntentFlow(snapshot)
        assertEquals("Laptop", flow.integrationActor(ticket))
        activity.remove("runner")
        assertEquals("Runner", flow.integrationActor(ticket))
        activity.put("runner", "check")
        ticket.put("status", "integration_repair_queued")
        assertEquals("Factory", flow.integrationActor(ticket))
    }

    @Test
    fun durableRunnerNameDoesNotDependOnPresenceOrInventConnectionState() {
        val snapshot =
            JSONObject()
                .put("runner_names", JSONObject().put("windows", "Windows"))
                .put("runners", JSONArray())
        val flow = IntentFlow(snapshot)
        assertEquals("Windows", flow.runnerName("windows"))
        assertNull(flow.runnerName("missing"))
        assertEquals(0, snapshot.getJSONArray("runners").length().toLong())
        snapshot.getJSONArray("runners").put(JSONObject().put("id", "laptop").put("name", "Laptop"))
        assertEquals("Laptop", IntentFlow(snapshot).runnerName("laptop"))
    }

    @Test
    fun unreachablePublicationRunnerHasShortPillAndFullBlocker() {
        val source =
            JSONObject()
                .put("id", "source")
                .put("stream_id", "stream")
                .put("kind", "run_agent")
                .put("state", "succeeded")
                .put("runner_id", "old")
                .put("agent_spec", JSONObject().put("role", "implementer"))
        val merger =
            JSONObject()
                .put("id", "merge")
                .put("stream_id", "stream")
                .put("kind", "run_agent")
                .put("state", "accepted")
                .put("runner_id", "windows")
                .put(
                    "agent_spec",
                    JSONObject().put("role", "merger").put("prompt", "factory_direct_merge=source"),
                )
        val runner =
            JSONObject()
                .put("id", "windows")
                .put("name", "Windows")
                .put("connection", "unreachable")
        val ticket =
            JSONObject()
                .put("id", "ticket")
                .put("status", "integration_queued")
                .put("execution_command", "merge")
        val snapshot =
            JSONObject()
                .put("commands", JSONArray().put(source).put(merger))
                .put("runners", JSONArray().put(runner))
        val flow = IntentFlow(snapshot)
        assertSame(source, flow.currentRun(ticket))
        assertSame(runner, flow.waitingRunner(ticket))
        assertEquals("Wartet auf Runner", flow.status(ticket))
        assertEquals(
            "Wartet auf Runner „Windows“ – nicht erreichbar. Review freigegeben; Integration ausstehend.",
            flow.statusDescription(ticket),
        )
        assertEquals(IntentFlow.VALIDATION.toLong(), flow.stage(ticket).toLong())
        assertEquals("integration_queued", ticket.getString("status"))
        source.put("state", "accepted")
        assertSame(
            "A reused source session does not own the publication's placement",
            runner,
            flow.waitingRunner(ticket),
        )
        source.put("state", "succeeded")
        runner.put("connection", "online")
        assertNull(flow.waitingRunner(ticket))
        assertEquals("Wartet auf Integration", flow.status(ticket))
        runner.put("connection", "unreachable")
        for (status in
            mutableListOf<String>(
                "internal_failure",
                "implementation_needs_reply",
                "waiting_acceptance",
                "cancelled",
            )) {
            ticket.put("status", status)
            assertNull(flow.waitingRunner(ticket))
            assertEquals(IntentFlow.state(ticket).label(true), flow.status(ticket))
        }
        ticket.put("status", "integration_queued")
        merger.put("state", "succeeded")
        assertNull(flow.waitingRunner(ticket))
    }

    @Test
    fun acceptedPromptStaysActiveUntilItsExecutionIsObserved() {
        val direct = JSONObject().put("state", "open").put("current_command_id", "old")
        val run = JSONObject().put("id", "old").put("kind", "run_agent").put("state", "succeeded")
        val flow = IntentFlow(JSONObject())
        val ready = flow.directActivity(direct, run, true, false)
        assertEquals("Fertig", ready.label)
        assertEquals(GREEN.toLong(), ready.color().toLong())
        val accepted = acceptedPromptActivity(ready, true)
        assertEquals("Antwort wird vorbereitet …", accepted.label)
        assertTrue(accepted.working)
        assertEquals(BLUE.toLong(), accepted.color().toLong())
        assertEquals(ready, acceptedPromptActivity(ready, false))
        run.put("state", "accepted").put("agent_progress", JSONObject().put("phase", "running"))
        val active = flow.directActivity(direct, run, true, false)
        assertEquals("Antwort entsteht …", active.label)
        assertTrue(active.working)
        assertEquals(active, acceptedPromptActivity(active, true))
    }

    @Test
    fun connectionWaitAndApprovalRemainDistinctFromNormalResponseWork() {
        val direct = JSONObject().put("state", "open").put("current_command_id", "turn")
        val run =
            JSONObject()
                .put("id", "turn")
                .put("runner_id", "runner")
                .put("state", "accepted")
                .put("kind", "run_agent")
        val runner =
            JSONObject().put("id", "runner").put("name", "Windows").put("connection", "unreachable")
        val state = JSONObject().put("kind", "working")
        val question =
            JSONObject()
                .put("command_id", "turn")
                .put("state", "pending")
                .put(
                    "external",
                    JSONObject().put("kind", "permission").put("payload", JSONObject()),
                )
        val snapshot =
            JSONObject()
                .put("runners", JSONArray().put(runner))
                .put("session_states", JSONObject().put("turn", state))
                .put("questions", JSONArray())
        val flow = IntentFlow(snapshot)
        val waiting = flow.directActivity(direct, run, true, false)
        assertEquals("Wartet auf Runner-Rückmeldung: Windows", waiting.label)
        assertEquals(AMBER.toLong(), waiting.color().toLong())
        assertFalse(waiting.working)
        snapshot.getJSONArray("questions").put(question)
        state.put("kind", "needs_input")
        val approval = flow.directActivity(direct, run, true, false)
        assertEquals("Freigabe erforderlich", approval.label)
        assertEquals(PURPLE.toLong(), approval.color().toLong())
        assertFalse(approval.working)
        question.getJSONObject("external").put("kind", "form")
        assertEquals(
            "Deine Antwort erforderlich",
            flow.directActivity(direct, run, true, false).label,
        )
    }

    @Test
    fun queueWaitExposesRetryDetailsUntilReleased() {
        val flow = IntentFlow(JSONObject())
        val direct =
            JSONObject()
                .put("state", "open")
                .put("current_command_id", "turn")
                .put("release_agent", true)
        val run = JSONObject().put("state", "succeeded").put("kind", "run_agent")
        for (kind in
            mutableListOf<String>("publication", "admission", "current_turn", "paused", "retry")) {
            direct.put(
                "queue_wait",
                JSONObject().put("kind", kind).put("detail", "Git fetch failed"),
            )
            val label =
                when (kind) {
                    "publication" -> "Wartet auf Git-Übernahme"
                    "admission",
                    "current_turn" -> "Antwort wird vorbereitet …"
                    "paused" -> "Projekt pausiert"
                    else -> "Automatischer Wiederholungsversuch: Git fetch failed"
                }
            val result = flow.directActivity(direct, run, true, false)
            assertEquals(label, result.label)
            val working = mutableListOf<String>("admission", "current_turn").contains(kind)
            assertEquals(working, result.working)
            assertEquals(
                (if (working) FactoryStyle.BLUE
                    else if ("retry" == kind) FactoryStyle.RED else FactoryStyle.AMBER)
                    .toLong(),
                result.color().toLong(),
            )
        }
        direct.remove("queue_wait")
        assertEquals("Fertig", flow.directActivity(direct, run, true, false).label)
        direct.put("state", "archived").put("queue_wait", JSONObject().put("kind", "publication"))
        assertEquals("Archiviert", flow.directActivity(direct, run, true, false).label)
    }

    @Test
    fun legacyPausedIntentsWaitForAutomaticReleaseWithoutManualActions() {
        for (state in
            mutableListOf<IntentState>(IntentState.ExecutionPaused, IntentState.ValidationPaused)) {
            assertFalse(state.permits("resume"))
            assertFalse(state.permits("pause"))
            assertEquals("technical", state.pillStatus())
        }
    }

    @Test
    fun runnerChangeIsAllowedOnlyBeforeExecutionAndSessionOwnership() {
        for (state in
            mutableListOf<IntentState>(
                IntentState.RunnerIncompatible,
                IntentState.RunnerUnavailable,
                IntentState.WaitingRunner,
                IntentState.ModelProblem,
                IntentState.McpProblem,
            )) {
            assertTrue(state.allowsRunnerReassignment(false, false))
            assertFalse(state.allowsRunnerReassignment(true, false))
            assertFalse(state.allowsRunnerReassignment(false, true))
        }
    }

    @Test
    fun fixedRunnerIsShownDuringOrchestrationWithoutHidingActualExecution() {
        val flow =
            IntentFlow(
                JSONObject(
                    """
                    {"streams":[{"id":"stream","runner_id":"actual"}]}
                    
                    """
                        .trimIndent()
                )
            )
        val ticket = JSONObject().put("requested_runner", "selected")
        val assigned = JSONObject().put("runner_id", "actual").put("stream_id", "stream")
        for (status in mutableListOf<String>("backlog", "dispatching", "waiting_runner")) {
            ticket.put("status", status)
            assertEquals("selected", flow.cardRunnerId(ticket, assigned))
            assertEquals("selected", flow.cardRunnerId(ticket, null))
        }
        ticket.put("status", "in_progress")
        assertEquals("actual", flow.cardRunnerId(ticket, assigned))
        assigned.remove("runner_id")
        assertEquals("actual", flow.cardRunnerId(ticket, assigned))
        assertEquals("selected", flow.cardRunnerId(ticket, null))
        ticket.put("status", "dispatching").remove("requested_runner")
        assertEquals("actual", flow.cardRunnerId(ticket, assigned))
        assertEquals("", flow.cardRunnerId(ticket, null))
    }

    @Test
    fun intentDeletionIsAvailableInEveryStateIncludingActiveSessions() {
        val flow =
            IntentFlow(JSONObject().put("server_capabilities", JSONArray().put("delete-intent-v2")))
        for (state in IntentState.values()) {
            val ticket =
                JSONObject()
                    .put("id", "intent")
                    .put("status", state.code)
                    .put("execution_command", "running-command")
            assertNull(state.code, flow.deleteBlocker(ticket, true, null))
            assertEquals("Keine Verbindung zur Factory.", flow.deleteBlocker(ticket, false, null))
            assertEquals(
                "Auftrag wird abgeglichen.",
                flow.deleteBlocker(ticket, true, "Auftrag wird abgeglichen."),
            )
        }
        assertNotNull(flow.deleteBlocker(null, true, null))
        assertNotNull(
            IntentFlow(JSONObject())
                .deleteBlocker(JSONObject().put("status", "in_progress"), true, null)
        )
    }

    @Test
    fun intentContextPreservesQuestionDetailsUnlessSnapshotIsNewer() {
        val context =
            JSONObject(
                """
                {"questions":[{"id":"answer","revision":4,"state":"answered",
                    "external":{"kind":"form","payload":{"questions":[
                        {"header":"Choice","question":"Which option?","options":[{"label":"First","description":"Details"}]}]}},
                    "answer":[["First"]]}]}
                
                """
                    .trimIndent()
            )
        val snapshot =
            JSONObject(
                """
                {"questions":[{"id":"answer","revision":4,"state":"answered",
                    "external":{"kind":"form","payload":{"_factory_metadata_only":true,
                        "questions":[{"header":"Choice","question":"Which option?"}]}}}]}
                
                """
                    .trimIndent()
            )
        val header = snapshot.getJSONArray("questions").getJSONObject(0)
        val full = context.getJSONArray("questions").getJSONObject(0)
        IntentSessionContext.apply(snapshot, context, true)
        val sameRevision = requireNotNull(IntentFlow(snapshot).find("questions", "answer"))
        assertFalse(ConversationQuestions.metadata(sameRevision))
        assertEquals(full.toString(2), OpenCodeQuestion.forHistory(sameRevision).plaintext())
        snapshot.put("questions", JSONArray().put(header.put("revision", 5)))
        IntentSessionContext.apply(snapshot, context, true)
        val selected = requireNotNull(IntentFlow(snapshot).find("questions", "answer"))
        assertEquals(5, selected.getLong("revision"))
        assertTrue(ConversationQuestions.metadata(selected))
    }

    @Test
    fun implementationUsesOnlyTheAssignedCurrentStartupStep() {
        val ticket =
            JSONObject().put("status", "implementation_preparing").put("execution_command", "run")
        val run =
            JSONObject("{\"id\":\"run\",\"kind\":\"prepare_workspace\",\"state\":\"pending\"}")
        val flow = IntentFlow(JSONObject().put("commands", JSONArray().put(run)))
        assertEquals("Wird vorbereitet", flow.conversationStatus(null, ticket))
        assertEquals("Warte auf Runner", flow.statusDescription(ticket))
        val progress = JSONObject().put("phase", "starting").put("summary", "direct-start:fetch:")
        run.put("state", "accepted").put("agent_progress", progress)
        assertEquals("Wird vorbereitet", flow.conversationStatus(null, ticket))
        assertEquals("Aktualisiere Git-Stand", flow.statusDescription(ticket))
        ticket.put("status", "in_progress")
        run.put("kind", "run_agent").put("agent_spec", JSONObject().put("role", "implementer"))
        progress.put("summary", "direct-start:mcp_wait:GitHub")
        assertEquals("Implementieren", flow.conversationStatus(run, ticket))
        ticket.put("status", "implementation_waiting_runner")
        assertNull(flow.implementationStartupLabel(ticket))
        ticket.put("status", "in_progress")
        progress.put("phase", "running")
        assertNull(flow.implementationStartupLabel(ticket))
        progress.put("phase", "starting")
        ticket.put("execution_command", "other")
        assertNull(flow.implementationStartupLabel(ticket))
    }

    @Test
    fun directActivityFollowsServerFailureRecoveryAndSending() {
        val states = JSONObject()
        val flow = IntentFlow(JSONObject().put("session_states", states))
        val direct = JSONObject("{\"state\":\"open\",\"current_command_id\":\"run\"}")
        val run =
            JSONObject(
                "{\"id\":\"run\",\"kind\":\"run_agent\",\"state\":\"accepted\",\"agent_progress\":{\"phase\":\"running\"}}"
            )
        val status = flow.directActivity(direct, run, true, false)
        assertEquals("Antwort entsteht …", status.label)
        assertEquals(FactoryStyle.BLUE.toLong(), status.color().toLong())
        assertTrue(status.working)
        states.put("run", JSONObject().put("kind", "failed"))
        val failed = flow.directActivity(direct, run, true, false)
        assertEquals("Fehlgeschlagen", failed.label)
        assertEquals(FactoryStyle.RED.toLong(), failed.color().toLong())
        assertFalse(failed.working)
        assertEquals("Wird gesendet …", flow.directActivity(direct, run, true, true).label)
        states.put("run", JSONObject().put("kind", "working"))
        assertEquals(status, flow.directActivity(direct, run, true, false))
    }

    @Test
    fun archivedOutcomeDoesNotEndANewerPromptOrAnotherCommand() {
        val prompt = ConversationHistory.Message("run", JSONObject("{\"type\":\"user\"}"), 1, 1)
        for (outcome in listOf("failed", "error", "interrupted", "succeeded")) {
            val failure =
                ConversationHistory.Message(
                    "run",
                    JSONObject().put("type", "idle").put("outcome", outcome),
                    2,
                    2,
                )
            val messages = mutableListOf<ConversationHistory.Message>(prompt, failure)
            assertTrue(ConversationHistory.currentTurnEnded(messages, "run"))
            assertEquals(outcome, ConversationHistory.currentTurnOutcome(messages, "run"))
            val newer = ConversationHistory.Message("run", JSONObject("{\"type\":\"user\"}"), 3, 3)
            val newerMessages = mutableListOf<ConversationHistory.Message>(newer, failure, prompt)
            assertNull(ConversationHistory.currentTurnOutcome(newerMessages, "run"))
            assertNull(ConversationHistory.currentTurnOutcome(messages, "another-command"))
        }
    }

    @Test
    fun clarificationBelongsToTheIntentNotTheControllerSession() {
        val ticket = JSONObject("{\"id\":\"intent\",\"execution_command\":\"implementation\"}")
        val question =
            JSONObject(
                "{\"command_id\":\"controller\",\"state\":\"pending\",\"external\":{\"external_id\":\"intent-clarification-1\",\"payload\":{\"ticket_id\":\"intent\",\"source_command_id\":\"implementation\"}}}"
            )
        assertTrue(IntentFlow.intentClarification(question, ticket))
        ticket.put("execution_command", "replacement")
        assertFalse(IntentFlow.intentClarification(question, ticket))
        ticket.put("execution_command", "implementation")
        question.put("state", "answered")
        assertFalse(IntentFlow.intentClarification(question, ticket))
    }

    @Test
    fun recoveryUsesOnlyTheSelectedIntentsCurrentProblem() {
        val ticket =
            JSONObject(
                "{\"id\":\"intent\",\"project_id\":\"p\",\"status\":\"recovery_queued\",\"execution_command\":\"current\",\"revision\":7}"
            )
        val current =
            JSONObject(
                "{\"ticket_id\":\"intent\",\"command_id\":\"current\",\"solution\":\"retry_workspace\"}"
            )
        val snapshot =
            JSONObject()
                .put("tickets", JSONArray().put(ticket))
                .put("projects", JSONArray().put(JSONObject().put("id", "p")))
                .put(
                    "intent_problems",
                    JSONArray()
                        .put(JSONObject("{\"ticket_id\":\"intent\",\"command_id\":\"old\"}"))
                        .put(JSONObject("{\"ticket_id\":\"other\",\"command_id\":\"current\"}"))
                        .put(current),
                )
        val flow = IntentFlow(snapshot)
        val recovery =
            requireNotNull(
                IntentRecovery.resolve(flow, ticket, true, { problem -> flow.problemOpen(problem) })
            )
        assertSame(current, recovery.problem)
        assertEquals(7, recovery.revision)
        assertFalse(
            requireNotNull(
                    IntentRecovery.resolve(
                        flow,
                        ticket,
                        false,
                        { problem -> flow.problemOpen(problem) },
                    )
                )
                .active
        )
        ticket.put("execution_command", "replacement")
        assertNull(
            IntentRecovery.resolve(flow, ticket, true, { problem -> flow.problemOpen(problem) })
        )
    }

    @Test
    fun blockedIntentUsesCurrentFailedCommandAndThenFactoryNote() {
        val ticket = JSONObject().put("routing_note", "Factory: Runner-Zuordnung prüfen.")
        val command =
            JSONObject()
                .put("id", "current")
                .put("state", "failed")
                .put(
                    "result",
                    JSONObject()
                        .put(
                            "agent",
                            JSONObject()
                                .put("summary", "OpenCode: model provider returned HTTP 503"),
                        ),
                )
        val flow = IntentFlow(JSONObject().put("commands", JSONArray().put(command)))
        for (status in arrayOf<String>("recovery_queued", "handoff_blocked")) {
            ticket.put("status", status).put("execution_command", "current")
            assertEquals(
                "OpenCode: model provider returned HTTP 503",
                flow.intentBlockerDetail(ticket),
            )
            ticket.put("execution_command", "replacement")
            assertEquals("Factory: Runner-Zuordnung prüfen.", flow.intentBlockerDetail(ticket))
        }
        ticket.put("status", "in_progress")
        assertEquals("", flow.intentBlockerDetail(ticket))
        ticket.put("status", "dispatch_blocked").put("routing_note", " ")
        assertTrue(IntentFlow.intentHasBlocker(ticket))
        assertEquals("", flow.intentBlockerDetail(ticket))
    }

    @Test
    fun implementationFollowupShowsTheNewQueueNotTheOldCompletion() {
        val ticket = JSONObject().put("status", "waiting_acceptance").put("revision", 12)
        assertEquals(
            "Folgeprompt eingereiht. Warte auf die Implementer-Session …",
            IntentFlow.implementationFollowupStatus(ticket, 13),
        )
        ticket
            .put("status", "waiting_runner")
            .put("revision", 14)
            .put("routing_note", "Der gewählte Runner ist offline.")
        assertEquals(
            "Wartet auf Runner\nDer gewählte Runner ist offline.",
            IntentFlow.implementationFollowupStatus(ticket, 13),
        )
        ticket
            .put("status", "implementation_preparing")
            .put("revision", 15)
            .put("routing_note", "Implementer kann nicht starten: Modellzugang fehlt.")
        assertEquals(
            "Wird vorbereitet\nImplementer kann nicht starten: Modellzugang fehlt.",
            IntentFlow.implementationFollowupStatus(ticket, 13),
        )
    }

    @Test
    fun discussionDecisionsAreNotInferredFromAnEndedCommand() {
        val ticket = JSONObject().put("status", "discussion_running")
        val flow = IntentFlow(JSONObject())
        assertFalse(IntentFlow.permits(ticket, "implement"))
        assertFalse(IntentFlow.permits(ticket, "close"))
        ticket.put("status", "discussion_needs_decision")
        assertTrue(IntentFlow.permits(ticket, "prompt"))
        assertTrue(IntentFlow.permits(ticket, "implement"))
        assertTrue(IntentFlow.permits(ticket, "close"))
        assertEquals(0, flow.attention(ticket).toLong())
        ticket.put("status", "discussion_closed")
        assertFalse(IntentFlow.discussionIntent(ticket))
        assertTrue(IntentFlow.permits(ticket, "reopen"))
    }

    @Test
    fun completedImplementationAndActiveReviewHaveDifferentPromptRoutes() {
        val ticket = JSONObject().put("status", "waiting_acceptance")
        val spec = JSONObject().put("role", "implementer")
        val run = JSONObject().put("kind", "run_agent").put("agent_spec", spec)
        assertTrue(IntentFlow.canRestartImplementation(ticket, run))
        spec.put("discussion", true)
        assertFalse(IntentFlow.canRestartImplementation(ticket, run))
        spec.put("discussion", false).put("role", "reviewer")
        assertFalse(IntentFlow.canRestartImplementation(ticket, run))
        spec.put("role", "implementer")
        ticket.put("status", "validation_needs_reply")
        assertTrue(IntentFlow.blocksImplementationPrompt(ticket))
        assertFalse(IntentFlow.canRestartImplementation(ticket, run))
        ticket.put("status", "in_progress")
        assertFalse(IntentFlow.blocksImplementationPrompt(ticket))
        assertFalse(IntentFlow.canRestartImplementation(ticket, run))
    }

    @Test
    fun ordinaryActionSafeguardsRetainQueuePauseAndWorkSnapshotFences() {
        val ticket =
            JSONObject().put("id", "intent").put("project_id", "p").put("status", "recovery_queued")
        val project = JSONObject().put("id", "p").put("paused", false)
        val snapshot =
            JSONObject()
                .put("server_capabilities", JSONArray().put(IntentState.CAPABILITY))
                .put("projects", JSONArray().put(project))
        var flow = IntentFlow(snapshot)
        assertNull(flow.actionBlocker(ticket, IntentAction.Requeue))
        assertNull(flow.actionBlocker(ticket, IntentAction.Implement))
        assertNotNull(flow.actionBlocker(ticket, IntentAction.Validate))
        project.put("paused", true)
        assertNull(flow.actionBlocker(ticket, IntentAction.Requeue))
        assertNotNull(flow.actionBlocker(ticket, IntentAction.Implement))
        project.put("paused", false)
        ticket.put("status", "validation_blocked")
        assertNotNull(flow.actionBlocker(ticket, IntentAction.Validate))
        val run =
            JSONObject()
                .put("id", "run")
                .put("stream_id", "stream")
                .put("kind", "run_agent")
                .put("state", "accepted")
        snapshot.put("commands", JSONArray().put(run))
        ticket.put("status", "handoff_blocked").put("execution_command", "run")
        flow = IntentFlow(snapshot)
        assertNotNull(flow.actionBlocker(ticket, IntentAction.Requeue))
        run.put("state", "failed")
        assertNull(flow.actionBlocker(ticket, IntentAction.Requeue))
        snapshot.put(
            "deferred_manual_turns",
            JSONArray()
                .put(
                    JSONObject()
                        .put("id", "deferred")
                        .put("state", "pending")
                        .put(
                            "agent_spec",
                            JSONObject()
                                .put("continuation", JSONObject().put("root_command_id", "run")),
                        )
                ),
        )
        assertNotNull(flow.actionBlocker(ticket, IntentAction.Requeue))
    }

    @Test
    fun waitingResultsSurviveRefreshWithoutTimeLimitAndArchiveOnlyOnAcceptance() {
        val ticket =
            JSONObject().put("id", "intent").put("project_id", "p").put("state_changed_unix_ms", 1)
        val snapshot =
            JSONObject()
                .put("server_capabilities", JSONArray().put(IntentState.CAPABILITY))
                .put("projects", JSONArray().put(JSONObject().put("id", "p").put("paused", true)))
                .put("tickets", JSONArray().put(ticket))
        for (status in arrayOf<String>("waiting_acceptance", "target_main_confirmed")) {
            ticket.put("status", status)
            val flow = IntentFlow(JSONObject(snapshot.toString()))
            val fresh = flow.find("tickets", "intent")
            assertEquals(IntentFlow.RESULT.toLong(), flow.stage(fresh).toLong())
            assertEquals(IntentFlow.CURRENT.toLong(), flow.bucket(fresh).toLong())
            assertEquals("Wartet auf Abnahme", flow.status(fresh))
            assertNull(flow.actionBlocker(fresh, IntentAction.Accept))
        }
        ticket.put("status", "accepted")
        val flow = IntentFlow(snapshot)
        assertEquals(-1, flow.stage(ticket).toLong())
        assertEquals(IntentFlow.ARCHIVE.toLong(), flow.bucket(ticket).toLong())
        assertEquals("Abgeschlossen", flow.status(ticket))
        assertNotNull(flow.actionBlocker(ticket, IntentAction.Accept))
    }

    @Test
    fun automaticActivityHasNoOpenUserTaskAndTerminalRunsAreHistory() {
        val command =
            JSONObject()
                .put("state", "accepted")
                .put("agent_progress", JSONObject().put("phase", "unknown"))
        assertEquals("Automatische Wiederherstellung", IntentFlow.activityStatus(command))
        assertEquals(AMBER.toLong(), IntentFlow.activityColor(command).toLong())
        assertFalse(IntentFlow.activityFinished(command))
        command.getJSONObject("agent_progress").put("phase", "running")
        assertEquals(BLUE.toLong(), IntentFlow.activityColor(command).toLong())
        command.put("state", "succeeded")
        assertEquals("Abgeschlossen", IntentFlow.activityStatus(command))
        assertEquals(GREEN.toLong(), IntentFlow.activityColor(command).toLong())
        assertTrue(IntentFlow.activityFinished(command))
        command.put("state", "failed")
        assertEquals(MUTED.toLong(), IntentFlow.activityColor(command).toLong())
        assertTrue(IntentFlow.activityFinished(command))
        command.getJSONObject("agent_progress").put("phase", "interrupted")
        assertEquals("Abgebrochen", IntentFlow.activityStatus(command))
    }
}
