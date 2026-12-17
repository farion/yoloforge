package dev.yoloforge.mobile;

import static org.junit.Assert.*;
import org.json.JSONArray;
import org.json.JSONObject;
import org.junit.Test;

public final class SentDraftTest {
    private static final String[] FIELDS={"prompt","include_project_knowledge","grill_me",
        "requested_runner","implementer","local_mcps"};

    @Test public void chatIntentWithDefaultOptionsMatchesDeliveredDraft()throws Exception{
        JSONObject draft=new JSONObject().put("prompt","Suche verbessern")
            .put("include_project_knowledge",true).put("requested_runner",JSONObject.NULL)
            .put("images",new JSONArray()).put("files",new JSONArray());
        JSONObject sent=new JSONObject().put("prompt","Suche verbessern")
            .put("include_project_knowledge",true).put("grill_me",false)
            .put("requested_runner","").put("implementer",JSONObject.NULL).put("local_mcps",JSONObject.NULL);
        assertTrue(SentDraft.matches(draft,sent,new JSONObject(),FIELDS));
    }

    @Test public void absentNullAndEmptyOptionsAreEquivalent()throws Exception{
        for(String field:new String[]{"requested_runner","implementer","local_mcps"}){
            for(Object saved:new Object[]{null,JSONObject.NULL,""}){
                for(Object sent:new Object[]{null,JSONObject.NULL,""}){
                    assertTrue(field,SentDraft.matches(new JSONObject().put(field,saved),
                        new JSONObject().put(field,sent),new JSONObject(),field));
                }
            }
        }
    }

    @Test public void editsMadeDuringDeliveryArePreserved()throws Exception{
        for(String field:FIELDS){
            JSONObject draft=new JSONObject().put(field,field.equals("grill_me")?true:"changed");
            JSONObject sent=new JSONObject().put(field,field.equals("grill_me")?false:"original");
            assertFalse(field,SentDraft.matches(draft,sent,new JSONObject(),FIELDS));
        }
        for(String field:new String[]{"images","files"}){
            assertFalse(field,SentDraft.matches(new JSONObject().put(field,new JSONArray().put("new")),
                new JSONObject(),new JSONObject().put(field,new JSONArray().put("sent")),FIELDS));
        }
    }

    @Test public void matchingExplicitOptionsAndAttachmentsCanBeCleared()throws Exception{
        JSONObject content=new JSONObject().put("prompt","Intent").put("grill_me",true)
            .put("requested_runner","runner").put("implementer",new JSONObject().put("model","chosen"))
            .put("local_mcps",new JSONArray().put("mcp")).put("images",new JSONArray().put("image"))
            .put("files",new JSONArray().put("file"));
        assertTrue(SentDraft.matches(new JSONObject(content.toString()),content,content,FIELDS));
        assertTrue(SentDraft.matches(null,content,content,FIELDS));
    }
}
