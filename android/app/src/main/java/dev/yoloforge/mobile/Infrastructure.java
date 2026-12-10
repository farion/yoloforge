package dev.yoloforge.mobile;

import org.json.JSONObject;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;

import static dev.yoloforge.mobile.FactoryStyle.*;
import static dev.yoloforge.mobile.IntentFlow.field;
import static dev.yoloforge.mobile.IntentFlow.records;

/** Information from the same snapshot and client observations as the desktop topology. */
final class Infrastructure {
    enum Kind { SERVER, THIS_DEVICE, CLIENT, RUNNER }
    record Node(Kind kind,String title,int icon,String status,int color,int linkColor,
                List<String> facts,long observed,boolean working) {
        boolean sameDisplay(Node other){
            return kind==other.kind&&title.equals(other.title)&&icon==other.icon&&status.equals(other.status)
                &&color==other.color&&linkColor==other.linkColor&&facts.equals(other.facts)&&working==other.working;
        }
    }

    /** Keep topology observations out of the snapshot used by navigation and OpenCode. */
    static final class Observations {
        private String endpoint="";
        private JSONObject navigationSnapshot,latest;
        private List<JSONObject> clients=List.of();

        void clear(){
            endpoint="";navigationSnapshot=null;latest=null;clients=List.of();
        }
        void open(String endpoint,JSONObject snapshot){
            if(!this.endpoint.equals(endpoint))clear();
            this.endpoint=endpoint;
            if(navigationSnapshot!=snapshot){navigationSnapshot=snapshot;latest=snapshot;}
        }
        void update(String endpoint,JSONObject snapshot,List<JSONObject> clients){
            if(!this.endpoint.equals(endpoint))return;
            if(snapshot!=null)latest=snapshot;
            if(clients!=null)this.clients=clients;
        }
        List<Node> nodes(String status,int color,boolean online,boolean internet,long now){
            return Infrastructure.nodes(latest,clients,endpoint,status,color,online,internet,now);
        }
    }

    static List<JSONObject> readClients(Api client)throws Exception{
        try{return records(client.array("/v1/desktop/clients"));}
        catch(Api.HttpFailure failure){
            if(failure.status==404||failure.status==405)return List.of(); // Older Factories have no client registry.
            throw failure;
        }
    }

    static JSONObject withPresence(JSONObject snapshot,JSONObject presence)throws org.json.JSONException{
        JSONObject merged=new JSONObject();
        for(var keys=snapshot.keys();keys.hasNext();){String key=keys.next();
            if(!"runner_activity".equals(key))merged.put(key,snapshot.get(key));}
        JSONObject activity=presence.optJSONObject("runner_activity");
        if(activity!=null)merged.put("runner_activity",activity);
        return merged.put("runners",presence.getJSONArray("runners"));
    }

    private static boolean current(IntentFlow flow,JSONObject command){
        String id=field(command,"id"), root=IntentFlow.root(command);
        if("check_open_code".equals(field(command,"kind"))||
            flow.list("session_closures").stream().anyMatch(c->root.equals(field(c,"root_command_id")))||
            flow.list("runtime_terminations").stream().anyMatch(t->id.equals(field(t,"command_id"))))return false;
        if(flow.manual(root))return true;
        if(flow.list("directs").stream().anyMatch(d->"open".equals(field(d,"state"))&&id.equals(field(d,"current_command_id"))))return true;
        JSONObject spec=IntentFlow.spec(command);
        return flow.list("tickets").stream().anyMatch(t->flow.bucket(t)==IntentFlow.CURRENT&&
            (id.equals(field(t,"execution_command"))||id.equals(field(flow.routing(t),"id"))||
                field(t,"id").equals(field(spec,"review_of"))&&!field(spec,"review_source").isEmpty()&&
                    field(spec,"review_source").equals(field(t,"execution_command"))));
    }

