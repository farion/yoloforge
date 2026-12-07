package dev.yoloforge.mobile;

import org.json.JSONArray;
import org.json.JSONObject;
import org.junit.Test;
import static org.junit.Assert.*;
import static dev.yoloforge.mobile.FactoryStyle.*;

/** Stateless tests of the real mobile projection, without services or an emulator. */
public final class IntentFlowTest {
    @Test public void pagedStateBlockersNeedNoSyntheticCommandOrHistoricalEvent() throws Exception {
        JSONObject ticket=new JSONObject().put("id","intent").put("status","state_unresolved");
        JSONObject snapshot=new JSONObject().put("tickets",new JSONArray().put(ticket))
            .put("_inbox_order",new JSONArray().put(new JSONObject().put("id","unresolved/intent")));
        assertEquals(1,new IntentFlow(snapshot).inboxStateBlockers().size());
        ticket.put("status","recovery_needs_reply");
        assertEquals(1,new IntentFlow(snapshot).inboxStateBlockers().size());
        // Waiting for a Runner update needs no user action, even with a stale Inbox cursor.
        for(String status:new String[]{"implementation_waiting_runner","implementation_uncertain"}){
            ticket.put("status",status);
            assertEquals(IntentState.ImplementationWaitingRunner,IntentFlow.state(ticket));
            assertTrue(status,new IntentFlow(snapshot).inboxStateBlockers().isEmpty());
        }
        ticket.put("status","in_progress").put("routing_note","Reviewer: Validierung blockiert");
        assertTrue(new IntentFlow(snapshot).inboxStateBlockers().isEmpty());
        ticket.put("status","state_unresolved");
        snapshot.put("_inbox_order",new JSONArray());
        assertTrue(new IntentFlow(snapshot).inboxStateBlockers().isEmpty());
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
                case "Completed" -> IntentFlow.RESULT;
                default -> -1;
            };
            assertEquals(state.code,column,flow.stage(ticket,1_000_000));
            assertEquals(state.code,"Completed".equals(state.column)?-1:column,
                flow.stage(ticket,1_000_000+IntentState.COMPLETION_VISIBLE_MS));
            if("Completed".equals(state.column)){
                assertEquals(IntentFlow.RESULT,flow.stage(ticket,1_000_000+IntentState.COMPLETION_VISIBLE_MS-1));
                assertEquals(IntentFlow.RESULT,flow.stage(ticket,999_999));
            }
            int bucket=state==IntentState.Draft?IntentFlow.DRAFT:
                ("done".equals(state.lifecycle)||"cancelled".equals(state.lifecycle)?IntentFlow.ARCHIVE:IntentFlow.CURRENT);
            assertEquals(state.code,bucket,flow.bucket(ticket));
            for(String action:new String[]{"edit","enqueue","reopen","retry","implement","close","answer","prompt","cancel","handoff","validate","approve","reconcile"})
                assertEquals(state.code+"/"+action,state.permits(action),IntentFlow.permits(ticket,action));
            assertEquals(state.code,state.permits("enqueue")||state.permits("reopen")||state.permits("retry"),IntentAction.Requeue.permittedBy(state));
            assertEquals(state.code,state.permits("implement")||state.permits("retry")||state.permits("reopen"),IntentAction.Implement.permittedBy(state));
            assertEquals(state.code,state.permits("validate"),IntentAction.Validate.permittedBy(state));
            assertEquals(state.code,state.permits("approve"),IntentAction.Merge.permittedBy(state));
            // Explanations, stale legacy flags and command phases never override the server fact.
            ticket.put("draft",state!=IntentState.Draft).put("routing_note","Diskussion offen");
            assertEquals(state.label(true),flow.status(ticket));
            assertEquals(bucket,flow.bucket(ticket));
            assertEquals(column,flow.stage(ticket,1_000_000));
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

    @Test public void ordinaryActionSafeguardsRetainQueuePauseAndWorkSnapshotFences() throws Exception {
        JSONObject ticket=new JSONObject().put("id","intent").put("project_id","p").put("status","blocked");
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
        ticket.put("status","blocked").put("execution_command","run");
        flow=new IntentFlow(snapshot);
        assertNotNull(flow.actionBlocker(ticket,IntentAction.Requeue));
        run.put("state","failed");
        assertNull(flow.actionBlocker(ticket,IntentAction.Requeue));
        snapshot.put("deferred_manual_turns",new JSONArray().put(new JSONObject().put("id","deferred").put("state","pending")
            .put("agent_spec",new JSONObject().put("continuation",new JSONObject().put("root_command_id","run")))));
        assertNotNull(flow.actionBlocker(ticket,IntentAction.Requeue));
    }

