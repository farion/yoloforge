package dev.yoloforge.mobile;

import org.json.JSONArray;
import org.json.JSONObject;
import org.junit.Test;
import static org.junit.Assert.*;

public class ProjectSyncTest {
    @Test public void remoteRunnerIntegrationIsProjectScopedAndUsesStoredCheckoutState() throws Exception {
        String project=java.util.UUID.randomUUID().toString(),runner=java.util.UUID.randomUUID().toString();
        assertEquals("/v1/projects/"+project+"/runner-checkouts/"+runner+"/integrate",
            ProjectSync.runnerCheckoutPath(project,runner));
        JSONObject checkout=new JSONObject().put("runner",runner).put("phase","local_changes");
        assertEquals(ProjectSync.Status.CHECKOUT_CHANGES,ProjectSync.runnerCheckoutStatus(checkout));
        assertEquals(FactoryStyle.AMBER,ProjectSync.runnerCheckoutStatus(checkout).color());
        checkout.put("phase","waiting").put("request",java.util.UUID.randomUUID().toString());
        assertEquals(ProjectSync.Status.CHECKOUT_WAITING,ProjectSync.runnerCheckoutStatus(checkout));
        assertEquals(R.drawable.ic_clock,ProjectSync.runnerCheckoutStatus(checkout).icon());
        checkout.put("error","Git index is locked");
        assertEquals(ProjectSync.Status.UNAVAILABLE,ProjectSync.runnerCheckoutStatus(checkout));
    }
    @Test public void generalIntegratorWorkNeverAnimatesCurrentProjectOrFactory() throws Exception {
        String project="p",runner=java.util.UUID.randomUUID().toString(),head="a".repeat(40);
        JSONObject integration=new JSONObject();
        JSONObject general=new JSONObject().put("waiting",1).put("working",true);
        JSONObject copies=new JSONObject().put("waiting",0).put("working",false);
        JSONObject state=new JSONObject().put("head",head).put("integration",integration)
            .put("integrator",general).put("local_targets",copies);
        JSONObject response=new JSONObject().put("state",state).put("runners",new JSONArray().put(
            new JSONObject().put("id",runner).put("connection","online")
                .put("project_sync_status",new JSONObject().put(project,
                    new JSONObject().put("applied",head).put("confirmed",true)))));
        for(boolean working:new boolean[]{true,false})for(boolean blocked:new boolean[]{false,true}){
            general.put("working",working).put("blocked",blocked);
            ProjectSync sync=ProjectSync.fromStatus(response,project,true);
            assertEquals(ProjectSync.Status.CURRENT,sync.summary);
            assertEquals(ProjectSync.Status.CURRENT,sync.factoryStatus(true));
            assertEquals(FactoryStyle.GREEN,sync.summary.color());
        }
        integration.put("waiting",1);
        ProjectSync sync=ProjectSync.fromStatus(response,project,true);
        assertEquals(ProjectSync.Status.CURRENT,sync.summary);
        assertEquals(ProjectSync.Status.CURRENT,sync.factoryStatus(true));
        integration.put("working",true);
        sync=ProjectSync.fromStatus(response,project,true);
        assertEquals(ProjectSync.Status.CURRENT,sync.summary);
        assertEquals(ProjectSync.Status.CURRENT,sync.factoryStatus(true));
        integration.put("working",false).put("blocked",true);
        assertEquals(ProjectSync.Status.CURRENT,ProjectSync.fromStatus(response,project,true).summary);
        integration.remove("waiting");integration.remove("blocked");
        copies.put("working",true);
        assertEquals(ProjectSync.Status.RUNNING,ProjectSync.fromStatus(response,project,true).summary);
    }

    @Test public void localCopyRemovalTargetsOnlyOneProjectAndDesktop() {
        String project=java.util.UUID.randomUUID().toString(),desktop=java.util.UUID.randomUUID().toString();
        String path=ProjectSync.targetRemovalPath(project,desktop);
        assertEquals("/v1/projects/"+project+"/local-targets/"+desktop,path);
        assertTrue(ProjectSync.targetRemoval("DELETE",path));
        assertFalse(ProjectSync.targetRemoval("GET",path));
        assertFalse(ProjectSync.targetRemoval("DELETE",path+"/extra"));
        assertFalse(ProjectSync.targetRemoval("DELETE","/v1/projects/"+project+"/local-targets"));
        assertFalse(ProjectSync.targetRemoval("DELETE","/v1/projects/invalid/local-targets/"+desktop));
        assertFalse(ProjectSync.targetRemoval("DELETE","/v1/projects/"+project+"/local-targets/invalid"));
    }

