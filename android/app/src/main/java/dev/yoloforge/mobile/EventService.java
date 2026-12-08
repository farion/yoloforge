package dev.yoloforge.mobile;

import android.app.*;
import android.content.Intent;
import android.content.pm.ServiceInfo;
import android.os.IBinder;
import org.json.*;

/** Optional foreground notification for the count of active agents. */
public final class EventService extends Service {
    private volatile boolean stopped;
    private NotificationManager notifications;
    private java.util.concurrent.ScheduledExecutorService activity;
    @Override public void onCreate() {
        super.onCreate();notifications=getSystemService(NotificationManager.class);
        notifications.createNotificationChannel(new NotificationChannel("connection","Factory-Verbindung",NotificationManager.IMPORTANCE_LOW));
        Notification running=activityNote("Verbindungsaufbau …");
        if(android.os.Build.VERSION.SDK_INT>=29)startForeground(1,running,ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC);else startForeground(1,running);
        activity=java.util.concurrent.Executors.newSingleThreadScheduledExecutor();
        activity.scheduleWithFixedDelay(this::refreshActivity,0,15,java.util.concurrent.TimeUnit.SECONDS);
    }
    @Override public int onStartCommand(Intent intent,int flags,int startId){
        return START_NOT_STICKY;
    }
    @Override public IBinder onBind(Intent intent){return null;}
    @Override public void onDestroy(){
        stopped=true;
        if(activity!=null)activity.shutdownNow();
        super.onDestroy();
    }
    @Override public void onTimeout(int startId,int fgsType){stopForeground(STOP_FOREGROUND_REMOVE);stopSelf();}
    private Notification activityNote(String value){
        return new Notification.Builder(this,"connection").setSmallIcon(R.drawable.ic_notification)
            .setContentTitle("YoloForge · Agentenstatus").setContentText(value).setOnlyAlertOnce(true)
            .setVisibility(Notification.VISIBILITY_PRIVATE).setOngoing(true).setContentIntent(PendingIntent.getActivity(this,0,new Intent(this,MainActivity.class)
                .setFlags(Intent.FLAG_ACTIVITY_NEW_TASK|Intent.FLAG_ACTIVITY_SINGLE_TOP),PendingIntent.FLAG_IMMUTABLE)).build();
    }
    private void refreshActivity(){
        String value="Factory nicht erreichbar · Agentenzahl unbekannt";
        try{
            JSONObject credentials=new Vault(this).get("credentials");
            if(credentials==null){stopSelf();return;}
            JSONObject activity=new Api(credentials.getString("base"),credentials.getString("token"))
                .request("GET","/v1/desktop/activity-count",null);
            long count=activity.getLong("running");
            value=count==1?"1 Agent läuft":count+" Agenten laufen";
        }catch(Api.HttpFailure failure){if(failure.status==401||failure.status==403){stopSelf();return;}}
        catch(Exception ignored){/* Never claim a cached count is current. */}
        if(!stopped)notifications.notify(1,activityNote(value));
    }
    static int agentCount(JSONObject snapshot){
        var online=new java.util.HashSet<String>();
        var paused=new java.util.HashSet<String>();
        var waiting=new java.util.HashSet<String>();
        var terminating=new java.util.HashSet<String>();
        var closed=new java.util.HashSet<String>();
        for(JSONObject runner:objects(snapshot,"runners"))if("online".equals(runner.optString("connection")))online.add(runner.optString("id"));
        for(JSONObject control:objects(snapshot,"controls"))if(!"released".equals(control.optString("state")))paused.add(control.optString("stream_id"));
        for(JSONObject question:objects(snapshot,"questions"))if("pending".equals(question.optString("state"))||"rejected".equals(question.optString("state")))waiting.add(question.optString("command_id"));
        for(JSONObject termination:objects(snapshot,"runtime_terminations"))terminating.add(termination.optString("command_id"));
        for(JSONObject closure:objects(snapshot,"session_closures"))closed.add(closure.optString("root_command_id"));
        int count=0;
        for(JSONObject cmd:objects(snapshot,"commands")){
            if(!"run_agent".equals(cmd.optString("kind"))||!"accepted".equals(cmd.optString("state"))
                || !online.contains(cmd.optString("runner_id"))||paused.contains(cmd.optString("stream_id"))||waiting.contains(cmd.optString("id"))
                || terminating.contains(cmd.optString("id")))continue;
            JSONObject spec=cmd.optJSONObject("agent_spec"), continuation=spec==null?null:spec.optJSONObject("continuation");
            if(closed.contains(continuation==null?cmd.optString("id"):continuation.optString("root_command_id")))continue;
            JSONObject progress=cmd.optJSONObject("agent_progress");
            if(progress==null || java.util.Arrays.asList("starting","running","finalizing").contains(progress.optString("phase")))count++;
        }
        return count;
    }
    private static java.util.List<JSONObject> objects(JSONObject source,String key){
        java.util.ArrayList<JSONObject> values=new java.util.ArrayList<>();
        JSONArray items=source.optJSONArray(key);
        if(items!=null)for(int i=0;i<items.length();i++){JSONObject item=items.optJSONObject(i);if(item!=null)values.add(item);}
        return values;
    }

}