    static List<Node> nodes(JSONObject snapshot,List<JSONObject> clients,String base,String connection,
                            int connectionColor,boolean online,boolean internet,long now) {
        if(snapshot==null)snapshot=new JSONObject();
        int protocol=snapshot.optInt("protocol_version",-1);
        IntentFlow flow=new IntentFlow(snapshot);
        Activity total=new Activity();
        Map<String,Activity> perRunner=new HashMap<>();
        JSONObject observed=snapshot.optJSONObject("runner_activity");
        if(observed!=null){
            for(var ids=observed.keys();ids.hasNext();){
                String id=ids.next();JSONObject counts=observed.optJSONObject(id);
                if(counts==null)continue;
                Activity activity=new Activity();
                activity.active=counts.optInt("running");activity.waiting=counts.optInt("waiting");activity.queued=counts.optInt("queued");
                perRunner.put(id,activity);
                total.active+=activity.active;total.waiting+=activity.waiting;total.queued+=activity.queued;
            }
        }else{
            Map<String,Boolean> questions=new HashMap<>();
            for(JSONObject question:records(snapshot.optJSONArray("questions")))
                questions.merge(field(question,"command_id"),MainActivity.questionOpen(question),Boolean::logicalOr);
            for(JSONObject command:records(snapshot.optJSONArray("commands"))){
                String state=field(command,"state");
                if(!"pending".equals(state)&&!"accepted".equals(state))continue;
                if(!current(flow,command))continue;
                String phase=IntentFlow.phase(command);
                boolean waiting="accepted".equals(state)&&!"finalizing".equals(phase)
                    &&(questions.getOrDefault(field(command,"id"),false)||"waiting_input".equals(phase));
                if("accepted".equals(state)&&!waiting&&!List.of("","starting","running","finalizing").contains(phase))continue;
                total.add(state,waiting);
                perRunner.computeIfAbsent(field(command,"runner_id"),id->new Activity()).add(state,waiting);
            }
        }

        List<Node> result=new ArrayList<>();
        result.add(new Node(Kind.SERVER,"Factory-Server",R.drawable.ic_hard_drives,connection,connectionColor,connectionColor,
            List.of(base,version(field(snapshot,"server_version"),protocol),
                compatibility(protocol,Api.PROTOCOL_VERSION,online),total.text()),0,false));
        JSONObject self=null;
        for(JSONObject client:clients){
            if(field(client,"id").endsWith(":"+Api.CLIENT_ID)){self=client;break;}
        }
        result.add(client(self,true,protocol,online,internet,now));
        clients.stream().filter(client->!field(client,"id").endsWith(":"+Api.CLIENT_ID))
            .sorted(java.util.Comparator.comparing((JSONObject client)->field(client,"name"))
                .thenComparing(client->field(client,"id")))
            .forEach(client->result.add(client(client,false,protocol,online,false,now)));
        List<JSONObject> runners=records(snapshot.optJSONArray("runners"));
        // Mirror the desktop's server-hosted runner priority without disturbing order within a group.
        runners.sort(java.util.Comparator.comparing(runner->!"server".equals(field(runner,"location"))));
        for(JSONObject runner:runners)result.add(runner(runner,perRunner.get(field(runner,"id")),online,now));
        return result;
    }

    private static Node client(JSONObject client,boolean self,int serverProtocol,boolean online,boolean internet,long now){
        long observed=client==null?0:client.optLong("observed_unix_ms");
        boolean fresh=online&&age(now,observed)<30;
        int protocol=self?Api.PROTOCOL_VERSION:client.optInt("protocol_version",-1);
        String name=self?"YoloForge Android":client.optString("name","Client");
        String os=field(client,"operating_system");
        String title="Desktop".equals(name)&&!os.isBlank()?name+" ("+os+")":name;
        int color=self?(online?GREEN:BLUE):fresh?GREEN:MUTED;
        int link=!online||!self&&!fresh?MUTED:
            (serverProtocol>=0&&protocol>=0&&serverProtocol!=protocol?RED:color);
        return new Node(self?Kind.THIS_DEVICE:Kind.CLIENT,title,
            internet?R.drawable.ic_globe:"Desktop".equals(name)?R.drawable.ic_desktop:
                self||"Android".equals(name)?R.drawable.ic_device_mobile:R.drawable.ic_terminal_window,
            self?"Dieses Gerät":fresh?"Kürzlich aktiv":"Kontakt veraltet",color,link,
            List.of(address(client,fresh),version(self?BuildConfig.VERSION_NAME:field(client,"version"),protocol),
                compatibility(serverProtocol,protocol,self?online:fresh),internet?"Über Internet verbunden":""),observed,false);
    }

