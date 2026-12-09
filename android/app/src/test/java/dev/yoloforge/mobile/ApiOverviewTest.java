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
                .put("intent_routing_commands",new JSONObject().put("intent-"+last,"run-"+last)))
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
}
