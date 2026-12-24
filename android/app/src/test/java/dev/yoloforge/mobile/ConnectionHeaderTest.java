package dev.yoloforge.mobile;

import org.json.JSONArray;
import org.json.JSONObject;
import org.junit.Test;
import static org.junit.Assert.*;

public class ConnectionHeaderTest {
    @Test public void runnerHealthIsGlobalWhileSyncBarsRemainProjectScoped() throws Exception {
        JSONObject runner=new JSONObject().put("id","r").put("name","Runner")
            .put("connection","online").put("last_seen_unix_ms",1000)
            .put("opencode",new JSONObject().put("status","ready"))
            .put("project_sync_status",new JSONObject()
                .put("current",new JSONObject().put("applied","head").put("confirmed",true))
                .put("pending",new JSONObject()).put("blocked",new JSONObject()));
        JSONObject snapshot=new JSONObject().put("runners",new JSONArray().put(runner))
            .put("runner_activity",new JSONObject())
            .put("project_sync",new JSONObject()
                .put("current",new JSONObject().put("head","head"))
                .put("pending",new JSONObject().put("repairs",new JSONObject().put("r",new JSONObject())))
                .put("blocked",new JSONObject().put("blocked",new JSONObject().put("r","Storage unavailable"))));
        var projects=java.util.List.of("current","pending","blocked");
        var statuses=java.util.List.of(ProjectSync.Status.CURRENT,ProjectSync.Status.QUEUED,ProjectSync.Status.RETRYING);
        for(boolean online:new boolean[]{true,false}) {
            for(int i=0;i<projects.size();i++) {
                String project=projects.get(i);
                var sync=new ProjectSync(snapshot,project,online);
                var item=ConnectionHeader.items(snapshot,snapshot,sync,project,online,"Online",FactoryStyle.GREEN,1000).get(1);
                assertEquals(online?FactoryStyle.GREEN:FactoryStyle.MUTED,item.color());
                assertEquals(online?"Online":"Offline",item.info().component().status());
                assertEquals(online?statuses.get(i):ProjectSync.Status.OFFLINE,item.sync());
            }
        }
    }

    @Test public void roleIconsAndInfrastructureTextFollowCapabilityNotLocationOrConnection() throws Exception {
        for(String location:java.util.List.of("server","local")) {
            for(boolean noIntents:new boolean[]{false,true}) {
                for(boolean online:new boolean[]{false,true}) {
                    JSONObject runner=new JSONObject().put("id","r").put("name","Runner")
                        .put("version","2.3").put("location",location)
                        .put("connection","online").put("last_seen_unix_ms",1000)
                        .put("opencode",new JSONObject().put("status","ready"));
                    if(noIntents) runner.put("capabilities",new JSONArray().put("no-intents-v1"));
                    JSONObject presence=new JSONObject().put("runners",new JSONArray().put(runner));
                    var node=Infrastructure.runner(runner,online,1000);
                    var item=ConnectionHeader.items(presence,presence,new ProjectSync(null,null,false),
                        null,online,"Online",FactoryStyle.GREEN,1000).get(1);
                    int expected=noIntents?R.drawable.ic_chat_circle_text:R.drawable.ic_cpu;
                    String label=noIntents?"Nur Chats":"Chats & Intents";
                    assertEquals(expected,node.icon());
                    assertEquals(expected,item.icon());
                    assertTrue(node.facts().contains(label));
                    assertTrue(item.hint().contains(label));
                    assertEquals("Runner",item.name());
                    assertEquals("2.3",item.detail()); // Header adds no role text.
                    assertEquals(online?FactoryStyle.GREEN:FactoryStyle.MUTED,node.color());
                }
            }
        }
        assertEquals(R.drawable.ic_cpu,RunnerRole.icon(null));
        assertFalse(RunnerRole.noIntents(new JSONObject().put("capabilities",new JSONArray().put("future-feature"))));
    }

    @Test public void unreachableRunnerIsGrayInInfrastructureAndHeaderDespiteCachedWorkAndErrors() throws Exception {
        JSONObject runner=new JSONObject().put("id","r").put("name","Runner")
            .put("connection","unreachable").put("last_seen_unix_ms",1000).put("release_running",true)
            .put("opencode",new JSONObject().put("status","unsupported"))
            .put("resources",new JSONObject().put("workspace_error","Workspace storage full"))
            .put("issues",new JSONArray().put(new JSONObject().put("operation","Command 123")
                .put("message","Workspace storage full").put("retrying",false)));
        JSONObject presence=new JSONObject().put("runners",new JSONArray().put(runner))
            .put("runner_activity",new JSONObject().put("r",new JSONObject().put("running",1)));
        var sync=new ProjectSync(null,null,false);
        for(long now:new long[]{1000,62000}) {
            var nodes=Infrastructure.nodes(presence,java.util.List.of(),"","Online",FactoryStyle.GREEN,true,false,now);
            var node=nodes.stream().filter(n->n.kind()==Infrastructure.Kind.RUNNER).findFirst().orElseThrow();
            assertEquals("Nicht erreichbar",node.status());
            assertEquals(FactoryStyle.MUTED,node.color());
            assertEquals(FactoryStyle.MUTED,node.linkColor());
            assertFalse(node.working());
            var item=ConnectionHeader.items(presence,presence,sync,null,true,"Online",FactoryStyle.GREEN,now).get(1);
            assertEquals(FactoryStyle.MUTED,item.color());
            assertEquals(FactoryStyle.MUTED,item.info().component().color());
            assertEquals("Offline",item.info().component().status());
        }
    }

