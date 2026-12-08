package dev.yoloforge.mobile;

import org.json.JSONArray;
import org.json.JSONObject;
import java.util.ArrayList;
import java.util.Comparator;
import java.util.List;

/** Presentation of server-owned automation facts; never infers success from prose. */
final class ProjectAutomation {
    static final String MERGER_CAPABILITY="factory-owned-merger-v1";
    static boolean mergerPrompt(String path){return path.matches("/v1/projects/[^/]+/merger/prompt");}
    static boolean mergerRetry(String path){return path.matches("/v1/projects/[^/]+/merger/retry");}
    static String blocker(String code){
        return switch(code){
            case "" -> "";
            case "server_upgrade" -> "Factory und App für den Projekt-Merger gemeinsam aktualisieren.";
            case "workspace_failed" -> "Der Merger-Arbeitsbereich konnte nicht vorbereitet werden.";
            case "prompt_unconfirmed" -> "Der Prompt ist bisher weder im OpenCode-Verlauf noch in der Inbox sichtbar.";
            case "legacy_takeover_required", "worker_missing" -> "Der bestehende Merger muss vor der Factory-Übernahme geprüft werden. Arbeitsstand und Verlauf bleiben erhalten.";
            case "model_missing" -> "Merger-Modell oder Zugang nicht bereit. Prüfe Default-Modelle und Provider in den Desktop-Settings.";
            case "factory_state" -> "Prüfe zuerst den Factory-Stand unter Synchronisierung.";
            case "paused" -> "Projekt pausiert. Setze die Verarbeitung im Projektmenü fort.";
            case "busy" -> "Der Projekt-Merger wartet auf seinen Arbeitsbereich oder einen freien Merge-Slot.";
            case "agent_failed", "execution_idle" -> "Setze den Projekt-Merger mit einem Prompt fort. Der Arbeitsstand bleibt erhalten.";
            case "opencode_unavailable" -> "Die Factory erreicht OpenCode nicht. Ein automatischer Wiederholungsversuch folgt.";
            case "archive_failed" -> "Der Merger-Verlauf konnte nicht gespeichert werden. Prüfe Factory-Speicher und Log.";
            case "git_failed" -> "Git-Integration fehlgeschlagen. Prüfe Factory-Log und Git-Speicher. Ein automatischer Wiederholungsversuch folgt.";
            default -> "Projekt-Merger meldet: "+code;
        };
    }
    static final class TimelineEntry {
        final String kind;
        final JSONObject value;
        final long time;
        TimelineEntry(String kind,JSONObject value,long time){this.kind=kind;this.value=value;this.time=time;}
    }
    static List<TimelineEntry> timeline(JSONObject view) {
        List<TimelineEntry> entries=new ArrayList<>();
        for(String kind:new String[]{"git_operations","validations","integration_events"}){
            JSONArray values=view.optJSONArray(kind);
            if(values==null)continue;
            for(int i=0;i<values.length();i++){
                JSONObject value=values.optJSONObject(i);if(value==null)continue;
                entries.add(new TimelineEntry(kind,value,value.optLong("integration_events".equals(kind)?"at_ms":"started_ms")));
            }
        }
        entries.sort(Comparator.comparingLong((TimelineEntry entry)->entry.time).thenComparing(entry->entry.kind));
        return entries;
    }
    static String status(String state) {
        return switch(state) {
            case "queued" -> "Wartet auf Runner";
            case "running" -> "In Ausführung";
            case "succeeded" -> "Erfolgreich";
            case "interrupted" -> "Wird erneut ausgeführt";
            case "failed", "script_error" -> "Fehlgeschlagen";
            default -> state;
        };
    }
    static String action(String action) {
        return switch(action) {
            case "waiting_runner" -> "Wartet auf geeigneten Projekt-Runner";
            case "running" -> "Validierung läuft";
            case "validated" -> "Validierung erfolgreich";
            case "rechecked" -> "Durch neueren Validierungslauf ersetzt";
            case "repair_product" -> "Merger repariert den Produktfehler";
            case "repair_integration" -> "Merger integriert die Skriptreparatur";
            case "repair_scripts" -> "Projekt-Engineer prüft und repariert das Validierungsskript";
            case "runner_reconnect" -> "Runner-Verbindung unterbrochen; Validierung wird erneut ausgeführt";
            case "diagnosing" -> "Projekt-Engineer untersucht den Ausführungsfehler";
            default -> action;
        };
    }
    static int color(String state) {
        return switch(state) {
            case "succeeded" -> FactoryStyle.GREEN;
            case "failed", "script_error" -> FactoryStyle.RED;
            case "running" -> FactoryStyle.BLUE;
            default -> FactoryStyle.PURPLE;
        };
    }
    static String details(JSONObject run) {
        return "$ bash .factory/validate.sh\nCommit: "+run.optString("commit")+
            "\nRunner: "+IntentFlow.field(run,"runner")+
            "\n"+(run.isNull("finished_ms")?"Laufend oder wartend":(run.optLong("finished_ms")-run.optLong("started_ms"))+" ms")+
            " · Exit: "+(run.isNull("exit_code")?"—":run.optInt("exit_code"))+
            "\n"+action(run.optString("next_action"))+"\n\n"+run.optString("log");
    }
    static JSONObject validationToOpen(JSONObject view,long integration){
        List<JSONObject> runs=orderedValidations(view.optJSONArray("validations"));
        for(int i=runs.size()-1;i>=0;i--){
            JSONObject run=runs.get(i);
            if(run.optLong("integration",-1)==integration)return run;
        }
        return null;
    }
    static String gitStatus(JSONObject operation){
        if(operation.optBoolean("spawn_failed"))return "Git konnte nicht gestartet werden.";
        if(operation.isNull("exit_code"))return "Durch Signal beendet";
        int exit=operation.optInt("exit_code");
        JSONArray args=operation.optJSONArray("arguments");
        if(exit==1&&args!=null&&"merge-base".equals(args.optString("-c".equals(args.optString(0))?6:0))){
            for(int i=0;i<args.length();i++)if("--is-ancestor".equals(args.optString(i)))return "Kein Vorfahr (Exit 1)";
        }
        return exit==0?"Erfolgreich":"Exit "+exit;
    }
    static String gitDetails(JSONObject operation){
        List<String> arguments=new ArrayList<>();
        JSONArray values=operation.optJSONArray("arguments");
        if(values!=null)for(int i=0;i<values.length();i++){
            String value=values.optString(i);
            arguments.add(value.matches("[A-Za-z0-9/._=:\\-]+")?value:"'"+value.replace("'","'\\''")+"'");
        }
        long duration=Math.max(0,operation.optLong("finished_ms")-operation.optLong("started_ms"));
        return "$ git "+String.join(" ",arguments)+"\n"+operation.optString("directory")+"\n"+gitStatus(operation)+" · "+duration+" ms";
    }
    static JSONObject integrationProgress(JSONObject view){
        JSONObject progress=view.optJSONObject("integration_progress");
        if(progress==null||!"integrated".equals(progress.optString("status")))return progress;
        JSONArray events=view.optJSONArray("integration_events");
        if(events!=null)for(int i=0;i<events.length();i++){
            JSONObject item=events.optJSONObject(i);
            if(item!=null&&item.optLong("integration",-1)==progress.optLong("integration")&&"factory_merged".equals(item.optString("step")))return null;
        }
        return progress;
    }
    static String integrationStatus(JSONObject progress){
        return switch(progress.optString("status")){
            case "integrated" -> "Im Factory-Stand übernommen";
            case "proposed" -> "Integrationskandidat wartet auf erfolgreiche Validierung";
            case "queued" -> progress.optBoolean("working")?"Factory führt den Git Merge aus":"Factory übernimmt automatisch";
            case "conflict" -> "Factory bereitet den Merger vor oder führt ihn aus";
            default -> progress.optString("status");
        };
    }
    static List<JSONObject> orderedValidations(JSONArray values) {
        List<JSONObject> rows=new ArrayList<>();
        if(values!=null)for(int i=0;i<values.length();i++)if(values.optJSONObject(i)!=null)rows.add(values.optJSONObject(i));
        rows.sort(Comparator.comparingLong(row->row.optLong("started_ms")));
        return rows;
    }
}
