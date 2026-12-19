package dev.yoloforge.mobile;

import java.util.List;
import org.json.JSONObject;
import org.junit.Test;
import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertTrue;

public final class RunnerWorkTest {
    @Test public void onlyCurrentQuestionsThatStillNeedAnAnswerCount()throws Exception{
        var snapshot=new JSONObject("""
            {"runners":[{"id":"laptop","connection":"online","last_seen_unix_ms":100000}],
             "commands":[
               {"id":"old","runner_id":"laptop","kind":"run_agent","state":"accepted",
                "created_unix_ms":1,"agent_progress":{"phase":"waiting_input"}},
               {"id":"now","runner_id":"laptop","kind":"run_agent","state":"accepted",
                "created_unix_ms":2,"agent_spec":{"continuation":{"root_command_id":"old"}},"agent_progress":{"phase":"running"}},
               {"id":"delivery","runner_id":"laptop","kind":"run_agent","state":"accepted","agent_progress":{"phase":"waiting_input"}},
               {"id":"automation","runner_id":"laptop","kind":"run_agent","state":"accepted","agent_progress":{"phase":"waiting_input"}},
               {"id":"ask","runner_id":"laptop","kind":"run_agent","state":"accepted","agent_progress":{"phase":"waiting_input"}}],
             "questions":[{"command_id":"old","state":"pending"},
                          {"command_id":"delivery","state":"answer_queued"},
                          {"command_id":"automation","state":"pending","orchestration_note":"automation pending"},
                          {"command_id":"ask","state":"pending"}]}
            """);
        var nodes=Infrastructure.nodes(snapshot,List.of(),"","Online",0,true,false,100100);
        assertTrue(nodes.get(0).facts().contains("1 aktiv · 1 wartet auf Antwort"));
        assertTrue(nodes.get(2).facts().contains("1 aktiv · 1 wartet auf Antwort"));
    }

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
        assertEquals(List.of("Fehlerhaft · Snapshot upload: HTTP 500: bundle rejected"),
            Infrastructure.runnerWork(snapshot,"laptop",true,100100).lines());
        runner.put("issues",new org.json.JSONArray());
        assertEquals("Online",Infrastructure.runner(runner,true,100100).status());
        assertEquals(List.of("Keine laufenden Tätigkeiten."),
            Infrastructure.runnerWork(snapshot,"laptop",true,100100).lines());
    }

    @Test public void showsOneOpenCodeReadNoticeAndKeepsBothTechnicalDetails()throws Exception{
        var snapshot=new JSONObject("""
            {"runners":[{"id":"laptop","connection":"online","last_seen_unix_ms":100000,"issues":[
                {"operation":"Command 123","message":"OpenCode read transport unavailable"},
                {"operation":"Command polling and maintenance","message":"Reading session: OpenCode read transport unavailable"},
                {"operation":"Snapshot upload","message":"HTTP 500: bundle rejected"}]}],"runner_work":{}}
            """);
        var work=Infrastructure.runnerWork(snapshot,"laptop",true,100100);
        assertEquals(List.of(Infrastructure.OPENCODE_READ_NOTICE,
            "Fehlerhaft · Snapshot upload: HTTP 500: bundle rejected"),work.lines());
        assertEquals(List.of("Command 123: OpenCode read transport unavailable",
            "Command polling and maintenance: Reading session: OpenCode read transport unavailable"),work.readFailures());
    }

    @Test public void deliveryWaitIsYellowAndClearsWithFreshPresenceWithoutHidingOtherFailures()throws Exception{
        var runner=new JSONObject("""
            {"id":"laptop","connection":"online","last_seen_unix_ms":100000,
             "opencode":{"status":"ready"},"issues":[
               {"operation":"Result delivery 123","message":"Factory nicht erreichbar"}]}
            """);
        var snapshot=new JSONObject().put("runners",new org.json.JSONArray().put(runner))
            .put("runner_work",new JSONObject());
        var observations=new Infrastructure.Observations();
        observations.open("factory",snapshot);
        var node=Infrastructure.runner(runner,true,100100);
        assertEquals(Infrastructure.RESULT_DELIVERY_PENDING,node.status());
        assertEquals(FactoryStyle.AMBER,node.color());
        assertEquals(FactoryStyle.AMBER,node.linkColor());
        var work=observations.runnerWork("laptop",true,100100);
        assertEquals(List.of(Infrastructure.RESULT_DELIVERY_PENDING+"\n"+Infrastructure.RESULT_DELIVERY_NOTICE),work.lines());
        assertEquals(List.of("Result delivery 123: Factory nicht erreichbar"),work.deliveryFailures());
        assertEquals(FactoryStyle.AMBER,observations.runnerNode("laptop",true,100100).color());
        runner.getJSONArray("issues").put(new JSONObject().put("operation","Command 456").put("message","Workspace storage full").put("retrying",false));
        assertEquals(FactoryStyle.RED,Infrastructure.runner(runner,true,100100).color());
        runner.getJSONArray("issues").remove(0);
        assertEquals(FactoryStyle.RED,Infrastructure.runner(runner,true,100100).color());
        runner.put("issues",new org.json.JSONArray());
        observations.update("factory",snapshot,null);
        assertEquals("Online",Infrastructure.runner(runner,true,100100).status());
        assertEquals(FactoryStyle.GREEN,Infrastructure.runner(runner,true,100100).color());
        assertEquals("Online",observations.runnerNode("laptop",true,100100).status());
        assertEquals(List.of("Keine laufenden Tätigkeiten."),observations.runnerWork("laptop",true,100100).lines());
        assertTrue(observations.runnerWork("laptop",true,100100).deliveryFailures().isEmpty());
    }

    @Test public void legacyDeliveryAndAutomaticRetriesAreYellowButStoppedRecoveryStaysRed()throws Exception{
        var runner=new JSONObject("""
            {"id":"windows","connection":"online","last_seen_unix_ms":100000,"issues":[
              {"operation":"Result delivery 123","message":"Factory nicht erreichbar"},
              {"operation":"Command 123","message":"Uploading snapshot bundle for command 123: Factory nicht erreichbar"}]}
            """);
        var snapshot=new JSONObject().put("runners",new org.json.JSONArray().put(runner))
            .put("runner_work",new JSONObject());
        assertEquals(FactoryStyle.AMBER,Infrastructure.runner(runner,true,100100).color());
        var work=Infrastructure.runnerWork(snapshot,"windows",true,100100);
        assertEquals(2,work.deliveryFailures().size());
        assertEquals(List.of(Infrastructure.RESULT_DELIVERY_PENDING+"\n"+Infrastructure.RESULT_DELIVERY_NOTICE),work.lines());
        // The first attempt alone, from an older runner, is also retryable.
        runner.getJSONArray("issues").remove(0);
        assertEquals(FactoryStyle.AMBER,Infrastructure.runner(runner,true,100100).color());
        for(String operation:List.of("Original input cleanup","Agent session deletion","Direct cleanup",
            "Input file cleanup","Session archive import","Runner maintenance","Command 789",
            "Command receive","Command wait 123")){
            String message="Factory nicht erreichbar";
            runner.put("issues",new org.json.JSONArray().put(new JSONObject().put("operation",operation).put("message",message)));
            assertEquals(operation,FactoryStyle.AMBER,Infrastructure.runner(runner,true,100100).color());
            assertFalse(Infrastructure.runnerWork(snapshot,"windows",true,100100).lines().get(0).startsWith("Fehlerhaft"));
        }
        runner.getJSONArray("issues").put(new JSONObject().put("operation","Command 456").put("message","Workspace storage full").put("retrying",false));
        assertEquals(FactoryStyle.RED,Infrastructure.runner(runner,true,100100).color());
    }

    @Test public void retryRecoveryCyclesNeverFlashRedAndExplicitStoppedRecoveryIsRed()throws Exception{
        var runner=new JSONObject("""
            {"id":"laptop","connection":"online","last_seen_unix_ms":100000,"opencode":{"status":"ready"}}
            """);
        for(String operation:List.of("Command receive","Command wait 123","Command 123","New retry operation",
            "Result delivery 123")){
            var issue=new JSONObject().put("operation",operation).put("message","Factory nicht erreichbar");
            if(operation.equals("New retry operation"))issue.put("retrying",true);
            for(int attempt=0;attempt<100;attempt++){
                runner.put("issues",new org.json.JSONArray().put(issue));
                assertEquals(FactoryStyle.AMBER,Infrastructure.runner(runner,true,100100).color());
                assertEquals(FactoryStyle.AMBER,Infrastructure.runner(runner,true,100100).linkColor());
                runner.put("issues",new org.json.JSONArray());
                assertEquals(FactoryStyle.GREEN,Infrastructure.runner(runner,true,100100).color());
            }
            issue.put("retrying",false);
            runner.put("issues",new org.json.JSONArray().put(issue));
            assertEquals(FactoryStyle.RED,Infrastructure.runner(runner,true,100100).color());
            assertFalse(Infrastructure.isResultDeliveryIssue(issue));
            var snapshot=new JSONObject().put("runners",new org.json.JSONArray().put(runner))
                .put("runner_work",new JSONObject());
            assertTrue(Infrastructure.runnerWork(snapshot,"laptop",true,100100).lines().get(0).startsWith("Fehlerhaft"));
        }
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
            observations.runnerWork("hetzner",true,100100).lines());
        assertEquals(List.of("Keine laufenden Tätigkeiten."),observations.runnerWork("laptop",true,100100).lines());
        assertEquals(List.of("Keine Verbindung zur Factory."),observations.runnerWork("hetzner",false,100100).lines());
        presence.put("runner_work",new JSONObject());
        presence.getJSONArray("runners").getJSONObject(0).remove("release_running");
        presence.getJSONArray("runners").getJSONObject(0).remove("project_sync_status");
        observations.update("https://factory.example",Infrastructure.withPresence(live,presence),null);
        assertEquals(List.of("Keine laufenden Tätigkeiten."),observations.runnerWork("hetzner",true,100100).lines());
        presence.remove("runner_work");
        presence.put("runner_activity",new JSONObject("{\"hetzner\":{\"running\":1}}"));
        observations.update("https://factory.example",Infrastructure.withPresence(live,presence),null);
        assertEquals(List.of("Laufende Agentenaufträge werden geladen …"),
            observations.runnerWork("hetzner",true,100100).lines());
        var fallback=Infrastructure.readLegacyWork("hetzner",query->{
            assertEquals("infrastructure",query.getString("view"));
            if(!query.has("before_sequence"))return new JSONObject("""
                {"next_sequence":12,"snapshot":{"boot_id":"factory","commands":[
                    {"id":"other","runner_id":"laptop","kind":"run_agent","state":"accepted"},
                    {"id":"waiting","runner_id":"hetzner","kind":"run_agent","state":"accepted",
                     "agent_progress":{"phase":"waiting_input"}}]}}
                """);
            assertEquals(12,query.getLong("before_sequence"));
            return new JSONObject("""
                {"snapshot":{"boot_id":"factory","commands":[
                    {"id":"job","runner_id":"hetzner","kind":"run_agent","state":"accepted",
                     "intent_key":"OTHER-42","stream_id":"stream","agent_spec":{"role":"reviewer"}}],
                    "streams":[{"id":"stream","project_id":"other"}],"projects":[{"id":"other","name":"Other project"}]}}
                """);
        });
        var legacy=Infrastructure.withPresence(navigation,presence).put("_legacy_runner_work",fallback);
        observations.update("https://factory.example",legacy,null);
        assertEquals(List.of("Reviewer · Other project · OTHER-42"),observations.runnerWork("hetzner",true,100100).lines());
        observations.update("https://factory.example",legacy.put("_legacy_runner_work",new org.json.JSONArray()),null);
        assertEquals(List.of("Für die vollständige Auftragsliste ist ein Factory-Server-Update erforderlich."),
            observations.runnerWork("hetzner",true,100100).lines());
    }
}