    @Test public void componentTooltipsSeparateStatusVersionSyncResourcesAndOnlyRealActivity() throws Exception {
        JSONObject usage=new JSONObject().put("process_memory_bytes",358L*1024*1024)
            .put("own_process_memory_bytes",98L*1024*1024).put("process_cpu_percent",12).put("host_cpu_percent",30)
            .put("host_memory_used_bytes",6L*1024*1024*1024).put("host_memory_total_bytes",16L*1024*1024*1024);
        JSONObject runner=new JSONObject().put("id","r").put("name","Runner").put("version","2.3")
            .put("connection","online").put("last_seen_unix_ms",1000).put("resources",usage)
            .put("opencode",new JSONObject().put("status","ready"));
        JSONObject presence=new JSONObject().put("server_version","1.2").put("server_resources",usage)
            .put("runners",new JSONArray().put(runner)).put("runner_activity",new JSONObject());
        var sync=new ProjectSync(null,null,false);
        var items=ConnectionHeader.items(presence,presence,sync,null,true,"Online",FactoryStyle.GREEN,1000);
        var info=items.get(1).info();
        assertEquals("2.3",info.description());
        assertEquals("Online",info.component().status());
        assertEquals(FactoryStyle.GREEN,info.component().color());
        assertEquals("",info.component().activity());
        assertEquals("",info.component().sync());
        assertEquals("",info.component().notes());
        assertEquals(java.util.List.of("CPU 12 % · Host 30 %","RAM 358 MiB","Host-RAM: 6.0 GiB / 16.0 GiB"),
            info.component().resources());
        assertEquals(info.component().resources(),items.get(0).info().component().resources());
        assertFalse(info.plainText().contains("Aktion"));
        assertFalse(info.plainText().contains("Leerlauf"));
        runner.put("release_running",true);
        assertEquals("Release läuft",ConnectionHeader.items(presence,presence,sync,null,true,
            "Online",FactoryStyle.GREEN,1000).get(1).info().component().activity());
        var offline=ConnectionHeader.items(presence,presence,sync,null,false,"Verbinde...",FactoryStyle.BLUE,1000);
        assertEquals(FactoryStyle.BLUE,offline.get(0).info().component().color());
        assertEquals("1.2",offline.get(0).info().description());
        assertEquals("Offline",offline.get(1).info().component().status());
        assertEquals(FactoryStyle.MUTED,offline.get(1).info().component().color());
        assertEquals(java.util.List.of("RAM: Stand veraltet"),offline.get(1).info().component().resources());
    }

    @Test public void showsFactoryAndEveryRunnerWithoutLocalCopies() throws Exception {
        JSONArray runners=new JSONArray();
        for(int i=0;i<12;i++)runners.put(new JSONObject().put("id","r"+i).put("name","Runner "+i)
            .put("version","2.3").put("location",i==0?"server":"local")
            .put("connection",i==11?"offline":"online").put("last_seen_unix_ms",1000)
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
        assertEquals(13,items.size());
        assertEquals("factory",items.get(0).key());
        assertEquals("1.2",items.get(0).detail());
        assertEquals(ProjectSync.Status.CURRENT,items.get(0).sync());
        assertEquals(ProjectSync.Status.CURRENT,items.get(1).sync());
        assertEquals(R.drawable.ic_cpu,items.get(1).icon());
        assertEquals(R.drawable.ic_cpu,items.get(2).icon());
        assertEquals(FactoryStyle.BLUE,items.get(2).color());
        assertEquals(ProjectSync.Status.OFFLINE,items.get(12).sync());
        assertTrue(items.stream().noneMatch(item->item.key().startsWith("cop")));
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

    @Test public void missingEmptyAndFailedCopyReadsNeverAddHeaderPlaceholders() throws Exception {
        JSONObject snapshot=new JSONObject().put("server_capabilities",
            new JSONArray().put(ProjectSync.TARGETS_CAPABILITY));
        for(boolean online:new boolean[]{false,true}){
            for(int state=0;state<3;state++){
                JSONObject view=new JSONObject().put("copies_read_failed",state==2);
                if(state!=0)view.put("copies",new JSONObject().put("entries",new JSONArray()));
                ProjectSync sync=ProjectSync.fromStatus(view,"p",online);
                var items=ConnectionHeader.items(snapshot,snapshot,sync,"p",online,"Verbunden",FactoryStyle.GREEN,1000);
                assertEquals(1,items.size());
                assertEquals("factory",items.get(0).key());
            }
        }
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
        assertEquals(ProjectSync.Status.COPY_OFFLINE,sync.copyStatus(copy,true));
        copy.put("fresh",true).put("phase","idle").put("commit","old");
        assertEquals(ProjectSync.Status.QUEUED,sync.copyStatus(copy,true));
    }
}
