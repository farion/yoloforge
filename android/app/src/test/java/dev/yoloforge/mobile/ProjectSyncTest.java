package dev.yoloforge.mobile;

import org.json.JSONArray;
import org.json.JSONObject;
import org.junit.Test;
import static org.junit.Assert.*;

public class ProjectSyncTest {
    @Test public void retriesAreNotTerminalFailuresAndLiveWorkTakesPriority() throws Exception {
        String id="1832c095-eb6c-4699-a3a3-88de0741f48a";
        JSONObject evidence=new JSONObject().put("syncing",false);
        JSONObject runner=new JSONObject().put("id",id).put("name","Laptop").put("connection","online")
            .put("project_sync_status",new JSONObject().put("p",evidence));
        JSONObject state=new JSONObject().put("head","a".repeat(40))
            .put("blocked",new JSONObject().put(id,"Earlier Git attempt"));
        JSONObject snapshot=new JSONObject().put("runners",new JSONArray().put(runner))
            .put("project_sync",new JSONObject().put("p",state));
        assertEquals(ProjectSync.Status.RETRYING,new ProjectSync(snapshot,"p",true).rows.get(0).status());
        evidence.put("syncing",true);
        assertEquals(ProjectSync.Status.RUNNING,new ProjectSync(snapshot,"p",true).rows.get(0).status());
        runner.put("connection","offline");
        assertEquals(ProjectSync.Status.OFFLINE,new ProjectSync(snapshot,"p",true).rows.get(0).status());
    }
}
