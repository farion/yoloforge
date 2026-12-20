package dev.yoloforge.mobile;

import java.util.List;
import org.json.JSONArray;
import org.json.JSONObject;

/** Transport decimals never pass through floating point or optLong defaults. */
final class StatisticsData {
    static final String[][] SECTIONS={
        {"tokens","Tokens","total"},{"workflow","Ablauf","executions"},{"files","Dateiänderungen","net_files"},
        {"tools","Werkzeuge","calls"},{"time","Zeit","active_elapsed_ms"},{"cost","Kosten","reported_usd"},
        {"reviews","Review-Ergebnisse","accepted"},{"coverage","Messabdeckung","messages_missing_tokens"}
    };
    static List<String> metrics(String section){
        return switch(section){
            case "tokens"->List.of("total","input","output","reasoning","cache_read","cache_write");
            case "workflow"->List.of("executions","implementation_rounds","review_steps","user_prompts","factory_prompts");
            case "files"->List.of("net_files","net_added","net_removed","volume_files","volume_added","volume_removed");
            case "tools"->List.of("calls","succeeded","failed","cancelled","retries");
            case "time"->List.of("active_elapsed_ms","llm_sum_ms","llm_elapsed_ms","tool_sum_ms","tool_elapsed_ms",
                "user_wait_ms","infrastructure_wait_ms");
            case "cost"->List.of("reported_usd");
            case "reviews"->List.of("accepted","rework_required","aborted","retry_required");
            case "coverage"->List.of("messages_missing_tokens","messages_missing_cost","tools_missing_duration",
                "tools_without_file_measurements","files_without_contiguous_baseline","activity_missing_terminal");
            default->List.of();
        };
    }
    static JSONObject find(JSONArray rows,String section,String metric){
        if(rows!=null)for(int i=0;i<rows.length();i++){
            JSONObject row=rows.optJSONObject(i);
            if(row!=null&&section.equals(row.optString("section"))&&metric.equals(row.optString("metric"))&&row.optString("dimension").isEmpty())return row;
        }
        return null;
    }
    static String value(JSONObject row){return row==null||row.isNull("value")?"Nicht erfasst":row.optString("value");}
    static String dimension(String value){
        try{
            JSONArray group=new JSONArray(value);
            if(group.length()==3)return group.getString(0)+" · "+group.getString(2)+" / "+group.getString(1);
        }catch(Exception ignored){/* A file type or category is not a JSON group. */}
        return switch(value){
            case "shell"->"Shell";case "read_search"->"Lesen/Suchen";case "write_edit"->"Schreiben/Editieren";
            case "other"->"Weitere Tools";case "binary"->"Binärdateien";case "extensionless"->"Endungslose Dateien";
            default->value;
        };
    }
}
