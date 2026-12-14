package dev.yoloforge.mobile;

import java.util.List;
import org.json.JSONObject;
import org.junit.Test;
import static org.junit.Assert.assertEquals;

public final class RunnerWorkTest {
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
