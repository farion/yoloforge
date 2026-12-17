package dev.yoloforge.mobile;

import java.util.*;
import org.json.*;

final class ProjectRelease {
    private ProjectRelease(){}
    static String busyReason(JSONObject overview){
        return hasRunningRelease(overview)
            ?"Ein anderer Release reserviert Tags und Veröffentlichung. Nach seinem Abschluss wird der Release-Start automatisch freigegeben."
            :"Das Projekt ist pausiert. Projekt fortsetzen, um ein Release zu starten.";
    }
    static boolean hasRunningRelease(JSONObject overview){
        JSONArray history=overview==null?null:overview.optJSONArray("history");
        if(history!=null)for(int i=0;i<history.length();i++)
            if("running".equals(IntentFlow.field(history.optJSONObject(i),"status")))return true;
        return false;
    }
    static String title(JSONObject release){
        String tag=IntentFlow.field(release,"tag");
        if(!tag.trim().isEmpty())return tag;
        JSONObject attributes=IntentFlow.child(release,"attributes");
        if(attributes!=null)for(String key:List.of("RESUME_TAG","RELEASE_TAG","TAG"))
            if(attributes.opt(key) instanceof String value&&!value.trim().isEmpty())return value;
        return "Release ohne Tag";
    }
    static JSONObject definition(JSONObject runner){
        JSONObject config=IntentFlow.child(runner,"configuration");
        return "ready".equals(IntentFlow.field(config,"state"))?IntentFlow.child(config,"definition"):null;
    }
    static List<JSONObject> matchingRunners(List<JSONObject> runners,JSONObject pinned){
        List<JSONObject> result=new ArrayList<>();
        for(JSONObject runner:runners){
            JSONObject candidate=definition(runner);
            if(candidate!=null&&IntentFlow.field(pinned,"script").equals(IntentFlow.field(candidate,"script"))
                &&IntentFlow.field(pinned,"manifest_blob").equals(IntentFlow.field(candidate,"manifest_blob")))result.add(runner);
        }
        return result;
    }
    static JSONObject refreshedForm(JSONObject previous,JSONObject next,JSONObject values)throws JSONException{
        JSONObject refreshed=new JSONObject(next.toString());
        JSONArray fields=IntentFlow.child(refreshed,"manifest").optJSONArray("attributes");
        JSONArray oldFields=IntentFlow.child(previous,"manifest").optJSONArray("attributes");
        if(fields!=null&&oldFields!=null)for(int i=0;i<fields.length();i++){
            JSONObject field=fields.getJSONObject(i);String key=field.optString("key");
            for(int j=0;j<oldFields.length();j++){
                JSONObject old=oldFields.getJSONObject(j);
                if(key.equals(old.optString("key"))&&field.optString("kind").equals(old.optString("kind"))&&values.has(key)){
                    try{field.put("default",value(field,values.opt(key)));}catch(IllegalArgumentException ignored){}
                }
            }
        }
        return refreshed;
    }
    static Object value(JSONObject field,Object raw){
        String kind=field.optString("kind");
        if(raw==null||raw==JSONObject.NULL||raw instanceof String s&&s.trim().isEmpty()&&!"choice".equals(kind)){
            if(field.optBoolean("required"))throw new IllegalArgumentException("Pflichtfeld");
            return JSONObject.NULL;
        }
        switch(kind){
            case "checkbox": if(raw instanceof Boolean)return raw;break;
            case "text": if(raw instanceof String s&&s.getBytes(java.nio.charset.StandardCharsets.UTF_8).length<=4096&&s.indexOf('\0')<0)return s;break;
            case "number":
                try{
                    String s=raw.toString().trim();
                    if(s.matches("[+-]?\\d+"))return Long.parseLong(s);
                    if(!s.matches("[+-]?(?:\\d+(?:\\.\\d*)?|\\.\\d+)(?:[eE][+-]?\\d+)?"))break;
                    double n=Double.parseDouble(s);if(Double.isFinite(n))return n;
                }catch(NumberFormatException ignored){}
                break;
            case "choice":
                JSONArray options=field.optJSONArray("options");
                if(options!=null)for(int i=0;i<options.length();i++)if(options.optString(i).equals(raw))return raw;
                break;
        }
        throw new IllegalArgumentException("Ungültiger Wert");
    }
    static String status(JSONObject release){
        return switch(IntentFlow.field(release,"status")){
            case "running" -> release.optBoolean("cancel_requested")?"Wird abgebrochen …":"Läuft";
            case "succeeded" -> "Abgeschlossen";
            case "failed" -> "Fehlgeschlagen";
            case "cancelled" -> "Abgebrochen";
            default -> "Unbekannt";
        };
    }
}
