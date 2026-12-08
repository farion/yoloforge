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
    @Test public void validationShortcutSelectsNewestRunOfTheDisplayedIntegration() throws Exception {
        JSONObject expected=new JSONObject().put("id","expected").put("integration",4).put("started_ms",20);
        JSONObject view=new JSONObject().put("validations",new JSONArray()
            .put(new JSONObject().put("id","unrelated").put("integration",5).put("started_ms",30))
            .put(expected)
            .put(new JSONObject().put("id","older").put("integration",4).put("started_ms",10)));
        assertSame(expected,ProjectAutomation.validationToOpen(view,4));
        assertNull(ProjectAutomation.validationToOpen(view,6));
    }
    @Test public void gitLogUsesExactArgumentsAndDoesNotTreatAncestryAsAProcessError() throws Exception {
        JSONObject git=new JSONObject().put("arguments",new JSONArray().put("merge-base").put("--is-ancestor").put("a b'c").put(""))
            .put("directory","/worktree").put("exit_code",1).put("started_ms",10).put("finished_ms",25);
        assertEquals("$ git merge-base --is-ancestor 'a b'\\''c' ''\n/worktree\nKein Vorfahr (Exit 1) · 15 ms",ProjectAutomation.gitDetails(git));
        assertEquals("Git konnte nicht gestartet werden.",ProjectAutomation.gitStatus(git.put("spawn_failed",true)));
        assertEquals("Durch Signal beendet",ProjectAutomation.gitStatus(git.put("spawn_failed",false).put("exit_code",JSONObject.NULL)));
    }
    @Test public void completedProgressIsOnlyHiddenWhenItsOwnAdoptionEventIsVisible() throws Exception {
        JSONObject progress=new JSONObject().put("integration",4).put("status","integrated");
        JSONArray events=new JSONArray().put(new JSONObject().put("integration",5).put("step","factory_merged"));
        JSONObject view=new JSONObject().put("integration_progress",progress).put("integration_events",events);
        assertSame(progress,ProjectAutomation.integrationProgress(view));
        events.put(new JSONObject().put("integration",4).put("step","factory_merged"));
        assertNull(ProjectAutomation.integrationProgress(view));
    }
}
