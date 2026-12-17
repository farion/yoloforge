package dev.yoloforge.mobile;

import org.json.JSONArray;
import org.json.JSONObject;
import org.junit.Test;
import static org.junit.Assert.*;

public final class ModelCatalogTest {
    private JSONObject settings(String name)throws Exception{
        return new JSONObject().put("accesses",new JSONArray().put(new JSONObject()
            .put("id","factory-openai-123").put("name",name)));
    }
    private String label(JSONObject snapshot)throws Exception{
        return ModelLabels.label(new JSONObject().put("model_id","gpt-6.1-sol")
            .put("provider_id","factory-openai-123"),"provider_id",snapshot.optJSONArray("_model_accesses"));
    }
    @Test public void everyViewReceivesCurrentProviderNames()throws Exception{
        ModelCatalog client=new ModelCatalog();
        for(String view:new String[]{"metadata","overview","intent","direct"}){
            JSONObject snapshot=new JSONObject().put("_query",new JSONObject().put("view",view));
            client.attach(snapshot,()->settings("OpenAI Sub"));
            assertEquals("gpt-6.1-sol / OpenAI Sub",label(snapshot));
        }
        JSONObject renamed=new JSONObject();
        client.attach(renamed,()->settings("Work account"));
        assertEquals("gpt-6.1-sol / Work account",label(renamed));
    }
    @Test public void failedReadsRetainNamesButSuccessfulDeletionClearsThem()throws Exception{
        ModelCatalog client=new ModelCatalog();
        client.attach(new JSONObject(),()->settings("OpenAI Sub"));
        JSONObject failed=new JSONObject();
        client.attach(failed,()->{throw new java.io.IOException("offline");});
        assertEquals("gpt-6.1-sol / OpenAI Sub",label(failed));
        client.attach(failed,()->new JSONObject());
        assertEquals("gpt-6.1-sol / OpenAI Sub",label(failed));
        client.attach(failed,()->new JSONObject().put("accesses",new JSONArray()));
        assertEquals("gpt-6.1-sol",label(failed));
        client.attach(failed,()->settings("OpenAI Sub"));
        client.attach(failed,()->null);
        assertEquals("gpt-6.1-sol",label(failed));
    }
    @Test public void separateClientsDoNotShareNames()throws Exception{
        ModelCatalog first=new ModelCatalog(),second=new ModelCatalog();
        first.attach(new JSONObject(),()->settings("Private account"));
        JSONObject snapshot=new JSONObject();
        second.attach(snapshot,()->{throw new java.io.IOException("offline");});
        assertEquals("gpt-6.1-sol",label(snapshot));
    }
    @Test public void cancellationIsNotSwallowed()throws Exception{
        ModelCatalog client=new ModelCatalog();
        assertThrows(InterruptedException.class,()->client.attach(new JSONObject(),
            ()->{throw new InterruptedException();}));
    }
}
