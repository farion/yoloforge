package dev.yoloforge.mobile;

import org.json.JSONArray;
import org.json.JSONObject;
import org.junit.Test;
import static org.junit.Assert.*;

public final class DirectOptionsTest {
    @Test public void firstPromptUsesRunnerBindingsFromProjectDetail() throws Exception {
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

        assertTrue(DirectOptions.runners(view,metadata,null).isEmpty());
        var choices=DirectOptions.runners(view,detail,null);
        assertEquals(1,choices.size());
        String selection=new DirectOptions().selection(choices.get(0).getString("id"),0,java.util.List.of()).getString("runner_id");
        assertEquals("bound",selection);
        JSONObject release=new JSONObject().put("runners",new JSONArray()
            .put(new JSONObject().put("id","bound").put("agent_ready",false)));
        assertTrue(DirectOptions.runners(view,detail,release).isEmpty());
    }
}
