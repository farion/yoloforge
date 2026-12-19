package dev.yoloforge.mobile;

import org.json.JSONArray;
import org.json.JSONObject;
import java.text.SimpleDateFormat;
import java.util.Date;
import java.util.Locale;

/** Only provider-reported quotas. Never estimate from local token counters. */
final class ProviderUsage {
    static final int ORANGE=0xfff49136;

    static int barColor(Double remaining,Double timeRemaining){
        if(remaining==null)return FactoryStyle.MUTED;
        if(timeRemaining!=null){
            double deficit=timeRemaining*100-remaining;
            return deficit>40?FactoryStyle.RED:deficit>0?ORANGE:FactoryStyle.GREEN;
        }
        // Keep absolute quota warnings when the provider supplies no reset time.
        return remaining<=5?FactoryStyle.RED:remaining<=20?FactoryStyle.AMBER:FactoryStyle.GREEN;
    }

    interface Reader {Object read(String path)throws Exception;}
    record Read(JSONArray rows,String error){}

    static Read read(Reader reader){
        String error=null;
        try{
            Object value=reader.read("/v1/models/usage");
            if(!(value instanceof JSONArray rows))throw new IllegalArgumentException("quota response");
            if(rows.length()>0)return new Read(rows,null);
        }catch(Exception failure){
            error=failure instanceof Api.HttpFailure http&&http.status==404
                ?"Diese Factory unterstützt die Kontingentabfrage noch nicht."
                :"Kontingente konnten nicht geladen werden. Wird automatisch erneut versucht.";
        }
        // Use the established connected-access API when quota data is absent.
        // Configuration alone is not proof of an active connection.
        JSONArray rows=new JSONArray();
        boolean incomplete=false;
        try{
            JSONObject settings=(JSONObject)reader.read("/v1/model-settings");
            JSONArray accesses=settings.getJSONArray("accesses");
            for(int i=0;i<accesses.length();i++){
                JSONObject access=accesses.getJSONObject(i);
                try{
                    String id=access.getString("id");
                    JSONObject status=(JSONObject)reader.read("/v1/model-settings/accesses/"+id+"/status");
                    String state=status.getString("state");
                    if(!state.equals("ready")&&!state.equals("local_only"))continue;
                    rows.put(new JSONObject().put("access_id",id).put("name",access.getString("name"))
                        .put("provider_id",id).put("windows",new JSONArray())
                        .put("plan",JSONObject.NULL).put("checked_unix_ms",JSONObject.NULL)
                        .put("issue","request_failed"));
                }catch(Exception failure){incomplete=true;}
            }
        }catch(Exception failure){incomplete=true;}
        if(incomplete&&error==null)error="Provider konnten nicht geladen werden. Wird automatisch erneut versucht.";
        return new Read(incomplete&&rows.length()==0?null:rows,error);
    }

