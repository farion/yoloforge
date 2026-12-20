package dev.yoloforge.mobile;

import org.json.JSONArray;
import org.json.JSONObject;
import org.junit.Test;
import static org.junit.Assert.*;

public class ProjectAutomationTest {
    @Test public void cleanupSnapshotsAreNotNewEventsOnLoadReloadOrRestart() {
        String old="Session ses_old: OpenCode HTTP 503; Zugriff prüfen";
        assertFalse(ProjectAutomation.newCleanupError(null,old));
        assertFalse(ProjectAutomation.newCleanupError(old,old));
        assertFalse(ProjectAutomation.newCleanupError(null,old)); // process restart
        assertFalse(ProjectAutomation.newCleanupError(old,""));
        assertTrue(ProjectAutomation.newCleanupError("",old));
        assertTrue(ProjectAutomation.newCleanupError(old,"Session ses_other: offene Eingaben"));
    }
    @Test public void cleanupDiscardsCachedHistoryAndIgnoresLatePages() throws Exception {
        var list=new ProjectAutomation.TaskList();
        var old=new JSONObject().put("tasks",new JSONArray().put(task(7,"old","integrated")));
        assertEquals(1,list.update(old,ProjectAutomation.timeline(old),java.util.List.of()).size());
        var cleared=new JSONObject().put("cleared_through_ms",100);
        assertTrue(list.update(cleared,ProjectAutomation.timeline(cleared),java.util.List.of()).isEmpty());
        assertTrue(list.commands.isEmpty());
        assertTrue(list.update(old,ProjectAutomation.timeline(old),java.util.List.of()).isEmpty());
        var fresh=new JSONObject().put("cleared_through_ms",100)
            .put("tasks",new JSONArray().put(task(8,"new","integrated")));
        assertEquals(1,list.update(fresh,ProjectAutomation.timeline(fresh),java.util.List.of()).size());
        assertFalse(list.tasks.containsKey("integration/7"));
        assertTrue(list.tasks.containsKey("integration/8"));
    }

    @Test public void legacyGitReadsStayUnderOneSyncWithAllCommandsVisible() throws Exception {
        var list=new ProjectAutomation.TaskList();
        JSONArray git=new JSONArray();
        for(String operation:java.util.List.of("symbolic-ref","status","rev-parse","fetch"))
            git.put(new JSONObject().put("sequence",git.length()+1).put("arguments",new JSONArray().put(operation)));
        var view=new JSONObject().put("git_operations",git);
        var rows=list.update(view,ProjectAutomation.timeline(view),java.util.List.of());
        assertEquals(1,rows.size());
        assertEquals("Sync durchführen",rows.get(0).title());
        assertEquals(4,rows.get(0).steps.size());
    }

    @Test public void intentTitlesUseServerKeysAndNamedSyncEndpoints() throws Exception {
        var a=new ProjectAutomation.Task("integration/7");
        a.metadata=task(7,"command","integrated").put("intent_key","YOLO-123").put("title","foobar");
        assertEquals("YOLO-123 „foobar“ integrieren",a.title());
        a.metadata.remove("title");
        a.metadata.remove("intent_key");
        a.metadata.put("source","personal/id").put("source_name","Laptop");
        assertEquals("Sync durchführen · Laptop · #7",a.title());
        a.metadata.put("source","desktop/id").put("source_name","Desktop (Linux)");
        assertEquals("Sync durchführen · Desktop (Linux) · #7",a.title());
        a.metadata.getJSONObject("progress").put("status","conflict");
        assertEquals("Sync reparieren · Desktop (Linux) · #7",a.title());
        a.metadata.put("source","release/id").remove("source_name");
        assertEquals("Release-Ergebnis integrieren · #7",a.title());
    }

    @Test public void validationTitlesNameTheIntentWithoutClaimingARepair() throws Exception {
        var a=new ProjectAutomation.Task("integration/7");
        a.metadata=task(7,"command","proposed").put("intent_key","YOLO-123");
        for(String state:java.util.List.of("queued","running")){
            a.metadata.getJSONObject("progress").put("validation_state",state);
            assertEquals("YOLO-123 für die Integration validieren",a.title());
        }
        a.metadata.remove("intent_key");
        assertEquals("Integration #7 validieren",a.title());
        a.metadata=null;
        assertEquals("Integration #7 verarbeiten",a.title());
        assertEquals("Integrator-Auftrag",new ProjectAutomation.Task("command/test").title());
    }

