package dev.yoloforge.mobile;

import org.json.JSONArray;
import org.json.JSONObject;
import org.junit.Test;
import static org.junit.Assert.*;

/** Admission validation runs before a delivery may be acknowledged or rendered. */
public final class ApiIntentStateTest {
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
