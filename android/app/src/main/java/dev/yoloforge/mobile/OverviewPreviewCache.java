package dev.yoloforge.mobile;

import java.util.HashMap;
import java.util.HashSet;
import java.util.Map;
import java.util.Set;

/** Keep the last preview visible while a newer snapshot's transcript is loading. */
final class OverviewPreviewCache<T> {
    private final Map<String,T> values=new HashMap<>();
    private final Set<String> fresh=new HashSet<>();

    T get(String id){return values.get(id);}
    boolean isFresh(String id){return fresh.contains(id);}

    void put(String id,T value){
        values.put(id,value);
        fresh.add(id);
    }

    void invalidate(Set<String> commands){
        values.keySet().retainAll(commands);
        fresh.clear();
    }

    void clear(){
        values.clear();
        fresh.clear();
    }
}
