package dev.yoloforge.mobile;

import org.json.JSONObject;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Set;

/** Explicit chat creation requests and their Factory-confirmed saved link. */
record ChatIntent(String title,String prompt,boolean enqueue,String ticket,boolean draft) {
    static ChatIntent from(JSONObject question){
        JSONObject external=IntentFlow.child(question,"external");
        JSONObject payload=IntentFlow.child(external,"payload");
        if(!"permission".equals(IntentFlow.field(external,"kind"))||payload==null)return null;
        JSONObject intent=IntentFlow.child(IntentFlow.child(payload,"metadata"),"direct_intent");
        String ticket=IntentFlow.field(payload,"ticket_id");
        if(!"draft".equals(payload.optString("stage"))&&!"queued".equals(payload.optString("stage")))ticket="";
        if(!"factory_direct_intent".equals(payload.optString("action"))&&ticket.isEmpty())return null;
        if(intent==null&&ticket.isEmpty())return null;
        return new ChatIntent(IntentFlow.field(intent,"title"),IntentFlow.field(intent,"prompt"),
            intent!=null&&intent.optBoolean("enqueue"),ticket,"draft".equals(payload.optString("stage")));
    }
    int action(){return enqueue?R.string.chat_intent_enqueue:R.string.chat_intent_save_draft;}
    int savedLabel(){return draft?R.string.chat_intent_draft_saved:R.string.chat_intent_saved;}
    static List<JSONObject> savedResults(List<JSONObject> full,List<JSONObject> headers,Set<String> sources){
        var saved=new LinkedHashMap<String,JSONObject>();
        for(List<JSONObject> rows:List.of(headers,full))for(JSONObject row:rows){
            ChatIntent intent=from(row);
            if(intent!=null&&!intent.ticket().isEmpty()&&sources.contains(row.optString("command_id")))
                saved.put(row.optString("id"),row);
        }
        return new ArrayList<>(saved.values());
    }
}
