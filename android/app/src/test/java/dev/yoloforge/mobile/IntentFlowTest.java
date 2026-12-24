package dev.yoloforge.mobile;

import org.json.JSONArray;
import org.json.JSONObject;
import org.junit.Test;
import java.util.ArrayList;
import java.util.List;
import static org.junit.Assert.*;
import static dev.yoloforge.mobile.FactoryStyle.*;

/** Stateless tests of the real mobile projection, without services or an emulator. */
public final class IntentFlowTest {
    @Test public void durableRunnerNameDoesNotDependOnPresenceOrInventConnectionState() throws Exception {
        var snapshot=new JSONObject().put("runner_names",new JSONObject().put("windows","Windows"))
            .put("runners",new JSONArray());
        var flow=new IntentFlow(snapshot);
        assertEquals("Windows",flow.runnerName("windows"));
        assertNull(flow.runnerName("missing"));
        assertEquals(0,snapshot.getJSONArray("runners").length());
        snapshot.getJSONArray("runners").put(new JSONObject().put("id","laptop").put("name","Laptop"));
        assertEquals("Laptop",new IntentFlow(snapshot).runnerName("laptop"));
    }

    @Test public void unreachablePublicationRunnerHasShortPillAndFullBlocker() throws Exception {
        var source=new JSONObject().put("id","source").put("stream_id","stream")
            .put("kind","run_agent").put("state","succeeded").put("runner_id","old")
            .put("agent_spec",new JSONObject().put("role","implementer"));
        var merger=new JSONObject().put("id","merge").put("stream_id","stream")
            .put("kind","run_agent").put("state","accepted").put("runner_id","windows")
            .put("agent_spec",new JSONObject().put("role","merger").put("prompt","factory_direct_merge=source"));
        var runner=new JSONObject().put("id","windows").put("name","Windows").put("connection","unreachable");
        var ticket=new JSONObject().put("id","ticket").put("status","integration_queued").put("execution_command","merge");
        var snapshot=new JSONObject().put("commands",new JSONArray().put(source).put(merger))
            .put("runners",new JSONArray().put(runner));
        var flow=new IntentFlow(snapshot);
        assertSame(source,flow.currentRun(ticket));
        assertSame(runner,flow.waitingRunner(ticket));
        assertEquals("Wartet auf Runner",flow.status(ticket));
        assertEquals("Wartet auf Runner „Windows“ – nicht erreichbar. Review freigegeben; Integration ausstehend.",
            flow.statusDescription(ticket));
        assertEquals(IntentFlow.VALIDATION,flow.stage(ticket));
        assertEquals("integration_queued",ticket.getString("status"));
        source.put("state","accepted");
        assertSame("A reused source session does not own the publication's placement",runner,flow.waitingRunner(ticket));
        source.put("state","succeeded");
        runner.put("connection","online");
        assertNull(flow.waitingRunner(ticket));
        assertEquals("Wartet auf Integration",flow.status(ticket));
        runner.put("connection","unreachable");
        for(var status:List.of("internal_failure","implementation_needs_reply","waiting_acceptance","cancelled")){
            ticket.put("status",status);
            assertNull(flow.waitingRunner(ticket));
            assertEquals(IntentFlow.state(ticket).label(true),flow.status(ticket));
        }
        ticket.put("status","integration_queued");
        merger.put("state","succeeded");
        assertNull(flow.waitingRunner(ticket));
    }

    @Test public void acceptedPromptStaysActiveUntilItsExecutionIsObserved() throws Exception {
        var direct=new JSONObject().put("state","open").put("current_command_id","old");
        var run=new JSONObject().put("id","old").put("kind","run_agent").put("state","succeeded");
        var flow=new IntentFlow(new JSONObject());
        var ready=flow.directActivity(direct,run,true,false,true);
        assertEquals("Bereit",ready.label());
        assertEquals(GREEN,ready.color());
        var accepted=IntentFlow.acceptedPromptActivity(ready,true);
        assertEquals("Antwort wird vorbereitet …",accepted.label());
        assertTrue(accepted.working());
        assertEquals(BLUE,accepted.color());
        assertEquals(ready,IntentFlow.acceptedPromptActivity(ready,false));
        for(var blocked:List.of(
            new IntentFlow.DirectActivity("Deine Antwort erforderlich",false),
            new IntentFlow.DirectActivity("Freigabe erforderlich",false),
            new IntentFlow.DirectActivity("Warte auf Runner-Verbindung …",false),
            new IntentFlow.DirectActivity("Konkreter Fehler",false,true))){
            assertEquals(blocked,IntentFlow.acceptedPromptActivity(blocked,true));
            assertFalse(blocked.working());
        }
        assertEquals(PURPLE,new IntentFlow.DirectActivity("Freigabe erforderlich",false).color());
        assertEquals(AMBER,new IntentFlow.DirectActivity("Warte auf Runner-Verbindung …",false).color());
        run.put("state","accepted").put("agent_progress",new JSONObject().put("phase","running"));
        var active=flow.directActivity(direct,run,true,false,false);
        assertEquals("Antwort entsteht …",active.label());
        assertTrue(active.working());
        assertEquals("Loading transcript completion must not change live activity",
            active,flow.directActivity(direct,run,true,false,true,"failed"));
        assertEquals(active,IntentFlow.acceptedPromptActivity(active,true));
    }

    @Test public void connectionWaitAndApprovalRemainDistinctFromNormalResponseWork() throws Exception {
        var direct=new JSONObject().put("state","open").put("current_command_id","turn");
        var run=new JSONObject().put("id","turn").put("runner_id","runner")
            .put("state","accepted").put("kind","run_agent");
        var runner=new JSONObject().put("id","runner").put("connection","unreachable");
        var state=new JSONObject().put("kind","working");
        var question=new JSONObject().put("command_id","turn").put("state","pending")
            .put("external",new JSONObject().put("kind","permission").put("payload",new JSONObject()));
        var snapshot=new JSONObject().put("runners",new JSONArray().put(runner))
            .put("session_states",new JSONObject().put("turn",state))
            .put("questions",new JSONArray());
        var flow=new IntentFlow(snapshot);
        var waiting=flow.directActivity(direct,run,true,false,false);
        assertEquals("Warte auf Runner-Verbindung …",waiting.label());
        assertEquals(AMBER,waiting.color());
        assertFalse(waiting.working());
        snapshot.getJSONArray("questions").put(question);
        state.put("kind","needs_input");
        var approval=flow.directActivity(direct,run,true,false,false);
        assertEquals("Freigabe erforderlich",approval.label());
        assertEquals(PURPLE,approval.color());
        assertFalse(approval.working());
        question.getJSONObject("external").put("kind","form");
        assertEquals("Deine Antwort erforderlich",flow.directActivity(direct,run,true,false,false).label());
    }

    @Test public void acceptanceNeverExposesOverviewActivityButKeepsTheSession() throws Exception {
        JSONObject run=new JSONObject().put("id","run").put("kind","run_agent").put("state","accepted")
            .put("agent_spec",new JSONObject().put("role","implementer"));
        JSONObject ticket=new JSONObject().put("execution_command","run").put("status","in_progress");
        IntentFlow flow=new IntentFlow(new JSONObject().put("commands",new JSONArray().put(run)));
        assertSame(run,flow.overviewActivityRun(ticket));
        for(String status:List.of("waiting_acceptance","target_main_confirmed")){
            ticket.put("status",status);
            assertSame(run,flow.currentRun(ticket));
            assertNull(flow.overviewActivityRun(ticket));
        }
    }

    @Test public void overviewUsesIntegrationActivityInsteadOfThePreviousImplementer() throws Exception {
        var implementer=new JSONObject().put("id","implementer").put("kind","run_agent");
        var merger=new JSONObject().put("id","merger").put("kind","run_agent");
        var ticket=new JSONObject().put("id","ticket").put("status","integration_agent_merge")
            .put("execution_command","implementer");
        var activity=new JSONObject().put("command","merger")
            .put("git_commands",new JSONArray().put("git status"));
        var snapshot=new JSONObject().put("commands",new JSONArray().put(implementer).put(merger))
            .put("intent_integration_activity",new JSONObject().put("ticket",activity));
        var flow=new IntentFlow(snapshot);
        assertSame(merger,flow.overviewActivityRun(ticket));
        assertTrue(flow.overviewGitCommands(ticket).isEmpty());
        activity.put("command","missing");
        assertNull(flow.overviewActivityRun(ticket));
        activity.put("command",JSONObject.NULL).put("git_commands",new JSONArray()
            .put("old").put("git status").put("").put("git merge").put("git diff").put(" "));
        assertNull(flow.overviewActivityRun(ticket));
        assertEquals(List.of("git status","git merge","git diff"),flow.overviewGitCommands(ticket));
        for(String status:List.of("waiting_acceptance","target_main_confirmed")){
            ticket.put("status",status);
            assertNull(flow.overviewActivityRun(ticket));
            assertTrue(flow.overviewGitCommands(ticket).isEmpty());
        }
        ticket.put("status","in_progress");
        snapshot.remove("intent_integration_activity");
        assertSame(implementer,flow.overviewActivityRun(ticket));
        assertTrue(flow.overviewGitCommands(ticket).isEmpty());
    }

    @Test public void nativePromptQueueAcceptsFollowupsBeforeRunnerStarts() throws Exception {
        String capability="session-prompt-queue-v1";
        JSONObject runner=new JSONObject().put("id","runner").put("capabilities",new JSONArray().put(capability));
        JSONObject run=new JSONObject().put("id","run").put("runner_id","runner").put("kind","run_agent")
            .put("agent_spec",new JSONObject().put("role","implementer").put("factory_handoff",true));
        JSONObject snapshot=new JSONObject().put("server_capabilities",new JSONArray().put(capability))
            .put("commands",new JSONArray().put(run)).put("runners",new JSONArray().put(runner));
        IntentFlow flow=new IntentFlow(snapshot);
        for(String state:List.of("pending","accepted")){
            run.put("state",state);
            for(String phase:List.of("","starting","running","waiting_input")){
                if(phase.isEmpty())run.remove("agent_progress");
                else run.put("agent_progress",new JSONObject().put("phase",phase));
                assertTrue(state+" "+phase,flow.nativePromptQueue(run));
            }
            for(String phase:List.of("finalizing","succeeded","failed","interrupted","unknown")){
                run.put("agent_progress",new JSONObject().put("phase",phase));
                assertFalse(flow.nativePromptQueue(run));
            }
        }
        run.put("state","succeeded").put("agent_progress",new JSONObject().put("phase","running"));
        assertFalse(flow.nativePromptQueue(run));
        run.put("state","accepted");
        runner.put("capabilities",new JSONArray());
        assertFalse(flow.nativePromptQueue(run));
        runner.put("capabilities",new JSONArray().put(capability));
        snapshot.put("server_capabilities",new JSONArray());
        assertFalse(flow.nativePromptQueue(run));
    }

    @Test public void queueWaitOutranksNativeIdleAndExposesRetryDetails() throws Exception {
        IntentFlow flow=new IntentFlow(new JSONObject());
        JSONObject direct=new JSONObject().put("state","open").put("current_command_id","turn").put("release_agent",true);
        JSONObject run=new JSONObject().put("state","succeeded").put("kind","run_agent");
        for(String kind:List.of("publication","admission","current_turn","paused","retry")){
            direct.put("queue_wait",new JSONObject().put("kind",kind).put("detail","Git fetch failed"));
            String label=switch(kind){
                case "publication" -> "Wartet auf Git-Übernahme";
                case "admission","current_turn" -> "Antwort wird vorbereitet …";
                case "paused" -> "Projekt pausiert";
                default -> "Automatischer Wiederholungsversuch: Git fetch failed";
            };
            for(boolean ended:List.of(false,true)){
                var result=flow.directActivity(direct,run,true,false,ended);
                assertEquals(label,result.label());
                boolean working=List.of("admission","current_turn").contains(kind);
                assertEquals(working,result.working());
                assertEquals(working?FactoryStyle.BLUE:"retry".equals(kind)?FactoryStyle.RED:FactoryStyle.AMBER,result.color());
            }
        }
        direct.remove("queue_wait");
        assertEquals("Bereit",flow.directActivity(direct,run,true,false,true).label());
        direct.put("state","archived").put("queue_wait",new JSONObject().put("kind","publication"));
        assertEquals("Archiviert",flow.directActivity(direct,run,true,false,true).label());
    }

