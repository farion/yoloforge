package dev.yoloforge.mobile;

import org.json.JSONArray;
import org.json.JSONObject;
import org.junit.Test;
import static org.junit.Assert.*;

public final class ProjectEngineerTest {
    @Test public void allEngineerLinksUseProjectIdentityNotAnAgentSession() {
        assertTrue(ProjectEngineer.isEngineer("engineer"));
        for (String role : new String[]{"merger","orchestrator","direct","",null})
            assertFalse(ProjectEngineer.isEngineer(role));
    }

    @Test public void missingSnapshotRequiresTheCanonicalEndpointNotAReadOnlySession() {
        assertNull(ProjectEngineer.direct(null,"project"));
        assertNull(ProjectEngineer.direct(new JSONArray(),"project"));
    }

    @Test public void reopeningSelectsTheSameDirectWithOrWithoutANativeRoot() throws Exception {
        JSONObject engineer=new JSONObject().put("id","engineer").put("project_id","project")
            .put("release_agent",true);
        JSONArray snapshot=new JSONArray()
            .put(new JSONObject().put("id","chat").put("project_id","project"))
            .put(new JSONObject().put("id","other").put("project_id","other").put("release_agent",true))
            .put(engineer);
        assertSame(engineer,ProjectEngineer.direct(snapshot,"project"));
        engineer.put("root_command_id","native");
        assertSame(engineer,ProjectEngineer.direct(snapshot,"project"));
        engineer.remove("root_command_id");
        assertSame(engineer,ProjectEngineer.direct(snapshot,"project"));
    }
}