    @Test public void mergerInputDoesNotHideActualTransfersOrSyncErrors() throws Exception {
        String id=java.util.UUID.randomUUID().toString(),head="a".repeat(40);
        JSONObject evidence=new JSONObject().put("applied",head).put("confirmed",true);
        JSONObject copies=new JSONObject();
        JSONObject state=new JSONObject().put("head",head).put("local_targets",copies)
            .put("integration",new JSONObject().put("waiting",1).put("working",true).put("blocked",true));
        JSONObject response=new JSONObject().put("state",state).put("requires_input",true)
            .put("runners",new JSONArray().put(new JSONObject().put("id",id).put("connection","online")
                .put("project_sync_status",new JSONObject().put("p",evidence))));
        assertEquals(ProjectSync.Status.CURRENT,ProjectSync.fromStatus(response,"p",true).summary);
        evidence.put("syncing",true);
        assertEquals(ProjectSync.Status.RUNNING,ProjectSync.fromStatus(response,"p",true).summary);
        evidence.put("syncing",false);
        state.put("blocked",new JSONObject().put(id,"Git fetch failed"));
        assertEquals(ProjectSync.Status.RETRYING,ProjectSync.fromStatus(response,"p",true).summary);
        state.remove("blocked");
        copies.put("working",true);
        assertEquals(ProjectSync.Status.RUNNING,ProjectSync.fromStatus(response,"p",true).summary);
        copies.put("working",false).put("blocked",true);
        assertEquals(ProjectSync.Status.NEEDS_INPUT,ProjectSync.fromStatus(response,"p",true).summary);
        copies.put("blocked",false);
        state.put("head","b".repeat(40));
        assertEquals(ProjectSync.Status.UNKNOWN,ProjectSync.fromStatus(response,"p",true).summary);
    }

    @Test public void offlineRunnerNamesConnectionWaitAndUsesNeutralColor() {
        assertEquals("Synchronisation wartet auf Runner-Verbindung",ProjectSync.Status.OFFLINE.runnerLabel());
        assertEquals(FactoryStyle.MUTED,ProjectSync.Status.OFFLINE.color());
    }

    @Test public void offlineCopiesAreNeutralRegardlessOfLastReportedPhase() throws Exception {
        ProjectSync sync=ProjectSync.fromStatus(new JSONObject()
            .put("state",new JSONObject().put("head","main")),"p",true);
        for(String phase:new String[]{"current","syncing","local_changes","waiting","unavailable"}){
            for(boolean online:new boolean[]{false,true})for(boolean fresh:new boolean[]{false,true}){
                if(online && fresh) continue;
                JSONObject copy=new JSONObject().put("phase",phase).put("fresh",fresh).put("commit","main");
                ProjectSync.Status status=sync.copyStatus(copy,online);
                assertEquals(phase+"/"+online+"/"+fresh,ProjectSync.Status.COPY_OFFLINE,status);
                assertEquals(FactoryStyle.MUTED,status.color());
                assertEquals("Warte auf Sync · GUI offline",status.label);
                assertEquals(R.drawable.ic_minus,status.icon());
            }
        }
    }

    @Test public void connectedCopiesKeepTheirActualStatusColors() throws Exception {
        ProjectSync sync=ProjectSync.fromStatus(new JSONObject()
            .put("state",new JSONObject().put("head","main")),"p",true);
        String[] phases={"current","syncing","local_changes","waiting","unavailable"};
        ProjectSync.Status[] statuses={ProjectSync.Status.CURRENT,ProjectSync.Status.RUNNING,
            ProjectSync.Status.LOCAL_CHANGES,ProjectSync.Status.INTEGRATION_WAITING,ProjectSync.Status.UNAVAILABLE};
        int[] colors={FactoryStyle.GREEN,FactoryStyle.BLUE,FactoryStyle.AMBER,FactoryStyle.AMBER,FactoryStyle.RED};
        for(int i=0;i<phases.length;i++){
            JSONObject copy=new JSONObject().put("phase",phases[i]).put("fresh",true).put("commit","main");
            ProjectSync.Status status=sync.copyStatus(copy,true);
            assertEquals(phases[i],statuses[i],status);
            assertEquals(phases[i],colors[i],status.color());
        }
    }