    @Test public void sharedServerStateOutranksNativeIdleForEveryInteractiveRole() throws Exception {
        JSONObject direct=new JSONObject().put("state","open").put("current_command_id","turn");
        JSONObject run=new JSONObject().put("id","turn").put("state","accepted").put("kind","run_agent");
        JSONObject states=new JSONObject();
        IntentFlow flow=new IntentFlow(new JSONObject().put("session_states",states));
        JSONArray fixtures;
        try(var stream=getClass().getResourceAsStream("/interactive-session-states.json")){
            assertNotNull(stream);
            fixtures=new JSONArray(new String(stream.readAllBytes(),java.nio.charset.StandardCharsets.UTF_8));
        }
        for(String role:List.of("direct","release-agent","implementer")){
            run.put("agent_spec",new JSONObject().put("role",role));
            for(int i=0;i<fixtures.length();i++){
                JSONObject fixture=fixtures.getJSONObject(i);
                JSONObject state=fixture.getJSONObject("state");
                states.put("turn",state);
                var active=flow.directActivity(direct,run,true,false,false);
                var nativeIdle=flow.directActivity(direct,run,true,false,true);
                assertEquals(active,nativeIdle);
                assertEquals("A delayed native outcome cannot replace the server's current turn",
                    active,flow.directActivity(direct,run,true,false,true,"failed"));
                assertNotEquals("Leerlauf",active.label());
                assertEquals("needs_input".equals(state.getString("kind")),"Deine Antwort erforderlich".equals(active.label()));
                assertEquals(fixture.getString("de"),active.label());
                assertEquals(fixture.getBoolean("working"),active.working());
                if(fixture.has("color"))assertEquals(switch(fixture.getString("color")){
                    case "amber" -> AMBER; case "purple" -> PURPLE; case "red" -> RED;
                    case "green" -> GREEN; case "blue" -> BLUE; default -> throw new AssertionError("Unexpected color");
                },active.color());
            }
        }
    }

    @Test public void promptReceiptTransitionsRemainBlueAndActiveThroughStartingSummaries() throws Exception {
        JSONObject direct=new JSONObject().put("state","open").put("current_command_id","turn");
        JSONObject run=new JSONObject().put("id","turn").put("state","accepted").put("kind","run_agent");
        JSONObject states=new JSONObject();
        JSONObject snapshot=new JSONObject().put("session_states",states);
        IntentFlow flow=new IntentFlow(snapshot);
        for(String role:List.of("direct","release-agent","implementer")){
            run.put("agent_spec",new JSONObject().put("role",role));
            String[][] transitions={
                {"starting","direct-start:send:","delivering","Antwort wird vorbereitet …"},
                {"starting","Wartet auf Zustellung","delivering","Antwort wird vorbereitet …"},
                {"starting","In Warteschlange","waiting_turn","Antwort wird vorbereitet …"},
                {"running","OpenCode execution active","working","Antwort entsteht …"}
            };
            for(String[] transition:transitions){
                run.put("agent_progress",new JSONObject().put("phase",transition[0]).put("summary",transition[1]));
                boolean working=true;
                for(boolean indexed:List.of(false,true)){
                    states.remove("turn");
                    if(indexed)states.put("turn",new JSONObject().put("kind",transition[2]));
                    var activity=flow.directActivity(direct,run,true,false,false);
                    assertEquals(transition[3],activity.label());
                    assertEquals(working,activity.working());
                    assertEquals(working?FactoryStyle.BLUE:FactoryStyle.AMBER,activity.color());
                }
            }
        }
    }

    @Test public void legacyPausedIntentsWaitForAutomaticReleaseWithoutManualActions() {
        for(IntentState state:List.of(IntentState.ExecutionPaused,IntentState.ValidationPaused)){
            assertFalse(state.permits("resume"));
            assertFalse(state.permits("pause"));
            assertEquals("technical",state.pillStatus());
        }
    }

    @Test public void actualFailuresAreRedAndTheirTooltipKeepsTheConcreteCause() throws Exception {
        IntentFlow flow=new IntentFlow(new JSONObject());
        for(IntentState state:List.of(IntentState.McpProblem,IntentState.ModelProblem,
                IntentState.RunnerIncompatible,IntentState.StorageFull,IntentState.PermissionDenied,
                IntentState.InternalFailure,IntentState.ValidationGitFailure)){
            JSONObject ticket=new JSONObject().put("status",state.code)
                .put("routing_note","Konkreter Fehler: Zugriff auf /work wurde verweigert.");
            assertEquals(RED,IntentFlow.intentColor(ticket));
            assertEquals("Konkreter Fehler: Zugriff auf /work wurde verweigert.",flow.statusDescription(ticket));
            ticket.remove("routing_note");
            assertFalse(flow.statusDescription(ticket).isBlank());
            assertFalse(state.explanation(false).isBlank());
        }
        JSONObject completed=new JSONObject().put("status","waiting_acceptance")
            .put("routing_note","Alter Fehler darf die Abnahme nicht erklären.");
        assertEquals(IntentState.WaitingAcceptance.explanation(true),flow.statusDescription(completed));
        assertEquals(PURPLE,IntentFlow.intentColor(completed));
    }

    @Test public void runnerChangeIsAllowedOnlyBeforeExecutionAndSessionOwnership() {
        for(IntentState state:List.of(IntentState.RunnerIncompatible,IntentState.RunnerUnavailable,
                IntentState.WaitingRunner,IntentState.ModelProblem,IntentState.McpProblem)){
            assertTrue(state.allowsRunnerReassignment(false,false));
            assertFalse(state.allowsRunnerReassignment(true,false));
            assertFalse(state.allowsRunnerReassignment(false,true));
        }
    }
    @Test public void fixedRunnerIsShownDuringOrchestrationWithoutHidingActualExecution() throws Exception {
        IntentFlow flow=new IntentFlow(new JSONObject("""
            {"streams":[{"id":"stream","runner_id":"actual"}]}
            """));
        JSONObject ticket=new JSONObject().put("requested_runner","selected");
        JSONObject assigned=new JSONObject().put("runner_id","actual").put("stream_id","stream");
        for(String status:List.of("backlog","dispatching","waiting_runner")){
            ticket.put("status",status);
            assertEquals("selected",flow.cardRunnerId(ticket,assigned));
            assertEquals("selected",flow.cardRunnerId(ticket,null));
        }
        ticket.put("status","in_progress");
        assertEquals("actual",flow.cardRunnerId(ticket,assigned));
        assigned.remove("runner_id");
        assertEquals("actual",flow.cardRunnerId(ticket,assigned));
        assertEquals("selected",flow.cardRunnerId(ticket,null));
        ticket.put("status","dispatching").remove("requested_runner");
        assertEquals("actual",flow.cardRunnerId(ticket,assigned));
        assertEquals("",flow.cardRunnerId(ticket,null));
    }

    @Test public void intentDeletionIsAvailableInEveryStateIncludingActiveSessions() throws Exception {
        IntentFlow flow=new IntentFlow(new JSONObject()
            .put("server_capabilities",new JSONArray().put("delete-intent-v2")));
        for(IntentState state:IntentState.values()){
            JSONObject ticket=new JSONObject().put("id","intent").put("status",state.code)
                .put("execution_command","running-command");
            assertNull(state.code,flow.deleteBlocker(ticket,true,null));
            assertEquals("Keine Verbindung zur Factory.",flow.deleteBlocker(ticket,false,null));
            assertEquals("Auftrag wird abgeglichen.",flow.deleteBlocker(ticket,true,"Auftrag wird abgeglichen."));
        }
        assertNotNull(flow.deleteBlocker(null,true,null));
        assertNotNull(new IntentFlow(new JSONObject()).deleteBlocker(
            new JSONObject().put("status","in_progress"),true,null));
    }

    @Test public void phaseRefreshRestoresImplementerWithoutDroppingOlderRuns() throws Exception {
        JSONObject ticket=new JSONObject("""
            {"id":"intent","project_id":"project","status":"waiting_acceptance","execution_command":"merge"}
            """);
        JSONObject cached=new JSONObject("""
            {"intent":{"id":"intent"},"commands":[
                {"id":"merge","kind":"run_agent","state":"succeeded","stream_id":"stream",
                 "agent_spec":{"role":"merger"}}],
             "streams":[{"id":"stream","project_id":"project","ticket_ids":["intent"]}]}
            """);
        JSONObject latest=new JSONObject("""
            {"commands":[{"id":"work","kind":"run_agent","state":"succeeded","stream_id":"stream",
              "agent_spec":{"role":"implementer"}}]}
            """);
        JSONObject context=IntentSessionContext.refreshPhases(cached,latest);
        JSONObject snapshot=new JSONObject();
        IntentSessionContext.apply(snapshot,context,true);
        IntentFlow flow=new IntentFlow(snapshot);
        assertNotNull(flow.find("commands","merge"));
        assertNotNull(flow.find("commands","work"));
        assertTrue(flow.phaseTabs(ticket).stream().anyMatch(tab->tab.phase()==IntentFlow.RunPhase.IMPLEMENTER));
        assertEquals(1,cached.getJSONArray("commands").length());
    }

    @Test public void valueGrantsUseCurrentAgentNames(){
        String[][] names={
            {"implementer","Implementer"},{"reviewer","Reviewer"},{"merger","Integrator"},
            {"integrator","Integrator"},{"direct","Chat"},{"release-agent","Projekt-Engineer"},
            {"supervisor","Supervisor"},{"orchestrator","Orchestrator"},
            {"orchestrator-question","Orchestrator"},{"orchestrator-memory","Memorizer"},
            {"memorizer","Memorizer"},{"future-role","future-role"}
        };
        for(String[] pair:names)assertEquals(pair[0],pair[1],IntentFlow.valueAgentName(pair[0]));
    }

    @Test public void intentMilestonesFollowCurrentWorkAndStopWhileWaiting() throws Exception {
        IntentFlow flow=new IntentFlow(new JSONObject("""
            {"commands":[{"id":"git","state":"accepted","agent_spec":{"role":"merger"}}]}
            """));
        JSONObject ticket=new JSONObject();
        IntentState[] states={IntentState.Draft,IntentState.Backlog,IntentState.InProgress,
            IntentState.ValidationQueued,IntentState.Validating,IntentState.ReworkQueued,
            IntentState.IntegrationQueued,IntentState.TargetMainPending,IntentState.WaitingAcceptance,
            IntentState.TargetMainConfirmed,IntentState.Accepted};
        int[] completed={0,1,1,2,2,1,3,3,4,4,5};
        boolean[] working={false,false,true,false,true,false,false,true,false,false,false};
        for(int i=0;i<states.length;i++){
            ticket.put("status",states[i].code);
            assertEquals(states[i].code,completed[i],states[i].completedMilestones);
            assertEquals(states[i].code,working[i],flow.milestoneWorking(ticket));
        }
        ticket.put("status",IntentState.IntegrationQueued.code).put("execution_command","git");
        assertFalse("A queued Intent must not animate from a stale accepted command",flow.milestoneWorking(ticket));
    }

    @Test public void intentMilestonesUseBlueOnlyForTheActiveStep(){
        for(IntentState state:new IntentState[]{IntentState.InProgress,IntentState.Validating,
                IntentState.IntegrationQueued,IntentState.TargetMainPending}){
            for(int step=0;step<5;step++){
                int expected=step<state.completedMilestones?GREEN:
                    step==state.completedMilestones?BLUE:0xff808080;
                assertEquals(state.code,expected,IntentFlow.milestoneStatus(state,true,step).color);
            }
        }
    }

    @Test public void intentMilestonesHighlightOnlyTheStepThatNeedsInput(){
        IntentState[] states={IntentState.DispatchBlocked,IntentState.ImplementationNeedsReply,
            IntentState.ValidationNeedsReply,IntentState.MergerExhausted,IntentState.WaitingAcceptance,
            IntentState.TargetMainConfirmed,IntentState.Accepted,IntentState.ImplementationWaitingRunner,
            IntentState.ValidationQueued};
        int[] input={0,1,2,3,4,4,-1,-1,-1};
        for(int i=0;i<states.length;i++)for(int step=0;step<5;step++){
            int expected=step==input[i]?PURPLE:step<states[i].completedMilestones?GREEN:0xff808080;
            assertEquals(states[i].code,expected,IntentFlow.milestoneStatus(states[i],false,step).color);
        }
        assertEquals(IntentFlow.MilestoneStatus.INPUT,
            IntentFlow.milestoneStatus(IntentState.ImplementationNeedsReply,true,1));
        assertEquals(IntentFlow.MilestoneStatus.NOT_NEEDED,
            IntentFlow.milestoneStatus(IntentState.WaitingAcceptance,false,3));
        assertEquals(IntentFlow.MilestoneStatus.WORKING,
            IntentFlow.milestoneStatus(IntentState.InProgress,true,1));
    }

