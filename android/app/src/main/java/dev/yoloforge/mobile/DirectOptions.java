package dev.yoloforge.mobile;

import java.util.*;
import org.json.*;

final class DirectOptions {
    static final String FACTORY_ENGINEER_CAPABILITY="factory-owned-engineer-v1";
    static final String FACTORY_EXECUTOR_ID="00000000-0000-4000-8000-000000000001";
    record Model(String label,JSONObject value){}
    record Mcp(String id,String name,boolean required){}
    final List<Model> models=new ArrayList<>();
    final List<Mcp> mcps=new ArrayList<>();

    DirectOptions(){models.add(new Model("Default Modell",null));}
    static boolean factoryEngineer(IntentFlow flow,boolean engineer){
        return engineer&&flow.supports(FACTORY_ENGINEER_CAPABILITY);
    }
    static List<JSONObject> factoryEngineerRunners(){
        try{return List.of(new JSONObject().put("id",FACTORY_EXECUTOR_ID).put("name","Factory"));}
        catch(JSONException failure){throw new IllegalStateException(failure);}
    }
    static List<JSONObject> runners(IntentFlow flow,JSONObject project,JSONObject release){
        Set<String> ready=new HashSet<>();
        JSONArray candidates=release==null?null:release.optJSONArray("runners");
        if(candidates!=null)for(int i=0;i<candidates.length();i++){
            JSONObject runner=candidates.optJSONObject(i);
            if(runner!=null&&runner.optBoolean("agent_ready"))ready.add(runner.optString("id"));
        }
        List<JSONObject> runners=flow.list("runners");
        runners.removeIf(r->!"online".equals(r.optString("connection"))
            ||!"ready".equals(IntentFlow.field(r.optJSONObject("opencode"),"status"))
            ||!IntentFlow.contains(r.optJSONArray("capabilities"),"direct-sessions-v1")
            ||release!=null&&!ready.contains(r.optString("id")));
        return runners;
    }
    static DirectOptions load(Api api,String project)throws Exception{
        DirectOptions options=new DirectOptions();
        if(object(api,"/v1/model-settings/setup").optBoolean("managed")){
            JSONObject settings=object(api,"/v1/model-settings");
            JSONArray accesses=settings.optJSONArray("accesses");
            if(accesses!=null)for(int i=0;i<accesses.length();i++){
                JSONObject access=accesses.getJSONObject(i);
                String id=access.getString("id");
                JSONObject status=object(api,"/v1/model-settings/accesses/"+android.net.Uri.encode(id)+"/status");
                if(Set.of("ready","local_only","checking").contains(status.optString("state")))options.addModels(access);
            }
        }
        JSONObject grants=object(api,"/v1/projects/"+project+"/mcp/local");
        if(grants.has("required")||grants.has("optional")){
            JSONArray choices=api.array("/v1/mcp/local/choices");
            options.addMcps(grants,choices);
        }
        return options;
    }
    private static JSONObject object(Api api,String path)throws Exception{
        try{return api.request("GET",path,null);}
        catch(Api.HttpFailure e){if(e.status==404||e.status==405)return new JSONObject();throw e;}
    }
    void addModels(JSONObject access)throws JSONException{
        String id=access.getString("id"), name=access.optString("name",id);
        JSONArray items=access.getJSONArray("models");
        for(int i=0;i<items.length();i++){
            String model=items.getString(i);
            models.add(new Model(model+" / "+name,new JSONObject().put("access_id",id).put("model_id",model)));
        }
    }
    void addMcps(JSONObject grants,JSONArray choices)throws JSONException{
        Map<String,String> names=new HashMap<>();
        for(int i=0;i<choices.length();i++){
            JSONObject choice=choices.getJSONObject(i);names.put(choice.getString("id"),choice.getString("name"));
        }
        Set<String> seen=new HashSet<>();
        for(String key:Arrays.asList("required","optional")){
            JSONArray ids=grants.optJSONArray(key);if(ids==null)continue;
            for(int i=0;i<ids.length();i++){
                String id=ids.getString(i);
                if(seen.add(id))mcps.add(new Mcp(id,names.getOrDefault(id,id),"required".equals(key)));
            }
        }
    }
    static DirectOptions loadMcps(Api api,String project)throws Exception{
        DirectOptions options=new DirectOptions();
        JSONObject grants=object(api,"/v1/projects/"+project+"/mcp/local");
        if(grants.has("required")||grants.has("optional"))
            options.addMcps(grants,api.array("/v1/mcp/local/choices"));
        return options;
    }
    static List<String> mcpNames(JSONArray selected,JSONArray choices){
        Map<String,String> names=new HashMap<>();
        if(choices!=null)for(int i=0;i<choices.length();i++){
            JSONObject choice=choices.optJSONObject(i);
            if(choice!=null&&!choice.optString("name").isBlank())
                names.put(choice.optString("id"),choice.optString("name"));
        }
        List<String> result=new ArrayList<>();
        if(selected!=null)for(int i=0;i<selected.length();i++){
            String id=selected.optString(i);
            result.add(names.getOrDefault(id,id));
        }
        return result;
    }
    JSONArray reconcile(JSONArray selected)throws JSONException{
        if(selected==null)return null; // Defaults are resolved against current server grants.
        JSONArray result=new JSONArray();
        for(Mcp m:mcps)if(!m.required()&&IntentFlow.contains(selected,m.id()))result.put(m.id());
        return result;
    }
    JSONObject selection(String runner,int model,Collection<String> checked)throws JSONException{
        JSONArray selected=new JSONArray();boolean changed=false;
        for(Mcp m:mcps)if(!m.required()){
            if(checked.contains(m.id()))selected.put(m.id());else changed=true;
        }
        JSONObject chosen=models.get(model).value();
        return new JSONObject().put("runner_id",runner).put("model",chosen==null?JSONObject.NULL:chosen)
            .put("optional_mcps",changed?selected:JSONObject.NULL);
    }
}
