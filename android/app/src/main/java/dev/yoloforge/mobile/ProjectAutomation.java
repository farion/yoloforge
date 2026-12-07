package dev.yoloforge.mobile;

import org.json.JSONArray;
import org.json.JSONObject;
import java.util.ArrayList;
import java.util.Comparator;
import java.util.List;

/** Presentation of server-owned automation facts; never infers success from prose. */
final class ProjectAutomation {
    static String status(String state) {
        return switch(state) {
            case "queued" -> "Wartet auf Runner";
            case "running" -> "In Ausführung";
            case "succeeded" -> "Erfolgreich";
            case "interrupted" -> "Wird erneut ausgeführt";
            default -> "Fehlgeschlagen";
        };
    }
    static String action(String action) {
        return switch(action) {
            case "waiting_runner" -> "Wartet auf geeigneten Projekt-Runner";
            case "running" -> "Validierung läuft";
            case "validated" -> "Validierung erfolgreich";
            case "repair_product" -> "Merger repariert den Produktfehler";
            case "repair_scripts" -> "Projekt-Engineer prüft und repariert das Validierungsskript";
            case "runner_reconnect" -> "Runner-Verbindung unterbrochen; Validierung wird erneut ausgeführt";
            default -> "Projekt-Engineer untersucht den Ausführungsfehler";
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
            "\nExit: "+(run.isNull("exit_code")?"—":run.optInt("exit_code"))+
            "\n"+action(run.optString("next_action"))+"\n\n"+run.optString("log");
    }
    static List<JSONObject> orderedValidations(JSONArray values) {
        List<JSONObject> rows=new ArrayList<>();
        if(values!=null)for(int i=0;i<values.length();i++)if(values.optJSONObject(i)!=null)rows.add(values.optJSONObject(i));
        rows.sort(Comparator.comparingLong(row->row.optLong("started_ms")));
        return rows;
    }
}
