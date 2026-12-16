package dev.yoloforge.mobile;

import org.json.JSONArray;
import org.json.JSONObject;
import org.junit.Test;
import static org.junit.Assert.*;

public class ProjectAutomationTest {
    @Test public void engineerTimelineKeepsOnlyItsOwnReleaseAndLeavesIntegrationRecordsVisible() throws Exception {
        JSONArray handoffs=new JSONArray();
        for(String reason:java.util.List.of("engineer_release","release_failed","script_changes",
                "script_conflict","validation_retry","product_repair")){
            handoffs.put(new JSONObject().put("reason",reason).put("release","owned").put("at_ms",10));
        }
        handoffs.put(new JSONObject().put("reason","engineer_release").put("release","integration-release").put("integration",1));
        handoffs.put(new JSONObject().put("reason","engineer_release"));
        JSONObject run=new JSONObject().put("id","validation").put("state","failed").put("started_ms",10)
            .put("finished_ms",20).put("log","test failure").put("next_action","repair_product");
        JSONObject view=new JSONObject().put("handoffs",handoffs).put("validations",new JSONArray().put(run))
            .put("history",new JSONArray().put(new JSONObject().put("id","owned").put("started_unix_ms",11))
                .put(new JSONObject().put("id","unrelated")).put(new JSONObject().put("id","integration-release")));
        var engineer=ProjectAutomation.engineerTimeline(view);
        assertEquals(2,engineer.size());
        assertEquals("handoffs",engineer.get(0).kind);
        assertEquals("engineer_release",engineer.get(0).value.getString("reason"));
        assertEquals("history",engineer.get(1).kind);
        assertEquals("owned",engineer.get(1).value.getString("id"));
        var integration=ProjectAutomation.timeline(view);
        assertTrue(integration.stream().anyMatch(entry->"validations".equals(entry.kind)&&entry.value==run));
        assertTrue(integration.stream().anyMatch(entry->"validation_handoff".equals(entry.kind)));
        assertEquals(8,integration.stream().filter(entry->"handoffs".equals(entry.kind)).count());
        assertTrue(ProjectAutomation.engineerTimeline(new JSONObject()).isEmpty());
    }

    @Test public void validationStatusUsesServerFactsNotLogText() throws Exception {
        JSONObject run=new JSONObject().put("state","failed").put("commit","abc")
            .put("exit_code",1).put("next_action","repair_product")
            .put("log","Earlier command printed SUCCESS but the actual test failed");
        assertEquals("Fehlgeschlagen",ProjectAutomation.status(run.getString("state")));
        assertEquals(FactoryStyle.RED,ProjectAutomation.color(run.getString("state")));
        assertTrue(ProjectAutomation.details(run).contains("Exit: 1"));
        assertTrue(ProjectAutomation.details(run).contains("Integrator repariert die fehlgeschlagene Validierung"));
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
    @Test public void nativeScriptStartAndValidationHandoffUseTheirOwnTimestamps() throws Exception {
        JSONObject tool=new JSONObject("{\"type\":\"tool\",\"tool\":\"bash\",\"state\":{\"status\":\"running\",\"input\":{\"command\":\"bash .factory/validate.sh\"},\"time\":{\"start\":25}}}");
        JSONObject message=new JSONObject().put("id","native").put("role","assistant")
            .put("time",new JSONObject().put("created",10)).put("parts",new JSONArray().put(tool));
        var nativeRow=new ConversationHistory.Message("command",message,2,2,99);
        var later=new ConversationHistory.Message("command",new JSONObject(),1,1,80);
        assertEquals(java.util.List.of(nativeRow,later),ProjectAutomation.chronological(java.util.List.of(later,nativeRow)));
        JSONObject run=new JSONObject().put("state","script_error").put("queued_ms",20).put("started_ms",27).put("finished_ms",30);
        JSONObject view=new JSONObject().put("validations",new JSONArray().put(run));
        var rows=ProjectAutomation.withNativeScripts(ProjectAutomation.timeline(view),java.util.List.of(nativeRow));
        assertEquals(java.util.List.of("validations","native_script","validation_handoff"),rows.stream().map(row->row.kind).collect(java.util.stream.Collectors.toList()));
        assertEquals(25,rows.get(1).time);
        assertEquals("In Ausführung",ProjectAutomation.nativeScriptStatus(tool));
        tool.getJSONObject("state").put("status","completed").getJSONObject("time").put("end",50);
        assertEquals(25,ProjectAutomation.withNativeScripts(ProjectAutomation.timeline(view),java.util.List.of(nativeRow)).get(1).time);
        tool.getJSONObject("state").getJSONObject("input").put("command","cat .factory/validate.sh");
        assertEquals("",ProjectAutomation.scriptCommand(tool));
        assertTrue(ProjectAutomation.handoff("product_repair").contains("→ Integrator"));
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
    @Test public void toolActivityUsesTheCurrentExecutionState() throws Exception {
        JSONObject tool=new JSONObject().put("status","running");
        JSONObject state=new JSONObject();
        assertTrue(ProjectAutomation.toolRunning(tool.put("state",state)));
        assertTrue(ProjectAutomation.toolRunning(tool.put("state",state.put("status","streaming"))));
        for(String status:java.util.List.of("pending","completed","success","failed","error","interrupted")){
            state.put("status",status);
            assertFalse(status,ProjectAutomation.toolRunning(tool));
        }
        assertFalse(ProjectAutomation.toolRunning(new JSONObject()));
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
    @Test public void currentProgressDistinguishesRunningWorkFromWaiting() throws Exception {
        JSONObject progress=new JSONObject().put("status","conflict").put("working",true);
        assertEquals("Factory arbeitet am Git-Konflikt",ProjectAutomation.integrationStatus(progress));
        assertEquals("Wartet auf Bearbeitung des Git-Konflikts",ProjectAutomation.integrationStatus(progress.put("working",false)));
        progress.put("status","proposed");
        assertEquals("Validierung wartet auf geeigneten Projekt-Runner",ProjectAutomation.integrationStatus(progress.put("validation_state","queued")));
        assertEquals("Validierung läuft",ProjectAutomation.integrationStatus(progress.put("validation_state","running")));
    }
}
