package dev.yoloforge.mobile

import dev.yoloforge.mobile.FactoryStyle.AMBER
import dev.yoloforge.mobile.FactoryStyle.BLUE
import dev.yoloforge.mobile.FactoryStyle.GREEN
import dev.yoloforge.mobile.FactoryStyle.PURPLE
import dev.yoloforge.mobile.FactoryStyle.RED
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class IntentDirectActivityTest {
    @Test
    fun waitingSessionPrioritizesOnlyReceiptsOfItsOwnCommand() {
        val run =
            JSONObject(
                """{"id":"run","state":"accepted","agent_progress":{"phase":"waiting_input"}}"""
            )
        val rows = JSONArray("""[{"command_id":"other","state":"pending"}]""")
        val flow = IntentFlow(JSONObject().put("questions", rows))
        fun status() = flow.sessionStatus(run, discussion = true)
        assertEquals("In Bearbeitung", status())
        rows.put(JSONObject("""{"command_id":"run","state":"answered"}"""))
        assertEquals("Wird fortgesetzt", status())
        rows.put(JSONObject("""{"command_id":"run","state":"unknown"}"""))
        assertEquals("OpenCode prüft die Antwortzustellung", status())
        rows.put(JSONObject("""{"command_id":"run","state":"answer_queued"}"""))
        assertEquals("Antwort gespeichert – wartet auf OpenCode", status())
        rows.put(JSONObject("""{"command_id":"run","state":"pending"}"""))
        assertEquals("Braucht Antwort", status())
        run.getJSONObject("agent_progress").put("phase", "finalizing")
        assertEquals("Wird abgeschlossen", status())
    }

    @Test
    fun decisionAndCurrentTurnUseTheServerCommandBeforeTheRunRowArrives() {
        val direct = JSONObject("""{"current_command_id":"live","decision_pending":true}""")
        val state = JSONObject("""{"kind":"needs_input"}""")
        val snapshot =
            JSONObject(
                    """{"questions":[{"command_id":"live","state":"pending","external":{"kind":"permission"}}]}"""
                )
                .put("session_states", JSONObject().put("live", state))
        val flow = IntentFlow(snapshot)
        fun status() = flow.directActivity(direct, null, true, false).label
        assertEquals("Freigabe erforderlich", status())
        direct
            .put("decision_pending", false)
            .put("queue_wait", JSONObject().put("kind", "current_turn"))
        assertEquals("Freigabe erforderlich", status())
        state.put("kind", "recovering")
        assertEquals("Session wird wiederhergestellt", status())
        state.put("kind", "idle")
        assertEquals("Antwort wird vorbereitet …", status())
        direct.put("preparation_failed", true).getJSONObject("queue_wait").put("kind", "admission")
        assertEquals("Fehlgeschlagen", status())
    }

    @Test
    fun nativePromptQueueAcceptsFollowupsBeforeRunnerStarts() {
        val capability = "session-prompt-queue-v1"
        val runner =
            JSONObject().put("id", "runner").put("capabilities", JSONArray().put(capability))
        val run =
            JSONObject()
                .put("id", "run")
                .put("runner_id", "runner")
                .put("kind", "run_agent")
                .put(
                    "agent_spec",
                    JSONObject().put("role", "implementer").put("factory_handoff", true),
                )
        val snapshot =
            JSONObject()
                .put("server_capabilities", JSONArray().put(capability))
                .put("commands", JSONArray().put(run))
                .put("runners", JSONArray().put(runner))
        val flow = IntentFlow(snapshot)
        for (state in mutableListOf<String>("pending", "accepted")) {
            run.put("state", state)
            for (phase in mutableListOf<String>("", "starting", "running", "waiting_input")) {
                if (phase.isEmpty()) run.remove("agent_progress")
                else run.put("agent_progress", JSONObject().put("phase", phase))
                assertTrue(state + " " + phase, flow.nativePromptQueue(run))
            }
            for (phase in
                mutableListOf<String>(
                    "finalizing",
                    "succeeded",
                    "failed",
                    "interrupted",
                    "unknown",
                )) {
                run.put("agent_progress", JSONObject().put("phase", phase))
                assertFalse(flow.nativePromptQueue(run))
            }
        }
        run.put("state", "succeeded").put("agent_progress", JSONObject().put("phase", "running"))
        assertFalse(flow.nativePromptQueue(run))
        run.put("state", "accepted")
        runner.put("capabilities", JSONArray())
        assertFalse(flow.nativePromptQueue(run))
        runner.put("capabilities", JSONArray().put(capability))
        snapshot.put("server_capabilities", JSONArray())
        assertFalse(flow.nativePromptQueue(run))
    }

    @Test
    fun sharedServerStateDrivesEveryInteractiveRole() {
        val direct = JSONObject().put("state", "open").put("current_command_id", "turn")
        val run = JSONObject().put("id", "turn").put("state", "accepted").put("kind", "run_agent")
        val states = JSONObject()
        val flow = IntentFlow(JSONObject().put("session_states", states))
        val fixtures = JSONArray(SharedFixtures.read("interactive-session-states.json"))
        for (role in mutableListOf<String>("direct", "release-agent", "implementer")) {
            run.put("agent_spec", JSONObject().put("role", role))
            for (i in 0..<requireNotNull(fixtures).length()) {
                val fixture = requireNotNull(fixtures).getJSONObject(i)
                val state = fixture.getJSONObject("state")
                states.put("turn", state)
                val active = flow.directActivity(direct, run, true, false)
                assertNotEquals("Leerlauf", active.label)
                assertEquals(
                    "needs_input" == state.getString("kind"),
                    "Deine Antwort erforderlich" == active.label,
                )
                assertEquals(fixture.getString("de"), active.label)
                assertEquals(fixture.getBoolean("working"), active.working)
                if (fixture.has("color"))
                    assertEquals(
                        when (fixture.getString("color")) {
                            "amber" -> AMBER
                            "purple" -> PURPLE
                            "red" -> RED
                            "green" -> GREEN
                            "blue" -> BLUE
                            else -> throw AssertionError("Unexpected color")
                        },
                        active.color(),
                    )
            }
        }
    }

    @Test
    fun promptReceiptTransitionsRemainBlueAndActiveThroughStartingSummaries() {
        val direct = JSONObject().put("state", "open").put("current_command_id", "turn")
        val run = JSONObject().put("id", "turn").put("state", "accepted").put("kind", "run_agent")
        val states = JSONObject()
        val snapshot = JSONObject().put("session_states", states)
        val flow = IntentFlow(snapshot)
        for (role in mutableListOf<String>("direct", "release-agent", "implementer")) {
            run.put("agent_spec", JSONObject().put("role", role))
            val transitions =
                arrayOf<Array<String?>>(
                    arrayOf<String?>(
                        "starting",
                        "direct-start:send:",
                        "delivering",
                        "Antwort wird vorbereitet …",
                    ),
                    arrayOf<String?>(
                        "starting",
                        "Wartet auf Zustellung",
                        "delivering",
                        "Antwort wird vorbereitet …",
                    ),
                    arrayOf<String?>(
                        "starting",
                        "In Warteschlange",
                        "waiting_turn",
                        "Antwort wird vorbereitet …",
                    ),
                    arrayOf<String?>(
                        "running",
                        "OpenCode execution active",
                        "working",
                        "Antwort entsteht …",
                    ),
                )
            for (transition in transitions) {
                run.put(
                    "agent_progress",
                    JSONObject().put("phase", transition[0]).put("summary", transition[1]),
                )
                val working = true
                for (indexed in mutableListOf<Boolean>(false, true)) {
                    states.remove("turn")
                    if (indexed) states.put("turn", JSONObject().put("kind", transition[2]))
                    val activity = flow.directActivity(direct, run, true, false)
                    assertEquals(requireNotNull(transition)[3], activity.label)
                    assertEquals(working, activity.working)
                    assertEquals(
                        (if (working) FactoryStyle.BLUE else FactoryStyle.AMBER).toLong(),
                        activity.color().toLong(),
                    )
                }
            }
        }
    }

    @Test
    fun factoryAgentsAreReadOnlyButImplementerAndEngineerAreNot() {
        assertEquals("Integrator", IntentFlow.factoryAgentName("merger"))
        assertEquals("Orchestrator", IntentFlow.factoryAgentName("orchestrator-question"))
        assertEquals("Memorizer", IntentFlow.factoryAgentName("memorizer"))
        assertEquals("Supervisor", IntentFlow.factoryAgentName("supervisor"))
        assertEquals("Reviewer", IntentFlow.factoryAgentName("reviewer"))
        assertEquals("", IntentFlow.factoryAgentName("implementer"))
        assertEquals("", IntentFlow.factoryAgentName("engineer"))
        assertEquals("", IntentFlow.factoryAgentName("direct"))
        assertEquals("", IntentFlow.factoryAgentName("release-agent"))
    }

    @Test
    fun engineerUsesItsOwnQueueCapabilityAndKeepsItsName() {
        val direct = JSONObject().put("state", "open").put("release_agent", true)
        val snapshot = JSONObject()
        val flow = IntentFlow(snapshot)
        snapshot.put("server_capabilities", JSONArray().put("direct-prompt-queue-v1"))
        assertFalse(flow.directPromptQueue(direct))
        snapshot.getJSONArray("server_capabilities").put("engineer-prompt-queue-v1")
        assertTrue(IntentFlow(snapshot).directPromptQueue(direct))
        assertEquals("Projekt-Engineer", flow.directTitle(direct))
        assertFalse(IntentFlow(snapshot).directPromptQueue(direct.put("state", "archived")))
    }

    @Test
    fun directTitleUsesTheRootSessionAcrossTurnsAndWithoutACommandRow() {
        val titles = JSONObject()
        val flow = IntentFlow(JSONObject().put("session_titles", titles))
        val direct = JSONObject().put("current_command_id", "later-turn")
        assertEquals("Chat", flow.directTitle(direct))
        direct.put("root_command_id", "first-turn")
        titles
            .put("ses_factory_firstturn", "Factory first-turn")
            .put("ses_factory_laterturn", "Anderer Titel")
        assertEquals("Chat", flow.directTitle(direct))
        titles.put("ses_factory_firstturn", "Suche verbessern")
        assertEquals("Suche verbessern", flow.directTitle(direct))
        assertEquals("Suche verbessern", flow.directCaption(direct))
        direct.put("reference", "YOLO-abcdef")
        assertEquals("Suche verbessern: YOLO-abcdef", flow.directCaption(direct))
        titles.put("ses_factory_firstturn", "Bla blupp")
        assertEquals("Bla blupp: YOLO-abcdef", flow.directCaption(direct))
        titles.put("ses_factory_firstturn", "Suche verbessern")
        direct.put("state", "archived")
        assertEquals("Suche verbessern", flow.directTitle(direct))
        assertEquals("Suche verbessern: YOLO-abcdef", flow.directCaption(direct))
        direct.put("reference", " ")
        assertEquals("Suche verbessern", flow.directCaption(direct))
        direct.put("reference", "YOLO-abcdef")
        direct.put("release_agent", true)
        assertEquals("Projekt-Engineer", flow.directTitle(direct))
        assertEquals("Projekt-Engineer", flow.directCaption(direct))
    }

    @Test
    fun directActivityDistinguishesDeliveryWorkAndServerCompletion() {
        var flow = IntentFlow(JSONObject())
        val direct =
            JSONObject(
                "{\"state\":\"open\",\"root_command_id\":\"run\",\"current_command_id\":\"run\"}"
            )
        val run = JSONObject("{\"id\":\"run\",\"kind\":\"run_agent\",\"state\":\"pending\"}")
        run.put("agent_spec", JSONObject().put("role", "direct"))
        assertEquals(
            DirectActivity("Wird gesendet …", true),
            flow.directActivity(direct, run, true, true),
        )
        direct.remove("root_command_id")
        assertEquals(
            DirectActivity("Antwort wird vorbereitet …", true),
            flow.directActivity(direct, run, true, false),
        )
        run.put("kind", "prepare_workspace")
            .put("state", "accepted")
            .put(
                "agent_progress",
                JSONObject().put("phase", "starting").put("summary", "direct-start:worktree:"),
            )
        assertEquals(
            DirectActivity("Lege Worktree an", true),
            flow.directActivity(direct, run, true, false),
        )
        run.put("kind", "run_agent").put("state", "pending")
        direct.put("root_command_id", "run")
        assertEquals(
            DirectActivity("Antwort wird vorbereitet …", true),
            flow.directActivity(direct, run, true, false),
        )
        assertFalse(IntentFlow.directPromptReceived(run))
        assertEquals(
            DirectActivity("Antwort wird vorbereitet …", true),
            flow.directActivity(direct, null, true, false),
        )
        run.put("state", "accepted").remove("agent_progress")
        assertEquals(
            DirectActivity("Antwort wird vorbereitet …", true),
            flow.directActivity(direct, run, true, false),
        )
        for (summary in
            mutableListOf<String>(
                "OpenCode lädt den Skill-Katalog",
                "direct-start:new_step:Details",
            )) {
            run.put("agent_progress", JSONObject().put("phase", "starting").put("summary", summary))
            assertEquals(
                DirectActivity(summary, true),
                flow.directActivity(direct, run, true, false),
            )
        }
        run.put("state", "pending").put("agent_progress", JSONObject().put("phase", "starting"))
        for (detail in
            mutableListOf<String>(
                "Wartet auf den laufenden Auftrag in dieser Session",
                "Wartet auf die Workspace-Vorbereitung",
                "Wartet auf die Freigabe des Worktrees",
                "Wartet auf die Freigabe des Git-/Worktree-Zugriffs",
            )) {
            run.getJSONObject("agent_progress").put("summary", "direct-start:runner_wait:" + detail)
            val waiting = flow.directActivity(direct, run, true, false)
            assertEquals(DirectActivity(detail, false), waiting)
            assertEquals(FactoryStyle.AMBER.toLong(), waiting.color().toLong())
        }
        run.put("state", "accepted")
            .getJSONObject("agent_progress")
            .put("summary", "direct-start:mcp_wait:GitHub")
        assertEquals(
            DirectActivity("Warte auf MCP: GitHub", true),
            flow.directActivity(direct, run, true, false),
        )
        run.put("state", "accepted").put("agent_progress", JSONObject().put("phase", "running"))
        val idle =
            ConversationHistory.Message(
                "run",
                JSONObject("{\"type\":\"idle\",\"outcome\":\"succeeded\"}"),
                1,
                1,
            )
        val prompt = ConversationHistory.Message("run", JSONObject("{\"type\":\"user\"}"), 2, 2)
        assertFalse(
            ConversationHistory.currentTurnEnded(
                mutableListOf<ConversationHistory.Message>(idle),
                "other",
            )
        )
        assertFalse(
            ConversationHistory.currentTurnEnded(
                mutableListOf<ConversationHistory.Message>(prompt, idle),
                "run",
            )
        )
        val active = flow.directActivity(direct, run, true, false)
        assertEquals(DirectActivity("Antwort entsteht …", true), active)
        assertEquals(FactoryStyle.BLUE.toLong(), active.color().toLong())
        assertTrue(IntentFlow.directPromptReceived(run))
        run.getJSONObject("agent_progress").put("phase", "unknown")
        val waiting = flow.directActivity(direct, run, true, false)
        assertEquals(DirectActivity("Wartet auf Runner-Rückmeldung", false), waiting)
        assertEquals(FactoryStyle.AMBER.toLong(), waiting.color().toLong())
        flow.snapshot.put("runner_names", JSONObject().put("assigned", "Windows"))
        run.put("runner_id", "assigned")
        assertEquals(
            "Wartet auf Runner-Rückmeldung: Windows",
            flow.directActivity(direct, run, true, false).label,
        )
        run.getJSONObject("agent_progress").put("phase", "succeeded")
        assertEquals(DirectActivity("Fertig", false), flow.directActivity(direct, run, true, false))
        run.getJSONObject("agent_progress").put("phase", "waiting_input")
        val input = flow.directActivity(direct, run, true, false)
        assertEquals(DirectActivity("Deine Antwort erforderlich", false), input)
        flow =
            IntentFlow(
                JSONObject()
                    .put(
                        "questions",
                        JSONArray()
                            .put(
                                JSONObject()
                                    .put("id", "old-question")
                                    .put("command_id", "run")
                                    .put("state", "answered")
                            ),
                    )
            )
        assertEquals(input, flow.directActivity(direct, run, true, false))
        assertEquals(FactoryStyle.PURPLE.toLong(), input.color().toLong())
        direct.put("release_agent", true)
        run.getJSONObject("agent_progress").put("phase", "starting")
        assertTrue(flow.directActivity(direct, run, true, false).working)
        assertFalse(IntentFlow.directPromptReceived(run))
        run.getJSONObject("agent_progress").put("phase", "waiting_input")
        assertEquals(input, flow.directActivity(direct, run, true, false))
        run.put("state", "succeeded")
        val completed = flow.directActivity(direct, run, true, false)
        assertEquals(DirectActivity("Fertig", false), completed)
        assertEquals(FactoryStyle.GREEN.toLong(), completed.color().toLong())
        run.put("state", "failed")
        assertEquals(
            FactoryStyle.RED.toLong(),
            flow.directActivity(direct, run, true, false).color().toLong(),
        )
    }

    @Test
    fun directsIndicatorUsesProjectStatusInsteadOfTheCurrentPage() {
        val snapshot =
            JSONObject().put("server_capabilities", JSONArray().put("indexed-desktop-reads-v1"))
        val navigation = JSONObject().put("project_id", "demo").put("directs_attention", "working")
        val flow = IntentFlow(snapshot)
        assertEquals(
            IntentFlow.DirectsAttention.WORKING,
            flow.directsAttention("demo", true, navigation),
        )
        navigation.put("directs_attention", "needs_input")
        assertEquals(
            IntentFlow.DirectsAttention.NEEDS_INPUT,
            flow.directsAttention("demo", true, navigation),
        )
        navigation.put("directs_attention", "working_needs_input")
        assertEquals(
            IntentFlow.DirectsAttention.WORKING_NEEDS_INPUT,
            flow.directsAttention("demo", true, navigation),
        )
        assertEquals(
            FactoryStyle.PURPLE.toLong(),
            IntentFlow.DirectsAttention.WORKING_NEEDS_INPUT.color.toLong(),
        )
        assertEquals(
            R.drawable.ic_gear_six.toLong(),
            IntentFlow.DirectsAttention.WORKING_NEEDS_INPUT.icon.toLong(),
        )
        assertEquals(FactoryStyle.BLUE.toLong(), IntentFlow.DirectsAttention.IDLE.color.toLong())
        assertEquals(0, IntentFlow.DirectsAttention.IDLE.icon.toLong())
        assertEquals(
            IntentFlow.DirectsAttention.IDLE,
            flow.directsAttention("other", true, navigation),
        )
        assertEquals(
            IntentFlow.DirectsAttention.IDLE,
            flow.directsAttention("demo", false, navigation),
        )
        assertEquals(IntentFlow.DirectsAttention.IDLE, flow.directsAttention("demo", true, null))
    }

    @Test
    fun idleChatBadgeUsesUnfilteredProjectTotalAndYieldsToStatus() {
        val snapshot =
            JSONObject().put("server_capabilities", JSONArray().put("indexed-desktop-reads-v1"))
        val flow = IntentFlow(snapshot)
        val navigation =
            JSONObject()
                .put("project_id", "demo")
                .put("directs_attention", "idle")
                .put("directs_open", 42)
        assertEquals(42, flow.directsMenuCount("demo", true, navigation).toLong())
        assertEquals(0, flow.directsMenuCount("other", true, navigation).toLong())
        assertEquals(0, flow.directsMenuCount("demo", true, null).toLong())
        for (attention in arrayOf<String>("working", "needs_input", "working_needs_input")) {
            navigation.put("directs_attention", attention)
            assertEquals(0, flow.directsMenuCount("demo", true, navigation).toLong())
        }
        navigation.put("directs_attention", "idle").put("directs_open", 0)
        assertEquals(0, flow.directsMenuCount("demo", true, navigation).toLong())
        navigation.remove("directs_open")
        assertEquals(0, flow.directsMenuCount("demo", true, navigation).toLong())
    }

    @Test
    fun legacyChatBadgeExcludesArchivedEngineerAndOtherProjects() {
        val directs = JSONArray()
        directs.put(JSONObject().put("project_id", "demo").put("state", "open"))
        directs.put(JSONObject().put("project_id", "demo").put("state", "archived"))
        directs.put(
            JSONObject().put("project_id", "demo").put("state", "open").put("release_agent", true)
        )
        directs.put(JSONObject().put("project_id", "other").put("state", "open"))
        val flow = IntentFlow(JSONObject().put("directs", directs))
        assertEquals(1, flow.directsMenuCount("demo", true, null).toLong())
        assertEquals(0, flow.directsMenuCount("empty", true, null).toLong())
    }

    @Test
    fun completedDirectPreservesServerDecisionUntilItIsHandled() {
        val direct =
            JSONObject()
                .put("state", "open")
                .put("current_command_id", "turn")
                .put("decision_pending", true)
        val run = JSONObject().put("id", "turn").put("state", "succeeded")
        val flow = IntentFlow(JSONObject())
        assertEquals("Bereit", flow.directActivity(direct, run, true, false).label)
        direct.put("decision_pending", false)
        assertEquals("Fertig", flow.directActivity(direct, run, true, false).label)
        val empty = flow.directActivity(JSONObject().put("state", "open"), null, true, false)
        assertEquals("Neuer Chat", empty.label)
        assertEquals(FactoryStyle.MUTED, empty.color())
    }

    @Test
    fun directDecisionUpdatesMenuAndListWithoutOpeningTheChat() {
        val direct =
            JSONObject()
                .put("state", "open")
                .put("project_id", "demo")
                .put("current_command_id", "turn")
        val run = JSONObject().put("id", "turn").put("state", "succeeded")
        val snapshot =
            JSONObject()
                .put("directs", JSONArray().put(direct))
                .put("commands", JSONArray().put(run))
                .put("session_states", JSONObject().put("turn", JSONObject().put("kind", "idle")))
        val flow = IntentFlow(snapshot)
        for (pending in booleanArrayOf(false, true, false, true, false)) {
            direct.put("decision_pending", pending)
            val row = flow.directActivity(direct, run, true, false)
            assertEquals(if (pending) "Bereit" else "Fertig", row.label)
            assertEquals(if (pending) PURPLE else GREEN, row.color())
            assertEquals(
                if (pending) R.drawable.ic_chat_circle_text else R.drawable.ic_check_circle,
                FactoryStyle.labeledStatusIcon(row.label, row.color()),
            )
            assertFalse(row.working)
            assertEquals(
                if (pending) IntentFlow.DirectsAttention.NEEDS_INPUT
                else IntentFlow.DirectsAttention.IDLE,
                flow.directsAttention("demo", true, null),
            )
            snapshot.put("server_capabilities", JSONArray().put("indexed-desktop-reads-v1"))
            val navigation =
                JSONObject()
                    .put("project_id", "demo")
                    .put("directs_attention", if (pending) "needs_input" else "idle")
            assertEquals(
                if (pending) IntentFlow.DirectsAttention.NEEDS_INPUT
                else IntentFlow.DirectsAttention.IDLE,
                flow.directsAttention("demo", true, navigation),
            )
            snapshot.remove("server_capabilities")
        }
        assertEquals(R.drawable.ic_chat_circle_text, IntentFlow.DirectsAttention.NEEDS_INPUT.icon)
        assertEquals("Bereit", IntentFlow.DirectsAttention.NEEDS_INPUT.hint)
    }

    @Test
    fun legacyDirectsIndicatorKeepsWorkVisibleWithIdleChatsAndQuestions() {
        val running =
            JSONObject(
                "{\"id\":\"running\",\"project_id\":\"demo\",\"state\":\"open\",\"current_command_id\":\"loading\"}"
            )
        val idle = JSONObject("{\"id\":\"idle\",\"project_id\":\"demo\",\"state\":\"open\"}")
        val question =
            JSONObject(
                "{\"id\":\"question\",\"project_id\":\"demo\",\"state\":\"open\",\"current_command_id\":\"waiting\"}"
            )
        val directs = JSONArray().put(idle).put(running)
        val snapshot =
            JSONObject()
                .put("directs", directs)
                .put(
                    "commands",
                    JSONArray()
                        .put(
                            JSONObject(
                                "{\"id\":\"waiting\",\"kind\":\"run_agent\",\"state\":\"accepted\",\"agent_progress\":{\"phase\":\"waiting_input\"}}"
                            )
                        ),
                )
        assertEquals(
            IntentFlow.DirectsAttention.WORKING,
            IntentFlow(snapshot).directsAttention("demo", true, null),
        )
        directs.put(question)
        assertEquals(
            IntentFlow.DirectsAttention.WORKING_NEEDS_INPUT,
            IntentFlow(snapshot).directsAttention("demo", true, null),
        )
        snapshot.put("directs", JSONArray().put(idle).put(question))
        assertEquals(
            IntentFlow.DirectsAttention.NEEDS_INPUT,
            IntentFlow(snapshot).directsAttention("demo", true, null),
        )
        snapshot.put("directs", JSONArray().put(idle))
        assertEquals(
            IntentFlow.DirectsAttention.IDLE,
            IntentFlow(snapshot).directsAttention("demo", true, null),
        )
    }

    @Test
    fun directsIndicatorKeepsInputVisibleWhenNavigationOnlyContainsCounts() {
        val question =
            JSONObject(
                "{\"id\":\"question\",\"project_id\":\"demo\",\"state\":\"open\",\"current_command_id\":\"waiting\"}"
            )
        val snapshot =
            JSONObject()
                .put("directs", JSONArray().put(question))
                .put(
                    "commands",
                    JSONArray()
                        .put(
                            JSONObject(
                                "{\"id\":\"waiting\",\"kind\":\"run_agent\",\"state\":\"accepted\",\"agent_progress\":{\"phase\":\"waiting_input\"}}"
                            )
                        ),
                )
        val navigation =
            JSONObject()
                .put("project_id", "demo")
                .put("working_agents", 0)
                .put("activity_working", 0)
        val attention = IntentFlow(snapshot).directsAttention("demo", true, navigation)
        assertEquals(IntentFlow.DirectsAttention.NEEDS_INPUT, attention)
        assertEquals(FactoryStyle.PURPLE.toLong(), attention.color.toLong())
        assertEquals(R.drawable.ic_chat_circle_text.toLong(), attention.icon.toLong())
        assertNotEquals(0, attention.icon.toLong())
        assertEquals(
            IntentFlow.DirectsAttention.NEEDS_INPUT,
            IntentFlow(snapshot)
                .directsAttention(
                    "demo",
                    true,
                    navigation.put("directs_attention", JSONObject.NULL),
                ),
        )
        assertEquals(
            IntentFlow.DirectsAttention.IDLE,
            IntentFlow(snapshot).directsAttention("other", true, navigation),
        )
        assertEquals(
            IntentFlow.DirectsAttention.IDLE,
            IntentFlow(snapshot).directsAttention("demo", false, navigation),
        )
        navigation.put("directs_attention", "idle")
        assertEquals(
            IntentFlow.DirectsAttention.IDLE,
            IntentFlow(snapshot).directsAttention("demo", true, navigation),
        )
        navigation.remove("directs_attention")
        snapshot.put("server_capabilities", JSONArray().put("indexed-desktop-reads-v1"))
        assertEquals(
            IntentFlow.DirectsAttention.IDLE,
            IntentFlow(snapshot).directsAttention("demo", true, navigation),
        )
    }

    @Test
    fun legacyDirectClosePreparationDoesNotOverrideSessionStatus() {
        val flow = IntentFlow(JSONObject())
        val direct =
            JSONObject(
                "{\"state\":\"archiving\",\"root_command_id\":\"run\",\"current_command_id\":\"run\"}"
            )
        val run = JSONObject("{\"id\":\"run\",\"kind\":\"run_agent\",\"state\":\"succeeded\"}")
        assertTrue(IntentFlow.directOpen(direct))
        assertEquals(DirectActivity("Fertig", false), flow.directActivity(direct, run, true, false))
        direct.put("state", "archived")
        assertFalse(IntentFlow.directOpen(direct))
        assertEquals(
            DirectActivity("Archiviert", false),
            flow.directActivity(direct, run, true, false),
        )
    }

    @Test
    fun durableDirectQueueWorksBeforeTheNativeSessionExists() {
        val direct = JSONObject("{\"state\":\"open\",\"current_command_id\":\"prepare\"}")
        val legacy = IntentFlow(JSONObject())
        val current =
            IntentFlow(JSONObject("{\"server_capabilities\":[\"direct-prompt-queue-v1\"]}"))
        assertFalse(legacy.directPromptQueue(direct))
        assertTrue(current.directPromptQueue(direct))
        direct.put("release_agent", true)
        assertFalse(current.directPromptQueue(direct))
        direct.put("release_agent", false).put("state", "archived")
        assertFalse(current.directPromptQueue(direct))
    }
}