    @Test public void validationAndRepairsReportWorkWaitAndFailureWithoutChangingFactoryReference() throws Exception {
        JSONObject check=new JSONObject().put("integration",380).put("state","failed").put("exit_code",1)
            .put("repair_role","engineer").put("repair_state","accepted");
        JSONObject state=new JSONObject().put("head","a".repeat(40)).put("integration",
            new JSONObject().put("waiting",7).put("working",true).put("blocked",true).put("check",check));
        JSONObject response=new JSONObject().put("state",state).put("runners",new JSONArray());
        for(String phase:new String[]{"queued","running","failed","script_error","interrupted","succeeded"}){
            for(String repair:new String[]{"pending","accepted","failed","succeeded",""}){
                for(boolean input:new boolean[]{false,true}){
                    check.put("state",phase).put("repair_state",repair);
                    response.put("requires_input",input);
                    ProjectSync sync=ProjectSync.fromStatus(response,"p",true);
                    assertEquals(phase+"/"+repair,ProjectSync.Status.CURRENT,sync.factoryStatus(true));
                    ProjectSync.Status expected=ProjectSync.Status.CURRENT;
                    if(phase.equals("running") || ((phase.equals("failed") || phase.equals("script_error")) && repair.equals("accepted")))
                        expected=ProjectSync.Status.RUNNING;
                    else if(phase.equals("queued") || ((phase.equals("failed") || phase.equals("script_error")) && repair.equals("pending")))
                        expected=ProjectSync.Status.INTEGRATION_WAITING;
                    else if(phase.equals("failed") || phase.equals("script_error")) expected=ProjectSync.Status.CHECK_FAILED;
                    if(input && expected!=ProjectSync.Status.CURRENT) expected=ProjectSync.Status.NEEDS_INPUT;
                    assertEquals(phase+"/"+repair,expected,sync.summary);
                    assertEquals(ProjectSync.Status.OFFLINE,sync.factoryStatus(false));
                }
            }
        }
    }

    @Test public void showsDistanceOnlyForTheMatchingFactoryHeadAndCopy() throws Exception {
        JSONObject comparison=new JSONObject().put("head","main").put("distances",new JSONObject()
            .put("old",new JSONObject().put("ahead",0).put("behind",3))
            .put("fork",new JSONObject().put("ahead",2).put("behind",1))
            .put("ahead",new JSONObject().put("ahead",4).put("behind",0)));
        JSONObject response=new JSONObject().put("state",new JSONObject().put("head","main")).put("comparison",comparison);
        ProjectSync sync=ProjectSync.fromStatus(response,"p",true);
        assertEquals("3 Commits zurück",sync.distance("old",sync.comparison));
        assertEquals("Abgezweigt: +2 / −1",sync.distance("fork",sync.comparison));
        assertEquals("Voraus: 4",sync.distance("ahead",sync.comparison));
        assertEquals("Aktuell",sync.distance("main",null));
        assertEquals("Kein Git-Abstand vorhanden",sync.distance("unreported",sync.comparison));
        comparison.put("head","different");
        assertEquals("Kein Git-Abstand vorhanden",sync.distance("old",sync.comparison));
    }

    @Test public void distanceShowsOnlyActualWorkAndTheConcreteGitError() throws Exception {
        JSONObject comparison=new JSONObject().put("head","main").put("distances",new JSONObject());
        JSONObject observations=new JSONObject();
        comparison.put("observations",observations);
        ProjectSync sync=ProjectSync.fromStatus(new JSONObject()
            .put("state",new JSONObject().put("head","main")).put("comparison",comparison),"p",true);
        assertEquals("Kein Git-Abstand vorhanden",sync.distance("copy",comparison));
        observations.put("copy","pending");
        assertEquals("Kein Git-Abstand vorhanden",sync.distance("copy",comparison));
        observations.put("copy","running");
        assertEquals("Berechne Git-Abstand",sync.distance("copy",comparison));
        observations.put("copy","failed");
        comparison.put("errors",new JSONObject().put("copy","fatal: bad object copy"));
        assertEquals("fatal: bad object copy",sync.distance("copy",comparison));
        comparison.put("head","old");
        assertEquals("Kein Git-Abstand vorhanden",sync.distance("copy",comparison));
        assertEquals(FactoryStyle.MUTED,ProjectSync.Status.UNKNOWN.color());
        assertEquals(FactoryStyle.RED,ProjectSync.Status.RETRYING.color());
    }

