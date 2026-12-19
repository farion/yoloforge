package dev.yoloforge.mobile;

import java.net.SocketTimeoutException;
import javax.net.ssl.SSLHandshakeException;
import org.json.JSONArray;
import org.json.JSONObject;
import org.junit.Test;
import static org.junit.Assert.*;

public final class DesktopParityTest {
    @Test public void resourceMemoryShowsOnlyTotalIncludingChildrenInMib() throws Exception {
        JSONObject usage=new JSONObject().put("process_memory_bytes",358L*1024*1024)
            .put("own_process_memory_bytes",98L*1024*1024);
        assertEquals(java.util.List.of("CPU — · Host —","RAM 358 MiB","Host-RAM: — / —"),
            Infrastructure.resourceFacts(java.util.List.of(),usage,true));
        usage.remove("own_process_memory_bytes");
        assertEquals(java.util.List.of("CPU — · Host —","RAM 358 MiB","Host-RAM: — / —"),
            Infrastructure.resourceFacts(java.util.List.of(),usage,true));
        usage.put("process_memory_bytes",1536L*1024*1024);
        assertEquals(java.util.List.of("CPU — · Host —","RAM 1536 MiB","Host-RAM: — / —"),
            Infrastructure.resourceFacts(java.util.List.of(),usage,true));
        assertEquals(java.util.List.of("RAM: Stand veraltet"),
            Infrastructure.resourceFacts(java.util.List.of(),usage,false));
        assertTrue(Infrastructure.resourceFacts(java.util.List.of(),null,true).isEmpty());
    }

    @Test public void resourceMemoryUsesCurrentServerPresenceInsteadOfOldSnapshot() throws Exception {
        JSONObject old=new JSONObject().put("server_resources",new JSONObject().put("process_memory_bytes",999));
        JSONObject usage=new JSONObject().put("process_memory_bytes",358L*1024*1024)
            .put("own_process_memory_bytes",98L*1024*1024);
        JSONObject presence=new JSONObject().put("runners",new JSONArray()).put("server_resources",usage);
        JSONObject merged=Infrastructure.withPresence(old,presence);
        var server=Infrastructure.nodes(merged,java.util.List.of(),"","Online",0,true,false,1000).get(0);
        assertTrue(server.facts().contains("RAM 358 MiB"));
        assertEquals(999,old.getJSONObject("server_resources").getLong("process_memory_bytes"));
        presence.remove("server_resources");
        assertFalse(Infrastructure.withPresence(old,presence).has("server_resources"));
    }
    @Test public void runnerActivityUsesGlobalPresenceWithoutScopedCommands() throws Exception {
        JSONObject presence=new JSONObject().put("runners",new JSONArray()
            .put(new JSONObject().put("id","working").put("connection","online").put("last_seen_unix_ms",1000))
            .put(new JSONObject().put("id","waiting").put("connection","online").put("last_seen_unix_ms",1000)))
            .put("runner_activity",new JSONObject()
                .put("working",new JSONObject().put("running",1))
                .put("waiting",new JSONObject().put("waiting",1)));
        JSONObject sync=new JSONObject();
        JSONObject observed=Infrastructure.withPresence(sync,presence);
        var nodes=Infrastructure.nodes(observed,java.util.List.of(),"","Online",0,true,false,1000);
        assertTrue(nodes.get(2).working());
        assertFalse(nodes.get(3).working());
        assertTrue(nodes.get(3).facts().contains("1 wartet auf Antwort"));
        assertFalse(Infrastructure.nodes(observed,java.util.List.of(),"","Offline",0,false,false,1000).get(2).working());
        presence.put("runner_activity",new JSONObject());
        assertFalse(Infrastructure.nodes(Infrastructure.withPresence(sync,presence),java.util.List.of(),"","Online",0,true,false,1000).get(2).working());
        assertFalse(sync.has("runner_activity"));
    }
    @Test public void onlyTransientSignInFailuresRetry() {
        assertTrue(Api.retrySignIn(new SocketTimeoutException()));
        for(int status:new int[]{408,429,500,502,503,504})assertTrue(Api.retrySignIn(new Api.HttpFailure(status)));
        for(int status:new int[]{400,401,403,404,409})assertFalse(Api.retrySignIn(new Api.HttpFailure(status)));
        assertFalse(Api.retrySignIn(new SSLHandshakeException("invalid certificate")));
        assertFalse(Api.retrySignIn(new IntentFlow.IncompatibleServer()));
    }
    @Test public void releaseIndicatorUsesRunningHistoryNotProjectBusyFlag() throws Exception {
        JSONObject overview=new JSONObject().put("busy",true);
        assertFalse(ProjectRelease.hasRunningRelease(null));
        assertFalse(ProjectRelease.hasRunningRelease(overview));
        assertTrue(ProjectRelease.busyReason(overview).contains("Projekt fortsetzen"));
        JSONObject release=new JSONObject().put("status","running").put("cancel_requested",true);
        overview.put("history",new JSONArray().put(new JSONObject().put("status","succeeded")).put(release));
        assertTrue(ProjectRelease.hasRunningRelease(overview));
        assertTrue(ProjectRelease.busyReason(overview).contains("automatisch freigegeben"));
        release.put("status","cancelled");
        assertFalse(ProjectRelease.hasRunningRelease(overview));
        assertTrue(ProjectRelease.busyReason(overview).contains("Projekt fortsetzen"));
    }
}
