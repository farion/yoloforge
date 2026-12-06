package dev.yoloforge.mobile;

import java.util.*;
import org.json.*;

/** Full question forms belong to the selected conversation, never to the global snapshot. */
final class ConversationQuestions {
    private static final int LIMIT=25;
    private final Map<String,JSONObject> details=new LinkedHashMap<>();
    private final Set<String> refresh=new LinkedHashSet<>();

    static boolean metadata(JSONObject row){
        JSONObject payload=IntentFlow.child(IntentFlow.child(row,"external"),"payload");
        return payload!=null&&(payload.optBoolean("_factory_metadata_only")
            ||!payload.has("fields")&&"form".equals(IntentFlow.field(IntentFlow.child(row,"external"),"kind"))
                &&payload.has("questions"));
    }

    private static boolean current(JSONObject detail,JSONObject header){
        return detail!=null&&detail.optLong("revision")>=header.optLong("revision");
    }

    private static boolean belongs(JSONObject row,Set<String> sources,String preferred){
        return row.optString("id").equals(preferred)||sources.contains(row.optString("command_id"));
    }

    List<JSONObject> read(Api client,List<JSONObject> headers,Set<String> sources,String preferred,boolean poll)
            throws Exception {
        Map<String,JSONObject> selected=new LinkedHashMap<>();
        for(JSONObject row:headers){
            String id=row.getString("id");
            if(belongs(row,sources,preferred))selected.put(id,row);
        }
        Set<String> wanted=new LinkedHashSet<>();
        if(preferred!=null&&!selected.containsKey(preferred)&&!details.containsKey(preferred))wanted.add(preferred);
        for(var item:selected.entrySet()){
            String id=item.getKey();JSONObject row=item.getValue();
            if(!metadata(row))remember(row);
            else if(!current(details.get(id),row))wanted.add(id);
        }
        // Answered rows disappear from compact polls. Re-read previously active
        // IDs once to obtain the answer receipt rather than dropping the row.
        if(poll)for(String id:refresh)
            if(!selected.containsKey(id)&&belongs(details.get(id),sources,preferred))wanted.add(id);
        if(!wanted.isEmpty()){
            List<String> ids=wanted.stream().limit(LIMIT).collect(java.util.stream.Collectors.toList());
            Object result=client.requestJson("POST","/v1/questions/details",new JSONObject().put("ids",new JSONArray(ids)));
            if(!(result instanceof JSONArray rows))throw new JSONException("Invalid question details response");
            Map<String,JSONObject> received=new LinkedHashMap<>();
            for(JSONObject row:IntentFlow.records(rows)){
                String id=row.getString("id");
                if(!ids.contains(id)||metadata(row)||received.put(id,row)!=null||!belongs(row,sources,preferred))
                    throw new JSONException("Question details outside the selected conversation");
            }
            if(received.size()!=ids.size())throw new JSONException("Incomplete question details response");
            for(JSONObject row:received.values())remember(row);
        }
        List<JSONObject> result=new ArrayList<>();
        for(JSONObject row:details.values()){
            String id=row.optString("id");JSONObject header=selected.get(id);
            // Compact pages can omit active forms. Keep cached forms in their conversation.
            if(belongs(row,sources,preferred)&&(header==null||current(row,header)))result.add(row);
        }
        return result;
    }

    private void remember(JSONObject row){
        String id=row.optString("id");
        if(current(details.get(id),row)&&details.get(id).optLong("revision")>row.optLong("revision"))return;
        details.remove(id);details.put(id,row);
        if(MainActivity.questionOpen(row)||IntentFlow.answerQueued(row)||"unknown".equals(row.optString("state")))refresh.add(id);
        else refresh.remove(id);
        if(details.size()>64){
            String oldest=details.keySet().iterator().next();details.remove(oldest);refresh.remove(oldest);
        }
    }
}
