package dev.yoloforge.mobile;

import org.json.JSONObject;

import java.util.ArrayList;
import java.util.Comparator;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.UUID;

import static dev.yoloforge.mobile.IntentFlow.child;
import static dev.yoloforge.mobile.IntentFlow.field;
import static dev.yoloforge.mobile.FactoryStyle.*;

/** Projects the Factory's verification receipts, not an inferred Git checkout state. */
final class ProjectSync {
    static final String CAPABILITY="project-sync-repair-v1";
    static final String STATUS_CAPABILITY="project-sync-status-v1";
    static final String TARGETS_CAPABILITY="project-sync-targets-v1";
    static final String REMOVE_TARGET_CAPABILITY="project-sync-remove-target-v1";

    static String targetRemovalPath(String project,String desktop){
        return "/v1/projects/"+UUID.fromString(project)+"/local-targets/"+UUID.fromString(desktop);
    }

    static boolean targetRemoval(String method,String path){
        if(!"DELETE".equals(method))return false;
        String[] parts=path.split("/",-1);
        if(parts.length!=6||!"v1".equals(parts[1])||!"projects".equals(parts[2])||!"local-targets".equals(parts[4]))return false;
        try{return path.equals(targetRemovalPath(parts[3],parts[5]));}
        catch(IllegalArgumentException invalid){return false;}
    }
    enum Status {
        NEEDS_INPUT("Nutzeraktion für Sync erforderlich"),
        RETRYING("Synchronisation blockiert"), RUNNING("Sync läuft"), CURRENT("Synchron"),
        OFFLINE("Offline · Warte auf Verbindung"), QUEUED("Warte auf Runner-Start"), UNKNOWN("Kein Sync-Status vorhanden"),
        LOCAL_CHANGES("Lokale Änderungen vorhanden"), LOCAL_BEHIND("Lokale Kopie nicht synchron"),
        UNAVAILABLE("Lokale Kopie nicht verfügbar");
        final String label;
        Status(String label){this.label=label;}
        String runnerLabel(){return this==OFFLINE?"Synchronisation wartet auf Runner-Verbindung":label;}
        int color(){
            return switch(this){
                case CURRENT -> GREEN;
                case RUNNING -> BLUE;
                case RETRYING, UNAVAILABLE -> RED;
                case QUEUED, LOCAL_BEHIND, OFFLINE -> AMBER;
                case LOCAL_CHANGES -> AMBER;
                case NEEDS_INPUT -> PURPLE;
                case UNKNOWN -> MUTED;
            };
        }
        int icon(){return this==LOCAL_CHANGES?R.drawable.ic_box_arrow_up:statusIcon(color());}
    }
    record Row(String id,String name,Status status,String applied,boolean supported,boolean pending,boolean connected,JSONObject runner){}
    final JSONObject state;
    final String head;
    final boolean conflict;
    final List<Row> rows;
    final Status summary;
    final boolean requiresInput;
    final JSONObject comparison, copies;
    final boolean copiesReadFailed;

    ProjectSync(JSONObject snapshot,String project,boolean online){
        this(child(child(snapshot,"project_sync"),project),new IntentFlow(snapshot).list("runners"),project,online,false,null,null,false);
    }

    static ProjectSync fromStatus(JSONObject response,String project,boolean online){
        return new ProjectSync(child(response,"state"),new IntentFlow(response).list("runners"),project,online,
            flag(response,"requires_input"),child(response,"comparison"),child(response,"copies"),flag(response,"copies_read_failed"));
    }

    private ProjectSync(JSONObject reported,List<JSONObject> runners,String project,boolean online,boolean requiresInput,
                        JSONObject comparison,JSONObject copies,boolean copiesReadFailed){
        this.requiresInput=requiresInput;
        this.comparison=comparison;
        this.copies=copies;
        this.copiesReadFailed=copiesReadFailed;
        state=reported;
        head=field(state,"head");
        conflict=state!=null&&state.optJSONArray("conflict")!=null&&state.optJSONArray("conflict").length()>0;
        JSONObject blocked=child(state,"blocked"),repairs=child(state,"repairs"),observed=child(state,"observed");
        var known=new LinkedHashMap<String,Row>();
        for(JSONObject runner:runners){
            String id=field(runner,"id");
            if(id.isEmpty())continue;
            boolean supported=false,merger=false;
            var capabilities=runner.optJSONArray("capabilities");
            if(capabilities!=null)for(int i=0;i<capabilities.length();i++){
                supported|=CAPABILITY.equals(capabilities.optString(i));
                merger|="factory-merger-worker-v1".equals(capabilities.optString(i));
            }
            if(merger)continue;
            JSONObject evidence=child(child(runner,"project_sync_status"),project);
            String applied=field(evidence,"applied");
            boolean connected=online&&"online".equals(field(runner,"connection"));
            boolean syncing=connected&&evidence!=null&&evidence.optBoolean("syncing");
            boolean pending=repairs!=null&&repairs.has(id);
            boolean failed=conflict||blocked!=null&&blocked.has(id);
            Status status=!connected?Status.OFFLINE:syncing?Status.RUNNING:failed?Status.RETRYING:
                pending?Status.QUEUED:evidence!=null&&evidence.optBoolean("confirmed")
                    &&!head.isEmpty()&&head.equals(applied)?Status.CURRENT:Status.UNKNOWN;
            known.put(id,new Row(id,runner.optString("name","Runner"),status,applied,supported,pending,connected,runner));
        }
        for(JSONObject map:new JSONObject[]{observed,blocked,repairs}){
            if(map==null)continue;
            map.keys().forEachRemaining(key->{
                String id=key.split("/",2)[0];
                try{UUID.fromString(id);}catch(IllegalArgumentException notRunner){return;}
                known.putIfAbsent(id,new Row(id,"Runner "+id,
                    Status.OFFLINE,"",false,repairs!=null&&repairs.has(id),false,null));
            });
        }
        var sorted=new ArrayList<>(known.values());
        sorted.sort(Comparator.comparing(Row::name).thenComparing(Row::id));
        rows=List.copyOf(sorted);
        summary=summarize(online);
    }

