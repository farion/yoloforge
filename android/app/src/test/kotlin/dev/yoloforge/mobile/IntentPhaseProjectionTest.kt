package dev.yoloforge.mobile

import dev.yoloforge.mobile.FactoryStyle.AMBER
import dev.yoloforge.mobile.FactoryStyle.BLUE
import dev.yoloforge.mobile.FactoryStyle.GREEN
import dev.yoloforge.mobile.FactoryStyle.PURPLE
import java.util.ArrayList
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class IntentPhaseProjectionTest {
    @Test
    fun coldSessionContextIncludesOlderRunsWithoutReadingHistoricalPages() {
        ArchiveHttpFixture().use { http ->
            val path = "/v1/desktop/intents/demo/context"
            http.reply(
                "$path?complete=true",
                json =
                    """{"payload":{"id":"demo"},"inputs":{},"history":{},
                    "context":{"intent":{"id":"demo"},"commands":[{"id":"old"},{"id":"current"}],
                    "review_outcomes":{"old":"approved"}}}""",
            )
            val context = requireNotNull(IntentSessionContext.read(http.client, "demo"))
            assertEquals(
                listOf("old", "current"),
                IntentFlow.records(context.getJSONArray("commands")).map { it.getString("id") },
            )
            assertEquals("approved", context.getJSONObject("review_outcomes").getString("old"))
            assertEquals(1, http.count("$path?complete=true"))
            assertEquals(0, http.count(path))
            assertEquals(0, http.count("$path?before=4"))
        }
    }

    @Test
    fun overviewUsesIntegrationActivityInsteadOfThePreviousImplementer() {
        val implementer = JSONObject().put("id", "implementer").put("kind", "run_agent")
        val merger = JSONObject().put("id", "merger").put("kind", "run_agent")
        val ticket =
            JSONObject()
                .put("id", "ticket")
                .put("status", "integration_agent_merge")
                .put("execution_command", "implementer")
        val activity =
            JSONObject().put("command", "merger").put("git_commands", JSONArray().put("git status"))
        val snapshot =
            JSONObject()
                .put("commands", JSONArray().put(implementer).put(merger))
                .put("intent_integration_activity", JSONObject().put("ticket", activity))
        val flow = IntentFlow(snapshot)
        assertSame(merger, flow.overviewActivityRun(ticket))
        assertTrue(flow.overviewGitCommands(ticket).isEmpty())
        activity.put("command", "missing")
        assertNull(flow.overviewActivityRun(ticket))
        activity
            .put("command", JSONObject.NULL)
            .put(
                "git_commands",
                JSONArray()
                    .put("old")
                    .put("git status")
                    .put("")
                    .put("git merge")
                    .put("git diff")
                    .put(" "),
            )
        assertNull(flow.overviewActivityRun(ticket))
        assertEquals(
            mutableListOf<String>("git status", "git merge", "git diff"),
            flow.overviewGitCommands(ticket),
        )
        for (status in mutableListOf<String>("waiting_acceptance", "target_main_confirmed")) {
            ticket.put("status", status)
            assertNull(flow.overviewActivityRun(ticket))
            assertTrue(flow.overviewGitCommands(ticket).isEmpty())
        }
        ticket.put("status", "in_progress")
        snapshot.remove("intent_integration_activity")
        assertSame(implementer, flow.overviewActivityRun(ticket))
        assertTrue(flow.overviewGitCommands(ticket).isEmpty())
    }

    @Test
    fun phaseRefreshRestoresImplementerWithoutDroppingOlderRuns() {
        val ticket =
            JSONObject(
                """
                {"id":"intent","project_id":"project","status":"waiting_acceptance","execution_command":"merge"}
                
                """
                    .trimIndent()
            )
        val cached =
            JSONObject(
                """
                {"intent":{"id":"intent"},"commands":[
                    {"id":"merge","kind":"run_agent","state":"succeeded","stream_id":"stream",
                     "agent_spec":{"role":"merger"}}],
                 "streams":[{"id":"stream","project_id":"project","ticket_ids":["intent"]}]}
                
                """
                    .trimIndent()
            )
        val latest =
            JSONObject(
                """
                {"commands":[{"id":"work","kind":"run_agent","state":"succeeded","stream_id":"stream",
                  "agent_spec":{"role":"implementer"}}]}
                
                """
                    .trimIndent()
            )
        cached.put("review_outcomes", JSONObject().put("review", "old").put("earlier", "kept"))
        latest.put("review_outcomes", JSONObject().put("review", "new"))
        val context = IntentSessionContext.refreshPhases(cached, latest)
        assertSame(cached.getJSONObject("intent"), context.getJSONObject("intent"))
        assertEquals("old", cached.getJSONObject("review_outcomes").getString("review"))
        assertEquals("new", context.getJSONObject("review_outcomes").getString("review"))
        assertEquals("kept", context.getJSONObject("review_outcomes").getString("earlier"))
        val snapshot = JSONObject()
        IntentSessionContext.apply(snapshot, context, true)
        val flow = IntentFlow(snapshot)
        assertNotNull(flow.find("commands", "merge"))
        assertNotNull(flow.find("commands", "work"))
        assertTrue(
            flow.phaseTabs(ticket).stream().anyMatch { tab: IntentFlow.PhaseTab? ->
                requireNotNull(tab).phase == IntentFlow.RunPhase.IMPLEMENTER
            }
        )
        assertEquals(1, cached.getJSONArray("commands").length().toLong())
    }

    @Test
    fun intentMilestonesFollowCurrentWorkAndStopWhileWaiting() {
        val flow =
            IntentFlow(
                JSONObject(
                    """
                    {"commands":[{"id":"git","state":"accepted","agent_spec":{"role":"merger"}}]}
                    
                    """
                        .trimIndent()
                )
            )
        val ticket = JSONObject()
        val states =
            arrayOf<IntentState?>(
                IntentState.Draft,
                IntentState.Backlog,
                IntentState.InProgress,
                IntentState.ValidationQueued,
                IntentState.Validating,
                IntentState.ReworkQueued,
                IntentState.IntegrationQueued,
                IntentState.TargetMainPending,
                IntentState.WaitingAcceptance,
                IntentState.TargetMainConfirmed,
                IntentState.Accepted,
            )
        val completed = intArrayOf(0, 1, 1, 2, 2, 1, 3, 3, 4, 4, 5)
        val working =
            booleanArrayOf(false, false, true, false, true, false, false, true, false, false, false)
        for (i in states.indices) {
            ticket.put("status", requireNotNull(states[i]).code)
            assertEquals(
                requireNotNull(states[i]).code,
                completed[i].toLong(),
                requireNotNull(states[i]).completedMilestones.toLong(),
            )
            assertEquals(requireNotNull(states[i]).code, working[i], flow.milestoneWorking(ticket))
        }
        ticket.put("status", IntentState.IntegrationQueued.code).put("execution_command", "git")
        assertFalse(
            "A queued Intent must not animate from a stale accepted command",
            flow.milestoneWorking(ticket),
        )
    }

    @Test
    fun intentMilestonesUseBlueOnlyForTheActiveStep() {
        for (state in
            arrayOf<IntentState>(
                IntentState.InProgress,
                IntentState.Validating,
                IntentState.IntegrationQueued,
                IntentState.TargetMainPending,
            )) {
            for (step in 0..4) {
                val expected =
                    if (step < state.completedMilestones) GREEN
                    else if (step == state.completedMilestones) BLUE else -0x7f7f80
                assertEquals(
                    state.code,
                    expected.toLong(),
                    IntentFlow.milestoneStatus(state, true, step).color.toLong(),
                )
            }
        }
    }

    @Test
    fun intentMilestonesHighlightOnlyTheStepThatNeedsInput() {
        val states =
            arrayOf<IntentState?>(
                IntentState.DispatchBlocked,
                IntentState.ImplementationNeedsReply,
                IntentState.ValidationNeedsReply,
                IntentState.MergerExhausted,
                IntentState.WaitingAcceptance,
                IntentState.TargetMainConfirmed,
                IntentState.Accepted,
                IntentState.ImplementationWaitingRunner,
                IntentState.ValidationQueued,
            )
        val input = intArrayOf(0, 1, 2, 3, 4, 4, -1, -1, -1)
        for (i in states.indices) for (step in 0..4) {
            val expected =
                if (step == input[i]) PURPLE
                else if (step < requireNotNull(states[i]).completedMilestones) GREEN else -0x7f7f80
            assertEquals(
                requireNotNull(states[i]).code,
                expected.toLong(),
                IntentFlow.milestoneStatus(requireNotNull(states[i]), false, step).color.toLong(),
            )
        }
        assertEquals(
            IntentFlow.MilestoneStatus.INPUT,
            IntentFlow.milestoneStatus(IntentState.ImplementationNeedsReply, true, 1),
        )
        assertEquals(
            IntentFlow.MilestoneStatus.NOT_NEEDED,
            IntentFlow.milestoneStatus(IntentState.WaitingAcceptance, false, 3),
        )
        assertEquals(
            IntentFlow.MilestoneStatus.WORKING,
            IntentFlow.milestoneStatus(IntentState.InProgress, true, 1),
        )
    }

    @Test
    fun intentPhaseTabsKeepEveryAgentWhenCommandsDisappear() {
        val ticket =
            JSONObject("{\"id\":\"intent\",\"status\":\"ready\",\"execution_command\":\"work\"}")
        val snapshot = JSONObject("{\"commands\":[]}")
        val flow = IntentFlow(snapshot)
        for (withWork in booleanArrayOf(false, true, false)) {
            snapshot.put(
                "commands",
                if (withWork)
                    JSONArray(
                        """
                        [{"id":"work","kind":"run_agent","state":"accepted"}]
                        
                        """
                            .trimIndent()
                    )
                else JSONArray(),
            )
            val tabs = flow.phaseTabs(ticket)
            assertEquals(
                mutableListOf<String>("Orchestrator", "Implementer", "Review", "Integrator"),
                tabs
                    .stream()
                    .map<String> { tab: IntentFlow.PhaseTab? -> requireNotNull(tab).phase.label }
                    .toList(),
            )
            for (tab in tabs) {
                if (withWork && tab.phase == IntentFlow.RunPhase.IMPLEMENTER) {
                    assertEquals("work", requireNotNull(tab.shown(null)).run.optString("id"))
                } else {
                    assertNull(tab.shown(null))
                    assertEquals(
                        IntentFlow.PhaseStatus.IDLE,
                        flow.phaseStatus(ticket, tab, null, true, { c: JSONObject? -> false }),
                    )
                }
            }
            assertFalse(flow.hasIntegration(ticket))
        }
    }

    @Test
    fun intentPhaseTabsRestoreArchivedRolesWithoutBorrowingOtherIntents() {
        val ticket =
            JSONObject("{\"id\":\"intent\",\"status\":\"done\",\"execution_command\":\"work\"}")
        val context =
            JSONObject(
                """
                {"intent":{"id":"intent"},"commands":[
                  {"id":"route","kind":"run_agent","created_unix_ms":1,"agent_spec":{"role":"orchestrator-question"}},
                  {"id":"discussion","kind":"run_agent","created_unix_ms":2,"agent_spec":{"discussion":true}},
                  {"id":"work","kind":"run_agent","created_unix_ms":3,"state":"accepted"},
                  {"id":"review","kind":"run_agent","created_unix_ms":4,"agent_spec":{"role":"reviewer","review_of":"intent"}},
                  {"id":"git","kind":"run_agent","created_unix_ms":5,"agent_spec":{"role":"approved-publication"}},
                  {"id":"merge","kind":"run_agent","created_unix_ms":6,"agent_spec":{"role":"merger","continuation":{"root_command_id":"other-merge"}}},
                  {"id":"supervise","kind":"run_agent","created_unix_ms":7,"agent_spec":{"role":"supervisor"}}
                ],"questions":[{"id":"open","state":"pending"},{"id":"answered","state":"answered"}]}
                
                """
                    .trimIndent()
            )
        val snapshot =
            JSONObject(
                """
                {"commands":[
                  {"id":"work","kind":"run_agent","created_unix_ms":3,"state":"succeeded"},
                  {"id":"other-route","kind":"run_agent","created_unix_ms":0,"agent_spec":{"role":"orchestrator","continuation":{"root_command_id":"route"}}},
                  {"id":"other-review","kind":"run_agent","created_unix_ms":8,"agent_spec":{"role":"reviewer","review_of":"other"}},
                  {"id":"other-merge","kind":"run_agent","created_unix_ms":0,"agent_spec":{"role":"merger"}}
                ]}
                
                """
                    .trimIndent()
            )
        IntentSessionContext.apply(snapshot, context, true)
        val flow = IntentFlow(snapshot)
        val tabs = flow.phaseTabs(ticket)
        assertEquals(
            mutableListOf<String>("Orchestrator", "Implementer", "Review", "Integrator"),
            tabs
                .stream()
                .map<String> { tab: IntentFlow.PhaseTab? -> requireNotNull(tab).phase.label }
                .toList(),
        )
        assertEquals(
            mutableListOf<String>("route", "work", "review", "merge"),
            tabs
                .stream()
                .map<String> { tab: IntentFlow.PhaseTab? ->
                    requireNotNull(requireNotNull(tab).shown(null)).run.optString("id")
                }
                .toList(),
        )
        assertEquals(
            "discussion",
            requireNotNull(tabs.get(1).shown(flow.find("commands", "discussion")))
                .run
                .optString("id"),
        )
        assertEquals(
            "supervise",
            requireNotNull(tabs.get(2).shown(flow.find("commands", "supervise")))
                .run
                .optString("id"),
        )
        assertEquals(
            mutableListOf<String>("Git Merge", "Integrator Versuch 1"),
            tabs.get(3).attempts.stream().map { choice -> choice.label }.toList(),
        )
        assertEquals(
            "git",
            requireNotNull(
                    requireNotNull(flow.integrationTab(ticket)).shown(flow.find("commands", "git"))
                )
                .run
                .optString("id"),
        )
        assertEquals("succeeded", requireNotNull(flow.currentRun(ticket)).getString("state"))
        assertEquals(
            mutableListOf<String>("route"),
            ConversationHistory.sources(flow, flow.find("commands", "route"), ticket),
        )
        assertEquals(
            mutableListOf<String>("git", "merge"),
            ConversationHistory.sources(flow, flow.find("commands", "merge"), ticket),
        )
        assertEquals(
            mutableListOf<String>("git", "merge"),
            ConversationHistory.sources(flow, null, ticket, true),
        )
        assertNull(flow.find("questions", "open"))
        assertNotNull(flow.find("questions", "answered"))
    }

    @Test
    fun integrationTabRequiresActivityForTheSelectedIntent() {
        val ticket = JSONObject("{\"id\":\"intent\",\"status\":\"waiting_source\"}")
        val snapshot =
            JSONObject(
                """
                {"commands":[{"id":"other-run","kind":"run_agent","agent_spec":{"role":"merger"}}],
                 "_intent_context":{"intent":{"id":"other"},"integration":{"progress":{"integration":1}}}}
                
                """
                    .trimIndent()
            )
        assertFalse(IntentFlow(snapshot).hasIntegration(ticket))
        snapshot.getJSONObject("_intent_context").getJSONObject("intent").put("id", "intent")
        assertTrue(IntentFlow(snapshot).hasIntegration(ticket))
    }

    @Test
    fun intentIntegratorUsesProjectTaskOwnershipNotSharedSessionOrSubmission() {
        val ticket = JSONObject("{\"id\":\"intent\",\"execution_command\":\"git\"}")
        val context =
            JSONObject(
                """
                {"intent":{"id":"intent"},"commands":[
                    {"id":"git","kind":"run_agent","agent_spec":{"role":"approved-publication"}},
                    {"id":"repair","kind":"run_agent","agent_spec":{"role":"merger","continuation":{"root_command_id":"other"}}}
                ],"integration":{"timeline":{"tasks":[{"integration":1606,"commands":["repair"]}]}}}
                
                """
                    .trimIndent()
            )
        val snapshot =
            JSONObject(
                """
                {"commands":[{"id":"other","kind":"run_agent","agent_spec":{"role":"merger"}}]}
                
                """
                    .trimIndent()
            )
        IntentSessionContext.apply(snapshot, context, true)
        val flow = IntentFlow(snapshot)
        assertEquals(
            mutableListOf<String>("repair"),
            ConversationHistory.sources(flow, null, ticket, true),
        )
        val nativeRows =
            mutableListOf<ConversationHistory.Message>(
                ConversationHistory.Message("git", JSONObject(), 1, 1),
                ConversationHistory.Message("repair", JSONObject(), 2, 2),
                ConversationHistory.Message("other", JSONObject(), 3, 3),
            )
        val view = flow.integrationTimeline(ticket)
        val owned = ProjectAutomation.ownedMessages(requireNotNull(view), nativeRows)
        assertEquals(
            mutableListOf<String>("repair"),
            owned.stream().map { message -> message.source }.toList(),
        )
        val tasks = ProjectAutomation.TaskList()
        assertEquals(
            mutableListOf<String>("integration/1606"),
            tasks
                .update(
                    requireNotNull(view),
                    mutableListOf<ProjectAutomation.TimelineEntry>(),
                    owned,
                )
                .stream()
                .map<String> { task: ProjectAutomation.Task? -> requireNotNull(task).key }
                .toList(),
        )
        assertEquals(
            "refreshes never create another parent",
            1,
            tasks
                .update(
                    requireNotNull(view),
                    mutableListOf<ProjectAutomation.TimelineEntry>(),
                    owned,
                )
                .size
                .toLong(),
        )
        assertNull(flow.integrationTimeline(JSONObject("{\"id\":\"other-intent\"}")))
    }

    @Test
    fun overviewIntegrationSwitchesBetweenGitAndItsOwnIntegrator() {
        val ticket =
            JSONObject(
                "{\"id\":\"intent\",\"status\":\"integration_retry\",\"execution_command\":\"impl\"}"
            )
        val impl =
            JSONObject(
                "{\"id\":\"impl\",\"kind\":\"run_agent\",\"state\":\"succeeded\",\"agent_spec\":{\"role\":\"\"}}"
            )
        val integrator =
            JSONObject(
                "{\"id\":\"integrator\",\"kind\":\"run_agent\",\"state\":\"accepted\",\"agent_spec\":{\"role\":\"merger\"}}"
            )
        val activity =
            JSONObject(
                "{\"command\":null,\"git_commands\":[\"$ git merge-tree --write-tree base source\"]}"
            )
        val snapshot =
            JSONObject()
                .put("commands", JSONArray().put(impl).put(integrator))
                .put("intent_integration_activity", JSONObject().put("intent", activity))
        val flow = IntentFlow(snapshot)
        assertNull(flow.overviewActivityRun(ticket))
        assertEquals(
            mutableListOf<String>("$ git merge-tree --write-tree base source"),
            flow.overviewGitCommands(ticket),
        )
        assertEquals("Git Merge", IntentState.IntegrationRetry.de)
        activity.put("command", "integrator")
        ticket.put("status", "integration_agent_merge")
        assertSame(integrator, flow.overviewActivityRun(ticket))
        assertTrue(flow.overviewGitCommands(ticket).isEmpty())
        assertEquals("Agent Merge", IntentFlow.state(ticket).de)
        assertEquals("working", IntentFlow.state(ticket).pillStatus)
        ticket.put("status", "target_main_confirmed")
        assertNull(flow.overviewActivityRun(ticket))
        assertTrue(flow.overviewGitCommands(ticket).isEmpty())
    }

    @Test
    fun optionalIntegrationTimelineDoesNotBlockArchivedIntentHistory() {
        val ticket = JSONObject("{\"id\":\"intent\"}")
        for (context in
            arrayOf<String>(
                "{}",
                "{\"intent\":{\"id\":\"intent\"}}",
                "{\"intent\":{\"id\":\"intent\"},\"integration\":null}",
                "{\"intent\":{\"id\":\"intent\"},\"integration\":{}}",
                "{\"intent\":{\"id\":\"intent\"},\"integration\":{\"timeline\":null}}",
                "{\"intent\":{\"id\":\"other\"},\"integration\":{\"timeline\":{\"tasks\":[]}}}",
            )) {
            val flow = IntentFlow(JSONObject().put("_intent_context", JSONObject(context)))
            assertNull(context, flow.integrationTimeline(ticket))
            assertEquals(
                context,
                mutableListOf<Any>(),
                ConversationHistory.sources(flow, null, ticket, true),
            )
        }
    }

    @Test
    fun intentTimelineMergesFactoryLogWithIntegrationStepsByTime() {
        val integration =
            JSONObject(
                """
                {"progress":{"integration":1},"steps":[
                    {"at_ms":30,"kind":"integrated"},{"at_ms":10,"kind":"git"},{"at_ms":20,"kind":"conflict"}
                ]}
                
                """
                    .trimIndent()
            )
        val log =
            mutableListOf<JSONObject>(
                JSONObject("{\"created_unix_ms\":20,\"sequence\":2}"),
                JSONObject("{\"created_unix_ms\":5,\"sequence\":1}"),
            )
        val timeline = ProjectAutomation.intentTimeline(integration, log)
        assertEquals(
            mutableListOf<Long>(5L, 10L, 20L, 20L, 30L),
            timeline
                .stream()
                .map<Long> { entry: ProjectAutomation.TimelineEntry? -> requireNotNull(entry).time }
                .toList(),
        )
        assertEquals(
            mutableListOf<String>(
                "intent_log",
                "intent_step",
                "intent_log",
                "intent_step",
                "intent_step",
            ),
            timeline
                .stream()
                .map<String> { entry: ProjectAutomation.TimelineEntry? ->
                    requireNotNull(entry).kind
                }
                .toList(),
        )
    }

    @Test
    fun gitLogIncludesBothStreamsAndDistinguishesSilentAndHistoricalCommands() {
        val log =
            JSONObject(
                """
                {"operation":{"arguments":["log","--oneline"],"exit_code":0},
                 "stdout":"abc First commit\ndef Last commit\n","stderr":"warning from Git\n","truncated":true}
                
                """
                    .trimIndent()
            )
        val text = IntegrationPresentation.gitLog(log, "Not recorded", "No output", "Truncated")
        assertTrue(text.contains("$ git log --oneline"))
        assertTrue(text.contains("stdout:\nabc First commit\ndef Last commit\n"))
        assertTrue(text.contains("stderr:\nwarning from Git\n"))
        assertTrue(text.endsWith("… Truncated"))
        log.put("stdout", "").put("stderr", "").put("truncated", false)
        assertTrue(
            IntegrationPresentation.gitLog(log, "Not recorded", "No output", "Truncated")
                .endsWith("No output")
        )
        log.remove("stdout")
        log.remove("stderr")
        assertTrue(
            IntegrationPresentation.gitLog(log, "Not recorded", "No output", "Truncated")
                .endsWith("Not recorded")
        )
    }

    @Test
    fun integratorShowsGitFailureRepairValidationAndIntegration() {
        val integration =
            JSONObject(
                """
                {"progress":{"status":"integrated"},"steps":[
                    {"kind":"git","operation":"merge-tree","exit_code":1,"spawn_failed":false},
                    {"kind":"conflict"},
                    {"kind":"agent","state":"accepted"},
                    {"kind":"candidate","commit":"candidate"},
                    {"kind":"validation","state":"succeeded","commit":"candidate"},
                    {"kind":"integrated","commit":"candidate"}
                ]}
                
                """
                    .trimIndent()
            )
        assertEquals(
            mutableListOf<String>(
                "Git merge-tree · Fehlgeschlagen (Exit 1)",
                "Git-Konflikt erkannt",
                "Integrator-Agent läuft",
                "Integrator hat die Reparatur zur Validierung übergeben",
                "Integrationsvalidierung · Erfolgreich",
                "Im Factory-Stand übernommen",
            ),
            IntentFlow.records(integration.getJSONArray("steps"))
                .stream()
                .map { obj -> ProjectAutomation.intentIntegrationStep(obj) }
                .toList(),
        )
        assertEquals(
            R.string.integration_result_integrated.toLong(),
            ProjectAutomation.intentIntegrationResult("integration_queued", integration).toLong(),
        )
        assertEquals(
            R.string.integration_result_handed_to_acceptance.toLong(),
            ProjectAutomation.intentIntegrationResult("target_main_confirmed", integration).toLong(),
        )
        assertEquals(
            R.string.intent_result_handed_to_acceptance.toLong(),
            ProjectAutomation.intentIntegrationResult("waiting_acceptance", null).toLong(),
        )
        assertEquals(
            R.string.integration_result_accepted.toLong(),
            ProjectAutomation.intentIntegrationResult("accepted", integration).toLong(),
        )
        assertEquals(
            R.string.integration_result_cancelled.toLong(),
            ProjectAutomation.intentIntegrationResult("cancelled", integration).toLong(),
        )
        integration.getJSONObject("progress").put("status", "queued").put("working", true)
        assertEquals(
            0,
            ProjectAutomation.intentIntegrationResult("integration_queued", integration).toLong(),
        )
        assertEquals(
            "Factory führt den Git Merge aus",
            ProjectAutomation.intentIntegrationStatus(integration),
        )
    }

    @Test
    fun waitingPhaseIconsUseTheSameYellowClock() {
        for (status in
            mutableListOf<IntentFlow.PhaseStatus>(
                IntentFlow.PhaseStatus.QUEUED,
                IntentFlow.PhaseStatus.WAITING_RUNNER,
                IntentFlow.PhaseStatus.WAITING_REVIEW,
                IntentFlow.PhaseStatus.WAITING_INTEGRATION,
            )) {
            assertEquals(R.drawable.ic_clock.toLong(), status.icon.toLong())
            assertEquals(FactoryStyle.AMBER.toLong(), status.color.toLong())
        }
    }

    @Test
    fun phaseIconsTrackActivityQuestionsAndFactoryOutcomes() {
        val ticket =
            JSONObject(
                "{\"id\":\"intent\",\"status\":\"in_progress\",\"execution_command\":\"work\"}"
            )
        val context =
            JSONObject(
                """
                {"intent":{"id":"intent"},"review_outcomes":{},"commands":[
                  {"id":"route","kind":"run_agent","state":"succeeded","agent_spec":{"role":"orchestrator"}},
                  {"id":"work","kind":"run_agent","state":"accepted","runner_id":"runner","agent_progress":{"phase":"running"}},
                  {"id":"review","kind":"run_agent","state":"succeeded","agent_spec":{"role":"reviewer","review_of":"intent"}},
                  {"id":"git","kind":"run_agent","state":"succeeded","agent_spec":{"role":"approved-publication"}}
                ],"integration":{"progress":{"status":"proposed","working":true}}}
                
                """
                    .trimIndent()
            )
        val snapshot = JSONObject("{\"runners\":[{\"id\":\"runner\",\"connection\":\"online\"}]}")
        IntentSessionContext.apply(snapshot, context, false)
        val flow = IntentFlow(snapshot)
        val tabs = flow.phaseTabs(ticket)
        val work = requireNotNull(tabs.get(1).shown(null)).run
        val review = requireNotNull(tabs.get(2).shown(null)).run
        val progress = context.getJSONObject("integration").getJSONObject("progress")
        fun status(index: Int): IntentFlow.PhaseStatus {
            val tab = tabs[index]
            return flow.phaseStatus(ticket, tab, requireNotNull(tab.shown(null)).run, true) {
                false
            }
        }
        assertEquals(IntentFlow.PhaseStatus.FINISHED, status(0))
        assertEquals(IntentFlow.PhaseStatus.WORKING, status(1))
        assertEquals(status(1), flow.headerActivity(ticket, true, { c: JSONObject? -> false }))
        snapshot.getJSONArray("runners").getJSONObject(0).put("connection", "unreachable")
        assertEquals(IntentFlow.PhaseStatus.WAITING_RUNNER, status(1))
        assertEquals(status(1), flow.headerActivity(ticket, true, { c: JSONObject? -> false }))
        snapshot.getJSONArray("runners").getJSONObject(0).put("connection", "online")
        assertEquals(IntentFlow.PhaseStatus.WAITING_REVIEW, status(2))
        assertEquals(IntentFlow.PhaseStatus.WORKING, status(3))

        work.getJSONObject("agent_progress").put("phase", "waiting_input")
        assertEquals(IntentFlow.PhaseStatus.QUESTION, status(1))
        assertEquals(status(1), flow.headerActivity(ticket, true, { c: JSONObject? -> false }))
        context.getJSONObject("review_outcomes").put(review.getString("id"), "not_approved")
        assertEquals(IntentFlow.PhaseStatus.NOT_APPROVED, status(2))
        progress.put("working", false)
        assertEquals(IntentFlow.PhaseStatus.WAITING_INTEGRATION, status(3))

        work.put("state", "succeeded")
        context.getJSONObject("review_outcomes").put(review.getString("id"), "approved")
        progress.put("status", "integrated")
        assertEquals(IntentFlow.PhaseStatus.FINISHED, status(1))
        assertEquals(IntentFlow.PhaseStatus.APPROVED, status(2))
        assertEquals(IntentFlow.PhaseStatus.FINISHED, status(3))
        assertEquals(
            IntentFlow.PhaseStatus.APPROVED,
            flow.phaseStatus(ticket, tabs.get(2), review, false, { c: JSONObject? -> false }),
        )
        assertEquals(
            IntentFlow.PhaseStatus.WAITING_REVIEW,
            flow.phaseStatus(
                JSONObject("{\"id\":\"other\"}"),
                tabs.get(2),
                review,
                true,
                { c: JSONObject? -> false },
            ),
        )

        // Stale integration data cannot override the current Intent workflow.
        progress.put("status", "proposed").put("working", true)
        for (intentState in mutableListOf<String>("target_main_confirmed", "waiting_acceptance")) {
            ticket.put("status", intentState)
            assertEquals(IntentFlow.PhaseStatus.ACCEPTANCE, status(3))
            assertEquals(FactoryStyle.PURPLE.toLong(), status(3).color.toLong())
            assertEquals(R.drawable.ic_check_circle.toLong(), status(3).icon.toLong())
        }
        ticket.put("status", "accepted")
        assertEquals(IntentFlow.PhaseStatus.FINISHED, status(3))
        ticket.put("status", "integration_queued")
        assertEquals(IntentFlow.PhaseStatus.WAITING_INTEGRATION, status(3))
        progress.put("status", "integrated").put("working", false)
        ticket.put("status", "target_main_pending")
        assertEquals(IntentFlow.PhaseStatus.WORKING, status(3))
    }

    @Test
    fun overviewActivityUsesPriorityCreationAndStableIdTies() {
        val flow = IntentFlow(JSONObject())
        val a =
            JSONObject()
                .put("id", "a")
                .put("status", "dispatching")
                .put("prompt", "Analyze")
                .put("created_unix_ms", 20)
                .put("priority", 1)
        val b = JSONObject(a.toString()).put("id", "b")
        val older = JSONObject(a.toString()).put("id", "older").put("created_unix_ms", 10)
        val priority =
            JSONObject(a.toString())
                .put("id", "priority")
                .put("priority", 2)
                .put("created_unix_ms", 30)
        val failure =
            JSONObject().put("id", "failure").put("status", "dispatch_blocked").put("priority", 255)
        val lane = ArrayList<JSONObject>(mutableListOf<JSONObject>(failure, b, a, priority, older))
        flow.sortOverviewLane(IntentFlow.ROUTING, lane)
        assertEquals(mutableListOf<JSONObject>(priority, older, a, b, failure), lane)
        lane.remove(older)
        lane.add(0, JSONObject(a.toString()).put("id", "c"))
        flow.sortOverviewLane(IntentFlow.ROUTING, lane)
        assertEquals(
            mutableListOf<String>("priority", "a", "b", "c", "failure"),
            lane
                .stream()
                .map<String> { t: JSONObject? -> requireNotNull(t).optString("id") }
                .toList(),
        )
    }
}
