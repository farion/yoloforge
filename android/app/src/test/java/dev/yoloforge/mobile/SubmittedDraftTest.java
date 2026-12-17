package dev.yoloforge.mobile;

import static org.junit.Assert.*;
import org.json.JSONArray;
import org.json.JSONObject;
import org.junit.Test;

public final class SubmittedDraftTest {
    private static final String[] FIELDS={"prompt","include_project_knowledge","grill_me",
        "requested_runner","implementer","local_mcps"};
    private JSONObject androidObject(){
        // The JVM org.json dependency otherwise hides Android's JSON-null stringification.
        return new JSONObject(){
            @Override public String optString(String field){
                Object value=opt(field);
                return value==null?"":value.toString();
            }
        };
    }
    private JSONObject draft()throws Exception{
        return androidObject().put("prompt","Chat umsetzen").put("include_project_knowledge",false)
            .put("requested_runner",JSONObject.NULL).put("images",new JSONArray()).put("files",new JSONArray());
    }
    private JSONObject submitted()throws Exception{
        return androidObject().put("prompt","Chat umsetzen").put("include_project_knowledge",false)
            .put("grill_me",false).put("requested_runner","")
            .put("implementer",JSONObject.NULL).put("local_mcps",JSONObject.NULL);
    }
    @Test public void chatConversionWithAutomaticOptionsClearsTheSubmittedDraft()throws Exception{
        assertTrue(SubmittedDraft.matches(draft(),submitted(),new JSONObject(),FIELDS));
    }
    @Test public void missingNullAndEmptyOptionsAreEquivalent()throws Exception{
        for(String field:new String[]{"requested_runner","implementer","local_mcps"}){
            for(Object local:new Object[]{null,JSONObject.NULL,""}){
                for(Object sent:new Object[]{null,JSONObject.NULL,""}){
                    assertTrue(SubmittedDraft.matches(androidObject().put(field,local),
                        androidObject().put(field,sent),new JSONObject(),field));
                }
            }
        }
    }
    @Test public void textAndOptionEditsDuringDeliveryKeepTheDraft()throws Exception{
        for(String field:FIELDS){
            JSONObject changed=draft().put(field,field.equals("include_project_knowledge")||field.equals("grill_me")?true:"changed");
            assertFalse(field,SubmittedDraft.matches(changed,submitted(),new JSONObject(),FIELDS));
        }
    }
    @Test public void changedAttachmentsKeepTheDraft()throws Exception{
        for(String field:new String[]{"images","files"}){
            JSONObject changed=draft().put(field,new JSONArray().put(new JSONObject().put("name","neu")));
            assertFalse(SubmittedDraft.matches(changed,submitted(),new JSONObject(),FIELDS));
            assertFalse(SubmittedDraft.matches(draft(),submitted(),changed,FIELDS));
            assertTrue(SubmittedDraft.matches(changed,submitted(),changed,FIELDS));
        }
    }
    @Test public void explicitModelAndMcpChoicesMustMatch()throws Exception{
        JSONObject content=submitted().put("implementer",new JSONObject().put("model_id","model"))
            .put("local_mcps",new JSONArray().put("mcp"));
        JSONObject local=draft().put("implementer",content.getJSONObject("implementer"))
            .put("local_mcps",content.getJSONArray("local_mcps"));
        assertTrue(SubmittedDraft.matches(local,content,new JSONObject(),FIELDS));
        assertFalse(SubmittedDraft.matches(local,submitted(),new JSONObject(),FIELDS));
    }
    @Test public void alreadyRemovedDraftIsComplete()throws Exception{
        assertTrue(SubmittedDraft.matches(null,submitted(),new JSONObject(),FIELDS));
    }
}
