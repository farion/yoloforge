package dev.yoloforge.mobile;

import java.util.LinkedHashMap;
import org.json.JSONArray;
import org.json.JSONObject;

/** Adds the same ticket-scoped historical runs that the Desktop loads separately. */
final class IntentSessionContext {
    private IntentSessionContext(){}

    static JSONObject read(Api client,String intent)throws Exception{
        String path=path(intent);
        JSONObject context;
        try{context=client.optionalObject(path);}
        catch(Api.HttpFailure failure){if(failure.status==404)return null;throw failure;}
        if(context==null||!intent.equals(IntentFlow.field(context.optJSONObject("intent"),"id")))return null;
        long before=context.optLong("next_before");
        while(before>0){
            if(Thread.currentThread().isInterrupted())throw new InterruptedException();
            JSONObject older=client.request("GET",path+"?before="+before,null);
             for(String key:new String[]{"commands","streams","questions"})
                 context.put(key,merge(older.optJSONArray(key),context.optJSONArray(key)));
             mergeReviewOutcomes(context,older,false);
            long next=older.optLong("next_before");
            if(next>=before)throw new IllegalStateException("Intent context cursor did not advance");
            before=next;
        }
        return context;
    }

    private static String path(String intent){return "/v1/desktop/intents/"+intent+"/context";}

    static JSONObject refreshIntegration(Api client,String intent,JSONObject cached)throws Exception{
        JSONObject latest=client.optionalObject(path(intent));
        if(latest==null||!intent.equals(IntentFlow.field(latest.optJSONObject("intent"),"id")))return cached;
        return refreshPhases(cached,latest);
    }

    static JSONObject refreshPhases(JSONObject cached,JSONObject latest)throws Exception{
        JSONObject context=new JSONObject(cached.toString());
        for(String key:new String[]{"commands","streams","questions"})
            context.put(key,merge(cached.optJSONArray(key),latest.optJSONArray(key)));
        context.put("integration",latest.optJSONObject("integration"));
        mergeReviewOutcomes(context,latest,true);
        return context;
    }

    private static void mergeReviewOutcomes(JSONObject context,JSONObject page,boolean overwrite)throws Exception{
        JSONObject source=page.optJSONObject("review_outcomes");
        if(source==null)return;
        JSONObject outcomes=context.optJSONObject("review_outcomes");
        if(outcomes==null){outcomes=new JSONObject();context.put("review_outcomes",outcomes);}
        for(var ids=source.keys();ids.hasNext();){
            String id=ids.next();
            if(overwrite||!outcomes.has(id))outcomes.put(id,source.getString(id));
        }
    }

    static void apply(JSONObject fresh,JSONObject context,boolean cached)throws Exception{
        if(context==null)return;
        var commands=IntentFlow.records(merge(context.optJSONArray("commands"),fresh.optJSONArray("commands")));
        commands.sort(java.util.Comparator.comparingLong((JSONObject row)->row.optLong("created_unix_ms"))
            .thenComparing(row->row.optString("id")));
        fresh.put("commands",new JSONArray(commands));
        fresh.put("streams",merge(context.optJSONArray("streams"),fresh.optJSONArray("streams")));
        var questions=IntentFlow.records(context.optJSONArray("questions"));
        if(cached)questions.removeIf(row->!"answered".equals(row.optString("state")));
        fresh.put("questions",merge(new JSONArray(questions),fresh.optJSONArray("questions")));
        fresh.put("_intent_context",context);
    }

    private static JSONArray merge(JSONArray history,JSONArray current){
        var rows=new LinkedHashMap<String,JSONObject>();
        for(JSONObject row:IntentFlow.records(history))rows.put(row.optString("id"),row);
        for(JSONObject row:IntentFlow.records(current)){
            String id=row.optString("id");
            JSONObject stored=rows.get(id);
            if(stored==null||row.optLong("revision")>stored.optLong("revision")
                ||row.optLong("revision")==stored.optLong("revision")&&(!metadata(row)||metadata(stored)))
                rows.put(id,row);
        }
        return new JSONArray(rows.values());
    }

    private static boolean metadata(JSONObject row){
        return row.optBoolean("_metadata")||ConversationQuestions.metadata(row);
    }
}