    @Test public void factoryAgentsAreReadOnlyButImplementerAndEngineerAreNot(){
        assertEquals("Integrator",IntentFlow.factoryAgentName("merger"));
        assertEquals("Orchestrator",IntentFlow.factoryAgentName("orchestrator-question"));
        assertEquals("Memorizer",IntentFlow.factoryAgentName("memorizer"));
        assertEquals("Supervisor",IntentFlow.factoryAgentName("supervisor"));
        assertEquals("Reviewer",IntentFlow.factoryAgentName("reviewer"));
        assertEquals("",IntentFlow.factoryAgentName("implementer"));
        assertEquals("",IntentFlow.factoryAgentName("engineer"));
        assertEquals("",IntentFlow.factoryAgentName("direct"));
        assertEquals("",IntentFlow.factoryAgentName("release-agent"));
    }
    @Test public void intentContextPreservesQuestionDetailsUnlessSnapshotIsNewer() throws Exception {
        JSONObject context=new JSONObject("""
            {"questions":[{"id":"answer","revision":4,"state":"answered",
                "external":{"kind":"form","payload":{"fields":[]}}}]}
            """);
        JSONObject snapshot=new JSONObject("""
            {"questions":[{"id":"answer","revision":4,"state":"answered",
                "external":{"kind":"form","payload":{"questions":[]}}}]}
            """);
        JSONObject header=snapshot.getJSONArray("questions").getJSONObject(0);
        IntentSessionContext.apply(snapshot,context,true);
        assertFalse(ConversationQuestions.metadata(new IntentFlow(snapshot).find("questions","answer")));
        snapshot.put("questions",new JSONArray().put(header.put("revision",5)));
        IntentSessionContext.apply(snapshot,context,true);
        JSONObject selected=new IntentFlow(snapshot).find("questions","answer");
        assertEquals(5,selected.getLong("revision"));
        assertTrue(ConversationQuestions.metadata(selected));
    }

    @Test public void engineerUsesItsOwnQueueCapabilityAndKeepsItsName() throws Exception {
        JSONObject direct=new JSONObject().put("state","open").put("release_agent",true);
        JSONObject snapshot=new JSONObject();
        IntentFlow flow=new IntentFlow(snapshot);
        snapshot.put("server_capabilities",new JSONArray().put("direct-prompt-queue-v1"));
        assertFalse(flow.directPromptQueue(direct));
        snapshot.getJSONArray("server_capabilities").put("engineer-prompt-queue-v1");
        assertTrue(new IntentFlow(snapshot).directPromptQueue(direct));
        assertEquals("Projekt-Engineer",flow.directTitle(direct));
        assertFalse(new IntentFlow(snapshot).directPromptQueue(direct.put("state","archived")));
    }

    @Test public void intentPhaseTabsKeepEveryAgentWhenCommandsDisappear() throws Exception {
        JSONObject ticket=new JSONObject("{\"id\":\"intent\",\"status\":\"ready\",\"execution_command\":\"work\"}");
        JSONObject snapshot=new JSONObject("{\"commands\":[]}");
        IntentFlow flow=new IntentFlow(snapshot);
        for(boolean withWork:new boolean[]{false,true,false}){
            snapshot.put("commands",withWork?new org.json.JSONArray("""
                [{"id":"work","kind":"run_agent","state":"accepted"}]
                """):new org.json.JSONArray());
            var tabs=flow.phaseTabs(ticket);
            assertEquals(List.of("Orchestrator","Implementer","Review","Integrator"),
                tabs.stream().map(tab->tab.phase().label).toList());
            for(var tab:tabs){
                if(withWork&&tab.phase()==IntentFlow.RunPhase.IMPLEMENTER){
                    assertEquals("work",tab.shown(null).run().optString("id"));
                }else{
                    assertNull(tab.shown(null));
                    assertEquals(IntentFlow.PhaseStatus.IDLE,flow.phaseStatus(ticket,tab,null,true,c->false));
                }
            }
            assertFalse(flow.hasIntegration(ticket));
        }
    }

    @Test public void intentPhaseTabsRestoreArchivedRolesWithoutBorrowingOtherIntents() throws Exception {
        JSONObject ticket=new JSONObject("{\"id\":\"intent\",\"status\":\"done\",\"execution_command\":\"work\"}");
        JSONObject context=new JSONObject("""
            {"intent":{"id":"intent"},"commands":[
              {"id":"route","kind":"run_agent","created_unix_ms":1,"agent_spec":{"role":"orchestrator-question"}},
              {"id":"discussion","kind":"run_agent","created_unix_ms":2,"agent_spec":{"discussion":true}},
              {"id":"work","kind":"run_agent","created_unix_ms":3,"state":"accepted"},
              {"id":"review","kind":"run_agent","created_unix_ms":4,"agent_spec":{"role":"reviewer","review_of":"intent"}},
              {"id":"git","kind":"run_agent","created_unix_ms":5,"agent_spec":{"role":"approved-publication"}},
              {"id":"merge","kind":"run_agent","created_unix_ms":6,"agent_spec":{"role":"merger","continuation":{"root_command_id":"other-merge"}}},
              {"id":"supervise","kind":"run_agent","created_unix_ms":7,"agent_spec":{"role":"supervisor"}}
            ],"questions":[{"id":"open","state":"pending"},{"id":"answered","state":"answered"}]}
            """);
        JSONObject snapshot=new JSONObject("""
            {"commands":[
              {"id":"work","kind":"run_agent","created_unix_ms":3,"state":"succeeded"},
              {"id":"other-route","kind":"run_agent","created_unix_ms":0,"agent_spec":{"role":"orchestrator","continuation":{"root_command_id":"route"}}},
              {"id":"other-review","kind":"run_agent","created_unix_ms":8,"agent_spec":{"role":"reviewer","review_of":"other"}},
              {"id":"other-merge","kind":"run_agent","created_unix_ms":0,"agent_spec":{"role":"merger"}}
            ]}
            """);
        IntentSessionContext.apply(snapshot,context,true);
        IntentFlow flow=new IntentFlow(snapshot);
        var tabs=flow.phaseTabs(ticket);
        assertEquals(List.of("Orchestrator","Implementer","Review","Integrator"),tabs.stream().map(tab->tab.phase().label).toList());
        assertEquals(List.of("route","work","review","merge"),tabs.stream().map(tab->tab.shown(null).run().optString("id")).toList());
        assertEquals("discussion",tabs.get(1).shown(flow.find("commands","discussion")).run().optString("id"));
        assertEquals("supervise",tabs.get(2).shown(flow.find("commands","supervise")).run().optString("id"));
        assertEquals(List.of("Git Merge","Integrator Versuch 1"),tabs.get(3).attempts().stream().map(IntentFlow.RunChoice::label).toList());
        assertEquals("git",flow.integrationTab(ticket).shown(flow.find("commands","git")).run().optString("id"));
        assertEquals("succeeded",flow.currentRun(ticket).getString("state"));
        assertEquals(List.of("route"),ConversationHistory.sources(flow,flow.find("commands","route"),ticket));
        assertEquals(List.of("git","merge"),ConversationHistory.sources(flow,flow.find("commands","merge"),ticket));
        assertEquals(List.of("git","merge"),ConversationHistory.sources(flow,null,ticket,true));
        assertNull(flow.find("questions","open"));
        assertNotNull(flow.find("questions","answered"));
    }

    @Test public void integrationTabRequiresActivityForTheSelectedIntent() throws Exception {
        JSONObject ticket=new JSONObject("{\"id\":\"intent\",\"status\":\"waiting_source\"}");
        JSONObject snapshot=new JSONObject("""
            {"commands":[{"id":"other-run","kind":"run_agent","agent_spec":{"role":"merger"}}],
             "_intent_context":{"intent":{"id":"other"},"integration":{"progress":{"integration":1}}}}
            """);
        assertFalse(new IntentFlow(snapshot).hasIntegration(ticket));
        snapshot.getJSONObject("_intent_context").getJSONObject("intent").put("id","intent");
        assertTrue(new IntentFlow(snapshot).hasIntegration(ticket));
    }

    @Test public void intentIntegratorUsesProjectTaskOwnershipNotSharedSessionOrSubmission() throws Exception {
        JSONObject ticket=new JSONObject("{\"id\":\"intent\",\"execution_command\":\"git\"}");
        JSONObject context=new JSONObject("""
            {"intent":{"id":"intent"},"commands":[
                {"id":"git","kind":"run_agent","agent_spec":{"role":"approved-publication"}},
                {"id":"repair","kind":"run_agent","agent_spec":{"role":"merger","continuation":{"root_command_id":"other"}}}
            ],"integration":{"timeline":{"tasks":[{"integration":1606,"commands":["repair"]}]}}}
            """);
        JSONObject snapshot=new JSONObject("""
            {"commands":[{"id":"other","kind":"run_agent","agent_spec":{"role":"merger"}}]}
            """);
        IntentSessionContext.apply(snapshot,context,true);
        IntentFlow flow=new IntentFlow(snapshot);
        assertEquals(List.of("repair"),ConversationHistory.sources(flow,null,ticket,true));
        var nativeRows=List.of(
            new ConversationHistory.Message("git",new JSONObject(),1,1),
            new ConversationHistory.Message("repair",new JSONObject(),2,2),
            new ConversationHistory.Message("other",new JSONObject(),3,3));
        JSONObject view=flow.integrationTimeline(ticket);
        var owned=ProjectAutomation.ownedMessages(view,nativeRows);
        assertEquals(List.of("repair"),owned.stream().map(ConversationHistory.Message::source).toList());
        var tasks=new ProjectAutomation.TaskList();
        assertEquals(List.of("integration/1606"),tasks.update(view,List.of(),owned).stream().map(task->task.key).toList());
        assertEquals("refreshes never create another parent",1,tasks.update(view,List.of(),owned).size());
        assertNull(flow.integrationTimeline(new JSONObject("{\"id\":\"other-intent\"}")));
    }

    @Test public void overviewIntegrationSwitchesBetweenGitAndItsOwnIntegrator() throws Exception {
        JSONObject ticket=new JSONObject("{\"id\":\"intent\",\"status\":\"integration_retry\",\"execution_command\":\"impl\"}");
        JSONObject impl=new JSONObject("{\"id\":\"impl\",\"kind\":\"run_agent\",\"state\":\"succeeded\",\"agent_spec\":{\"role\":\"\"}}");
        JSONObject integrator=new JSONObject("{\"id\":\"integrator\",\"kind\":\"run_agent\",\"state\":\"accepted\",\"agent_spec\":{\"role\":\"merger\"}}");
        JSONObject activity=new JSONObject("{\"command\":null,\"git_commands\":[\"$ git merge-tree --write-tree base source\"]}");
        JSONObject snapshot=new JSONObject().put("commands",new JSONArray().put(impl).put(integrator))
            .put("intent_integration_activity",new JSONObject().put("intent",activity));
        IntentFlow flow=new IntentFlow(snapshot);
        assertNull(flow.overviewActivityRun(ticket));
        assertEquals(List.of("$ git merge-tree --write-tree base source"),flow.overviewGitCommands(ticket));
        assertEquals("Git Merge",IntentState.IntegrationRetry.de);
        activity.put("command","integrator");
        ticket.put("status","integration_agent_merge");
        assertSame(integrator,flow.overviewActivityRun(ticket));
        assertTrue(flow.overviewGitCommands(ticket).isEmpty());
        assertEquals("Agent Merge",IntentFlow.state(ticket).de);
        assertEquals("working",IntentFlow.state(ticket).pillStatus);
        ticket.put("status","target_main_confirmed");
        assertNull(flow.overviewActivityRun(ticket));
        assertTrue(flow.overviewGitCommands(ticket).isEmpty());
    }

