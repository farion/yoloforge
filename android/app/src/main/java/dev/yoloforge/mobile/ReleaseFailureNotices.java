package dev.yoloforge.mobile;

import java.util.*;
import org.json.JSONObject;

/** Foreground notifications, scoped to the signed-in Factory's durable event cursor. */
final class ReleaseFailureNotices {
    private String base,boot;
    private long cursor;

    List<JSONObject> observe(String endpoint,JSONObject snapshot){
        long next=snapshot.optLong("event_cursor",-1);
        if(next<0)return Collections.emptyList();
        String nextBoot=snapshot.optString("boot_id");
        if(!endpoint.equals(base)||!nextBoot.equals(boot)&&next<cursor){
            base=endpoint;boot=nextBoot;cursor=next;
            return Collections.emptyList();
        }
        if(next<cursor)return Collections.emptyList();
        List<JSONObject> failures=IntentFlow.records(snapshot.optJSONArray("release_failures"));
        failures.sort(Comparator.comparingLong(event->event.optLong("sequence")));
        List<JSONObject> unseen=new ArrayList<>();
        long last=cursor;
        for(JSONObject event:failures){
            long seq=event.optLong("sequence");
            if(seq>last&&seq<=next){unseen.add(event);last=seq;}
        }
        boot=nextBoot;cursor=next;
        return unseen;
    }
}
