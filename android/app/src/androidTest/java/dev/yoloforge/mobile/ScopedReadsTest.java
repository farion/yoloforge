package dev.yoloforge.mobile;

import androidx.test.ext.junit.runners.AndroidJUnit4;
import org.json.JSONArray;
import org.json.JSONObject;
import org.junit.Test;
import org.junit.runner.RunWith;
import static org.junit.Assert.*;

@RunWith(AndroidJUnit4.class)
public final class ScopedReadsTest {
    @Test public void onePagePreservesCursorWithoutFetchingHistory() throws Exception {
        try(DelayedFactory factory=new DelayedFactory()){
            JSONObject row=new JSONObject().put("id","intent").put("preview","Preview")
                .put("status","draft").put("has_prompt",true).put("attachment_count",7);
            JSONObject cursor=new JSONObject().put("sort_key",42).put("id","intent");
            factory.reply("POST "+Api.VIEW_PATH,200,new JSONObject()
                .put("snapshot",new JSONObject().put("tickets",new JSONArray())
                    .put("server_capabilities",new JSONArray().put(IntentState.CAPABILITY)))
                .put("rows",new JSONArray().put(row)).put("next",cursor).toString());
            Api api=new Api(factory.endpoint(),"test");
            JSONObject query=new JSONObject().put("view","tasks").put("project","project")
                .put("q","search").put("bucket","draft");
            JSONObject page=api.view(query);
            assertEquals(1,factory.count("POST "+Api.VIEW_PATH));
            assertEquals(42,page.getJSONObject("_page").getLong("sort_key"));
            assertEquals("search",page.getJSONObject("_query").getString("q"));
            assertTrue(page.getJSONArray("tickets").getJSONObject(0).getBoolean("_metadata"));
            assertEquals(7,page.getJSONArray("tickets").getJSONObject(0).getInt("attachment_count"));
            assertFalse(page.getJSONArray("tickets").getJSONObject(0).has("files"));
        }
    }

    @Test public void unsupportedServerDoesNotFallBackToFullSnapshot() throws Exception {
        try(DelayedFactory factory=new DelayedFactory()){
            factory.reply("POST "+Api.VIEW_PATH,404,"{}");
            try{
                new Api(factory.endpoint(),"test").view(new JSONObject().put("view","overview"));
                fail("An incompatible server must be reported");
            }catch(Api.HttpFailure failure){assertEquals(404,failure.status);}
            assertEquals(1,factory.count("POST "+Api.VIEW_PATH));
            assertEquals(0,factory.count("GET /v1/desktop/snapshot"));
            assertEquals(0,factory.count("GET /v1/snapshot"));
        }
    }

    @Test public void oversizedViewIsRejectedBeforeParsing() throws Exception {
        try(DelayedFactory factory=new DelayedFactory()){
            factory.reply("POST "+Api.VIEW_PATH,200,new JSONObject().put("snapshot",
                new JSONObject().put("unexpected","x".repeat(200_001))).toString());
            try{
                new Api(factory.endpoint(),"test").view(new JSONObject().put("view","overview"));
                fail("Uncompressed list budget must be enforced");
            }catch(Exception failure){assertTrue(failure.getMessage().contains("Groessenlimit"));}
        }
    }

    @Test public void missingCapabilityAndUnknownStateNeverBecomeQueued() throws Exception {
        try(DelayedFactory factory=new DelayedFactory()){
            JSONObject snapshot=new JSONObject().put("tickets",new JSONArray());
            for(int scenario=0;scenario<3;scenario++){
                if(scenario>0){
                    snapshot.put("server_capabilities",new JSONArray().put(IntentState.CAPABILITY));
                    snapshot.put("tickets",new JSONArray().put(scenario==1?
                        new JSONObject().put("status","future_state"):new JSONObject()));
                }
                factory.reply("POST "+Api.VIEW_PATH,200,new JSONObject().put("snapshot",snapshot).toString());
                try{new Api(factory.endpoint(),"test").view(new JSONObject().put("view","overview"));fail("Incompatible response accepted");}
                catch(IntentFlow.IncompatibleServer expected){assertTrue(expected.getMessage().contains(IntentState.CAPABILITY));}
            }
            assertEquals(0,factory.count("GET /v1/desktop/snapshot"));
            assertEquals(0,factory.count("GET /v1/snapshot"));
        }
    }
}