    @Test public void optionalIntegrationTimelineDoesNotBlockArchivedIntentHistory() throws Exception {
        JSONObject ticket=new JSONObject("{\"id\":\"intent\"}");
        for(String context:new String[]{
            "{}",
            "{\"intent\":{\"id\":\"intent\"}}",
            "{\"intent\":{\"id\":\"intent\"},\"integration\":null}",
            "{\"intent\":{\"id\":\"intent\"},\"integration\":{}}",
            "{\"intent\":{\"id\":\"intent\"},\"integration\":{\"timeline\":null}}",
            "{\"intent\":{\"id\":\"other\"},\"integration\":{\"timeline\":{\"tasks\":[]}}}"
        }){
            IntentFlow flow=new IntentFlow(new JSONObject().put("_intent_context",new JSONObject(context)));
            assertNull(context,flow.integrationTimeline(ticket));
            assertEquals(context,List.of(),ConversationHistory.sources(flow,null,ticket,true));
        }
    }

    @Test public void intentTimelineMergesFactoryLogWithIntegrationStepsByTime() throws Exception {
        JSONObject integration=new JSONObject("""
            {"progress":{"integration":1},"steps":[
                {"at_ms":30,"kind":"integrated"},{"at_ms":10,"kind":"git"},{"at_ms":20,"kind":"conflict"}
            ]}
            """);
        var log=List.of(new JSONObject("{\"created_unix_ms\":20,\"sequence\":2}"),
            new JSONObject("{\"created_unix_ms\":5,\"sequence\":1}"));
        var timeline=ProjectAutomation.intentTimeline(integration,log);
        assertEquals(List.of(5L,10L,20L,20L,30L),timeline.stream().map(entry->entry.time).toList());
        assertEquals(List.of("intent_log","intent_step","intent_log","intent_step","intent_step"),
            timeline.stream().map(entry->entry.kind).toList());
    }

    @Test public void gitLogIncludesBothStreamsAndDistinguishesSilentAndHistoricalCommands() throws Exception {
        JSONObject log=new JSONObject("""
            {"operation":{"arguments":["log","--oneline"],"exit_code":0},
             "stdout":"abc First commit\\ndef Last commit\\n","stderr":"warning from Git\\n","truncated":true}
            """);
        String text=ProjectAutomation.gitLog(log,"Not recorded","No output","Truncated");
        assertTrue(text.contains("$ git log --oneline"));
        assertTrue(text.contains("stdout:\nabc First commit\ndef Last commit\n"));
        assertTrue(text.contains("stderr:\nwarning from Git\n"));
        assertTrue(text.endsWith("… Truncated"));
        log.put("stdout","").put("stderr","").put("truncated",false);
        assertTrue(ProjectAutomation.gitLog(log,"Not recorded","No output","Truncated").endsWith("No output"));
        log.remove("stdout");log.remove("stderr");
        assertTrue(ProjectAutomation.gitLog(log,"Not recorded","No output","Truncated").endsWith("Not recorded"));
    }

    @Test public void integratorShowsGitFailureRepairValidationAndIntegration() throws Exception {
        JSONObject integration=new JSONObject("""
            {"progress":{"status":"integrated"},"steps":[
                {"kind":"git","operation":"merge-tree","exit_code":1,"spawn_failed":false},
                {"kind":"conflict"},
                {"kind":"agent","state":"accepted"},
                {"kind":"candidate","commit":"candidate"},
                {"kind":"validation","state":"succeeded","commit":"candidate"},
                {"kind":"integrated","commit":"candidate"}
            ]}
            """);
        assertEquals(List.of("Git merge-tree · Fehlgeschlagen (Exit 1)","Git-Konflikt erkannt",
            "Integrator-Agent läuft","Integrator hat die Reparatur zur Validierung übergeben",
            "Integrationsvalidierung · Erfolgreich","Im Factory-Stand übernommen"),
            IntentFlow.records(integration.getJSONArray("steps")).stream().map(ProjectAutomation::intentIntegrationStep).toList());
        assertEquals(R.string.integration_result_integrated,ProjectAutomation.intentIntegrationResult("integration_queued",integration));
        assertEquals(R.string.integration_result_handed_to_acceptance,ProjectAutomation.intentIntegrationResult("target_main_confirmed",integration));
        assertEquals(R.string.intent_result_handed_to_acceptance,ProjectAutomation.intentIntegrationResult("waiting_acceptance",null));
        assertEquals(R.string.integration_result_accepted,ProjectAutomation.intentIntegrationResult("accepted",integration));
        assertEquals(R.string.integration_result_cancelled,ProjectAutomation.intentIntegrationResult("cancelled",integration));
        integration.getJSONObject("progress").put("status","queued").put("working",true);
        assertEquals(0,ProjectAutomation.intentIntegrationResult("integration_queued",integration));
        assertEquals("Factory führt den Git Merge aus",ProjectAutomation.intentIntegrationStatus(integration));
    }

    @Test public void waitingPhaseIconsUseTheSameYellowClock() {
        for(var status:List.of(IntentFlow.PhaseStatus.QUEUED,IntentFlow.PhaseStatus.WAITING_RUNNER,
            IntentFlow.PhaseStatus.WAITING_REVIEW,IntentFlow.PhaseStatus.WAITING_INTEGRATION)){
            assertEquals(R.drawable.ic_clock,status.icon);
            assertEquals(FactoryStyle.AMBER,status.color);
        }
    }

    @Test public void phaseIconsTrackActivityQuestionsAndFactoryOutcomes() throws Exception {
        JSONObject ticket=new JSONObject("{\"id\":\"intent\",\"status\":\"in_progress\",\"execution_command\":\"work\"}");
        JSONObject context=new JSONObject("""
            {"intent":{"id":"intent"},"review_outcomes":{},"commands":[
              {"id":"route","kind":"run_agent","state":"succeeded","agent_spec":{"role":"orchestrator"}},
              {"id":"work","kind":"run_agent","state":"accepted","runner_id":"runner","agent_progress":{"phase":"running"}},
              {"id":"review","kind":"run_agent","state":"succeeded","agent_spec":{"role":"reviewer","review_of":"intent"}},
              {"id":"git","kind":"run_agent","state":"succeeded","agent_spec":{"role":"approved-publication"}}
            ],"integration":{"progress":{"status":"proposed","working":true}}}
            """);
        JSONObject snapshot=new JSONObject("{\"runners\":[{\"id\":\"runner\",\"connection\":\"online\"}]}");
        IntentSessionContext.apply(snapshot,context,false);
        IntentFlow flow=new IntentFlow(snapshot);
        var tabs=flow.phaseTabs(ticket);
        var work=tabs.get(1).shown(null).run();
        var review=tabs.get(2).shown(null).run();
        var progress=context.getJSONObject("integration").getJSONObject("progress");
        java.util.function.Function<Integer,IntentFlow.PhaseStatus> status=i->
            flow.phaseStatus(ticket,tabs.get(i),tabs.get(i).shown(null).run(),true,c->false);
        assertEquals(IntentFlow.PhaseStatus.FINISHED,status.apply(0));
        assertEquals(IntentFlow.PhaseStatus.WORKING,status.apply(1));
        assertEquals(status.apply(1),flow.headerActivity(ticket,true,c->false));
        snapshot.getJSONArray("runners").getJSONObject(0).put("connection","unreachable");
        assertEquals(IntentFlow.PhaseStatus.WAITING_RUNNER,status.apply(1));
        assertEquals(status.apply(1),flow.headerActivity(ticket,true,c->false));
        snapshot.getJSONArray("runners").getJSONObject(0).put("connection","online");
        assertEquals(IntentFlow.PhaseStatus.WAITING_REVIEW,status.apply(2));
        assertEquals(IntentFlow.PhaseStatus.WORKING,status.apply(3));

        work.getJSONObject("agent_progress").put("phase","waiting_input");
        assertEquals(IntentFlow.PhaseStatus.QUESTION,status.apply(1));
        assertEquals(status.apply(1),flow.headerActivity(ticket,true,c->false));
        context.getJSONObject("review_outcomes").put(review.getString("id"),"not_approved");
        assertEquals(IntentFlow.PhaseStatus.NOT_APPROVED,status.apply(2));
        progress.put("working",false);
        assertEquals(IntentFlow.PhaseStatus.WAITING_INTEGRATION,status.apply(3));

        work.put("state","succeeded");
        context.getJSONObject("review_outcomes").put(review.getString("id"),"approved");
        progress.put("status","integrated");
        assertEquals(IntentFlow.PhaseStatus.FINISHED,status.apply(1));
        assertEquals(IntentFlow.PhaseStatus.APPROVED,status.apply(2));
        assertEquals(IntentFlow.PhaseStatus.FINISHED,status.apply(3));
        assertEquals(IntentFlow.PhaseStatus.APPROVED,flow.phaseStatus(ticket,tabs.get(2),review,false,c->false));
        assertEquals(IntentFlow.PhaseStatus.WAITING_REVIEW,
            flow.phaseStatus(new JSONObject("{\"id\":\"other\"}"),tabs.get(2),review,true,c->false));

        // Stale integration data cannot override the current Intent workflow.
        progress.put("status","proposed").put("working",true);
        for(String intentState:List.of("target_main_confirmed","waiting_acceptance")){
            ticket.put("status",intentState);
            assertEquals(IntentFlow.PhaseStatus.ACCEPTANCE,status.apply(3));
            assertEquals(FactoryStyle.PURPLE,status.apply(3).color);
            assertEquals(R.drawable.ic_check_circle,status.apply(3).icon);
        }
        ticket.put("status","accepted");
        assertEquals(IntentFlow.PhaseStatus.FINISHED,status.apply(3));
        ticket.put("status","integration_queued");
        assertEquals(IntentFlow.PhaseStatus.WAITING_INTEGRATION,status.apply(3));
        progress.put("status","integrated").put("working",false);
        ticket.put("status","target_main_pending");
        assertEquals(IntentFlow.PhaseStatus.WORKING,status.apply(3));
    }

    @Test public void directTitleUsesTheRootSessionAcrossTurnsAndWithoutACommandRow() throws Exception {
        JSONObject titles=new JSONObject();
        IntentFlow flow=new IntentFlow(new JSONObject().put("session_titles",titles));
        JSONObject direct=new JSONObject().put("current_command_id","later-turn");
        assertEquals("Chat",flow.directTitle(direct));
        direct.put("root_command_id","first-turn");
        titles.put("ses_factory_firstturn","Factory first-turn").put("ses_factory_laterturn","Anderer Titel");
        assertEquals("Chat",flow.directTitle(direct));
        titles.put("ses_factory_firstturn","Suche verbessern");
        assertEquals("Suche verbessern",flow.directTitle(direct));
        direct.put("state","archived");
        assertEquals("Suche verbessern",flow.directTitle(direct));
        direct.put("release_agent",true);
        assertEquals("Projekt-Engineer",flow.directTitle(direct));
    }

    @Test public void implementationUsesOnlyTheAssignedCurrentStartupStep() throws Exception {
        JSONObject ticket=new JSONObject().put("status","implementation_preparing").put("execution_command","run");
        JSONObject run=new JSONObject("{\"id\":\"run\",\"kind\":\"prepare_workspace\",\"state\":\"pending\"}");
        IntentFlow flow=new IntentFlow(new JSONObject().put("commands",new JSONArray().put(run)));
        assertEquals("Warte auf Runner",flow.conversationStatus(null,ticket));
        JSONObject progress=new JSONObject().put("phase","starting").put("summary","direct-start:fetch:");
        run.put("state","accepted").put("agent_progress",progress);
        assertEquals("Aktualisiere Git-Stand",flow.conversationStatus(null,ticket));
        ticket.put("status","in_progress");
        run.put("kind","run_agent").put("agent_spec",new JSONObject().put("role","implementer"));
        progress.put("summary","direct-start:mcp_wait:GitHub");
        assertEquals("Warte auf MCP: GitHub",flow.conversationStatus(run,ticket));
        ticket.put("status","implementation_waiting_runner");
        assertNull(flow.implementationStartupLabel(ticket));
        ticket.put("status","in_progress");
        progress.put("phase","running");
        assertNull(flow.implementationStartupLabel(ticket));
        progress.put("phase","starting");
        ticket.put("execution_command","other");
        assertNull(flow.implementationStartupLabel(ticket));
    }