    @Test public void queuedRepairIsNotRunningWork() throws Exception {
        String runner=java.util.UUID.randomUUID().toString();
        JSONObject evidence=new JSONObject().put("applied","main").put("confirmed",true);
        JSONObject response=new JSONObject().put("state",new JSONObject().put("head","main")
            .put("repairs",new JSONObject().put(runner,java.util.UUID.randomUUID().toString())))
            .put("runners",new JSONArray().put(new JSONObject().put("id",runner).put("connection","online")
                .put("project_sync_status",new JSONObject().put("p",evidence))));
        assertEquals(ProjectSync.Status.QUEUED,ProjectSync.fromStatus(response,"p",true).summary);
        evidence.put("syncing",true);
        assertEquals(ProjectSync.Status.RUNNING,ProjectSync.fromStatus(response,"p",true).summary);
    }

    @Test public void pendingUploadOutranksPassiveCheckoutWait() throws Exception {
        JSONObject copies=new JSONObject().put("waiting",1).put("local_changes",true);
        JSONObject state=new JSONObject().put("head","a".repeat(40)).put("local_targets",copies);
        JSONObject response=new JSONObject().put("state",state).put("runners",new JSONArray());
        ProjectSync sync=ProjectSync.fromStatus(response,"p",true);
        assertEquals(ProjectSync.Status.LOCAL_CHANGES,sync.summary);
        assertEquals("Lokale Änderungen vorhanden",sync.summary.label);
        assertEquals(FactoryStyle.AMBER,sync.summary.color());
        assertEquals(R.drawable.ic_box_arrow_up,sync.summary.icon());
        copies.put("local_changes",false);
        assertEquals(ProjectSync.Status.LOCAL_BEHIND,ProjectSync.fromStatus(response,"p",true).summary);
        copies.put("local_changes",true);
        copies.put("waiting",0);
        assertEquals(ProjectSync.Status.LOCAL_CHANGES,ProjectSync.fromStatus(response,"p",true).summary);
    }
    @Test public void manualErrorsRetryAndSyncAllTakePriorityOverUpload() throws Exception {
        JSONObject copies=new JSONObject().put("local_changes",true);
        JSONObject integration=new JSONObject();
        JSONObject state=new JSONObject().put("head","a".repeat(40))
            .put("local_targets",copies).put("integration",integration);
        JSONObject response=new JSONObject().put("state",state).put("runners",new JSONArray());
        assertEquals(ProjectSync.Status.LOCAL_CHANGES,ProjectSync.fromStatus(response,"p",true).summary);
        integration.put("waiting",1);
        assertEquals(ProjectSync.Status.LOCAL_CHANGES,ProjectSync.fromStatus(response,"p",true).summary);
        integration.put("working",true);
        assertEquals(ProjectSync.Status.LOCAL_CHANGES,ProjectSync.fromStatus(response,"p",true).summary);
        integration.put("blocked",true);
        assertEquals(ProjectSync.Status.LOCAL_CHANGES,ProjectSync.fromStatus(response,"p",true).summary);
        response.put("requires_input",true);
        assertEquals(ProjectSync.Status.LOCAL_CHANGES,ProjectSync.fromStatus(response,"p",true).summary);
        response.put("requires_input",false);
        copies.put("blocked",true);
        assertEquals(ProjectSync.Status.NEEDS_INPUT,ProjectSync.fromStatus(response,"p",true).summary);
        copies.remove("blocked");
        state.put("conflict",new JSONArray().put("b".repeat(40)));
        assertEquals(ProjectSync.Status.RETRYING,ProjectSync.fromStatus(response,"p",true).summary);
        integration.put("working",false);
        assertEquals(ProjectSync.Status.RETRYING,ProjectSync.fromStatus(response,"p",true).summary);
        assertEquals(ProjectSync.Status.RETRYING,ProjectSync.fromStatus(response,"p",true).factoryStatus(true));
        JSONObject check=new JSONObject().put("state","running");
        integration.put("check",check);
        assertEquals(ProjectSync.Status.RETRYING,ProjectSync.fromStatus(response,"p",true).summary);
        check.put("state","failed").put("repair_state","accepted");
        assertEquals(ProjectSync.Status.RETRYING,ProjectSync.fromStatus(response,"p",true).summary);
        assertEquals(ProjectSync.Status.RETRYING,ProjectSync.fromStatus(response,"p",true).factoryStatus(true));
        response.put("requires_input",true);
        assertEquals(ProjectSync.Status.RETRYING,ProjectSync.fromStatus(response,"p",true).summary);
        copies.put("working",true);
        assertEquals(ProjectSync.Status.RUNNING,ProjectSync.fromStatus(response,"p",true).summary);
    }

