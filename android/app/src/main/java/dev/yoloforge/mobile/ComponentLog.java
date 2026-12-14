package dev.yoloforge.mobile;

import org.json.JSONObject;

import java.util.AbstractList;
import java.util.ArrayDeque;
import java.util.ArrayList;
import java.util.Collections;
import java.util.Comparator;
import java.util.HashSet;
import java.util.List;
import java.util.Map;
import java.util.RandomAccess;
import java.util.Set;
import java.util.TreeMap;
import java.util.TreeSet;
import java.util.UUID;

/** Factory history for the current sign-in and local diagnostics for this app run. */
final class ComponentLog {
    static final String ALL="", GUI="GUI", FACTORY="Factory";
    private static final String RUNNER="runner:";
    record Source(String key,String label){@Override public String toString(){return label;}}
    record Entry(long time,String source,String message,long sequence){}
    private static final Comparator<Entry> NEWEST=Comparator.comparingLong(Entry::time).reversed()
            .thenComparing(entry->!GUI.equals(entry.source()))
            .thenComparing(Comparator.comparingLong(Entry::sequence).reversed());

    private final Set<Long> sequences=new HashSet<>();
    private final TreeSet<Entry> events=new TreeSet<>(NEWEST);
    private final Map<String,TreeSet<Entry>> eventsBySource=new TreeMap<>();
    private final Map<String,String> runners=new TreeMap<>();
    private final ArrayDeque<Entry> gui=new ArrayDeque<>();
    private boolean initialized;
    private long before, latest, guiSequence;
    private List<Source> cachedSources;
    private List<Entry> serverRows;
    private List<Entry> cachedEntries;
    private String cachedSelection;
    String selected=ALL;

    ComponentLog(){ }

    ComponentLog(ComponentLog previous){
        gui.addAll(previous.gui);
        guiSequence=previous.guiSequence;
    }

    long before(){return before;}
    String latestPath(){return initialized?"/v1/events?after="+latest:"/v1/events/history";}

    boolean accept(JSONObject result,boolean history){
        long next=history?result.optLong("next_before"):before;
        boolean changed=!initialized||next!=before;
        before=next;initialized=true;
        for(JSONObject event:IntentFlow.records(result.optJSONArray("events"))){
            long sequence=event.optLong("sequence");
            if(sequence<=0||!sequences.add(sequence))continue;
            Entry row=entry(event,sequence);
            events.add(row);
            serverRows=null;
            if(!eventsBySource.containsKey(row.source()))cachedSources=null;
            eventsBySource.computeIfAbsent(row.source(),key->new TreeSet<>(NEWEST)).add(row);
            if(ALL.equals(cachedSelection)||row.source().equals(cachedSelection))cachedEntries=null;
            latest=Math.max(latest,sequence);
            changed=true;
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
        if(changed)cachedSources=null;
        return changed;
    }

    void gui(String message){
        while(gui.size()>=200)gui.removeLast();
        gui.addFirst(new Entry(System.currentTimeMillis(),GUI,message,++guiSequence));
        if(ALL.equals(cachedSelection)||GUI.equals(cachedSelection))cachedEntries=null;
    }

    List<Source> sources(){
        if(cachedSources!=null)return cachedSources;
        Map<String,String> ids=new TreeMap<>(runners);
        for(String source:eventsBySource.keySet())if(source.startsWith(RUNNER)){
            String id=source.substring(RUNNER.length());ids.putIfAbsent(id,id);
        }
        List<Source> values=new ArrayList<>(List.of(new Source(ALL,"Alle Komponenten"),new Source(GUI,GUI),new Source(FACTORY,FACTORY)));
        ids.forEach((id,name)->values.add(new Source(RUNNER+id,"Runner · "+name)));
        return cachedSources=Collections.unmodifiableList(values);
    }

    List<Entry> entries(){
        if(cachedEntries!=null&&selected.equals(cachedSelection))return cachedEntries;
        List<Entry> rows;
        if(ALL.equals(selected)||GUI.equals(selected)){
            List<Entry> local=new ArrayList<>(gui);
            local.sort(NEWEST);
            if(ALL.equals(selected)){
                if(serverRows==null)serverRows=new ArrayList<>(events);
                rows=new MergedRows(serverRows,local);
            }else{
                rows=local;
            }
        }else{
            TreeSet<Entry> source=eventsBySource.get(selected);
            rows=source==null?new ArrayList<>():new ArrayList<>(source);
        }
        cachedSelection=selected;
        return cachedEntries=Collections.unmodifiableList(rows);
    }

    static int indexOf(List<Entry> rows,Entry entry){return Collections.binarySearch(rows,entry,NEWEST);}

    /** GUI-only updates must not copy the full server history on the UI thread. */
    private static final class MergedRows extends AbstractList<Entry> implements RandomAccess {
        private final List<Entry> server,local;
        private final int[] positions;

        MergedRows(List<Entry> server,List<Entry> local){
            this.server=server;this.local=local;
            positions=new int[local.size()];
            for(int i=0;i<positions.length;i++)positions[i]=~ComponentLog.indexOf(server,local.get(i))+i;
        }

        @Override public int size(){return server.size()+local.size();}
        @Override public Entry get(int index){
            int position=java.util.Arrays.binarySearch(positions,index);
            return position>=0?local.get(position):server.get(index-(~position));
        }
    }

    private static Entry entry(JSONObject event,long sequence){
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
        return new Entry(event.optLong("created_unix_ms"),source,String.join(" · ",parts),sequence);
    }
}
