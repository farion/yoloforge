package dev.yoloforge.mobile;

import org.json.JSONArray;
import org.json.JSONObject;
import java.util.ArrayList;
import java.util.Comparator;
import java.util.List;

/** Presentation of server-owned automation facts; never infers success from prose. */
final class ProjectAutomation {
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
    static List<JSONObject> orderedValidations(JSONArray values) {
        List<JSONObject> rows=new ArrayList<>();
        if(values!=null)for(int i=0;i<values.length();i++)if(values.optJSONObject(i)!=null)rows.add(values.optJSONObject(i));
        rows.sort(Comparator.comparingLong(row->row.optLong("started_ms")));
        return rows;
    }
}
