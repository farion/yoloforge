package dev.yoloforge.mobile;

import org.json.JSONArray;
import org.json.JSONObject;
import java.util.function.Consumer;

/** Per API client: names survive failed reads, never a connection/account switch. */
final class ModelCatalog {
    private volatile JSONArray accesses;
    interface Reader { JSONObject read() throws Exception; }

    void attach(JSONObject snapshot,Reader reader,Consumer<String> diagnostic) throws Exception {
        try{
            JSONObject settings=reader.read();
            accesses=settings==null?new JSONArray():settings.getJSONArray("accesses");
        }catch(InterruptedException cancelled){throw cancelled;}
        catch(Exception failure){
            // A transient read failure must not discard names already loaded by this client.
            if(diagnostic!=null)diagnostic.accept("Model provider names could not be refreshed: "+failure);
        }
        snapshot.put("_model_accesses",accesses);
    }

    void attach(JSONObject snapshot,Reader reader) throws Exception {
        attach(snapshot,reader,null);
    }
}