    @Test public void standaloneValidationsNeverClaimToRepairSync() throws Exception {
        for(String state:java.util.List.of("queued","running","succeeded","failed","script_error","interrupted")){
            var view=new JSONObject().put("validations",new JSONArray().put(new JSONObject()
                .put("id","run").put("integration",1232).put("state",state).put("started_ms",10)));
            var rows=new ProjectAutomation.TaskList().update(view,ProjectAutomation.timeline(view),java.util.List.of());
            assertEquals(1,rows.size());
            assertEquals("Integration #1232 validieren",rows.get(0).title());
        }
    }

    @Test public void syncQueueOnlyAnimatesActualWork() throws Exception {
        var running=new ProjectAutomation.Task("integration/7");
        running.metadata=task(7,"command","proposed").put("source","desktop/id").put("source_name","Desktop");
        running.metadata.remove("title");
        running.metadata.getJSONObject("progress").put("validation_state","running");
        var waiting=new ProjectAutomation.Task("integration/8");
        waiting.metadata=new JSONObject(running.metadata.toString()).put("integration",8);
        waiting.metadata.getJSONObject("progress").put("integration",8).put("status","queued").put("working",false);
        assertNotEquals(running.title(),waiting.title());
        assertFalse(running.waiting());
        assertTrue(waiting.waiting());
        assertEquals("Wartet auf Git Merge",waiting.current());
        for(String validation:java.util.List.of("queued","succeeded","interrupted")){
            waiting.metadata.getJSONObject("progress").put("status","proposed").put("validation_state",validation);
            assertTrue(waiting.waiting());
        }
        waiting.metadata.getJSONObject("progress").put("blocker","git_failed");
        assertFalse(waiting.waiting());
        waiting.metadata.getJSONObject("progress").remove("blocker");
        waiting.metadata.getJSONObject("progress").put("status","integrated");
        assertFalse(waiting.waiting());
    }

