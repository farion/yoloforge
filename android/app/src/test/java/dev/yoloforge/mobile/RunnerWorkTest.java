package dev.yoloforge.mobile;

import java.util.List;
import org.json.JSONObject;
import org.junit.Test;
import static org.junit.Assert.assertEquals;

public final class RunnerWorkTest {
    @Test public void operationalFailureIsRedAndItsReasonClearsAfterRecovery()throws Exception{
        var runner=new JSONObject("""
            {"id":"laptop","connection":"online","last_seen_unix_ms":100000,
             "opencode":{"status":"ready"},"issues":[
               {"operation":"Snapshot upload","message":"HTTP 500: bundle rejected"}]}
            """);
        var snapshot=new JSONObject().put("runners",new org.json.JSONArray().put(runner))
            .put("runner_work",new JSONObject());
        var node=Infrastructure.runner(runner,true,100100);
        assertEquals("Fehlerhaft",node.status());
        assertEquals(Infrastructure.RED,node.color());
        assertEquals(List.of("Fehlerhaft · Snapshot upload: HTTP 500: bundle rejected\nAutomatischer Wiederholungsversuch folgt."),
            Infrastructure.runnerWork(snapshot,"laptop",true,100100));
        runner.put("issues",new org.json.JSONArray());
        assertEquals("Online",Infrastructure.runner(runner,true,100100).status());
        assertEquals(List.of("Keine laufenden Tätigkeiten."),
            Infrastructure.runnerWork(snapshot,"laptop",true,100100));
    }

    @Test public void showsGlobalWorkForOnlyTheSelectedRunnerAndClearsItOnRefresh()throws Exception{
        var navigation=new JSONObject("{\"commands\":[]}");
        var presence=new JSONObject("""
            {"runners":[{"id":"hetzner","connection":"online","last_seen_unix_ms":100000,
                          "release_running":true,"project_sync_status":{"p":{"syncing":true}}},
                        {"id":"laptop","connection":"online","last_seen_unix_ms":100000}],
             "runner_work":{"hetzner":[{"kind":"run_agent","role":"reviewer","project":"Other project",
                                         "intent_key":"OTHER-42","title":"Read me"}]}}
            """);
        var observations=new Infrastructure.Observations();
        observations.open("https://factory.example",navigation);
        var live=Infrastructure.withPresence(navigation,presence);
        observations.update("https://factory.example",live,null);
        assertEquals(List.of("Release läuft","Sync läuft","Reviewer · Other project · OTHER-42 · Read me"),
            observations.runnerWork("hetzner",true,100100));
        assertEquals(List.of("Keine laufenden Tätigkeiten."),observations.runnerWork("laptop",true,100100));
        assertEquals(List.of("Keine Verbindung zur Factory."),observations.runnerWork("hetzner",false,100100));
        presence.put("runner_work",new JSONObject());
        presence.getJSONArray("runners").getJSONObject(0).remove("release_running");
        presence.getJSONArray("runners").getJSONObject(0).remove("project_sync_status");
        observations.update("https://factory.example",Infrastructure.withPresence(live,presence),null);
        assertEquals(List.of("Keine laufenden Tätigkeiten."),observations.runnerWork("hetzner",true,100100));
        presence.remove("runner_work");
        presence.put("runner_activity",new JSONObject("{\"hetzner\":{\"running\":1}}"));
        observations.update("https://factory.example",Infrastructure.withPresence(live,presence),null);
        assertEquals(List.of("1 aktiv","Factory liefert keine einzelnen Tätigkeiten."),
            observations.runnerWork("hetzner",true,100100));
    }
}