    @Test public void failedCandidateOverridesAStaleBusyCopyUntilRepairActuallyStarts() throws Exception {
        JSONObject check=new JSONObject().put("integration",1714).put("state","failed").put("exit_code",1);
        JSONObject state=new JSONObject().put("head","main")
            .put("local_targets",new JSONObject().put("working",true))
            .put("integration",new JSONObject().put("check",check));
        JSONObject response=new JSONObject().put("state",state).put("runners",new JSONArray());
        ProjectSync sync=ProjectSync.fromStatus(response,"p",true);
        assertEquals(ProjectSync.Status.CHECK_FAILED,sync.summary);
        assertEquals(FactoryStyle.RED,sync.summary.color());
        assertTrue(sync.validationMessages().get(0).contains("#1714"));
        check.put("repair_state","pending");
        assertEquals(ProjectSync.Status.INTEGRATION_WAITING,ProjectSync.fromStatus(response,"p",true).summary);
        check.put("repair_state","accepted");
        assertEquals(ProjectSync.Status.RUNNING,ProjectSync.fromStatus(response,"p",true).summary);
        check.put("state","succeeded");
        state.put("local_targets",new JSONObject());
        assertEquals(ProjectSync.Status.CURRENT,ProjectSync.fromStatus(response,"p",true).summary);
    }
    @Test public void menuChecksTheConfirmedHeadAndActiveCheckouts() throws Exception {
        String head="a".repeat(40), offline=java.util.UUID.randomUUID().toString();
        JSONObject evidence=new JSONObject().put("confirmed",true).put("applied",head);
        JSONObject runner=new JSONObject().put("id",java.util.UUID.randomUUID().toString()).put("connection","online")
            .put("project_sync_status",new JSONObject().put("p",evidence));
        JSONObject copies=new JSONObject();
        JSONObject state=new JSONObject().put("head",head).put("local_targets",copies)
            .put("blocked",new JSONObject().put(offline,"Earlier Git attempt"))
            .put("repairs",new JSONObject().put(offline,"Queued repair"));
        JSONObject status=new JSONObject().put("runners",new JSONArray().put(runner)).put("state",state);
        ProjectSync sync=ProjectSync.fromStatus(status,"p",true);
        assertEquals(ProjectSync.Status.CURRENT,sync.summary);
        assertTrue(sync.rows.stream().anyMatch(row->row.pending()&&row.status()==ProjectSync.Status.OFFLINE));
        assertEquals(ProjectSync.Status.OFFLINE,ProjectSync.fromStatus(status,"p",false).summary);
        copies.put("waiting",1);
        assertEquals(ProjectSync.Status.LOCAL_BEHIND,ProjectSync.fromStatus(status,"p",true).summary);
        copies.remove("waiting");
        evidence.put("applied","b".repeat(40));
        assertEquals(ProjectSync.Status.UNKNOWN,ProjectSync.fromStatus(status,"p",true).summary);
        copies.put("local_changes",true);
        assertEquals(ProjectSync.Status.LOCAL_CHANGES,ProjectSync.fromStatus(status,"p",true).summary);
        assertEquals(R.drawable.ic_box_arrow_up,ProjectSync.fromStatus(status,"p",true).summary.icon());
        copies.remove("local_changes");
        state.remove("head");
        runner.put("connection","unreachable");
        assertEquals(ProjectSync.Status.UNKNOWN,ProjectSync.fromStatus(status,"p",true).summary);
    }

    @Test public void retriesAreNotTerminalFailuresAndLiveWorkTakesPriority() throws Exception {
        String id="1832c095-eb6c-4699-a3a3-88de0741f48a";
        JSONObject evidence=new JSONObject().put("syncing",false);
        JSONObject runner=new JSONObject().put("id",id).put("name","Laptop").put("connection","online")
            .put("project_sync_status",new JSONObject().put("p",evidence));
        JSONObject state=new JSONObject().put("head","a".repeat(40))
            .put("blocked",new JSONObject().put(id,"Earlier Git attempt"));
        JSONObject snapshot=new JSONObject().put("runners",new JSONArray().put(runner))
            .put("project_sync",new JSONObject().put("p",state));
        assertEquals(ProjectSync.Status.RETRYING,new ProjectSync(snapshot,"p",true).rows.get(0).status());
        evidence.put("syncing",true);
        assertEquals(ProjectSync.Status.RUNNING,new ProjectSync(snapshot,"p",true).rows.get(0).status());
        runner.put("connection","offline");
        assertEquals(ProjectSync.Status.OFFLINE,new ProjectSync(snapshot,"p",true).rows.get(0).status());
    }
}