    @Test public void directActivityDistinguishesDeliveryWorkAndServerCompletion() throws Exception {
        IntentFlow flow=new IntentFlow(new JSONObject());
        JSONObject direct=new JSONObject("{\"state\":\"open\",\"root_command_id\":\"run\",\"current_command_id\":\"run\"}");
        JSONObject run=new JSONObject("{\"id\":\"run\",\"kind\":\"run_agent\",\"state\":\"pending\"}");
        run.put("agent_spec",new JSONObject().put("role","direct"));
        assertEquals(new IntentFlow.DirectActivity("Wird gesendet …",true),flow.directActivity(direct,run,true,true,false));
        direct.remove("root_command_id");
        assertEquals(new IntentFlow.DirectActivity("Antwort wird vorbereitet …",true),flow.directActivity(direct,run,true,false,false));
        run.put("kind","prepare_workspace").put("state","accepted").put("agent_progress",new JSONObject()
            .put("phase","starting").put("summary","direct-start:worktree:"));
        assertEquals(new IntentFlow.DirectActivity("Lege Worktree an",true),flow.directActivity(direct,run,true,false,false));
        run.put("kind","run_agent").put("state","pending");
        direct.put("root_command_id","run");
        assertEquals(new IntentFlow.DirectActivity("Antwort wird vorbereitet …",true),flow.directActivity(direct,run,true,false,false));
        assertFalse(IntentFlow.directPromptReceived(run));
        assertEquals(new IntentFlow.DirectActivity("Antwort wird vorbereitet …",true),
            flow.directActivity(direct,null,true,false,false));
        run.put("state","accepted").remove("agent_progress");
        assertEquals(new IntentFlow.DirectActivity("Antwort wird vorbereitet …",true),
            flow.directActivity(direct,run,true,false,false));
        for(String summary:List.of("OpenCode lädt den Skill-Katalog","direct-start:new_step:Details")){
            run.put("agent_progress",new JSONObject().put("phase","starting").put("summary",summary));
            assertEquals(new IntentFlow.DirectActivity(summary,true),flow.directActivity(direct,run,true,false,false));
        }
        run.put("state","pending").put("agent_progress",new JSONObject().put("phase","starting"));
        for(String detail:List.of(
            "Wartet auf den laufenden Auftrag in dieser Session",
            "Wartet auf die Workspace-Vorbereitung",
            "Wartet auf die Freigabe des Worktrees",
            "Wartet auf die Freigabe des Git-/Worktree-Zugriffs")){
            run.getJSONObject("agent_progress").put("summary","direct-start:runner_wait:"+detail);
            var waiting=flow.directActivity(direct,run,true,false,false);
            assertEquals(new IntentFlow.DirectActivity(detail,false),waiting);
            assertEquals(FactoryStyle.AMBER,waiting.color());
        }
        run.put("state","accepted").getJSONObject("agent_progress").put("summary","direct-start:mcp_wait:GitHub");
        assertEquals(new IntentFlow.DirectActivity("Warte auf MCP: GitHub",true),flow.directActivity(direct,run,true,false,false));
        run.put("state","accepted").put("agent_progress",new JSONObject().put("phase","running"));
        var idle=new ConversationHistory.Message("run",new JSONObject("{\"type\":\"idle\",\"outcome\":\"succeeded\"}"),1,1);
        var prompt=new ConversationHistory.Message("run",new JSONObject("{\"type\":\"user\"}"),2,2);
        assertFalse(ConversationHistory.currentTurnEnded(List.of(idle),"other"));
        assertFalse(ConversationHistory.currentTurnEnded(List.of(prompt,idle),"run"));
        var active=flow.directActivity(direct,run,true,false,false);
        assertEquals(new IntentFlow.DirectActivity("Antwort entsteht …",true),active);
        assertEquals(FactoryStyle.BLUE,active.color());
        assertTrue(IntentFlow.directPromptReceived(run));
        assertEquals("Loading an archived completion cannot finish a running command",active,
            flow.directActivity(direct,run,true,false,ConversationHistory.currentTurnEnded(List.of(idle),"run")));
        run.getJSONObject("agent_progress").put("phase","unknown");
        var waiting=flow.directActivity(direct,run,true,false,true);
        assertEquals(new IntentFlow.DirectActivity("Wartet auf Runner-Rückmeldung",false),waiting);
        assertEquals(FactoryStyle.AMBER,waiting.color());
        run.getJSONObject("agent_progress").put("phase","succeeded");
        assertEquals(new IntentFlow.DirectActivity("Bereit",false),flow.directActivity(direct,run,true,false,false));
        run.getJSONObject("agent_progress").put("phase","waiting_input");
        var input=flow.directActivity(direct,run,true,false,true);
        assertEquals(new IntentFlow.DirectActivity("Deine Antwort erforderlich",false),input);
        flow=new IntentFlow(new JSONObject().put("questions",new JSONArray().put(new JSONObject()
            .put("id","old-question").put("command_id","run").put("state","answered"))));
        assertEquals(input,flow.directActivity(direct,run,true,false,true));
        assertEquals(FactoryStyle.PURPLE,input.color());
        direct.put("release_agent",true);
        run.getJSONObject("agent_progress").put("phase","starting");
        assertTrue(flow.directActivity(direct,run,true,false,false).working());
        assertFalse(IntentFlow.directPromptReceived(run));
        run.getJSONObject("agent_progress").put("phase","waiting_input");
        assertEquals(input,flow.directActivity(direct,run,true,false,false));
        run.put("state","succeeded");
        var completed=flow.directActivity(direct,run,true,false,false);
        assertEquals(new IntentFlow.DirectActivity("Bereit",false),completed);
        assertEquals(FactoryStyle.GREEN,completed.color());
        run.put("state","failed");
        assertEquals(FactoryStyle.RED,flow.directActivity(direct,run,true,false,false).color());
    }

    @Test public void archivedFailureDoesNotReplaceCurrentServerActivityOrEndANewerPrompt() throws Exception {
        var states=new JSONObject();
        IntentFlow flow=new IntentFlow(new JSONObject().put("session_states",states));
        JSONObject direct=new JSONObject("{\"state\":\"open\",\"current_command_id\":\"run\"}");
        JSONObject run=new JSONObject("{\"id\":\"run\",\"kind\":\"run_agent\",\"state\":\"accepted\",\"agent_progress\":{\"phase\":\"running\"}}");
        var prompt=new ConversationHistory.Message("run",new JSONObject("{\"type\":\"user\"}"),1,1);
        for(String outcome:List.of("failed","error")){
            states.remove("run");
            var failure=new ConversationHistory.Message("run",new JSONObject().put("type","idle").put("outcome",outcome),2,2);
            var messages=List.of(prompt,failure);
            assertTrue(ConversationHistory.currentTurnEnded(messages,"run"));
            assertEquals(outcome,ConversationHistory.currentTurnOutcome(messages,"run"));
            var status=flow.directActivity(direct,run,true,false,ConversationHistory.currentTurnEnded(messages,"run"),
                ConversationHistory.currentTurnOutcome(messages,"run"));
            assertEquals(flow.directActivity(direct,run,true,false,false),status);
            assertEquals("Antwort entsteht …",status.label());
            assertEquals(FactoryStyle.BLUE,status.color());
            assertTrue(status.working());
            states.put("run",new JSONObject().put("kind","failed"));
            var failed=flow.directActivity(direct,run,true,false,true,outcome);
            assertEquals("Fehlgeschlagen",failed.label());
            assertEquals(FactoryStyle.RED,failed.color());
            assertFalse(failed.working());
            assertEquals("Wird gesendet …",flow.directActivity(direct,run,true,true,true,outcome).label());
            var newer=new ConversationHistory.Message("run",new JSONObject("{\"type\":\"user\"}"),3,3);
            var newerMessages=List.of(newer,failure,prompt);
            assertNull(ConversationHistory.currentTurnOutcome(newerMessages,"run"));
            assertNull(ConversationHistory.currentTurnOutcome(messages,"another-command"));
            assertEquals("Loading an archived prompt cannot restart a failed execution",failed,
                flow.directActivity(direct,run,true,false,ConversationHistory.currentTurnEnded(newerMessages,"run"),
                    ConversationHistory.currentTurnOutcome(newerMessages,"run")));
            states.put("run",new JSONObject().put("kind","working"));
            assertEquals(status,flow.directActivity(direct,run,true,false,true,outcome));
        }
    }

    @Test public void removedStateAliasesAreRejected() {
        for(String removed:new String[]{"blocked","target_main_blocked","discussion_uncertain","implementation_uncertain"}){
            assertThrows(IllegalArgumentException.class,()->IntentState.parse(removed));
        }
    }

    @Test public void directsIndicatorUsesProjectStatusInsteadOfTheCurrentPage() throws Exception {
        JSONObject snapshot=new JSONObject().put("server_capabilities",new JSONArray().put("indexed-desktop-reads-v1"));
        JSONObject navigation=new JSONObject().put("project_id","demo").put("directs_attention","working");
        IntentFlow flow=new IntentFlow(snapshot);
        assertEquals(IntentFlow.DirectsAttention.WORKING,flow.directsAttention("demo",true,navigation));
        navigation.put("directs_attention","needs_input");
        assertEquals(IntentFlow.DirectsAttention.NEEDS_INPUT,flow.directsAttention("demo",true,navigation));
        navigation.put("directs_attention","working_needs_input");
        assertEquals(IntentFlow.DirectsAttention.WORKING_NEEDS_INPUT,flow.directsAttention("demo",true,navigation));
        assertEquals(FactoryStyle.PURPLE,IntentFlow.DirectsAttention.WORKING_NEEDS_INPUT.color);
        assertEquals(R.drawable.ic_gear_six,IntentFlow.DirectsAttention.WORKING_NEEDS_INPUT.icon);
        assertEquals(FactoryStyle.BLUE,IntentFlow.DirectsAttention.IDLE.color);
        assertEquals(0,IntentFlow.DirectsAttention.IDLE.icon);
        assertEquals(IntentFlow.DirectsAttention.IDLE,flow.directsAttention("other",true,navigation));
        assertEquals(IntentFlow.DirectsAttention.IDLE,flow.directsAttention("demo",false,navigation));
        assertEquals(IntentFlow.DirectsAttention.IDLE,flow.directsAttention("demo",true,null));
    }

    @Test public void idleChatBadgeUsesUnfilteredProjectTotalAndYieldsToStatus() throws Exception {
        var snapshot=new JSONObject().put("server_capabilities",new JSONArray().put("indexed-desktop-reads-v1"));
        var flow=new IntentFlow(snapshot);
        var navigation=new JSONObject().put("project_id","demo").put("directs_attention","idle").put("directs_open",42);
        assertEquals(42,flow.directsMenuCount("demo",true,navigation));
        assertEquals(0,flow.directsMenuCount("other",true,navigation));
        assertEquals(0,flow.directsMenuCount("demo",true,null));
        for(String attention:new String[]{"working","needs_input","working_needs_input"}){
            navigation.put("directs_attention",attention);
            assertEquals(0,flow.directsMenuCount("demo",true,navigation));
        }
        navigation.put("directs_attention","idle").put("directs_open",0);
        assertEquals(0,flow.directsMenuCount("demo",true,navigation));
        navigation.remove("directs_open");
        assertEquals(0,flow.directsMenuCount("demo",true,navigation));
    }

    @Test public void legacyChatBadgeExcludesArchivedEngineerAndOtherProjects() throws Exception {
        var directs=new JSONArray();
        directs.put(new JSONObject().put("project_id","demo").put("state","open"));
        directs.put(new JSONObject().put("project_id","demo").put("state","archived"));
        directs.put(new JSONObject().put("project_id","demo").put("state","open").put("release_agent",true));
        directs.put(new JSONObject().put("project_id","other").put("state","open"));
        var flow=new IntentFlow(new JSONObject().put("directs",directs));
        assertEquals(1,flow.directsMenuCount("demo",true,null));
        assertEquals(0,flow.directsMenuCount("empty",true,null));
    }

    @Test public void completedDirectPreservesServerDecisionUntilItIsHandled() throws Exception {
        var direct=new JSONObject().put("state","open").put("current_command_id","turn").put("decision_pending",true);
        var run=new JSONObject().put("id","turn").put("state","succeeded");
        var flow=new IntentFlow(new JSONObject());
        assertEquals("Deine Antwort erforderlich",flow.directActivity(direct,run,true,false,true).label());
        direct.put("decision_pending",false);
        assertEquals("Bereit",flow.directActivity(direct,run,true,false,true).label());
    }

