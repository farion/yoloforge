package dev.yoloforge.mobile;

import java.io.IOException;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;
import org.json.JSONArray;
import org.json.JSONObject;
import org.junit.Test;

import static org.junit.Assert.*;

public final class ApiOverviewTest {
    private static JSONObject page(int first,int last,boolean more) throws Exception {
        JSONArray rows=new JSONArray();
        for(int i=first;i>=last;i--)rows.put(new JSONObject().put("id","intent-"+i));
        return new JSONObject().put("rows",rows)
            .put("snapshot",new JSONObject().put("boot_id","factory")
                .put("commands",new JSONArray().put(new JSONObject().put("id","run-"+last)))
                .put("session_states",new JSONObject().put("run-"+last,new JSONObject().put("kind","recovering")))
                .put("intent_routing_commands",new JSONObject().put("intent-"+last,"run-"+last))
                .put("intent_integration_activity",new JSONObject().put("intent-"+last,
                    new JSONObject().put("command","merge-"+last).put("git_commands",new JSONArray().put("$ git merge-tree base source")))))
            .put("next",more?new JSONObject().put("sort_key",last).put("id","intent-"+last):JSONObject.NULL);
    }

    @Test public void overviewCollectsAllPagesWithoutChangingTheNavigationQuery() throws Exception {
        JSONObject query=new JSONObject().put("view","overview").put("project","selected");
        List<Long> requests=new ArrayList<>();
        JSONObject board=Api.readView(query,request->{
            assertEquals("selected",request.getString("project"));
            long cursor=request.optLong("before_key",6);
            requests.add(cursor);
            int last=(int)cursor-1;
            return page((int)cursor,last,last>1);
        });
        assertEquals(Arrays.asList(6L,5L,4L,3L,2L),requests);
        JSONArray rows=board.getJSONArray("rows");
        assertEquals(6,rows.length());
        assertEquals("intent-1",rows.getJSONObject(5).getString("id"));
        assertEquals(5,board.getJSONObject("snapshot").getJSONArray("commands").length());
        assertEquals("run-1",board.getJSONObject("snapshot").getJSONObject("intent_routing_commands").getString("intent-1"));
        JSONObject integrations=board.getJSONObject("snapshot").getJSONObject("intent_integration_activity");
        assertEquals(5,integrations.length());
        assertEquals("merge-5",integrations.getJSONObject("intent-5").getString("command"));
        assertEquals("merge-1",integrations.getJSONObject("intent-1").getString("command"));
        assertEquals("$ git merge-tree base source",integrations.getJSONObject("intent-1").getJSONArray("git_commands").getString(0));
        assertEquals(5,board.getJSONObject("snapshot").getJSONObject("session_states").length());
        assertEquals("recovering",board.getJSONObject("snapshot").getJSONObject("session_states").getJSONObject("run-1").getString("kind"));
        assertTrue(board.isNull("next"));
        assertFalse(query.has("before_key"));
    }

    @Test public void taskListStillReadsOnlyTheRequestedPage() throws Exception {
        JSONObject result=Api.readView(new JSONObject().put("view","tasks"),request->{
            assertFalse(request.has("before_key"));
            return page(6,5,true);
        });
        assertFalse(result.isNull("next"));
        assertEquals(2,result.getJSONArray("rows").length());
    }

    @Test(expected=IOException.class)
    public void repeatedOverviewCursorFailsInsteadOfLooping() throws Exception {
        Api.readView(new JSONObject().put("view","overview"),request->page(6,5,true));
    }

    @Test public void logosLoadForUnselectedProjectsAndAreCachedOnlyAtTheMatchingRevision() throws Exception {
        Api api=new Api("http://localhost",null);
        JSONObject active=new JSONObject().put("id","active").put("revision",1);
        JSONObject other=new JSONObject().put("id","other").put("revision",2);
        JSONArray projects=new JSONArray().put(active).put(other);
        JSONObject picker=new JSONObject().put("active",new JSONObject().put("has_logo",false))
            .put("other",new JSONObject().put("has_logo",true));
        JSONObject logo=new JSONObject().put("png_base64","test artwork");
        api.attachPickerArtwork(projects,picker,id->{
            assertEquals("other",id);
            return new JSONObject().put("id",id).put("revision",2).put("logo",logo);
        });
        assertSame(logo,other.getJSONObject("logo"));
        assertFalse(active.has("logo"));
        other.remove("logo");
        api.attachPickerArtwork(projects,picker,id->{throw new AssertionError("Expected cached artwork");});
        assertSame(logo,other.getJSONObject("logo"));
        other.remove("logo");
        other.put("revision",3);
        api.attachPickerArtwork(projects,picker,id->new JSONObject().put("id",id).put("revision",2).put("logo",logo));
        assertFalse(other.has("logo"));
        picker.getJSONObject("other").put("has_logo",false);
        api.attachPickerArtwork(projects,picker,id->{throw new AssertionError("Project has no artwork");});
        assertFalse(other.has("logo"));
    }

    @Test public void missingPickerMetadataLoadsAndCachesArtworkForTheWholeProjectList() throws Exception {
        Api api=new Api("http://localhost",null);
        JSONObject active=new JSONObject().put("id","active").put("revision",1);
        JSONObject other=new JSONObject().put("id","other").put("revision",2);
        JSONArray projects=new JSONArray().put(active).put(other);
        JSONObject logo=new JSONObject().put("png_base64","other artwork");
        List<String> reads=new ArrayList<>();
        api.attachPickerArtwork(projects,null,id->{
            reads.add(id);
            boolean inactive=id.equals("other");
            return new JSONObject().put("id",id).put("revision",inactive?2:1).put("logo",inactive?logo:null);
        });
        assertEquals(Arrays.asList("active","other"),reads);
        assertSame(logo,other.getJSONObject("logo"));
        assertFalse(active.has("logo"));

        other.remove("logo");
        api.attachPickerArtwork(projects,new JSONObject(),id->{throw new AssertionError("Expected cached result");});
        assertSame(logo,other.getJSONObject("logo"));
        other.remove("logo");
        other.put("revision",3);
        api.attachPickerArtwork(projects,null,id->{
            assertEquals("other",id);
            return new JSONObject().put("id",id).put("revision",3);
        });
        assertFalse(other.has("logo"));
    }
}