    static Node runner(JSONObject runner,boolean online,long now){return runner(runner,null,online,now);}

    private static Node runner(JSONObject runner,Activity activity,boolean online,long now){
        long observed=runner.optLong("last_seen_unix_ms");
        long age=age(now,observed);
        String connection=field(runner,"connection");
        boolean fresh=online&&"online".equals(connection)&&age<30;
        boolean unreachable="unreachable".equals(connection)||observed>0&&age>=60;
        String workspaceError=field(runner.optJSONObject("resources"),"workspace_error");
        boolean storageBlocked=fresh&&!workspaceError.isEmpty();
        int color=!online?MUTED:storageBlocked?RED:fresh?GREEN:unreachable?RED:AMBER;
        String status=!online?"Stand veraltet":storageBlocked?"Arbeitsbereich nicht verfügbar":fresh?"Online":unreachable?"Nicht erreichbar":"Wartet auf Runner-Rückmeldung";
        JSONObject opencode=runner.optJSONObject("opencode");
        String runtimeVersion=field(opencode,"version");
        String runtime=switch(field(opencode,"status")){
            case "ready" -> "bereit";
            case "unavailable" -> "nicht erreichbar";
            case "unsupported" -> "Version nicht unterstützt";
            case "not_configured" -> "nicht eingerichtet";
            default -> "Status unbekannt";
        };
        String location=switch(field(runner,"location")){
            case "server" -> "Auf dem Factory-Server";
            case "local" -> "Externer Runner";
            default -> "";
        };
        boolean releasing=runner.optBoolean("release_running");
        String work=activity==null?"Leerlauf":activity.text();
        if(releasing)work=(fresh?"Release läuft":"Release läuft (letzter Stand)")
            +(activity==null?"":" · "+work);
        return new Node(Kind.RUNNER,runner.optString("name","Runner"),R.drawable.ic_cpu,status,color,
            fresh&&!storageBlocked&&"unsupported".equals(field(opencode,"status"))?AMBER:color,
            List.of(address(runner,fresh),location,version(field(runner,"version"),-1),
                storageBlocked?workspaceError:"OpenCode: "+(fresh?runtime:"Stand veraltet")+(runtimeVersion.isEmpty()?"":" · "+runtimeVersion),
                  work),observed,fresh&&(releasing||activity!=null&&activity.active>0));
    }

    private static long age(long now,long observed){return observed<=0?Long.MAX_VALUE:Math.max(0,now-observed)/1000;}
    private static String address(JSONObject node,boolean fresh){
        String ip=field(node,"ip");
        long ping=!fresh||node==null?-1:node.optLong("ping_ms",-1);
        return (ip.isBlank()?"IP unbekannt":ip)+" · "+(ping<0?"Ping unbekannt":"Ping "+ping+" ms");
    }
    private static String version(String version,int protocol){
        return (version.isBlank()?"Version unbekannt":version.startsWith("v")?version:"v"+version)
            +(protocol<0?"":" · Protokoll "+protocol);
    }
    private static String compatibility(int server,int client,boolean fresh){
        return !fresh||server<0||client<0?"":server==client?"Protokoll kompatibel":"Protokoll inkompatibel";
    }

    private static final class Activity {
        private int active,waiting,queued;
        void add(String state,boolean waits){if("pending".equals(state))queued++;else if(waits)waiting++;else active++;}
        String text(){
            List<String> parts=new ArrayList<>();
            if(active>0)parts.add(active+" aktiv");
            if(waiting>0)parts.add(waiting+(waiting==1?" wartet auf Antwort":" warten auf Antwort"));
            if(queued>0)parts.add(queued+" eingereiht");
            return parts.isEmpty()?"Leerlauf":String.join(" · ",parts);
        }
    }
}
