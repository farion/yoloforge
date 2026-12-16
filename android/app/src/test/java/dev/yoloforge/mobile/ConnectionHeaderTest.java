package dev.yoloforge.mobile;

import org.json.JSONArray;
import org.json.JSONObject;
import org.junit.Test;
import static org.junit.Assert.*;

public class ConnectionHeaderTest {
    @Test public void showsFactoryEveryRunnerAndEveryCopyWithProjectSync() throws Exception {
        JSONArray runners=new JSONArray();
        for(int i=0;i<12;i++)runners.put(new JSONObject().put("id","r"+i).put("name","Runner "+i)
            .put("version","2.3").put("connection",i==11?"offline":"online").put("last_seen_unix_ms",1000)
            .put("project_sync_status",new JSONObject().put("p",new JSONObject().put("applied","head").put("confirmed",true))));
        JSONArray copies=new JSONArray();
        for(int i=0;i<8;i++)copies.put(new JSONObject().put("desktop","c"+i).put("name","Copy "+i)
            .put("path","/work/"+i).put("fresh",true).put("commit","head").put("phase",i==7?"syncing":"idle"));
        JSONObject snapshot=new JSONObject().put("server_version","1.2")
            .put("server_capabilities",new JSONArray().put(ProjectSync.TARGETS_CAPABILITY)).put("runners",runners)
            .put("runner_activity",new JSONObject().put("r1",new JSONObject().put("running",1)));
        ProjectSync sync=ProjectSync.fromStatus(new JSONObject().put("state",new JSONObject().put("head","head"))
            .put("runners",runners).put("copies",new JSONObject().put("entries",copies)),"p",true);
        var items=ConnectionHeader.items(snapshot,snapshot,sync,"p",true,"Verbunden",FactoryStyle.GREEN,1000);
        assertEquals(21,items.size());
        assertEquals("factory",items.get(0).key());
        assertEquals("1.2",items.get(0).detail());
        assertEquals(ProjectSync.Status.CURRENT,items.get(0).sync());
        assertEquals(ProjectSync.Status.CURRENT,items.get(1).sync());
        assertEquals(R.drawable.ic_gear_six,items.get(2).icon());
        assertEquals(FactoryStyle.BLUE,items.get(2).color());
        assertEquals(ProjectSync.Status.OFFLINE,items.get(12).sync());
        assertEquals(ProjectSync.Status.RUNNING,items.get(20).sync());
        assertEquals("copy:c7",items.get(20).key());
        assertTrue(items.get(20).hint().contains("/work/7"));
        var offline=ConnectionHeader.items(snapshot,snapshot,sync,"p",false,"Verbinde...",FactoryStyle.BLUE,1000);
        assertTrue(offline.stream().allMatch(item->item.sync()==ProjectSync.Status.OFFLINE));
        assertEquals("Verbinde...",offline.get(0).detail());
    }

    @Test public void supportsMenuBeforeSnapshotAndWithoutSelectedProject() {
        var items=ConnectionHeader.items(null,null,new ProjectSync(null,null,false),null,false,
            "Nicht verbunden",FactoryStyle.MUTED,1000);
        assertEquals(1,items.size());
        assertEquals("factory",items.get(0).key());
        assertNull(items.get(0).sync());
        assertTrue(items.get(0).hint().contains("Nicht verbunden"));
    }

    @Test public void copyStatusMatchesSyncPageForAllPhasesAndStaleReports() throws Exception {
        ProjectSync sync=ProjectSync.fromStatus(new JSONObject().put("state",new JSONObject().put("head","head")),"p",true);
        JSONObject copy=new JSONObject().put("fresh",true).put("commit","head");
        assertEquals(ProjectSync.Status.CURRENT,sync.copyStatus(copy,true));
        copy.put("phase","local_changes");
        assertEquals(ProjectSync.Status.LOCAL_CHANGES,sync.copyStatus(copy,true));
        copy.put("phase","unavailable");
        assertEquals(ProjectSync.Status.UNAVAILABLE,sync.copyStatus(copy,true));
        copy.put("phase","syncing");
        assertEquals(ProjectSync.Status.RUNNING,sync.copyStatus(copy,true));
        copy.put("fresh",false);
        assertEquals(ProjectSync.Status.OFFLINE,sync.copyStatus(copy,true));
        copy.put("fresh",true).put("phase","idle").put("commit","old");
        assertEquals(ProjectSync.Status.QUEUED,sync.copyStatus(copy,true));
    }
}