    @Test public void directDecisionUpdatesMenuAndListWithoutOpeningTheChat() throws Exception {
        var direct=new JSONObject().put("state","open").put("project_id","demo")
            .put("current_command_id","turn");
        var run=new JSONObject().put("id","turn").put("state","succeeded");
        var snapshot=new JSONObject().put("directs",new JSONArray().put(direct))
            .put("commands",new JSONArray().put(run))
            .put("session_states",new JSONObject().put("turn",new JSONObject().put("kind","idle")));
        var flow=new IntentFlow(snapshot);
        for(boolean pending:new boolean[]{false,true,false,true,false}){
            direct.put("decision_pending",pending);
            for(boolean ended:new boolean[]{false,true}){
                var row=flow.directActivity(direct,run,true,false,ended);
                assertEquals(pending?"Deine Antwort erforderlich":"Bereit",row.label());
                assertFalse(row.working());
            }
            assertEquals(pending?IntentFlow.DirectsAttention.NEEDS_INPUT:IntentFlow.DirectsAttention.IDLE,
                flow.directsAttention("demo",true,null));
            snapshot.put("server_capabilities",new JSONArray().put("indexed-desktop-reads-v1"));
            var navigation=new JSONObject().put("project_id","demo")
                .put("directs_attention",pending?"needs_input":"idle");
            assertEquals(pending?IntentFlow.DirectsAttention.NEEDS_INPUT:IntentFlow.DirectsAttention.IDLE,
                flow.directsAttention("demo",true,navigation));
            snapshot.remove("server_capabilities");
        }
    }

    @Test public void legacyDirectsIndicatorKeepsWorkVisibleWithIdleChatsAndQuestions() throws Exception {
        var running=new JSONObject("{\"id\":\"running\",\"project_id\":\"demo\",\"state\":\"open\",\"current_command_id\":\"loading\"}");
        var idle=new JSONObject("{\"id\":\"idle\",\"project_id\":\"demo\",\"state\":\"open\"}");
        var question=new JSONObject("{\"id\":\"question\",\"project_id\":\"demo\",\"state\":\"open\",\"current_command_id\":\"waiting\"}");
        var directs=new JSONArray().put(idle).put(running);
        var snapshot=new JSONObject().put("directs",directs).put("commands",new JSONArray().put(
            new JSONObject("{\"id\":\"waiting\",\"kind\":\"run_agent\",\"state\":\"accepted\",\"agent_progress\":{\"phase\":\"waiting_input\"}}")));
        assertEquals(IntentFlow.DirectsAttention.WORKING,new IntentFlow(snapshot).directsAttention("demo",true,null));
        directs.put(question);
        assertEquals(IntentFlow.DirectsAttention.WORKING_NEEDS_INPUT,new IntentFlow(snapshot).directsAttention("demo",true,null));
        snapshot.put("directs",new JSONArray().put(idle).put(question));
        assertEquals(IntentFlow.DirectsAttention.NEEDS_INPUT,new IntentFlow(snapshot).directsAttention("demo",true,null));
        snapshot.put("directs",new JSONArray().put(idle));
        assertEquals(IntentFlow.DirectsAttention.IDLE,new IntentFlow(snapshot).directsAttention("demo",true,null));
    }

    @Test public void directsIndicatorKeepsInputVisibleWhenNavigationOnlyContainsCounts() throws Exception {
        var question=new JSONObject("{\"id\":\"question\",\"project_id\":\"demo\",\"state\":\"open\",\"current_command_id\":\"waiting\"}");
        var snapshot=new JSONObject().put("directs",new JSONArray().put(question)).put("commands",new JSONArray().put(
            new JSONObject("{\"id\":\"waiting\",\"kind\":\"run_agent\",\"state\":\"accepted\",\"agent_progress\":{\"phase\":\"waiting_input\"}}")));
        var navigation=new JSONObject().put("project_id","demo").put("working_agents",0).put("activity_working",0);
        var attention=new IntentFlow(snapshot).directsAttention("demo",true,navigation);
        assertEquals(IntentFlow.DirectsAttention.NEEDS_INPUT,attention);
        assertEquals(FactoryStyle.PURPLE,attention.color);
        assertEquals(R.drawable.ic_question,attention.icon);
        assertNotEquals(0,attention.icon);
        assertEquals(IntentFlow.DirectsAttention.NEEDS_INPUT,
            new IntentFlow(snapshot).directsAttention("demo",true,navigation.put("directs_attention",JSONObject.NULL)));
        assertEquals(IntentFlow.DirectsAttention.IDLE,
            new IntentFlow(snapshot).directsAttention("other",true,navigation));
        assertEquals(IntentFlow.DirectsAttention.IDLE,
            new IntentFlow(snapshot).directsAttention("demo",false,navigation));
        navigation.put("directs_attention","idle");
        assertEquals(IntentFlow.DirectsAttention.IDLE,new IntentFlow(snapshot).directsAttention("demo",true,navigation));
        navigation.remove("directs_attention");
        snapshot.put("server_capabilities",new JSONArray().put("indexed-desktop-reads-v1"));
        assertEquals(IntentFlow.DirectsAttention.IDLE,new IntentFlow(snapshot).directsAttention("demo",true,navigation));
    }

    @Test public void intentMenuCountsOnlyProjectDraftsAndDoesNotCountAPagedSnapshot() throws Exception {
        JSONArray tickets=new JSONArray()
            .put(new JSONObject().put("project_id","demo").put("status","draft"))
            .put(new JSONObject().put("project_id","demo").put("status","backlog"))
            .put(new JSONObject().put("project_id","other").put("status","draft"));
        JSONObject snapshot=new JSONObject().put("tickets",tickets);
        assertEquals(1,new IntentFlow(snapshot).intentMenuDraftCount("demo",true,null));
        snapshot.put("server_capabilities",new JSONArray().put("indexed-desktop-reads-v1"));
        var flow=new IntentFlow(snapshot);
        var navigation=new JSONObject().put("project_id","demo").put("intents",15).put("drafts",6);
        assertEquals(6,flow.intentMenuDraftCount("demo",true,navigation));
        assertEquals(0,flow.intentMenuDraftCount("other",true,navigation));
        assertEquals(0,flow.intentMenuDraftCount("demo",true,null));
        assertEquals(0,flow.intentMenuDraftCount("demo",false,navigation));
        assertEquals(0,flow.intentMenuDraftCount("demo",true,navigation.put("drafts",0)));
    }

    @Test public void legacyDirectClosePreparationDoesNotOverrideSessionStatus() throws Exception {
        IntentFlow flow=new IntentFlow(new JSONObject());
        JSONObject direct=new JSONObject("{\"state\":\"archiving\",\"root_command_id\":\"run\",\"current_command_id\":\"run\"}");
        JSONObject run=new JSONObject("{\"id\":\"run\",\"kind\":\"run_agent\",\"state\":\"succeeded\"}");
        assertTrue(IntentFlow.directOpen(direct));
        assertEquals(new IntentFlow.DirectActivity("Bereit",false),flow.directActivity(direct,run,true,false,false));
        direct.put("state","archived");
        assertFalse(IntentFlow.directOpen(direct));
        assertEquals(new IntentFlow.DirectActivity("Archiviert",false),flow.directActivity(direct,run,true,false,false));
    }

    @Test public void durableDirectQueueWorksBeforeTheNativeSessionExists() throws Exception {
        JSONObject direct=new JSONObject("{\"state\":\"open\",\"current_command_id\":\"prepare\"}");
        IntentFlow legacy=new IntentFlow(new JSONObject());
        IntentFlow current=new IntentFlow(new JSONObject("{\"server_capabilities\":[\"direct-prompt-queue-v1\"]}"));
        assertFalse(legacy.directPromptQueue(direct));
        assertTrue(current.directPromptQueue(direct));
        direct.put("release_agent",true);
        assertFalse(current.directPromptQueue(direct));
        direct.put("release_agent",false).put("state","archived");
        assertFalse(current.directPromptQueue(direct));
    }

    @Test public void overviewActiveLanesMatchDesktopActivityGroups() throws Exception {
        IntentState[][] states={
            {IntentState.RecoveryNeedsReply,IntentState.DispatchBlocked,IntentState.ReworkQueued},
            {IntentState.ImplementationNeedsReply,IntentState.ExecutionModelMissing,IntentState.InProgress},
            {IntentState.ValidationNeedsReply,IntentState.ValidationBlocked,IntentState.Validating}
        };
        for(int stage=IntentFlow.ROUTING;stage<=IntentFlow.VALIDATION;stage++){
            JSONArray commands=new JSONArray();
            JSONObject reply=new JSONObject().put("id","reply").put("status",states[stage][0].code);
            JSONObject failure=new JSONObject().put("id","failure").put("status",states[stage][1].code).put("priority",255);
            List<JSONObject> activity=new ArrayList<>();
            for(String phase:List.of("running","starting","finalizing","waiting_input","unknown")){
                String id="run-"+phase;
                commands.put(new JSONObject().put("id",id).put("kind","run_agent").put("state","accepted")
                    .put("agent_spec",new JSONObject().put("role",stage==IntentFlow.VALIDATION?"reviewer":"implementer"))
                    .put("agent_progress",new JSONObject().put("phase",phase)));
                activity.add(new JSONObject().put("id",id).put("status",states[stage][2].code)
                    .put("execution_command",id).put("created_unix_ms",activity.size()));
            }
            JSONObject idle=new JSONObject().put("id","idle").put("status",states[stage][2].code);
            List<JSONObject> lane=new ArrayList<>(List.of(idle,failure,activity.get(4),activity.get(3),
                activity.get(2),activity.get(1),activity.get(0),reply));
            IntentFlow flow=new IntentFlow(new JSONObject().put("commands",commands));
            flow.sortOverviewLane(stage,lane);
            // Running (including resumed waiting_input) precedes failures; accepted
            // but non-running commands follow failures, ahead of queued work.
            assertEquals("stage "+stage,List.of(reply,activity.get(0),activity.get(1),activity.get(2),
                activity.get(3),failure,activity.get(4),idle),lane);
        }
    }

    @Test public void overviewActivityUsesPriorityCreationAndStableIdTies() throws Exception {
        IntentFlow flow=new IntentFlow(new JSONObject());
        JSONObject a=new JSONObject().put("id","a").put("status","dispatching").put("prompt","Analyze")
            .put("created_unix_ms",20).put("priority",1);
        JSONObject b=new JSONObject(a.toString()).put("id","b");
        JSONObject older=new JSONObject(a.toString()).put("id","older").put("created_unix_ms",10);
        JSONObject priority=new JSONObject(a.toString()).put("id","priority").put("priority",2).put("created_unix_ms",30);
        JSONObject failure=new JSONObject().put("id","failure").put("status","dispatch_blocked").put("priority",255);
        List<JSONObject> lane=new ArrayList<>(List.of(failure,b,a,priority,older));
        flow.sortOverviewLane(IntentFlow.ROUTING,lane);
        assertEquals(List.of(priority,older,a,b,failure),lane);
        lane.remove(older);
        lane.add(0,new JSONObject(a.toString()).put("id","c"));
        flow.sortOverviewLane(IntentFlow.ROUTING,lane);
        assertEquals(List.of("priority","a","b","c","failure"),lane.stream().map(t->t.optString("id")).toList());
    }

    @Test public void overviewAcceptanceKeepsOrderWhenTheServerPageRefills() throws Exception {
        IntentFlow flow=new IntentFlow(new JSONObject());
        JSONObject first=new JSONObject().put("id","b").put("status","waiting_acceptance").put("created_unix_ms",20);
        JSONObject second=new JSONObject().put("id","a").put("status","waiting_acceptance").put("created_unix_ms",20);
        JSONObject older=new JSONObject().put("id","c").put("status","waiting_acceptance").put("created_unix_ms",10)
            .put("priority",255);
        List<JSONObject> lane=new ArrayList<>(List.of(second,first));
        flow.sortOverviewLane(IntentFlow.RESULT,lane);
        assertEquals(List.of(first,second),lane);

        lane.remove(first);
        lane.add(0,older);
        flow.sortOverviewLane(IntentFlow.RESULT,lane);
        assertEquals(List.of(second,older),lane);
    }

