package dev.yoloforge.mobile;

import org.json.JSONArray;
import org.json.JSONObject;
import org.junit.Test;
import static org.junit.Assert.*;

public final class ModelLabelsTest {
    private JSONObject selection(String key,String provider)throws Exception{
        return new JSONObject().put(key,provider).put("model_id","gpt-6.1-sol");
    }
    @Test public void resolvesProfilesAndSelectionsWithoutChangingTheirIds()throws Exception{
        JSONArray accesses=new JSONArray().put(new JSONObject().put("id","factory-openai-123").put("name","OpenAI Sub"));
        for(String key:new String[]{"provider_id","access_id"}){
            JSONObject model=selection(key,"factory-openai-123");
            assertEquals("gpt-6.1-sol / OpenAI Sub",ModelLabels.label(model,key,accesses));
            assertEquals("factory-openai-123",model.getString(key));
        }
        accesses.getJSONObject(0).put("name","My subscription");
        assertEquals("gpt-6.1-sol / My subscription",ModelLabels.label(selection("access_id","factory-openai-123"),"access_id",accesses));
    }
    @Test public void missingNamesAndLegacyProvidersRemainUsable()throws Exception{
        assertEquals("",ModelLabels.label(null,"access_id",null));
        assertEquals("gpt-6.1-sol",ModelLabels.label(selection("access_id",""),"access_id",null));
        assertEquals("gpt-6.1-sol / openai",ModelLabels.label(selection("provider_id","openai"),"provider_id",new JSONArray()));
        JSONArray accesses=new JSONArray().put(new JSONObject().put("id","factory-openai-123").put("name"," "));
        assertEquals("gpt-6.1-sol",ModelLabels.label(selection("access_id","factory-openai-123"),"access_id",accesses));
        assertEquals("gpt-6.1-sol",ModelLabels.label(selection("provider_id","factory-openai-123"),"provider_id",null));
        assertEquals("gpt-6.1-sol",ModelLabels.label(selection("provider_id","factory-openai-123"),"provider_id",new JSONArray()));
        assertEquals("OpenAI Sub",ModelLabels.label(new JSONObject().put("provider_id","factory-openai-123"),
            "provider_id",new JSONArray().put(new JSONObject().put("id","factory-openai-123").put("name","OpenAI Sub"))));
    }
    @Test public void identicalNamesDoNotConflateDifferentAccesses()throws Exception{
        JSONObject first=selection("access_id","first"),second=selection("access_id","second");
        JSONArray accesses=new JSONArray()
            .put(new JSONObject().put("id","first").put("name","OpenAI Sub"))
            .put(new JSONObject().put("id","second").put("name","OpenAI Sub"));
        assertEquals(ModelLabels.label(first,"access_id",accesses),ModelLabels.label(second,"access_id",accesses));
        assertFalse(ModelLabels.sameSelection(first,second));
        assertTrue(ModelLabels.sameSelection(first,new JSONObject(first.toString())));
        assertFalse(ModelLabels.sameSelection(first,new JSONObject(first.toString()).put("model_id","other")));
        assertFalse(ModelLabels.sameSelection(first,null));
    }
}
