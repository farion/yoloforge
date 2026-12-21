package dev.yoloforge.mobile;

import org.json.JSONArray;
import org.json.JSONObject;
import org.junit.Test;
import static org.junit.Assert.*;

public class ProjectReleaseTest {
    @Test public void titleExplainsAutomaticTagAndKeepsExistingTags() throws Exception {
        JSONObject run = new JSONObject().put("status", "running").put("tag", " \t");
        assertEquals("Tag wird noch automatisch gesetzt …", ProjectRelease.title(run));
        for (String key : new String[]{"RESUME_TAG", "RELEASE_TAG", "TAG"}) {
            run.put("attributes", new JSONObject().put(key, "v1.2.3"));
            assertEquals("v1.2.3", ProjectRelease.title(run));
        }
        run.put("tag", "v2.0.0");
        assertEquals("v2.0.0", ProjectRelease.title(run));
        run.remove("tag");
        run.remove("attributes");
        for (String status : new String[]{"succeeded", "failed", "cancelled"}) {
            run.put("status", status);
            assertEquals("Kein Tag gesetzt", ProjectRelease.title(run));
        }
    }

    @Test public void durationUsesOnlyTheRecordedTerminalInterval() throws Exception {
        JSONObject run = new JSONObject().put("status", "running").put("started_unix_ms", 10000);
        assertNull(ProjectRelease.duration(run));
        run.put("finished_unix_ms", 3671999);
        assertNull(ProjectRelease.duration(run));
        for (String status : new String[]{"succeeded", "failed", "cancelled"}) {
            run.put("status", status);
            assertEquals("Dauer: 1 h 1 min 1 s", ProjectRelease.duration(run));
        }
        run.remove("finished_unix_ms");
        assertNull(ProjectRelease.duration(run));
        run.put("finished_unix_ms", 9999);
        assertNull(ProjectRelease.duration(run));
        long[] intervals = {999, 59000, 60000, 3600000, 90061000};
        String[] durations = {"0 s", "59 s", "1 min 0 s", "1 h 0 min 0 s", "25 h 1 min 1 s"};
        for (int i = 0; i < intervals.length; i++) {
            run.put("finished_unix_ms", 10000 + intervals[i]);
            assertEquals("Dauer: " + durations[i], ProjectRelease.duration(run));
        }
    }

    private JSONObject definition(String script,String manifest)throws Exception{
        return new JSONObject().put("script",script).put("manifest_blob",manifest)
            .put("manifest",new JSONObject().put("attributes",new JSONArray()
                .put(new JSONObject().put("key","TEXT").put("kind","text").put("default","default"))
                .put(new JSONObject().put("key","NUMBER").put("kind","number"))
                .put(new JSONObject().put("key","CHOICE").put("kind","choice")
                    .put("options",new JSONArray().put("new")).put("default","new"))));
    }

    @Test public void refreshKeepsCompatibleInputsWithoutMutatingServerDefinition()throws Exception{
        JSONObject old=definition("one","old"),next=definition("two","new");
        JSONObject form=ProjectRelease.refreshedForm(old,next,new JSONObject()
            .put("TEXT","keep").put("NUMBER",12.5).put("CHOICE","removed"));
        JSONArray fields=form.getJSONObject("manifest").getJSONArray("attributes");
        assertEquals("keep",fields.getJSONObject(0).getString("default"));
        assertEquals(12.5,fields.getJSONObject(1).getDouble("default"),0);
        assertEquals("new",fields.getJSONObject(2).getString("default"));
        assertEquals("default",next.getJSONObject("manifest").getJSONArray("attributes").getJSONObject(0).getString("default"));
        assertEquals("two",form.getString("script"));
        assertEquals("new",form.getString("manifest_blob"));
    }

    @Test public void changedManifestRefreshesTheFormWithoutFilteringRunners()throws Exception{
        JSONObject old=definition("same","old"),next=definition("same","new");
        JSONObject runner=new JSONObject().put("configuration",new JSONObject().put("state","ready").put("definition",next));
        assertFalse(ProjectRelease.sameDefinition(old,ProjectRelease.definition(runner)));
        assertTrue(ProjectRelease.sameDefinition(next,ProjectRelease.definition(runner)));
        assertFalse(ProjectRelease.sameDefinition(old,null));
    }
}