    @Test public void intentListPreviewDropsOnlyBlankLines(){
        assertEquals("Erste Zeile\n  Zweite Zeile\nDritte Zeile",
            IntentFlow.listPreview("\r\nErste Zeile\r\n \t\r\n  Zweite Zeile\n\u00a0\nDritte Zeile\n"));
        assertEquals("",IntentFlow.listPreview("\n \t\r\n"));
    }
    @Test public void clarificationBelongsToTheIntentNotTheControllerSession() throws Exception {
        JSONObject ticket=new JSONObject("{\"id\":\"intent\",\"execution_command\":\"implementation\"}");
        JSONObject question=new JSONObject("{\"command_id\":\"controller\",\"state\":\"pending\",\"external\":{\"external_id\":\"intent-clarification-1\",\"payload\":{\"ticket_id\":\"intent\",\"source_command_id\":\"implementation\"}}}");
        assertTrue(IntentFlow.intentClarification(question,ticket));
        ticket.put("execution_command","replacement");
        assertFalse(IntentFlow.intentClarification(question,ticket));
        ticket.put("execution_command","implementation");
        question.put("state","answered");
        assertFalse(IntentFlow.intentClarification(question,ticket));
    }

    @Test public void recoveryUsesOnlyTheSelectedIntentsCurrentProblem() throws Exception {
        JSONObject ticket=new JSONObject("{\"id\":\"intent\",\"project_id\":\"p\",\"status\":\"recovery_queued\",\"execution_command\":\"current\",\"revision\":7}");
        JSONObject current=new JSONObject("{\"ticket_id\":\"intent\",\"command_id\":\"current\",\"solution\":\"retry_workspace\"}");
        JSONObject snapshot=new JSONObject().put("tickets",new JSONArray().put(ticket))
            .put("projects",new JSONArray().put(new JSONObject().put("id","p")))
            .put("intent_problems",new JSONArray()
                .put(new JSONObject("{\"ticket_id\":\"intent\",\"command_id\":\"old\"}"))
                .put(new JSONObject("{\"ticket_id\":\"other\",\"command_id\":\"current\"}"))
                .put(current));
        IntentFlow flow=new IntentFlow(snapshot);
        IntentRecovery recovery=IntentRecovery.resolve(flow,ticket,true,flow::problemOpen);
        assertSame(current,recovery.problem());
        assertEquals(7,recovery.revision());
        assertFalse(IntentRecovery.resolve(flow,ticket,false,flow::problemOpen).active());
        ticket.put("execution_command","replacement");
        assertNull(IntentRecovery.resolve(flow,ticket,true,flow::problemOpen));
    }
    @Test public void blockedIntentUsesCurrentFailedCommandAndThenFactoryNote() throws Exception {
        JSONObject ticket=new JSONObject().put("routing_note","Factory: Runner-Zuordnung prüfen.");
        JSONObject command=new JSONObject().put("id","current").put("state","failed").put("result",
            new JSONObject().put("agent",new JSONObject().put("summary","OpenCode: model provider returned HTTP 503")));
        IntentFlow flow=new IntentFlow(new JSONObject().put("commands",new JSONArray().put(command)));
        for(String status:new String[]{"recovery_queued","handoff_blocked"}){
            ticket.put("status",status).put("execution_command","current");
            assertEquals("OpenCode: model provider returned HTTP 503",flow.intentBlockerDetail(ticket));
            ticket.put("execution_command","replacement");
            assertEquals("Factory: Runner-Zuordnung prüfen.",flow.intentBlockerDetail(ticket));
        }
        ticket.put("status","in_progress");
        assertEquals("",flow.intentBlockerDetail(ticket));
        ticket.put("status","dispatch_blocked").put("routing_note"," ");
        assertTrue(IntentFlow.intentHasBlocker(ticket));
        assertEquals("",flow.intentBlockerDetail(ticket));
    }

    @Test public void implementationFollowupShowsTheNewQueueNotTheOldCompletion() throws Exception {
        JSONObject ticket=new JSONObject().put("status","waiting_acceptance").put("revision",12);
        assertEquals("Folgeprompt eingereiht. Warte auf die Implementer-Session …",IntentFlow.implementationFollowupStatus(ticket,13));
        ticket.put("status","waiting_runner").put("revision",14).put("routing_note","Der gewählte Runner ist offline.");
        assertEquals("Wartet auf Runner\nDer gewählte Runner ist offline.",IntentFlow.implementationFollowupStatus(ticket,13));
        ticket.put("status","implementation_preparing").put("revision",15)
            .put("routing_note","Implementer kann nicht starten: Modellzugang fehlt.");
        assertEquals("Wird vorbereitet\nImplementer kann nicht starten: Modellzugang fehlt.",IntentFlow.implementationFollowupStatus(ticket,13));
    }

    @Test public void everyCanonicalStateControlsLabelsActionsBucketsAndOverview() throws Exception {
        IntentFlow flow=new IntentFlow(new JSONObject());
        for(IntentState state:IntentState.values()){
            JSONObject ticket=new JSONObject().put("status",state.code).put("state_changed_unix_ms",1_000_000).put("updated_unix_ms",1_000_000);
            assertEquals(state.label(true),flow.status(ticket));
            assertEquals(state.label(false),IntentFlow.state(ticket).label(false));
            int column=switch(state.column){
                case "Orchestrator" -> IntentFlow.ROUTING;
                case "Implementer" -> IntentFlow.EXECUTION;
                case "Validation" -> IntentFlow.VALIDATION;
                case "Completed" -> state.permits("accept")?IntentFlow.RESULT:-1;
                default -> -1;
            };
            assertEquals(state.code,column,flow.stage(ticket));
            int bucket=state==IntentState.Draft?IntentFlow.DRAFT:
                state.permits("accept")?IntentFlow.CURRENT:
                ("done".equals(state.lifecycle)||"cancelled".equals(state.lifecycle)?IntentFlow.ARCHIVE:IntentFlow.CURRENT);
            assertEquals(state.code,bucket,flow.bucket(ticket));
            for(String action:new String[]{"edit","enqueue","reopen","retry","implement","close","answer","prompt","cancel","handoff","validate","approve","reconcile"})
                assertEquals(state.code+"/"+action,state.permits(action),IntentFlow.permits(ticket,action));
            assertEquals(state.code,state.permits("enqueue")||state.permits("reopen")||state.permits("retry"),IntentAction.Requeue.permittedBy(state));
            assertEquals(state.code,state.permits("implement")||state.permits("retry")||state.permits("reopen"),IntentAction.Implement.permittedBy(state));
            assertEquals(state.code,state.permits("validate"),IntentAction.Validate.permittedBy(state));
            assertEquals(state.code,state.permits("approve"),IntentAction.Merge.permittedBy(state));
            assertEquals(state.code,state.permits("accept"),IntentAction.Accept.permittedBy(state));
            // Explanations, stale legacy flags and command phases never override the server fact.
            ticket.put("draft",state!=IntentState.Draft).put("routing_note","Diskussion offen");
            assertEquals(state.label(true),flow.status(ticket));
            assertEquals(bucket,flow.bucket(ticket));
            assertEquals(column,flow.stage(ticket));
            ticket.put("routing_note","Merge blockiert: Zielbranch ist mit überlappenden lokalen Änderungen ausgecheckt.");
            assertEquals(state.label(true),flow.status(ticket));
        }
    }

    @Test public void incompatibleServersAndUnknownOrMissingStatesFailClosed() throws Exception {
        JSONObject snapshot=new JSONObject().put("tickets",new JSONArray());
        assertIncompatible(snapshot);
        snapshot.put("server_capabilities",new JSONArray().put(IntentState.CAPABILITY));
        IntentFlow.validate(snapshot);
        snapshot.put("tickets",new JSONArray().put(new JSONObject().put("status","future_state")));
        assertIncompatible(snapshot);
        snapshot.put("tickets",new JSONArray().put(new JSONObject()));
        assertIncompatible(snapshot);
        for(IntentState state:IntentState.values()){
            snapshot.put("tickets",new JSONArray().put(new JSONObject().put("status",state.code)));
            IntentFlow.validate(snapshot);
        }
    }

    @Test public void discussionDecisionsAreNotInferredFromAnEndedCommand() throws Exception {
        JSONObject ticket=new JSONObject().put("status","discussion_running");
        IntentFlow flow=new IntentFlow(new JSONObject());
        assertFalse(IntentFlow.permits(ticket,"implement"));
        assertFalse(IntentFlow.permits(ticket,"close"));
        ticket.put("status","discussion_needs_decision");
        assertTrue(IntentFlow.permits(ticket,"prompt"));
        assertTrue(IntentFlow.permits(ticket,"implement"));
        assertTrue(IntentFlow.permits(ticket,"close"));
        assertEquals(0,flow.attention(ticket));
        ticket.put("status","discussion_closed");
        assertFalse(IntentFlow.discussionIntent(ticket));
        assertTrue(IntentFlow.permits(ticket,"reopen"));
    }

    @Test public void completedImplementationAndActiveReviewHaveDifferentPromptRoutes() throws Exception {
        JSONObject ticket=new JSONObject().put("status","waiting_acceptance");
        JSONObject spec=new JSONObject().put("role","implementer");
        JSONObject run=new JSONObject().put("kind","run_agent").put("agent_spec",spec);
        assertTrue(IntentFlow.canRestartImplementation(ticket,run));
        spec.put("discussion",true);
        assertFalse(IntentFlow.canRestartImplementation(ticket,run));
        spec.put("discussion",false).put("role","reviewer");
        assertFalse(IntentFlow.canRestartImplementation(ticket,run));
        spec.put("role","implementer");
        ticket.put("status","validation_needs_reply");
        assertTrue(IntentFlow.blocksImplementationPrompt(ticket));
        assertFalse(IntentFlow.canRestartImplementation(ticket,run));
        ticket.put("status","in_progress");
        assertFalse(IntentFlow.blocksImplementationPrompt(ticket));
        assertFalse(IntentFlow.canRestartImplementation(ticket,run));
    }

    @Test public void ordinaryActionSafeguardsRetainQueuePauseAndWorkSnapshotFences() throws Exception {
        JSONObject ticket=new JSONObject().put("id","intent").put("project_id","p").put("status","recovery_queued");
        JSONObject project=new JSONObject().put("id","p").put("paused",false);
        JSONObject snapshot=new JSONObject().put("server_capabilities",new JSONArray().put(IntentState.CAPABILITY))
            .put("projects",new JSONArray().put(project));
        IntentFlow flow=new IntentFlow(snapshot);
        assertNull(flow.actionBlocker(ticket,IntentAction.Requeue));
        assertNull(flow.actionBlocker(ticket,IntentAction.Implement));
        assertNotNull(flow.actionBlocker(ticket,IntentAction.Validate));
        project.put("paused",true);
        assertNull(flow.actionBlocker(ticket,IntentAction.Requeue));
        assertNotNull(flow.actionBlocker(ticket,IntentAction.Implement));
        project.put("paused",false);
        ticket.put("status","validation_blocked");
        assertNotNull(flow.actionBlocker(ticket,IntentAction.Validate));
        JSONObject run=new JSONObject().put("id","run").put("stream_id","stream").put("kind","run_agent").put("state","accepted");
        snapshot.put("commands",new JSONArray().put(run));
        ticket.put("status","handoff_blocked").put("execution_command","run");
        flow=new IntentFlow(snapshot);
        assertNotNull(flow.actionBlocker(ticket,IntentAction.Requeue));
        run.put("state","failed");
        assertNull(flow.actionBlocker(ticket,IntentAction.Requeue));
        snapshot.put("deferred_manual_turns",new JSONArray().put(new JSONObject().put("id","deferred").put("state","pending")
            .put("agent_spec",new JSONObject().put("continuation",new JSONObject().put("root_command_id","run")))));
        assertNotNull(flow.actionBlocker(ticket,IntentAction.Requeue));
    }

    @Test public void waitingResultsSurviveRefreshWithoutTimeLimitAndArchiveOnlyOnAcceptance() throws Exception {
        JSONObject ticket=new JSONObject().put("id","intent").put("project_id","p").put("state_changed_unix_ms",1);
        JSONObject snapshot=new JSONObject().put("server_capabilities",new JSONArray().put(IntentState.CAPABILITY))
            .put("projects",new JSONArray().put(new JSONObject().put("id","p").put("paused",true)))
            .put("tickets",new JSONArray().put(ticket));
        for(String status:new String[]{"waiting_acceptance","target_main_confirmed"}){
            ticket.put("status",status);
            IntentFlow flow=new IntentFlow(new JSONObject(snapshot.toString()));
            JSONObject fresh=flow.find("tickets","intent");
            assertEquals(IntentFlow.RESULT,flow.stage(fresh));
            assertEquals(IntentFlow.CURRENT,flow.bucket(fresh));
            assertEquals("Wartet auf Abnahme",flow.status(fresh));
            assertNull(flow.actionBlocker(fresh,IntentAction.Accept));
        }
        ticket.put("status","accepted");
        IntentFlow flow=new IntentFlow(snapshot);
        assertEquals(-1,flow.stage(ticket));
        assertEquals(IntentFlow.ARCHIVE,flow.bucket(ticket));
        assertEquals("Abgeschlossen",flow.status(ticket));
        assertNotNull(flow.actionBlocker(ticket,IntentAction.Accept));
    }