    @Test public void futureCompletionClampsAtFirstObservationAndNeverExtendsOnRefresh() throws Exception {
        IntentCompletionVisibility deadlines=new IntentCompletionVisibility();
        JSONObject ticket=new JSONObject().put("id","intent").put("status","done").put("state_changed_unix_ms",9_000_000).put("updated_unix_ms",9_000_000);
        JSONObject snapshot=new JSONObject().put("boot_id","boot").put("tickets",new JSONArray().put(ticket));
        long first=1_000_000;
        deadlines.observe("server",snapshot,first);
        assertEquals(IntentFlow.RESULT,new IntentFlow(snapshot,deadlines).stage(ticket,first));
        ticket.put("updated_unix_ms",10_000_000).put("intent_title","New title").put("routing_note","New explanation");
        deadlines.observe("server",snapshot,first+60_000);
        assertEquals(IntentFlow.RESULT,new IntentFlow(snapshot,deadlines).stage(ticket,first+119_999));
        deadlines.observe("server",snapshot,first+120_000);
        assertEquals(-1,new IntentFlow(snapshot,deadlines).stage(ticket,first+120_000));
        // A new completion is distinguished by its canonical transition timestamp.
        ticket.put("status","in_progress").put("state_changed_unix_ms",first+130_000);deadlines.observe("server",snapshot,first+130_000);
        ticket.put("status","done").put("state_changed_unix_ms",first+140_000);deadlines.observe("server",snapshot,first+140_000);
        assertEquals(IntentFlow.RESULT,new IntentFlow(snapshot,deadlines).stage(ticket,first+140_000));
        assertEquals(-1,new IntentFlow(snapshot,deadlines).stage(ticket,first+260_000));
        ticket.put("state_changed_unix_ms",9_000_000);
        deadlines.observe("other-server",snapshot,first+300_000);
        assertEquals(IntentFlow.RESULT,new IntentFlow(snapshot,deadlines).stage(ticket,first+300_000));
        snapshot.put("boot_id","new-boot");deadlines.observe("other-server",snapshot,first+500_000);
        assertEquals(IntentFlow.RESULT,new IntentFlow(snapshot,deadlines).stage(ticket,first+500_000));
    }

    @Test public void completionWithoutTransitionTimestampNeverFallsBackToUpdatedTime() throws Exception {
        IntentFlow flow=new IntentFlow(new JSONObject());
        JSONObject ticket=new JSONObject().put("id","intent").put("status","done").put("updated_unix_ms",1_000_000);
        assertEquals(-1,flow.stage(ticket,1_000_000));
        ticket.put("state_changed_unix_ms",0);
        assertEquals(-1,flow.stage(ticket,1_000_000));
        ticket.put("state_changed_unix_ms",-1);
        assertEquals(-1,flow.stage(ticket,1_000_000));
        ticket.put("state_changed_unix_ms",1_000_000);
        assertEquals(IntentFlow.RESULT,flow.stage(ticket,1_000_000));
    }

    @Test public void changingOverviewPageDoesNotRestartAFutureCompletionDeadline() throws Exception {
        IntentCompletionVisibility deadlines=new IntentCompletionVisibility();
        JSONObject ticket=new JSONObject().put("id","intent").put("status","done").put("state_changed_unix_ms",9_000_000);
        JSONObject snapshot=new JSONObject().put("boot_id","boot").put("tickets",new JSONArray().put(ticket));
        deadlines.observe("server",snapshot,1_000_000);
        deadlines.observe("server",new JSONObject().put("boot_id","boot").put("tickets",new JSONArray()),1_060_000);
        deadlines.observe("server",snapshot,1_120_000);
        assertEquals(-1,new IntentFlow(snapshot,deadlines).stage(ticket,1_120_000));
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
                boolean relevant=state.requiresAttention()&&("in_progress".equals(state.lifecycle)||"blocked".equals(state.lifecycle));
                assertEquals(state.code,relevant,flow.problemOpen(problem));
                assertEquals(state.code,state.requiresAttention(),flow.attention(ticket)<2);
            }
            String[] statuses={"target_main_blocked","target_main_pending","integration_queued","snapshot_retry","in_progress","blocked"};
            boolean[] expected={false,false,false,false,false,true};
            for(int i=0;i<statuses.length;i++){
                ticket.put("status",statuses[i]);
                assertEquals(statuses[i],expected[i],flow.problemOpen(problem));
            }
        }
        ticket.put("status","target_main_blocked");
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
            int expected=switch(state.tone()){
                case "neutral" -> MUTED;
                case "info" -> BLUE;
                case "warning" -> AMBER;
                case "error" -> RED;
                default -> throw new AssertionError("Unsupported shared tone: "+state.tone());
            };
            assertEquals(state.code,expected,IntentFlow.intentColor(ticket));
            assertEquals(state.code,expected,flow.conversationColor(null,ticket));
            // Neither explanation nor either generated translation controls the color.
            ticket.put("routing_note","Fehlgeschlagen Antwort blockiert");
            assertEquals(state.code,expected,IntentFlow.intentColor(ticket));
            assertEquals(state.label(true),flow.status(ticket));
            assertEquals(state.code,expected,flow.conversationColor(null,ticket));
        }
        assertEquals(AMBER,IntentFlow.intentColor(new JSONObject().put("status","implementation_needs_reply")));
        assertEquals(MUTED,IntentFlow.intentColor(new JSONObject().put("status","discussion_closed")));
        // Historical executions retain their separate technical status palette.
        JSONObject completedRun=new JSONObject().put("id","historical").put("state","succeeded");
        assertEquals(IntentFlow.pillColor("Fertig"),flow.conversationColor(completedRun,null));
    }

    private static void assertIncompatible(JSONObject snapshot){
        try{IntentFlow.validate(snapshot);fail("Incompatible state accepted");}
        catch(IntentFlow.IncompatibleServer expected){assertTrue(expected.getMessage().contains(IntentState.CAPABILITY));}
    }
}
