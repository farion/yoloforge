package dev.yoloforge.mobile;

import org.json.JSONArray;
import org.json.JSONObject;
import org.junit.Test;
import static org.junit.Assert.*;

public final class DirectOptionsTest {
    @Test public void defaultModelIsRecognizableAndStillUsesServerDefault() throws Exception {
        DirectOptions options=new DirectOptions();
        assertEquals("Default Modell",options.models.get(0).label());
        assertNull(options.models.get(0).value());
        assertTrue(options.selection("runner",0,java.util.List.of()).isNull("model"));
    }

    @Test public void intentMcpsDisplayCatalogNamesInSavedOrderWithoutChangingIds() throws Exception {
        JSONArray selected=new JSONArray("[\"mcp-remote-id\",\"local-id\",\"deleted-id\"]");
        JSONArray choices=new JSONArray("[{\"id\":\"local-id\",\"name\":\"Local docs\"},"
            +"{\"id\":\"mcp-remote-id\",\"name\":\"OpenArt\",\"remote\":true}]");
        assertEquals(java.util.List.of("OpenArt","Local docs","deleted-id"),DirectOptions.mcpNames(selected,choices));
        assertEquals("[\"mcp-remote-id\",\"local-id\",\"deleted-id\"]",selected.toString());
        assertTrue(DirectOptions.mcpNames(new JSONArray(),choices).isEmpty());
        assertEquals(java.util.List.of("mcp-remote-id","local-id","deleted-id"),DirectOptions.mcpNames(selected,null));
    }

    @Test public void refreshedGrantsDropRevokedAndPromotedMcpsButKeepExplicitOptOuts() throws Exception {
        DirectOptions current=new DirectOptions();
        current.addMcps(new JSONObject("{\"required\":[\"promoted\"],\"optional\":[\"remote\",\"new\"]}"),
            new JSONArray("[{\"id\":\"promoted\",\"name\":\"Required\"},{\"id\":\"remote\",\"name\":\"Remote\"},{\"id\":\"new\",\"name\":\"New\"}]"));
        JSONArray local=new JSONArray("[\"revoked\",\"promoted\",\"remote\"]");
        assertEquals("[\"remote\"]",current.reconcile(local).toString());
        assertEquals("[\"revoked\",\"promoted\",\"remote\"]",local.toString());
        assertEquals("[]",current.reconcile(new JSONArray()).toString());
        assertNull(current.reconcile(null));
        assertEquals("[\"remote\"]",current.selection("windows",0,java.util.List.of("revoked","promoted","remote"))
            .getJSONArray("optional_mcps").toString());
    }

    @Test public void engineerRunsOnFactoryWithoutAnyOnlineRunnerOrCheckout() throws Exception {
        IntentFlow flow=new IntentFlow(new JSONObject().put("server_capabilities",
            new JSONArray().put(DirectOptions.FACTORY_ENGINEER_CAPABILITY)).put("runners",new JSONArray()));
        assertTrue(DirectOptions.factoryEngineer(flow,true));
        assertFalse(DirectOptions.factoryEngineer(flow,false));
        assertFalse(DirectOptions.factoryEngineer(new IntentFlow(new JSONObject()),true));
        var choices=DirectOptions.factoryEngineerRunners();
        assertEquals(1,choices.size());
        assertEquals("Factory",choices.get(0).getString("name"));
        assertEquals(DirectOptions.FACTORY_EXECUTOR_ID,new DirectOptions()
            .selection(choices.get(0).getString("id"),0,java.util.List.of()).getString("runner_id"));
    }

    @Test public void chatsOfferOnlineCapableRunnersWithoutCheckoutBindings() throws Exception {
        JSONObject runner=new JSONObject().put("id","bound").put("connection","online")
            .put("opencode",new JSONObject().put("status","ready"))
            .put("capabilities",new JSONArray().put("direct-sessions-v1"));
        JSONObject unbound=new JSONObject(runner.toString()).put("id","unbound");
        JSONObject offline=new JSONObject(runner.toString()).put("id","offline").put("connection","unreachable");
        JSONObject metadata=new JSONObject().put("id","project").put("_metadata",true);
        IntentFlow view=new IntentFlow(new JSONObject().put("projects",new JSONArray().put(metadata))
            .put("runners",new JSONArray().put(runner).put(unbound).put(offline)));
        JSONObject detail=new JSONObject().put("id","project").put("runner_bindings",
            new JSONObject().put("bound",new JSONObject()).put("offline",new JSONObject()));

        assertEquals(2,DirectOptions.runners(view,metadata,null).size());
        var choices=DirectOptions.runners(view,detail,null);
        assertEquals(2,choices.size());
        String selection=new DirectOptions().selection(choices.get(1).getString("id"),0,java.util.List.of()).getString("runner_id");
        assertEquals("unbound",selection);
        JSONObject release=new JSONObject().put("runners",new JSONArray()
            .put(new JSONObject().put("id","bound").put("agent_ready",false)));
        assertTrue(DirectOptions.runners(view,detail,release).isEmpty());
    }

    @Test public void chatsStillRequireNativeReadinessAndChatCapability() throws Exception {
        JSONObject ready=new JSONObject().put("id","ready").put("connection","online")
            .put("opencode",new JSONObject().put("status","ready"))
            .put("capabilities",new JSONArray().put("direct-sessions-v1"));
        JSONObject unsupported=new JSONObject(ready.toString()).put("id","unsupported").put("capabilities",new JSONArray());
        JSONObject unavailable=new JSONObject(ready.toString()).put("id","unavailable")
            .put("opencode",new JSONObject().put("status","unavailable"));
        IntentFlow view=new IntentFlow(new JSONObject().put("runners",new JSONArray().put(ready).put(unsupported).put(unavailable)));
        var choices=DirectOptions.runners(view,new JSONObject(),null);
        assertEquals(1,choices.size());
        assertEquals("ready",choices.get(0).getString("id"));
    }
}