    @Test public void oldProblemStopsRequiringAttentionWhenCanonicalBlockerIsResolved() throws Exception {
        JSONObject ticket=new JSONObject().put("id","intent").put("project_id","p").put("execution_command","run");
        JSONObject problem=new JSONObject().put("ticket_id","intent").put("command_id","run");
        JSONObject snapshot=new JSONObject().put("tickets",new JSONArray().put(ticket))
            .put("projects",new JSONArray().put(new JSONObject().put("id","p")));
        IntentFlow flow=new IntentFlow(snapshot);
        for(String note:new String[]{"", "arbitrary explanation", "Diskussion offen", "Reviewer: Validierung blockiert"}){
            ticket.put("routing_note",note);
            for(IntentState state:IntentState.values()){
                ticket.put("status",state.code);
                boolean relevant=state==IntentState.RecoveryQueued||state.requiresAttention()
                    &&("in_progress".equals(state.lifecycle)||"recovery_queued".equals(state.lifecycle));
                assertEquals(state.code,relevant,flow.problemOpen(problem));
                assertEquals(state.code,state.requiresAttention(),flow.attention(ticket)<2);
            }
            String[] statuses={"target_main_pending","integration_queued","snapshot_retry","in_progress","recovery_queued","handoff_blocked"};
            boolean[] expected={false,false,false,false,true,true};
            for(int i=0;i<statuses.length;i++){
                ticket.put("status",statuses[i]);
                assertEquals(statuses[i],expected[i],flow.problemOpen(problem));
            }
        }
        ticket.put("status","target_main_pending");
        problem.put("command_id","old-run");
        assertFalse(flow.problemOpen(problem));
        problem.put("command_id","run");
        snapshot.put("draft_resets",new JSONArray().put(new JSONObject().put("ticket_id","intent").put("command_id","run")));
        assertFalse(flow.problemOpen(problem));
        snapshot.remove("draft_resets");
        snapshot.put("projects",new JSONArray());
        assertFalse(new IntentFlow(snapshot).problemOpen(problem));
        snapshot.put("tickets",new JSONArray());
        assertFalse(new IntentFlow(snapshot).problemOpen(problem));
    }

    @Test public void everyIntentUsesCanonicalToneForStatusPillsCardsAndConversation() throws Exception {
        IntentFlow flow=new IntentFlow(new JSONObject());
        for(IntentState state:IntentState.values()){
            JSONObject ticket=new JSONObject().put("status",state.code);
            int expected=switch(state.pillStatus()){
                case "inactive" -> MUTED;
                case "ready" -> GREEN;
                case "working" -> BLUE;
                case "technical" -> state.waitYellowAfterMs < 0 ? BLUE : AMBER;
                case "user" -> PURPLE;
                case "error" -> RED;
                default -> throw new AssertionError("Unsupported shared tone: "+state.tone());
            };
            assertEquals(state.code,expected,IntentFlow.intentColor(ticket));
            assertEquals(state.code,expected,IntentFlow.pillColor(state.de));
            assertEquals(state.code,expected,IntentFlow.pillColor(state.en));
            assertEquals(state.code,expected,flow.conversationColor(null,ticket));
            // Neither explanation nor either generated translation controls the color.
            ticket.put("routing_note","Fehlgeschlagen Antwort blockiert");
            assertEquals(state.code,expected,IntentFlow.intentColor(ticket));
            assertEquals(state.label(true),flow.status(ticket));
            assertEquals(state.code,expected,flow.conversationColor(null,ticket));
        }
        assertEquals(PURPLE,IntentFlow.intentColor(new JSONObject().put("status","implementation_needs_reply")));
        assertEquals(GREEN,IntentFlow.intentColor(new JSONObject().put("status","discussion_closed")));
        // Historical executions retain their separate technical status palette.
        JSONObject completedRun=new JSONObject().put("id","historical").put("state","succeeded");
        assertEquals(IntentFlow.pillColor("Fertig"),flow.conversationColor(completedRun,null));
    }

    @Test public void sixPillMeaningsAndIconsAreIndependentOfNativeContent() throws Exception {
        assertEquals(GREEN,IntentFlow.pillColor("Bereit"));
        assertEquals(GREEN,IntentFlow.pillColor("Abgeschlossen"));
        assertEquals(BLUE,IntentFlow.pillColor("In Bearbeitung"));
        assertEquals(AMBER,IntentFlow.pillColor("Wartet auf Runner"));
        assertEquals(PURPLE,IntentFlow.pillColor("Wartet auf Abnahme"));
        assertEquals(RED,IntentFlow.pillColor("Fehlgeschlagen"));
        assertEquals(MUTED,IntentFlow.pillColor("Runner offline"));
        assertEquals(MUTED,IntentFlow.pillColor("Abgebrochen"));
        assertEquals(AMBER,IntentFlow.color("Runner offline"));
        assertEquals(0xfff4be54,AMBER);
        assertEquals(0xffb48feb,PURPLE);
        assertEquals(PURPLE,IntentFlow.color("Antwort erforderlich"));
        assertEquals(PURPLE,IntentFlow.color("Wartet auf Abnahme"));
        assertEquals(PURPLE,IntentFlow.color("Wartet auf Eingabe"));
        assertEquals(PURPLE,IntentFlow.pillColor("Wartet auf Eingabe"));
        assertEquals(PURPLE,IntentFlow.pillColor("Eingabe nötig"));
        assertEquals(AMBER,IntentFlow.color("Wartet auf Runner"));
        assertEquals(AMBER,IntentFlow.color("Antwort gespeichert – wartet auf OpenCode"));
        int[] colors={GREEN,BLUE,AMBER,PURPLE,RED,MUTED};
        int[] icons={R.drawable.ic_check_circle,R.drawable.ic_gear_six,R.drawable.ic_clock,
            R.drawable.ic_question,R.drawable.ic_warning_circle,R.drawable.ic_minus};
        for(int i=0;i<colors.length;i++)assertEquals(icons[i],statusIcon(colors[i]));
        assertEquals(R.drawable.ic_check_circle,labeledStatusIcon("Wartet auf Abnahme",PURPLE));
        assertEquals(R.drawable.ic_check_circle,labeledStatusIcon("Waiting for acceptance",PURPLE));
        assertEquals(R.drawable.ic_question,labeledStatusIcon("Braucht Antwort",PURPLE));
    }

    @Test public void projectChooserPlaceholderHasNoOverviewAttention() throws Exception {
        JSONObject snapshot=new JSONObject();
        IntentFlow flow=new IntentFlow(snapshot);
        assertNull(flow.overviewAttention(null));
        assertNull(flow.overviewAttention(""));
        assertNull(flow.overviewAttention("demo"));
        snapshot.put("_navigation",new JSONObject().put("overview_waiting_acceptance",true));
        assertNull(flow.overviewAttention(""));
        assertNull(flow.overviewAttention("demo"));
    }

    @Test public void overviewWorkAndWaitingTakePriorityOverAcceptanceButNotQuestions() throws Exception {
        JSONObject ticket=new JSONObject().put("status","waiting_runner").put("project_id","demo");
        JSONObject other=new JSONObject().put("status","waiting_runner").put("project_id","demo");
        JSONObject blockedElsewhere=new JSONObject().put("status","handoff_blocked").put("project_id","elsewhere");
        JSONObject snapshot=new JSONObject().put("tickets",new JSONArray().put(ticket).put(other).put(blockedElsewhere));
        IntentFlow flow=new IntentFlow(snapshot);
        assertNull(flow.overviewAttention(null));
        assertEquals(R.drawable.ic_clock,flow.overviewAttention("demo").icon());
        assertEquals(AMBER,flow.overviewAttention("demo").color);
        ticket.put("status","waiting_acceptance");
        for(String status:new String[]{"waiting_runner","recovery_queued","integration_queued"}){
            other.put("status",status);
            assertEquals(IntentFlow.OverviewAttention.WAITING,flow.overviewAttention("demo"));
            assertEquals(AMBER,flow.overviewAttention("demo").color);
        }
        other.put("status","target_main_confirmed");
        assertEquals(R.drawable.ic_check_circle,flow.overviewAttention("demo").icon());
        other.put("status","in_progress");
        assertEquals(R.drawable.ic_gear_six,flow.overviewAttention("demo").icon());
        assertEquals(BLUE,flow.overviewAttention("demo").color);
        ticket.put("status","implementation_needs_reply");
        assertEquals(R.drawable.ic_question,flow.overviewAttention("demo").icon());
        ticket.put("status","waiting_acceptance");
        other.put("status","implementation_needs_reply");
        assertEquals(R.drawable.ic_question,flow.overviewAttention("demo").icon());
        ticket.put("status","handoff_blocked");
        assertEquals(R.drawable.ic_warning_circle,flow.overviewAttention("demo").icon());

        JSONObject navigation=new JSONObject().put("project_id","demo")
            .put("overview_attention","questions").put("overview_waiting_acceptance",true);
        snapshot.put("_navigation",navigation);
        assertEquals(R.drawable.ic_check_circle,flow.overviewAttention("demo").icon());
        assertEquals(R.drawable.ic_warning_circle,flow.overviewAttention("elsewhere").icon());
        navigation.put("overview_waiting_acceptance",false);
        assertEquals(R.drawable.ic_question,flow.overviewAttention("demo").icon());
        navigation.put("overview_attention","working");
        assertEquals(R.drawable.ic_gear_six,flow.overviewAttention("demo").icon());
        navigation.put("overview_attention","waiting");
        assertEquals(R.drawable.ic_clock,flow.overviewAttention("demo").icon());
        assertEquals(BLUE,flow.overviewAttention("demo").color);
        navigation.put("overview_wait_yellow_at_ms",1);
        assertEquals(AMBER,flow.overviewAttention("demo").color);

        snapshot.put("tickets",new JSONArray());
        snapshot.put("_project_picker",new JSONObject()
            .put("demo",new JSONObject().put("overview_attention","blocked"))
            .put("elsewhere",new JSONObject().put("overview_attention","questions").put("overview_waiting_acceptance",true))
            .put("empty",new JSONObject().put("overview_attention",JSONObject.NULL)));
        assertEquals(R.drawable.ic_warning_circle,flow.overviewAttention("demo").icon());
        assertEquals(R.drawable.ic_check_circle,flow.overviewAttention("elsewhere").icon());
        assertNull(flow.overviewAttention("empty"));
    }

    @Test public void automaticActivityHasNoOpenUserTaskAndTerminalRunsAreHistory() throws Exception {
        JSONObject command=new JSONObject().put("state","accepted")
            .put("agent_progress",new JSONObject().put("phase","unknown"));
        assertEquals("Automatische Wiederherstellung",IntentFlow.activityStatus(command));
        assertEquals(AMBER,IntentFlow.activityColor(command));
        assertFalse(IntentFlow.activityFinished(command));
        command.getJSONObject("agent_progress").put("phase","running");
        assertEquals(BLUE,IntentFlow.activityColor(command));
        command.put("state","succeeded");
        assertEquals("Abgeschlossen",IntentFlow.activityStatus(command));
        assertEquals(GREEN,IntentFlow.activityColor(command));
        assertTrue(IntentFlow.activityFinished(command));
        command.put("state","failed");
        assertEquals(MUTED,IntentFlow.activityColor(command));
        assertTrue(IntentFlow.activityFinished(command));
        command.getJSONObject("agent_progress").put("phase","interrupted");
        assertEquals("Abgebrochen",IntentFlow.activityStatus(command));
    }

    private static void assertIncompatible(JSONObject snapshot){
        try{IntentFlow.validate(snapshot);fail("Incompatible state accepted");}
        catch(IntentFlow.IncompatibleServer expected){assertTrue(expected.getMessage().contains(IntentState.CAPABILITY));}
    }
}