    @Test public void lazyGitPagesStayWithTheirIntentAndDeduplicate() throws Exception {
        var list=new ProjectAutomation.TaskList();
        JSONObject metadata=task(7,"a","integrated");
        list.update(new JSONObject().put("tasks",new JSONArray().put(metadata)),java.util.List.of(),java.util.List.of());
        JSONObject git=new JSONObject().put("sequence",11).put("integration",7).put("exit_code",0)
            .put("arguments",new JSONArray().put("merge-tree")).put("directory","/factory");
        JSONObject page=new JSONObject().put("git_integration",7).put("git_operations",new JSONArray().put(git));
        list.update(page,ProjectAutomation.timeline(page),java.util.List.of());
        var rows=list.update(page,ProjectAutomation.timeline(page),java.util.List.of());
        assertEquals(1,rows.size());assertEquals(1,rows.get(0).steps.size());
        assertTrue(rows.get(0).complete());
    }
    @Test public void syncRowsNameTheirSourceAndTheirActualResultCommit() throws Exception {
        var a=new ProjectAutomation.Task("integration/7");
        a.metadata=new JSONObject().put("integration",7).put("source","desktop/alice")
            .put("progress",new JSONObject().put("status","integrated").put("commit","abcdef1234567890"));
        var b=new ProjectAutomation.Task("integration/8");
        b.metadata=new JSONObject(a.metadata.toString()).put("source","personal/bob");
        assertEquals("Sync durchführen · alice · #7",a.title());
        assertEquals("Sync durchführen · bob · #7",b.title());
        assertNotEquals(a.title(),b.title());
        assertEquals("abcdef123456",a.current());
    }
    private JSONObject task(long id,String command,String state) throws Exception {
        return new JSONObject().put("integration",id).put("title","Login "+id).put("commands",new JSONArray().put(command))
            .put("progress",new JSONObject().put("integration",id).put("status",state).put("working",true));
    }
    @Test public void hierarchicalTasksKeepParallelRepairsAndCompletedFailuresUnderOneParent() throws Exception {
        var list=new ProjectAutomation.TaskList();
        JSONObject a=task(7,"repair-a","conflict"),b=task(8,"repair-b","proposed");
        JSONObject run=new JSONObject().put("id","failed").put("integration",7).put("state","failed")
            .put("started_ms",10).put("finished_ms",20).put("log","FULL failure output");
        JSONObject view=new JSONObject().put("tasks",new JSONArray().put(a).put(b)).put("validations",new JSONArray().put(run));
        var first=list.update(view,ProjectAutomation.timeline(view),java.util.List.of(
            new ConversationHistory.Message("repair-a",new JSONObject().put("id","a").put("text","full answer A"),1,1,25),
            new ConversationHistory.Message("repair-b",new JSONObject().put("id","b").put("text","full answer B"),2,2,25)));
        assertEquals(java.util.List.of("integration/7","integration/8"),first.stream().map(t->t.key).toList());
        assertEquals(1,first.get(0).messages.size());assertEquals(1,first.get(1).messages.size());
        assertEquals("Validierungsfehler beheben",first.get(0).current());
        var failed=first.get(0).steps.get("validations/failed");
        assertTrue(ProjectAutomation.stepDone(failed));assertTrue(ProjectAutomation.stepFailed(failed));
        a.getJSONObject("progress").put("status","integrated");
        var finished=list.update(view,ProjectAutomation.timeline(view),java.util.List.of());
        assertTrue(finished.get(0).complete());assertEquals(2,finished.size());
        assertEquals("FULL failure output",finished.get(0).steps.get("validations/failed").value.getString("log"));
        assertTrue(ProjectAutomation.stepFailed(finished.get(0).steps.get("validations/failed")));
    }
    @Test public void hierarchicalTaskOrderSurvivesCompletionRetriesAndOlderPages() throws Exception {
        var list=new ProjectAutomation.TaskList();
        JSONObject a=task(7,"a","conflict"),b=task(8,"b","proposed"),c=task(9,"c","queued");
        list.update(new JSONObject().put("tasks",new JSONArray().put(a).put(b)),java.util.List.of(),java.util.List.of());
        a.getJSONObject("progress").put("status","integrated");
        var rows=list.update(new JSONObject().put("tasks",new JSONArray().put(b).put(a).put(c)),java.util.List.of(),java.util.List.of());
        assertEquals(java.util.List.of("integration/7","integration/8","integration/9"),rows.stream().map(t->t.key).toList());
        rows=list.update(new JSONObject().put("tasks",new JSONArray().put(task(1,"older","integrated"))),java.util.List.of(),java.util.List.of());
        assertEquals(java.util.List.of("integration/7","integration/8","integration/9","integration/1"),rows.stream().map(t->t.key).toList());
        assertTrue(rows.get(0).complete());
    }
    @Test public void lateTaskOwnershipMovesFullNativeContentWithoutDuplicatingOrReordering() throws Exception {
        var list=new ProjectAutomation.TaskList();
        var message=new ConversationHistory.Message("a",new JSONObject().put("id","prompt").put("text","complete prompt"),1,1,10);
        list.update(new JSONObject(),java.util.List.of(),java.util.List.of(message));
        var rows=list.update(new JSONObject().put("tasks",new JSONArray().put(task(7,"a","conflict")).put(task(8,"b","queued"))),
            java.util.List.of(),java.util.List.of(message));
        assertEquals(java.util.List.of("integration/7","integration/8"),rows.stream().map(t->t.key).toList());
        assertEquals(1,rows.get(0).messages.size());
        assertSame(message,rows.get(0).messages.values().iterator().next());
    }
    @Test public void oneGitCaptureStaysOneTaskAcrossPagesAndDoesNotRewriteSuccessfulSteps() throws Exception {
        var list=new ProjectAutomation.TaskList();
        JSONObject last=new JSONObject().put("sequence",11).put("batch",10).put("batch_failed",true)
            .put("started_ms",30).put("exit_code",0).put("arguments",new JSONArray().put("fetch"));
        JSONObject earlier=new JSONObject().put("sequence",10).put("batch",10).put("batch_failed",true)
            .put("started_ms",20).put("exit_code",1);
        JSONObject parallel=new JSONObject().put("sequence",12).put("batch",12).put("exit_code",0).put("started_ms",40);
        var view=new JSONObject().put("git_operations",new JSONArray().put(last).put(parallel));
        list.update(view,ProjectAutomation.timeline(view),java.util.List.of());
        var older=new JSONObject().put("git_operations",new JSONArray().put(earlier));
        var rows=list.update(older,ProjectAutomation.timeline(older),java.util.List.of());
        assertEquals(java.util.List.of("git-batch/10","git-batch/12"),rows.stream().map(t->t.key).toList());
        assertEquals(2,rows.get(0).steps.size());
        assertFalse(ProjectAutomation.stepFailed(rows.get(0).steps.get("git_operations/11")));
        assertTrue(ProjectAutomation.stepFailed(rows.get(0).steps.get("git_operations/10")));
    }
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
        JSONObject run=new JSONObject().put("state","script_error").put("queued_ms",20).put("started_ms",27).put("finished_ms",30)
            .put("next_action","repair_product");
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
    @Test public void automationKeepsPromptBeforeInstructionsDespiteConflictingClocks() throws Exception {
        var prompt=new ConversationHistory.Message("command",
            new JSONObject("{\"id\":\"prompt\",\"type\":\"user\",\"text\":\"Skip Tests\",\"time\":{\"created\":30}}"),1,1,80);
        var instruction=new ConversationHistory.Message("command",
            new JSONObject("{\"id\":\"instruction\",\"type\":\"synthetic\",\"text\":\"Instructions from: AGENTS.md\",\"time\":{\"created\":10}}"),2,2,80);
        var reply=new ConversationHistory.Message("command",
            new JSONObject("{\"id\":\"reply\",\"type\":\"assistant\",\"text\":\"Done\"}"),3,3,80);
        var task=new ProjectAutomation.Task("integration/1");
        task.messages.put("reply",reply);
        task.messages.put("instruction",instruction);
        task.messages.put("prompt",prompt);
        var nativeRows=task.orderedMessages();
        var expected=java.util.List.of(prompt,instruction,reply);
        assertEquals(expected,nativeRows);
        assertEquals(java.util.List.of(reply,instruction,prompt),new java.util.ArrayList<>(task.messages.values()));
        ProjectAutomation.withNativeScripts(ProjectAutomation.timeline(new JSONObject()),nativeRows);
        assertEquals(expected,nativeRows);
    }
    @Test public void taskAgentMessagesUseArchivePositionsPerCommandAfterOlderPagesAndUpdates() throws Exception {
        var prompt=new ConversationHistory.Message("first",
            new JSONObject("{\"id\":\"prompt\",\"type\":\"user\",\"time\":{\"created\":30}}"),1,1,80);
        var instruction=new ConversationHistory.Message("first",
            new JSONObject("{\"id\":\"instruction\",\"type\":\"synthetic\",\"time\":{\"created\":10}}"),2,2,80);
        var reply=new ConversationHistory.Message("first",
            new JSONObject("{\"id\":\"reply\",\"type\":\"assistant\"}"),3,3,80);
        var updatedReply=new ConversationHistory.Message("first",
            new JSONObject("{\"id\":\"reply\",\"type\":\"assistant\",\"text\":\"Updated\"}"),9,3,100);
        var next=new ConversationHistory.Message("second",
            new JSONObject("{\"id\":\"next\",\"type\":\"user\",\"time\":{\"created\":5}}"),1,1,90);
        var tasks=new ProjectAutomation.TaskList();
        JSONObject view=new JSONObject().put("tasks",new JSONArray().put(new JSONObject()
            .put("integration",1).put("commands",new JSONArray().put("first").put("second"))));
        tasks.update(view,java.util.List.of(),java.util.List.of(reply,next));
        var task=tasks.update(view,java.util.List.of(),java.util.List.of(prompt,instruction,updatedReply)).get(0);
        var jobs=task.agentMessages();
        assertEquals(java.util.List.of("first","second"),new java.util.ArrayList<>(jobs.keySet()));
        assertEquals(java.util.List.of(prompt,instruction,updatedReply),jobs.get("first"));
        assertEquals(java.util.List.of(next),jobs.get("second"));
        assertEquals(java.util.List.of(reply.value().getString("id"),next.value().getString("id"),
            prompt.value().getString("id"),instruction.value().getString("id")),
            task.messages.values().stream().map(row->row.value().optString("id")).toList());
    }
    @Test public void automationTaskOrdersUpdatedAndBackfilledMessagesByNativePosition() throws Exception {
        var list=new ProjectAutomation.TaskList();
        var reply=new ConversationHistory.Message("command",
            new JSONObject("{\"id\":\"reply\",\"type\":\"assistant\",\"text\":\"Working\"}"),2,2,20);
        var task=list.update(new JSONObject(),java.util.List.of(),java.util.List.of(reply)).get(0);
        var prompt=new ConversationHistory.Message("command",
            new JSONObject("{\"id\":\"prompt\",\"type\":\"user\",\"text\":\"Request\"}"),3,1,30);
        var updated=new ConversationHistory.Message("command",
            new JSONObject("{\"id\":\"reply\",\"type\":\"assistant\",\"text\":\"Done\"}"),4,2,40);
        task=list.update(new JSONObject(),java.util.List.of(),java.util.List.of(updated,prompt)).get(0);
        assertEquals(java.util.List.of(prompt,updated),task.orderedMessages());
        assertEquals(java.util.List.of(updated,prompt),new java.util.ArrayList<>(task.messages.values()));
        assertEquals(java.util.List.of(prompt,updated),task.orderedMessages());
    }
    @Test public void failedValidationDoesNotInventAnAgentHandoff() throws Exception {
        for(String state:java.util.List.of("failed","script_error")){
            JSONObject run=new JSONObject().put("state",state).put("started_ms",10).put("finished_ms",20)
                .put("next_action","validation_failed");
            JSONObject view=new JSONObject().put("validations",new JSONArray().put(run));
            assertEquals(1,ProjectAutomation.timeline(view).size());
            assertEquals("validations",ProjectAutomation.timeline(view).get(0).kind);
            assertEquals("Validierung fehlgeschlagen",ProjectAutomation.action("validation_failed"));
        }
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
