package dev.yoloforge.mobile;

import android.graphics.Bitmap;
import android.graphics.Canvas;
import android.view.View;
import android.view.ViewGroup;
import android.widget.TextView;
import androidx.test.ext.junit.runners.AndroidJUnit4;
import androidx.test.platform.app.InstrumentationRegistry;
import org.json.JSONObject;
import org.junit.Test;
import org.junit.runner.RunWith;

import java.util.ArrayList;
import java.util.List;
import java.util.concurrent.atomic.AtomicReference;

import static dev.yoloforge.mobile.FactoryStyle.*;
import static org.junit.Assert.*;

@RunWith(AndroidJUnit4.class)
public final class InfrastructureTest {
    @Test public void topologyCacheRetainsObservationsOfflineAndRejectsOtherEndpoints()throws Exception{
        var observations=new Infrastructure.Observations();
        String first="https://first.example",second="https://second.example";
        var initial=new JSONObject().put("server_version","1.2.3");
        var polled=new JSONObject().put("server_version","1.2.4");
        var desktop=new JSONObject().put("id","desktop:fixture").put("name","Fixture Desktop");
        observations.open(first,initial);
        observations.update(first,polled,List.of(desktop));
        observations.open(first,initial); // Reopen after an unsuccessful refresh.
        var offline=observations.nodes("Offline",MUTED,false,false,100000);
        assertTrue(offline.get(0).facts().contains("v1.2.4"));
        assertEquals("Fixture Desktop",offline.get(2).title());

        observations.open(first,new JSONObject().put("server_version","1.2.5"));
        assertTrue(observations.nodes("Online",GREEN,true,false,100000).get(0).facts().contains("v1.2.5"));
        observations.open(second,new JSONObject().put("server_version","2.0.0"));
        observations.update(first,polled,List.of(desktop));
        var switched=observations.nodes("Online",GREEN,true,false,100000);
        assertTrue(switched.get(0).facts().contains("v2.0.0"));
        assertEquals(2,switched.size());
    }

    @Test public void cardsUseReportedDetailsAndRetainOfflineObservations()throws Exception{
        JSONObject snapshot=new JSONObject("""
            {"server_version":"1.2.3","protocol_version":1,
             "runners":[{"id":"r","name":"Build Runner","connection":"online","location":"server",
                         "ip":"192.0.2.4","ping_ms":13,"version":"1.2.1","last_seen_unix_ms":100000,
                         "opencode":{"status":"ready","version":"1.0.0"}}],
             "commands":[{"id":"a","runner_id":"r","state":"accepted"},
                         {"id":"b","runner_id":"r","state":"accepted"},
                         {"id":"c","runner_id":"r","state":"pending"},
                         {"id":"checkpoint","kind":"checkpoint","runner_id":"r","state":"accepted"},
                         {"id":"check","kind":"check_open_code","runner_id":"r","state":"accepted"}],
             "manual_sessions":["a","b","c","check"],
             "questions":[{"command_id":"b","state":"pending"}]}
            """);
        JSONObject own=new JSONObject().put("id","device:"+Api.CLIENT_ID).put("ip","198.51.100.3")
            .put("observed_unix_ms",100000).put("ping_ms",27);
        JSONObject desktop=new JSONObject("""
            {"name":"Desktop","id":"desktop:other","version":"1.1.0","ip":"192.0.2.5",
              "protocol_version":2,"observed_unix_ms":100000,"operating_system":"Windows"}
            """);
        List<JSONObject> clients=List.of(own,desktop);
        String url="https://factory.example";
        var nodes=Infrastructure.nodes(snapshot,clients,url,"Online",GREEN,true,true,100100);
        assertEquals("Factory-Server",nodes.get(0).title());
        assertEquals(List.of(url,"v1.2.3 · Protokoll 1","Protokoll kompatibel","2 aktiv · 1 wartet auf Antwort · 1 eingereiht"),nodes.get(0).facts());
        assertEquals(4,nodes.size()); // The current device is enriched, not added twice.
        assertTrue(nodes.get(1).facts().contains("198.51.100.3 · Ping 27 ms"));
        assertTrue(nodes.get(1).facts().contains("Über Internet verbunden"));
        assertTrue(nodes.get(2).facts().contains("Protokoll inkompatibel"));
        assertEquals("Desktop (Windows)",nodes.get(2).title());
        assertEquals(R.drawable.ic_desktop,nodes.get(2).icon());
        assertEquals(RED,nodes.get(2).linkColor());
        assertEquals(List.of("192.0.2.4 · Ping 13 ms","Auf dem Factory-Server","v1.2.1","OpenCode: bereit · 1.0.0",
            "2 aktiv · 1 wartet auf Antwort · 1 eingereiht"),nodes.get(3).facts());
        assertTrue(nodes.get(3).working());

        var stale=Infrastructure.nodes(snapshot,clients,url,"Online",GREEN,true,false,131000);
        assertEquals("Kontakt veraltet",stale.get(2).status());
        assertEquals("Wartet auf Runner-Rückmeldung",stale.get(3).status());
        assertFalse(stale.get(3).working());
        var offline=Infrastructure.nodes(snapshot,clients,url,"Offline",MUTED,false,false,100100);
        assertEquals("Offline",offline.get(0).status());
        assertEquals("Kontakt veraltet",offline.get(2).status());
        assertEquals("Stand veraltet",offline.get(3).status());
        assertTrue(offline.get(3).facts().contains("192.0.2.4 · Ping unbekannt"));
        assertTrue(offline.stream().allMatch(node->node.linkColor()==MUTED));
        assertFalse(offline.get(3).working());

        snapshot.getJSONArray("commands").getJSONObject(0).put("state","succeeded");
        snapshot.getJSONArray("commands").getJSONObject(3).put("state","succeeded");
        var waiting=Infrastructure.nodes(snapshot,clients,url,"Online",GREEN,true,true,100100);
        assertFalse(waiting.get(3).working()); // An open question and a queued command are not work.
    }

    @Test public void livePresenceReplacesOnlyRunners()throws Exception{
        var snapshot=new JSONObject("{\"commands\":[{\"id\":\"work\"}],\"runners\":[{\"id\":\"old\"}]}");
        var presence=new JSONObject("{\"runners\":[{\"id\":\"live\"}],\"clients\":[]}");
        var merged=Infrastructure.withPresence(snapshot,presence);
        assertEquals("old",snapshot.getJSONArray("runners").getJSONObject(0).getString("id"));
        assertEquals("live",merged.getJSONArray("runners").getJSONObject(0).getString("id"));
        assertSame(snapshot.getJSONArray("commands"),merged.getJSONArray("commands"));
    }

    @Test public void activeReleaseMarksOnlyTheAssignedOnlineRunner()throws Exception{
        var runner=new JSONObject("{\"id\":\"release\",\"connection\":\"online\",\"last_seen_unix_ms\":100000,\"release_running\":true}");
        var idle=new JSONObject("{\"id\":\"idle\",\"connection\":\"online\",\"last_seen_unix_ms\":100000}");
        assertTrue(Infrastructure.runner(runner,true,100100).working());
        assertTrue(Infrastructure.runner(runner,true,100100).facts().contains("Release läuft"));
        assertFalse(Infrastructure.runner(idle,true,100100).working());
        assertFalse(Infrastructure.runner(runner,false,100100).working());
        runner.remove("release_running");
        assertFalse(Infrastructure.runner(runner,true,100100).working());
    }

}
