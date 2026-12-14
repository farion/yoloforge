package dev.yoloforge.mobile;

import java.util.List;
import org.json.JSONObject;
import org.junit.Test;
import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertTrue;

public final class RunnerWorkTest {
    @Test public void checkpointAndSyncMarkTheRunnerWhileHealthChecksAndWaitingDoNot()throws Exception{
        var snapshot=new JSONObject("""
            {"runners":[{"id":"laptop","connection":"online","last_seen_unix_ms":100000,
                         "opencode":{"status":"unavailable"}}],
             "commands":[{"id":"save","kind":"checkpoint","runner_id":"laptop","state":"accepted"},
                         {"id":"check","kind":"check_open_code","runner_id":"laptop","state":"accepted"},
                         {"id":"next","kind":"target_git","runner_id":"laptop","state":"pending"},
                         {"id":"ask","kind":"run_agent","runner_id":"laptop","state":"accepted"}],
             "questions":[{"command_id":"ask","state":"pending"}]}
            """);
        var nodes=Infrastructure.nodes(snapshot,List.of(),"","Online",0,true,false,100100);
        assertTrue(nodes.get(2).working());
        assertTrue(nodes.get(2).facts().contains("1 aktiv · 1 wartet auf Antwort · 1 eingereiht"));
        snapshot.getJSONArray("commands").getJSONObject(0).put("state","succeeded");
        assertFalse(Infrastructure.nodes(snapshot,List.of(),"","Online",0,true,false,100100).get(2).working());

        var runner=snapshot.getJSONArray("runners").getJSONObject(0);
        runner.put("project_sync_status",new JSONObject("{\"other\":{\"syncing\":true}}"));
        assertTrue(Infrastructure.runner(runner,true,100100).working());
        assertTrue(Infrastructure.runner(runner,true,100100).facts().contains("Sync läuft"));
        assertFalse(Infrastructure.runner(runner,false,100100).working());
    }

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
        assertEquals(FactoryStyle.RED,node.color());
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
