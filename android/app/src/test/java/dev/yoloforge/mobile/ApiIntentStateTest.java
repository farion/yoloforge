package dev.yoloforge.mobile;

import org.json.JSONArray;
import org.json.JSONObject;
import org.junit.Test;
import static org.junit.Assert.*;

/** Admission validation runs before a delivery may be acknowledged or rendered. */
public final class ApiIntentStateTest {
    @Test public void freshIntentEnablesKnowledgeWithoutChangingSavedDrafts() throws Exception {
        assertTrue(IntentFlow.composerProjectKnowledge(null));
        JSONObject draft=new JSONObject();
        assertFalse(IntentFlow.composerProjectKnowledge(draft));
        draft.put("include_project_knowledge",false);
        assertFalse(IntentFlow.composerProjectKnowledge(draft));
        draft.put("include_project_knowledge",true);
        assertTrue(IntentFlow.composerProjectKnowledge(draft));
        assertTrue(IntentFlow.composerProjectKnowledge(null));
    }

    @Test public void intentOutboxPreservesExplicitAndLegacyKnowledgeOptOut() throws Exception {
        String path="/v1/tasks/submit";
        JSONObject legacy=new JSONObject().put("task",new JSONObject());
        JSONObject upgraded=Outbox.wireBody(path,legacy);
        assertFalse(legacy.has("include_project_knowledge"));
        assertTrue(upgraded.has("include_project_knowledge"));
        assertFalse(upgraded.getBoolean("include_project_knowledge"));
        for(boolean setting:new boolean[]{false,true}){
            JSONObject body=new JSONObject().put("submission",new JSONObject().put("include_project_knowledge",setting));
            assertEquals(setting,Outbox.wireBody("/v1/tasks/submit-with-model",body)
                .getJSONObject("submission").getBoolean("include_project_knowledge"));
        }
    }

    @Test public void directConversionSendsOnlyTheNestedTaskRequestId() throws Exception {
        JSONObject submission=new JSONObject().put("task",new JSONObject().put("request_id","request"))
            .put("draft",false).put("include_project_knowledge",true);
        JSONObject pending=new JSONObject().put("request_id","request").put("submission",submission)
            .put("implementer",JSONObject.NULL);
        JSONObject wire=Outbox.wireBody("/v1/directs/direct/finish/intent/none/without-changes",pending);
        assertEquals("request",pending.getString("request_id"));
        assertFalse(wire.has("request_id"));
        assertFalse(wire.getJSONObject("submission").has("request_id"));
        assertEquals("request",wire.getJSONObject("submission").getJSONObject("task").getString("request_id"));
        assertTrue(wire.getJSONObject("submission").getBoolean("include_project_knowledge"));
    }

    @Test public void missingIntentSettingsRouteIsNotTheSameAsAMissingIntent(){
        assertTrue(Api.missingIntentSettingsRoute("{\"code\":\"not_found\",\"message\":\"Route not found\"}"));
        assertFalse(Api.missingIntentSettingsRoute("{\"code\":\"not_found\",\"message\":\"Requested aggregate not found\"}"));
        assertFalse(Api.missingIntentSettingsRoute("{\"code\":\"unauthorized\",\"message\":\"Route not found\"}"));
        assertFalse(Api.missingIntentSettingsRoute("<html>404 Not Found</html>"));
    }

    @Test public void modelSubmissionKeepsChoicesAndOnlyTheTaskRequestId() throws Exception {
        JSONObject model=new JSONObject().put("access_id","provider").put("model_id","model");
        JSONObject submission=new JSONObject().put("request_id","request")
            .put("task",new JSONObject().put("request_id","request")).put("grill_me",true);
        JSONObject pending=new JSONObject().put("request_id","request").put("submission",submission)
            .put("implementer",model).put("local_mcps",new JSONArray().put("tool"));
        JSONObject wire=Outbox.wireBody("/v1/tasks/submit-with-model",pending);
        assertTrue(pending.has("request_id"));
        assertFalse(wire.has("request_id"));
        assertFalse(wire.getJSONObject("submission").has("request_id"));
        assertEquals("request",wire.getJSONObject("submission").getJSONObject("task").getString("request_id"));
        assertTrue(wire.getJSONObject("submission").getBoolean("grill_me"));
        assertEquals("model",wire.getJSONObject("implementer").getString("model_id"));
        assertEquals("tool",wire.getJSONArray("local_mcps").getString(0));
    }

    @Test public void releaseWaitNamesTheAutomaticGateWithoutAskingForAnAnswer() throws Exception {
        IntentState state=IntentState.parse("waiting_release");
        JSONObject ticket=new JSONObject().put("status",state.code);
        IntentFlow flow=new IntentFlow(new JSONObject().put("tickets",new JSONArray().put(ticket)));
        assertEquals("Wartet auf Release",flow.status(ticket));
        assertEquals("Waiting for release",state.label(false));
        assertEquals("Orchestrator",state.column);
        assertEquals("backlog",state.lifecycle);
        assertEquals(FactoryStyle.PURPLE,IntentFlow.intentColor(ticket));
        assertFalse(state.requiresAttention());
        assertFalse(state.permits("answer"));
        Api.validateIntentResponse("POST","/v1/tasks",ticket);
    }