    private Status summarize(boolean online){
        if(!online)return Status.OFFLINE;
        // Integration, preparation, validation and their input requests belong
        // to the Integrator, not to the health of the current Git checkouts.
        JSONObject copies=child(state,"local_targets");
        if(flag(copies,"blocked"))return Status.NEEDS_INPUT;
        if(flag(copies,"working")
            ||rows.stream().anyMatch(row->row.status==Status.RUNNING))return Status.RUNNING;
        if(conflict||rows.stream().anyMatch(row->row.status==Status.RETRYING))return Status.RETRYING;
        if(rows.stream().anyMatch(row->row.connected&&row.status==Status.QUEUED))return Status.QUEUED;
        if(rows.stream().anyMatch(row->row.connected&&row.status==Status.UNKNOWN))return Status.UNKNOWN;
        if(copies!=null&&copies.optLong("waiting")>0)return Status.LOCAL_BEHIND;
        if(flag(copies,"local_changes"))return Status.LOCAL_CHANGES;
        return !head.isEmpty()&&rows.stream().filter(Row::connected).allMatch(row->row.status==Status.CURRENT)
            ?Status.CURRENT:Status.UNKNOWN;
    }
    private static boolean flag(JSONObject value,String name){return value!=null&&value.optBoolean(name);}

    Status factoryStatus(boolean online){
        if(!online)return Status.OFFLINE;
        if(conflict)return Status.RETRYING;
        return head.isEmpty()?Status.UNKNOWN:Status.CURRENT;
    }

    Status copyStatus(JSONObject copy,boolean online){
        if(!online||!copy.optBoolean("fresh"))return Status.OFFLINE;
        return switch(field(copy,"phase")){
            case "syncing" -> Status.RUNNING;
            case "unavailable" -> Status.UNAVAILABLE;
            case "local_changes" -> Status.LOCAL_CHANGES;
            default -> !field(copy,"commit").isEmpty()&&head.equals(field(copy,"commit"))?Status.CURRENT:Status.QUEUED;
        };
    }

    String distance(String commit,JSONObject comparison){
        if(commit.isEmpty())return "Kein Stand zum Vergleichen";
        if(head.isEmpty()||conflict)return "Kein Factory-Referenzstand";
        if(head.equals(commit))return "Aktuell";
        JSONObject distance=head.equals(field(comparison,"head"))?child(child(comparison,"distances"),commit):null;
        if(distance==null){
            String observation=head.equals(field(comparison,"head"))?field(child(comparison,"observations"),commit):"";
            if("failed".equals(observation)){
                String error=field(child(comparison,"errors"),commit);
                return error.isEmpty()?"Git-Abstandsberechnung fehlgeschlagen":error;
            }
            if("running".equals(observation))return "Berechne Git-Abstand";
            return "Kein Git-Abstand vorhanden";
        }
        long ahead=distance.optLong("ahead"),behind=distance.optLong("behind");
        if(ahead==0)return behind==1?"1 Commit zurück":behind+" Commits zurück";
        return behind==0?"Voraus: "+ahead:"Abgezweigt: +"+ahead+" / −"+behind;
    }

    boolean repairInProgress(){return rows.stream().anyMatch(row->row.pending&&(row.status==Status.RUNNING||row.status==Status.QUEUED));}
    List<Row> targets(){return rows.stream().filter(row->row.status!=Status.CURRENT&&!row.pending&&row.supported)
        .collect(java.util.stream.Collectors.toList());}
    long revision(){return state==null?-1:state.optLong("revision",-1);}
}
