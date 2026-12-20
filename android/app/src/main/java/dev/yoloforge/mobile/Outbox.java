package dev.yoloforge.mobile;

import org.json.JSONObject;

/** One encrypted immutable request; a late completion cannot erase a newer request. */
final class Outbox {
    private final Vault vault;
    Outbox(Vault vault){this.vault=vault;}
    void prepare(Api api,String path,JSONObject body)throws Exception{
        prepare(api,"POST",path,body);
    }
    void prepare(Api api,String method,String path,JSONObject body)throws Exception{
        prepare(api,method,path,body,null);
    }
    void prepare(Api api,String method,String path,JSONObject body,String draftPath)throws Exception{
        prepare(api,method,path,body,draftPath,false);
    }
    void prepare(Api api,String method,String path,JSONObject body,String draftPath,boolean nextIntent)throws Exception{
        prepare(api,method,path,body,draftPath,nextIntent,null);
    }
    void prepare(Api api,String method,String path,JSONObject body,String draftPath,boolean nextIntent,String directAction)throws Exception{
        synchronized(Vault.class){
            if(vault.get("pending")!=null)throw new Exception("Ein gespeicherter Auftrag muss zuerst zugestellt werden");
            body.getString("request_id");
            JSONObject pending=new JSONObject().put("base",api.base).put("method",method).put("path",path).put("body",body).put("draft_path",draftPath);
            if(nextIntent)pending.put("next_intent",true);
            if(directAction!=null)pending.put("direct_action",directAction);
            vault.put("pending",pending);
        }
    }
    JSONObject send(Api api)throws Exception{
        return send(api,false);
    }
    JSONObject send(Api api,boolean reconcile)throws Exception{
        JSONObject pending;
        synchronized(Vault.class){pending=vault.get("pending");}
        if(pending==null)return null;
        if(!api.base.equals(pending.getString("base")))throw new Exception("Auftrag gehoert zu einer anderen Factory");
        try{
            String method=pending.optString("method","POST"),path=pending.getString("path");
            JSONObject body=wireBody(path,pending.getJSONObject("body"));
            if(reconcile&&"POST".equals(method)&&path.startsWith("/v1/projects/")&&path.endsWith("/releases")){
                try{
                    JSONObject run=api.request("GET",path+"/"+body.getString("request_id"),null).getJSONObject("release");
                    if(!body.getString("request_id").equals(run.optString("id")))throw new IllegalStateException("Unexpected release receipt");
                    clear(pending,false);return run;
                }catch(Api.HttpFailure error){if(error.status!=404)throw error;}
            }
            if(reconcile&&"DELETE".equals(method)&&path.startsWith("/v1/projects/")&&path.contains("/releases/")){
                JSONObject run=api.request("GET",path,null).getJSONObject("release");
                if(!path.equals("/v1/projects/"+run.getString("project")+"/releases/"+run.getString("id")))
                    throw new IllegalStateException("Unexpected release receipt");
                if(run.optBoolean("cancel_requested")||java.util.List.of("succeeded","failed","cancelled").contains(run.optString("status"))){
                    clear(pending,false);return run;
                }
            }
            Object result=api.requestJson(method,path,requestBody(method,path,body));
            if("POST".equals(method)&&path.startsWith("/v1/commands/")&&path.endsWith("/queued-prompt")
                &&(!(result instanceof JSONObject receipt)||!body.getString("request_id").equals(receipt.optString("request_id"))
                ||!path.equals("/v1/commands/"+receipt.optString("root")+"/queued-prompt")||receipt.optString("command_id").isEmpty()))
                throw new IllegalStateException("Unexpected prompt queue receipt");
            if("POST".equals(method)&&path.startsWith("/v1/projects/")&&path.endsWith("/releases")
                &&(!(result instanceof JSONObject run)||!body.getString("request_id").equals(run.optString("id"))))
                throw new IllegalStateException("Unexpected release receipt");
            if("POST".equals(method)&&path.startsWith("/v1/tasks/")&&path.endsWith("/edit")){
                String token=body.optString("edit_token",body.getString("request_id"));
                if(!(result instanceof JSONObject edit)||!token.equals(edit.optString("edit_token")))
                    throw new IllegalStateException("Unexpected edit receipt");
                JSONObject ticket=edit.getJSONObject("ticket");
                if(!path.equals("/v1/tasks/"+ticket.getString("id")+"/edit")||(IntentFlow.state(ticket)==IntentState.Draft)==body.optBoolean("keep_queued"))
                    throw new IllegalStateException("Unexpected edit ticket");
            }
            clear(pending,false);return result instanceof JSONObject object?object:null;
        }
        catch(Api.HttpFailure error){if(rejected(error.status)){
            clear(pending,true);
        }throw error;}
    }
    static boolean rejected(int status){return status>=400&&status<500&&status!=401&&status!=408&&status!=429;}
    static Object requestBody(String method,String path,JSONObject body)throws Exception{
        // Opening the canonical Engineer is bodyless, just like on Desktop.
        // Keep the delivery key in the encrypted outbox for retries/clearing only.
        if(ProjectEngineer.openRequest(method,path))return null;
        return ProjectAutomation.mergerRetry(path)?body.getString("request_id"):body;
    }
    static JSONObject wireBody(String path,JSONObject body)throws Exception{
        boolean direct=path.startsWith("/v1/directs/")&&body.optJSONObject("submission")!=null;
        if(!direct&&!"/v1/tasks/submit".equals(path)&&!"/v1/tasks/submit-with-model".equals(path))return body;
        JSONObject copy=new JSONObject(body.toString());
        JSONObject submission=direct||"/v1/tasks/submit-with-model".equals(path)?copy.optJSONObject("submission"):copy;
        copy.remove("request_id"); // Local delivery key; the server reads task.request_id.
        if(submission!=null)submission.remove("request_id");
        if(submission!=null&&!submission.has("include_project_knowledge"))submission.put("include_project_knowledge",false);
        return copy;
    }
    private void clear(JSONObject sent,boolean restoreDraft)throws Exception{
        synchronized(Vault.class){
            JSONObject current=vault.get("pending");
            if(current!=null && current.getString("base").equals(sent.getString("base")) && current.getJSONObject("body").getString("request_id").equals(sent.getJSONObject("body").getString("request_id"))){
                if(restoreDraft && "/v1/tasks".equals(sent.getString("path"))){
                    String key="draft:"+sent.getString("base")+":"+sent.getJSONObject("body").getString("project_id");
                    if(vault.get(key)==null)vault.put(key,sent.getJSONObject("body"));
                }
                vault.put("pending",null);
            }
        }
    }
}