    @Test public void concreteExecutionActionIsAlsoUsedInTheSessionHeader() throws Exception {
        JSONObject run=new JSONObject().put("id","run").put("kind","run_agent").put("state","accepted")
            .put("agent_spec",new JSONObject()).put("agent_progress",new JSONObject().put("phase","unknown"));
        JSONObject ticket=new JSONObject().put("execution_command","run");
        IntentFlow flow=new IntentFlow(new JSONObject().put("tickets",new JSONArray().put(ticket)));
        for(IntentState action:new IntentState[]{IntentState.ExecutionReconnecting,IntentState.ExecutionRestoringSession,
            IntentState.ExecutionDeliveringPrompt,IntentState.ExecutionDeliveringFollowup,
            IntentState.ExecutionModelMissing,IntentState.ExecutionModelMismatch,IntentState.ExecutionWaitingSession,
            IntentState.ExecutionWaitingPromptReceipt,IntentState.ExecutionWaitingRuntime}){
            ticket.put("status",action.code);
            assertEquals(action.label(true),flow.sessionStatus(run));
        }
    }
    @Test public void factoryHandoffIsControlTrafficAndNeverAHumanReply() throws Exception {
        JSONObject q=new JSONObject().put("command_id","run").put("external",new JSONObject()
            .put("kind","permission").put("payload",new JSONObject().put("action","factory_handoff")))
            .put("answer",new JSONObject().put("decision","once"));
        JSONObject run=new JSONObject().put("id","run").put("state","accepted");
        IntentFlow flow=new IntentFlow(new JSONObject().put("questions",new JSONArray().put(q)));
        for(String state:new String[]{"pending","answer_queued","answered","rejected","unknown"}){
            q.put("state",state);
            assertTrue(IntentFlow.factoryHandoff(q));
            assertFalse(MainActivity.questionOpen(q));
            assertFalse(IntentFlow.answerQueued(q));
            assertNull(flow.promptQuestionBlocker(run));
            int expected=switch(state){
                case "answer_queued" -> R.string.open_code_handoff_confirming;
                case "answered" -> R.string.open_code_handoff_requested;
                case "rejected" -> R.string.open_code_handoff_retrying;
                default -> R.string.open_code_handoff_processing;
            };
            assertEquals(expected,IntentFlow.factoryHandoffStatus(q));
            assertEquals("once",q.getJSONObject("answer").getString("decision"));
        }
    }
    @Test public void reviewQueueAndRecoveryAreNotRenderedAsRunningValidationOrRedErrors() throws Exception {
        IntentState[] states={IntentState.ValidationQueued,IntentState.ValidationStarting,
            IntentState.ValidationRecovering,IntentState.ValidationFinalizing};
        String[] labels={"Wartet auf Reviewer","Reviewer wird gestartet",
            "Reviewer wird wiederhergestellt","Review wird gespeichert"};
        for(int i=0;i<states.length;i++){
            IntentState state=states[i];
            assertEquals(state,IntentState.parse(state.code));
            assertEquals("validating",state.lifecycle);
            assertEquals("Validation",state.column);
            assertEquals(labels[i],state.label(true));
            assertFalse(state.requiresAttention());
            assertNotEquals("error",state.tone());
            assertNotEquals(IntentState.Validating.label(true),state.label(true));
            Api.validateIntentResponse("POST","/v1/tasks",new JSONObject().put("status",state.code));
        }
    }
    @Test public void allTicketAndEditReceiptsRejectUnknownMissingOrNonObjectStates() throws Exception {
        String[] routes={"/v1/tasks","/v1/tasks/submit","/v1/tasks/intent/action","/v1/tasks/intent/retry",
            "/v1/tasks/intent/discussion","/v1/tasks/intent/discussion-prompt","/v1/tasks/intent/accept-solution",
            "/v1/tasks/intent/skip-blocked-mcp"};
        for(String route:routes){
            for(Object result:new Object[]{JSONObject.NULL,new JSONArray(),new JSONObject(),
                new JSONObject().put("status","future_state")}){
                assertIncompatible("POST",route,result);
            }
            Api.validateIntentResponse("POST",route,new JSONObject().put("status","backlog"));
        }
        for(Object result:new Object[]{JSONObject.NULL,new JSONObject(),new JSONObject().put("ticket",new JSONObject()),
            new JSONObject().put("ticket",new JSONObject().put("status","future_state"))}){
            assertIncompatible("POST","/v1/tasks/intent/edit",result);
        }
        Api.validateIntentResponse("POST","/v1/tasks/intent/edit",
            new JSONObject().put("ticket",new JSONObject().put("status","draft")));
        assertIncompatible("GET","/v1/tasks/intent",new JSONObject());
        assertIncompatible("PATCH","/v1/tickets/intent",new JSONObject().put("status","future_state"));
    }

    @Test public void embeddedTicketsAreValidatedButUnrelatedDomainStatusesAreNotIntents() throws Exception {
        assertIncompatible("GET","/v1/commands/run/execution-context",
            new JSONObject().put("tickets",new JSONArray().put(new JSONObject().put("status","future_state"))));
        Api.validateIntentResponse("GET","/v1/projects/project/releases/release",new JSONObject().put("status","running"));
        Api.validateIntentResponse("POST","/v1/tasks/intent/return-to-draft",new JSONObject().put("state","requested"));
        Api.validateIntentResponse("POST","/v1/commands/run/manual-prompt",
            new JSONObject().put("command",new JSONObject().put("state","accepted")));
    }

    private static void assertIncompatible(String method,String path,Object result){
        try{Api.validateIntentResponse(method,path,result);fail("Invalid ticket receipt accepted: "+path);}
        catch(IntentFlow.IncompatibleServer expected){assertTrue(expected.getMessage().contains(IntentState.CAPABILITY));}
    }
}