    static Double remaining(JSONObject row,long now,boolean online){
        if(!online||!row.isNull("issue"))return null;
        Double remaining=null;
        JSONArray windows=row.optJSONArray("windows");
        if(windows==null)return null;
        for(int i=0;i<windows.length();i++){
            JSONObject window=windows.optJSONObject(i);
            if(window==null||!window.isNull("scope"))continue;
            if(!window.isNull("resets_unix_ms")&&window.optLong("resets_unix_ms")<=now)return null;
            double value=window.optDouble("remaining_percent",Double.NaN);
            if(!Double.isFinite(value))continue;
            value=Math.max(0,Math.min(100,value));
            remaining=remaining==null?value:Math.min(remaining,value);
        }
        return remaining;
    }
    private static JSONObject bindingWindow(JSONObject row,long now,boolean online){
        Double remaining=remaining(row,now,online);
        if(remaining==null)return null;
        JSONArray windows=row.optJSONArray("windows");
        for(int i=0;i<windows.length();i++){
            JSONObject window=windows.optJSONObject(i);
            if(window==null||!window.isNull("scope"))continue;
            double value=window.optDouble("remaining_percent",Double.NaN);
            if(!Double.isFinite(value)||Math.max(0,Math.min(100,value))!=remaining)continue;
            return window;
        }
        return null;
    }
    static Double remainingTimeFraction(JSONObject row,long now,boolean online){
        JSONObject window=bindingWindow(row,now,online);
        if(window==null||window.isNull("resets_unix_ms"))return null;
        double seconds=window.optDouble("duration_seconds",0);
        if(!Double.isFinite(seconds)||seconds<=0)return null;
        return Math.max(0,Math.min(1,(window.optLong("resets_unix_ms")-now)/(seconds*1000)));
    }
    static String resetCountdown(JSONObject row,long now,boolean online){
        JSONObject window=bindingWindow(row,now,online);
        if(window==null||window.isNull("resets_unix_ms"))return null;
        long minutes=(window.optLong("resets_unix_ms")-now)/60000;
        if(minutes>=1440)return minutes/1440+"d "+minutes/60%24+"h";
        if(minutes>=60)return minutes/60+"h "+minutes%60+"m";
        return minutes>0?minutes+"m":"<1m";
    }
    static String time(long millis){
        return new SimpleDateFormat("dd.MM. HH:mm",Locale.getDefault()).format(new Date(millis));
    }
    static String providerLabel(JSONObject row){
        String id=row.optString("access_id");
        if(id.equals("claude-agent"))return "Claude Agent (OpenCode)";
        if(id.equals("opencode"))return "OpenCode (kostenlos)";
        if(reservedAccess(id,"factory-github-copilot-"))return "GitHub Copilot";
        String[][] keys={{"google","Google Gemini"},{"openrouter","OpenRouter"},{"anthropic","Anthropic (Claude)"},
            {"litellm","LiteLLM"},{"ollama","Ollama"},{"opencode-console","OpenCode Console"}};
        for(String[] key:keys)if(reservedAccess(id,"factory-"+key[0]+"-"))return key[1];
        if(row.optString("provider_id").equals("openai")||id.startsWith("factory-openai-"))return "OpenAI (ChatGPT)";
        return null;
    }
    private static boolean reservedAccess(String id,String prefix){
        if(!id.startsWith(prefix))return false;
        String suffix=id.substring(prefix.length());
        try{return java.util.UUID.fromString(suffix).toString().equals(suffix);}
        catch(IllegalArgumentException invalid){return false;}
    }
    static String rowLabel(JSONObject row){
        String name=row.optString("name"),provider=providerLabel(row);
        if(provider==null)return name;
        String normalized=provider.toLowerCase(Locale.ROOT),accessName=name.toLowerCase(Locale.ROOT);
        if(accessName.contains(normalized)||normalized.split(" \\(",2)[0].equals(accessName.trim()))return name;
        return name+"  "+provider;
    }
    static String details(JSONObject row,boolean online,long now){
        return tooltip(row,online,now).plainText();
    }
    static InfoTooltip tooltip(JSONObject row,boolean online,long now){
        String provider=providerLabel(row);
        StringBuilder text=new StringBuilder(provider==null?row.optString("provider_id"):provider);
        if(!row.isNull("plan"))text.append("\nAbo: ").append(row.optString("plan"));
        if(!online)text.append("\nKeine Verbindung zur Factory.");
        InfoTooltip info=new InfoTooltip(row.optString("name"),text.toString());
        text.setLength(0);
        JSONArray windows=row.optJSONArray("windows");
        if(windows!=null)for(int i=0;i<windows.length();i++){
            JSONObject window=windows.optJSONObject(i);if(window==null)continue;
            double seconds=window.optDouble("duration_seconds");
            if(text.length()>0)text.append("\n");
            if(!window.isNull("scope"))text.append(window.optString("scope")).append(": ");
            text.append(String.format(Locale.getDefault(),"%.1f %s: %.0f %% verbleibend",
                seconds/(seconds>=86400?86400:3600),seconds>=86400?"Tage":"Stunden",
                window.optDouble("remaining_percent")));
            if(!window.isNull("resets_unix_ms"))text.append("\nZurücksetzung: ").append(time(window.optLong("resets_unix_ms")));
        }
        info=info.section("Kontingent",text.toString());
        text.setLength(0);
        switch(row.optString("issue","")){
            case "not_reported" -> text.append("\nDieser Provider meldet kein Restkontingent.");
            case "authentication_required" -> text.append("\nKontingentabfrage erfordert eine gültige Anmeldung.");
            case "request_failed" -> text.append("\nKontingentabfrage fehlgeschlagen. Wird automatisch erneut versucht.");
            default -> {if(online&&remaining(row,now,true)==null)text.append("\nKontingent wird aktualisiert.");}
        }
        if(!row.isNull("checked_unix_ms"))text.append("\nAktualisiert: ").append(time(row.optLong("checked_unix_ms")));
        return info.section("Status",text.toString().stripLeading());
    }
}
