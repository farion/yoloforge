package dev.yoloforge.mobile;

import java.util.LinkedHashMap;
import java.util.Map;
import org.json.JSONObject;

/** Same first-observation deadline as Desktop FlowState; never persisted. */
final class IntentCompletionVisibility {
    private String source;
    private record Transition(String ticket,long changed){}
    private final Map<Transition,Long> deadlines=new LinkedHashMap<>(32,0.75f,true){
        @Override protected boolean removeEldestEntry(Map.Entry<Transition,Long> eldest){return size()>512;}
    };

    void observe(String server,JSONObject snapshot,long now){
        String current=server+"\n"+IntentFlow.field(snapshot,"boot_id");
        if(!current.equals(source)){deadlines.clear();source=current;}
        for(JSONObject ticket:IntentFlow.records(snapshot.optJSONArray("tickets"))){
            if("Completed".equals(IntentFlow.state(ticket).column))deadline(ticket,now);
        }
    }

    boolean visible(JSONObject ticket,long now){return now<deadline(ticket,now);}
    long deadline(JSONObject ticket,long now){
        long changed=ticket.optLong("state_changed_unix_ms");
        if(changed<=0)return 0;
        return deadlines.computeIfAbsent(new Transition(IntentFlow.field(ticket,"id"),changed),key->{
            long first=Math.min(changed,now);
            long duration=IntentState.COMPLETION_VISIBLE_MS;
            return first>Long.MAX_VALUE-duration?Long.MAX_VALUE:first+duration;
        });
    }
}
