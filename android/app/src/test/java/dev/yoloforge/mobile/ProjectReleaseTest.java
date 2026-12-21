package dev.yoloforge.mobile;

import org.json.JSONArray;
import org.json.JSONObject;
import org.junit.Test;
import static org.junit.Assert.*;

public class ProjectReleaseTest {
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
