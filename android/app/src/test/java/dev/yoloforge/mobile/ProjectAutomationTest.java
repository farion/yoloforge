package dev.yoloforge.mobile;

import org.json.JSONArray;
import org.json.JSONObject;
import org.junit.Test;
import static org.junit.Assert.*;

public class ProjectAutomationTest {
    @Test public void validationStatusUsesServerFactsNotLogText() throws Exception {
        JSONObject run=new JSONObject().put("state","failed").put("commit","abc")
            .put("exit_code",1).put("next_action","repair_product")
            .put("log","Earlier command printed SUCCESS but the actual test failed");
        assertEquals("Fehlgeschlagen",ProjectAutomation.status(run.getString("state")));
        assertEquals(FactoryStyle.RED,ProjectAutomation.color(run.getString("state")));
        assertTrue(ProjectAutomation.details(run).contains("Exit: 1"));
        assertTrue(ProjectAutomation.details(run).contains("Merger repariert den Produktfehler"));
        assertTrue(ProjectAutomation.details(run).contains(run.getString("log")));
    }
    @Test public void missingRunnerIsWaitingAndNeverSuccess() {
        assertEquals("Wartet auf Runner",ProjectAutomation.status("queued"));
        assertEquals("Wartet auf geeigneten Projekt-Runner",ProjectAutomation.action("waiting_runner"));
        assertNotEquals(FactoryStyle.GREEN,ProjectAutomation.color("queued"));
        assertEquals("Validierung erfolgreich",ProjectAutomation.action("validated"));
    }
    @Test public void runsKeepTheirServerTimestampsAndOrder() throws Exception {
        JSONArray runs=new JSONArray().put(new JSONObject().put("id","later").put("started_ms",20))
            .put(new JSONObject().put("id","earlier").put("started_ms",10));
        assertEquals("earlier",ProjectAutomation.orderedValidations(runs).get(0).getString("id"));
        assertEquals("later",ProjectAutomation.orderedValidations(runs).get(1).getString("id"));
    }
    @Test public void gitValidationAndAdoptionAreInterleavedChronologically() throws Exception {
        JSONObject view=new JSONObject()
            .put("git_operations",new JSONArray().put(new JSONObject().put("started_ms",10)))
            .put("validations",new JSONArray().put(new JSONObject().put("started_ms",20)))
            .put("integration_events",new JSONArray().put(new JSONObject().put("at_ms",30)));
        assertEquals("git_operations",ProjectAutomation.timeline(view).get(0).kind);
        assertEquals("validations",ProjectAutomation.timeline(view).get(1).kind);
        assertEquals("integration_events",ProjectAutomation.timeline(view).get(2).kind);
    }
}
