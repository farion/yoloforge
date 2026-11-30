package dev.yoloforge.mobile;

import org.json.JSONObject;

import java.util.ArrayDeque;
import java.util.ArrayList;
import java.util.Comparator;
import java.util.List;
import java.util.Map;
import java.util.TreeMap;
import java.util.UUID;

/** Factory history and Android-only diagnostics for the current sign-in. */
final class ComponentLog {
    static final String ALL="", GUI="GUI", FACTORY="Factory";
    private static final String RUNNER="runner:";
    record Source(String key,String label){@Override public String toString(){return label;}}
    record Entry(long time,String source,String message){}

    private final TreeMap<Long,Entry> events=new TreeMap<>();
    private final Map<String,String> runners=new TreeMap<>();
    private final ArrayDeque<Entry> gui=new ArrayDeque<>();
    private boolean initialized;
    private long before;
    String selected=ALL;

    long before(){return before;}
    String latestPath(){return initialized?"/v1/events?after="+(events.isEmpty()?0:events.lastKey()):"/v1/events/history";}

    boolean accept(JSONObject result,boolean history){
        long next=history?result.optLong("next_before"):before;
        boolean changed=!initialized||next!=before;
        before=next;initialized=true;
        for(JSONObject event:IntentFlow.records(result.optJSONArray("events"))){
            long sequence=event.optLong("sequence");
            if(sequence>0&&!events.containsKey(sequence)){events.put(sequence,entry(event));changed=true;}
        }
        return changed;
    }

    boolean observeRunners(JSONObject snapshot){
        if(snapshot==null)return false;
        boolean changed=false;
        for(JSONObject runner:IntentFlow.records(snapshot.optJSONArray("runners"))){
            String id=IntentFlow.field(runner,"id"), name=IntentFlow.field(runner,"name");
            if(!id.isEmpty()&&!name.isEmpty())changed|=!name.equals(runners.put(id,name));
        }
        return changed;
    }

    void gui(String message){
        while(gui.size()>=200)gui.removeLast();
        gui.addFirst(new Entry(System.currentTimeMillis(),GUI,message));
    }

    List<Source> sources(){
        Map<String,String> ids=new TreeMap<>(runners);
        for(Entry e:events.values())if(e.source.startsWith(RUNNER)){
            String id=e.source.substring(RUNNER.length());ids.putIfAbsent(id,id);
        }
        List<Source> values=new ArrayList<>(List.of(new Source(ALL,"Alle Komponenten"),new Source(GUI,GUI),new Source(FACTORY,FACTORY)));
        ids.forEach((id,name)->values.add(new Source(RUNNER+id,"Runner · "+name)));
        return values;
    }

    List<Entry> entries(){
        List<Entry> rows=new ArrayList<>(gui);
        rows.addAll(events.descendingMap().values());
        if(!ALL.equals(selected))rows.removeIf(row->!selected.equals(row.source));
        rows.sort(Comparator.comparingLong(Entry::time).reversed());
        return rows;
    }

    private static Entry entry(JSONObject event){
        JSONObject payload=event.optJSONObject("payload");
        String kind=IntentFlow.field(event,"kind"), state=IntentFlow.field(payload,"state");
        String source=FACTORY, description=kind;
        if("command.created".equals(kind))description="Auftrag eingeplant";
        else if("command.updated".equals(kind)){
            description=switch(state){
                case "accepted" -> "Auftrag angenommen";
                case "succeeded" -> "Auftrag abgeschlossen";
                case "failed" -> "Auftrag fehlgeschlagen";
                default -> kind;
            };
            if(!description.equals(kind))try{
                source=RUNNER+UUID.fromString(IntentFlow.field(payload,"runner_id"));
            }catch(IllegalArgumentException ignored){}
        }
        List<String> parts=new ArrayList<>();parts.add(description);
        String command=IntentFlow.field(payload,"kind"), phase=IntentFlow.field(IntentFlow.child(payload,"agent_progress"),"phase");
        if(kind.startsWith("command.")&&!command.isEmpty())parts.add(command);
        if(!phase.isEmpty())parts.add(phase);
        parts.add(IntentFlow.field(event,"aggregate_id"));
        return new Entry(event.optLong("created_unix_ms"),source,String.join(" · ",parts));
    }
}
