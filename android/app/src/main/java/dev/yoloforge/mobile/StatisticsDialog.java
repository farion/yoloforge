package dev.yoloforge.mobile;

import android.app.Dialog;
import android.content.Context;
import android.view.View;
import android.widget.*;
import java.util.HashSet;
import java.util.Set;
import java.util.concurrent.Executor;
import java.util.function.Consumer;
import org.json.JSONArray;
import org.json.JSONObject;

/** Prepared-data-only reader, refreshed by the existing foreground event feed. */
final class StatisticsDialog {
    private final String id,path;
    private final Api api;
    private final Executor io;
    private final Consumer<Runnable> ui;
    private final Dialog dialog;
    private final LinearLayout content;
    private final Set<String> expanded=new HashSet<>();
    private boolean loading,dirty;
    StatisticsDialog(Context context,String kind,String id,Api api,Executor io,Consumer<Runnable> ui){
        this.id=id;this.api=api;this.io=io;this.ui=ui;
        path="/v1/"+("intent".equals(kind)?"tickets":"directs")+"/"+id+"/statistics";
        dialog=new Dialog(context);
        LinearLayout root=new LinearLayout(context);root.setOrientation(LinearLayout.VERTICAL);
        root.setPadding(dp(24),dp(24),dp(24),dp(24));root.setBackgroundColor(FactoryStyle.PANEL);
        LinearLayout header=new LinearLayout(context);
        header.addView(text("Statistik",20),new LinearLayout.LayoutParams(0,-2,1));
        ImageButton close=new ImageButton(context);close.setImageResource(R.drawable.ic_x);
        close.setContentDescription("Schließen");close.setTooltipText("Schließen");
        close.setImageTintList(android.content.res.ColorStateList.valueOf(FactoryStyle.TEXT));
        close.setBackgroundColor(android.graphics.Color.TRANSPARENT);
        close.setOnClickListener(v->dialog.dismiss());header.addView(close,new LinearLayout.LayoutParams(dp(40),dp(40)));
        root.addView(header);
        ScrollView scroll=new ScrollView(context);
        content=new LinearLayout(context);content.setOrientation(LinearLayout.VERTICAL);
        scroll.addView(content);root.addView(scroll,new LinearLayout.LayoutParams(-1,0,1));
        dialog.setContentView(root);dialog.show();
        android.util.DisplayMetrics metrics=context.getResources().getDisplayMetrics();
        dialog.getWindow().setLayout(Math.min(dp(720),metrics.widthPixels-dp(64)),metrics.heightPixels-dp(64));
        refresh();
    }
    void changed(String scope){
        if(!dialog.isShowing()||!scope.isEmpty()&&!id.equals(scope))return;
        if(loading)dirty=true;else refresh();
    }
    void close(){dialog.dismiss();}
    private void refresh(){
        if(!dialog.isShowing())return;
        loading=true;
        if(content.getChildCount()==0)content.addView(new ProgressBar(content.getContext()));
        io.execute(()->{
            try{
                JSONObject result=api.request("GET",path,null);
                ui.accept(()->{if(dialog.isShowing())render(result);finished();});
            }catch(Exception error){
                ui.accept(()->{
                    if(dialog.isShowing()){content.removeAllViews();TextView failure=text(error.getMessage(),14);failure.setTextColor(FactoryStyle.RED);content.addView(failure);}
                    finished();
                });
            }
        });
    }
    private void finished(){loading=false;if(dirty){dirty=false;refresh();}}
    private void render(JSONObject result){
        content.removeAllViews();
        content.addView(text("Nur gemessene Werte. Fehlende Messwerte sind keine Nullwerte.",14));
        content.addView(text("Beobachtete Anfragedauer ist keine Modellrechenzeit. Gemeldete Kosten sind keine Rechnung.",14));
        JSONArray rows=result.optJSONArray("rows");
        for(String[] section:StatisticsData.SECTIONS){
            TextView title=text(section[1],17);title.setPadding(0,dp(16),0,dp(8));content.addView(title);
            JSONObject primary=null;
            if(rows!=null)for(int i=0;i<rows.length();i++){
                JSONObject r=rows.optJSONObject(i);
                if(r!=null&&section[0].equals(r.optString("section"))&&section[2].equals(r.optString("metric"))&&r.optString("dimension").isEmpty())primary=r;
            }
            content.addView(row(section[2],primary));
            TextView toggle=text(content.getContext().getString(expanded.contains(section[0])
                ?R.string.statistics_details_expanded:R.string.statistics_details_collapsed),14);
            toggle.setContentDescription(content.getContext().getString(R.string.statistics_section_details,section[1]));
            toggle.setPadding(0,dp(8),0,dp(8));
            content.addView(toggle);
            LinearLayout details=new LinearLayout(content.getContext());details.setOrientation(LinearLayout.VERTICAL);
            for(String metric:StatisticsData.metrics(section[0])){
                if(!metric.equals(section[2]))details.addView(row(metric,StatisticsData.find(rows,section[0],metric)));
            }
            if(rows!=null)for(int i=0;i<rows.length();i++){
                JSONObject r=rows.optJSONObject(i);
                if(r==null||!section[0].equals(r.optString("section"))||r.optString("dimension").isEmpty())continue;
                details.addView(text(StatisticsData.dimension(r.optString("dimension")),12));
                details.addView(row(r.optString("metric"),r));
            }
            details.setVisibility(expanded.contains(section[0])?View.VISIBLE:View.GONE);content.addView(details);
            toggle.setOnClickListener(v->{
                if(!expanded.add(section[0]))expanded.remove(section[0]);
                details.setVisibility(expanded.contains(section[0])?View.VISIBLE:View.GONE);
                toggle.setText(expanded.contains(section[0])
                    ?R.string.statistics_details_expanded:R.string.statistics_details_collapsed);
            });
        }
    }
    private View row(String metric,JSONObject record){
        LinearLayout row=new LinearLayout(content.getContext());row.setPadding(0,dp(4),0,dp(4));
        row.addView(text(label(metric),14),new LinearLayout.LayoutParams(0,-2,1));
        row.addView(text(StatisticsData.value(record),14));
        return row;
    }
    private static String label(String metric){
        return switch(metric){
            case "total"->"Gesamt";case "input"->"Input";case "output"->"Output";case "reasoning"->"Reasoning";
            case "cache_read"->"Cache gelesen";case "cache_write"->"Cache geschrieben";case "executions"->"Ausführungen";
            case "implementation_rounds"->"Implementierungsrunden";case "review_steps"->"Reviewschritte";
            case "user_prompts"->"Nutzerprompts";case "factory_prompts"->"Factory-Prompts";case "calls"->"Tool-Aufrufe";
            case "succeeded"->"Erfolgreich";case "failed"->"Fehler";case "cancelled","aborted"->"Abgebrochen";
            case "retries"->"Wiederholungen";case "active_elapsed_ms"->"Aktive Agentenzeit (verstrichen, ms)";
            case "llm_sum_ms"->"LLM-Anfragedauer (Summe, ms)";case "llm_elapsed_ms"->"LLM-Anfragedauer (verstrichen, ms)";
            case "tool_sum_ms"->"Tool-Ausführungsdauer (Summe, ms)";case "tool_elapsed_ms"->"Tool-Ausführungsdauer (verstrichen, ms)";
            case "user_wait_ms"->"Warten auf Nutzer (ms)";case "infrastructure_wait_ms"->"Warten auf Infrastruktur (ms)";
            case "reported_usd"->"Gemeldete Kosten (USD)";case "accepted"->"Akzeptiert";
            case "rework_required"->"Nacharbeit erforderlich";case "completed"->"Abgeschlossen";
            case "retry_required"->"Erneuter Review erforderlich";
            case "net_added"->"Netto hinzugefügte Zeilen";case "net_removed"->"Netto entfernte Zeilen";case "net_files"->"Netto betroffene Dateien";
            case "volume_added"->"Bearbeitungsvolumen: hinzugefügte Zeilen";case "volume_removed"->"Bearbeitungsvolumen: entfernte Zeilen";
            case "volume_files"->"Bearbeitungsvolumen: betroffene Dateien";case "messages_missing_tokens"->"Nachrichten ohne Tokenmessung";
            case "messages_missing_cost"->"Nachrichten ohne Kostenmeldung";case "tools_missing_duration"->"Tools ohne Dauermessung";
            case "tools_without_file_measurements"->"Tools ohne vollständige Dateiänderungsdaten";
            case "files_without_contiguous_baseline"->"Dateien mit unterbrochener Änderungsfolge";
            case "activity_missing_terminal"->"Aktivintervalle ohne Abschlussereignis";
            default->metric;
        };
    }
    private TextView text(String value,int size){TextView text=new TextView(contentContext());text.setText(value);text.setTextSize(size);text.setTextColor(FactoryStyle.TEXT);return text;}
    private Context contentContext(){return dialog.getContext();}
    private int dp(int value){return FactoryStyle.dp(dialog.getContext(),value);}
}
