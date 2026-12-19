package dev.yoloforge.mobile;

import org.json.JSONObject;
import org.json.JSONArray;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;

import static dev.yoloforge.mobile.FactoryStyle.*;
import static dev.yoloforge.mobile.IntentFlow.field;
import static dev.yoloforge.mobile.IntentFlow.records;

/** Information from the same snapshot and client observations as the desktop topology. */
final class Infrastructure {
    static final String OPENCODE_READ_NOTICE=
        "Der Runner kann gerade keine Session-Daten von OpenCode abrufen und versucht es automatisch erneut.";
    static final String RESULT_DELIVERY_PENDING="Ergebnisübertragung ausstehend";
    static final String RESULT_DELIVERY_NOTICE=
        "Ergebnis lokal gespeichert. Die Übertragung an die Factory wird automatisch erneut versucht. Andere Aufträge können weiterlaufen.";
    record RunnerWork(List<String> lines,List<String> readFailures,List<String> deliveryFailures) {
        RunnerWork(List<String> lines){this(lines,List.of(),List.of());}
    }
    enum Kind { SERVER, THIS_DEVICE, CLIENT, RUNNER }
    record Node(Kind kind,String title,int icon,String status,int color,int linkColor,
                List<String> facts,long observed,boolean working,String runnerId,String activity) {
        Node(Kind kind,String title,int icon,String status,int color,int linkColor,
             List<String> facts,long observed,boolean working,String runnerId){
            this(kind,title,icon,status,color,linkColor,facts,observed,working,runnerId,"");
        }
        Node(Kind kind,String title,int icon,String status,int color,int linkColor,
             List<String> facts,long observed,boolean working){
            this(kind,title,icon,status,color,linkColor,facts,observed,working,"");
        }
        boolean sameDisplay(Node other){
            return kind==other.kind&&title.equals(other.title)&&icon==other.icon&&status.equals(other.status)
                &&color==other.color&&linkColor==other.linkColor&&facts.equals(other.facts)&&working==other.working
                 &&runnerId.equals(other.runnerId)&&activity.equals(other.activity);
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
        RunnerWork runnerWork(String id,boolean online,long now){
            return Infrastructure.runnerWork(latest,id,online,now);
        }
        Node runnerNode(String id,boolean online,long now){
            return latest==null?null:records(latest.optJSONArray("runners")).stream()
                .filter(r->id.equals(field(r,"id"))).findFirst()
                .map(r->Infrastructure.runner(r,online,now)).orElse(null);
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
            if(!"runner_activity".equals(key)&&!"runner_work".equals(key)&&!"server_resources".equals(key)&&!key.startsWith("_legacy_runner_"))
                merged.put(key,snapshot.get(key));}
        JSONObject activity=presence.optJSONObject("runner_activity");
        if(activity!=null)merged.put("runner_activity",activity);
        JSONObject work=presence.optJSONObject("runner_work");
        if(work!=null)merged.put("runner_work",work);
        JSONObject resources=presence.optJSONObject("server_resources");
        if(resources!=null)merged.put("server_resources",resources);
        return merged.put("runners",presence.getJSONArray("runners"));
    }

    static JSONObject observePresence(Api client,JSONObject snapshot,JSONObject presence,String runnerId)throws Exception{
        if(presence==null&&(runnerId==null||snapshot==null||snapshot.optJSONArray("runners")==null))return null;
        JSONObject merged=withPresence(snapshot,presence==null?snapshot:presence);
        if(runnerId!=null&&needsLegacyWork(merged,runnerId,System.currentTimeMillis())){
            try{
                merged.put("_legacy_runner_work",readLegacyWork(runnerId,query->client.request("POST",Api.VIEW_PATH,query)));
            }catch(InterruptedException cancelled){throw cancelled;}
            catch(Exception failure){merged.put("_legacy_runner_error",failure.toString());}
        }
        return merged;
    }

    private static int running(JSONObject snapshot,String id){
        JSONObject activity=snapshot.optJSONObject("runner_activity");
        JSONObject counts=activity==null?null:activity.optJSONObject(id);
        return counts==null?0:counts.optInt("running");
    }

    private static boolean needsLegacyWork(JSONObject snapshot,String id,long now){
        return snapshot.optJSONObject("runner_work")==null
            &&(running(snapshot,id)>0||snapshot.optJSONObject("runner_activity")==null)
            &&records(snapshot.optJSONArray("runners")).stream().anyMatch(r->id.equals(field(r,"id"))
                &&"online".equals(field(r,"connection"))&&age(now,r.optLong("last_seen_unix_ms"))<30);
    }

    static JSONArray readLegacyWork(String runner,Api.ViewReader reader)throws Exception{
        JSONObject query=new JSONObject().put("view","infrastructure").put("independent_sync_status",true);
        JSONArray work=new JSONArray();
        var seen=new java.util.HashSet<String>();
        String boot=null;
        long before=Long.MAX_VALUE;
        while(true){
            if(Thread.currentThread().isInterrupted())throw new InterruptedException();
            JSONObject view=reader.read(query),page=view.getJSONObject("snapshot");
            String pageBoot=page.getString("boot_id");
            if(boot!=null&&!boot.equals(pageBoot))throw new java.io.IOException("Factory wurde neu gestartet.");
            boot=pageBoot;
            IntentFlow flow=new IntentFlow(page);
            for(JSONObject command:flow.list("commands")){
                if(!runner.equals(field(command,"runner_id"))||!"run_agent".equals(field(command,"kind"))
                    ||!"accepted".equals(field(command,"state")))continue;
                String phase=IntentFlow.phase(command),id=command.getString("id");
                if(!List.of("","starting","running","finalizing").contains(phase)
                    ||!trackable(flow,command)
                    ||!"finalizing".equals(phase)&&records(page.optJSONArray("questions")).stream()
                        .anyMatch(q->id.equals(field(q,"command_id"))&&MainActivity.questionOpen(q))
                    ||!seen.add(id))continue;
                String projectId=records(page.optJSONArray("streams")).stream()
                    .filter(s->field(command,"stream_id").equals(field(s,"id")))
                    .map(s->field(s,"project_id")).findFirst().orElse("");
                String project=records(page.optJSONArray("projects")).stream().filter(p->projectId.equals(field(p,"id")))
                    .map(p->field(p,"name")).findFirst().orElse(projectId);
                work.put(new JSONObject().put("kind","run_agent").put("role",IntentFlow.role(command))
                    .put("project",project).put("intent_key",field(command,"intent_key")));
            }
            if(view.isNull("next_sequence"))return work;
            long next=view.getLong("next_sequence");
            if(next<=0||next>=before)throw new java.io.IOException("Ungültiger Seitenzeiger der Factory.");
            before=next;
            query.put("before_sequence",next);
        }
    }

    static RunnerWork runnerWork(JSONObject snapshot,String id,boolean online,long now){
        if(!online)return new RunnerWork(List.of("Keine Verbindung zur Factory."));
        JSONObject runner=snapshot==null?null:records(snapshot.optJSONArray("runners")).stream()
            .filter(r->id.equals(field(r,"id"))).findFirst().orElse(null);
        if(runner==null)return new RunnerWork(List.of("Der Runner ist noch nicht verbunden."));
        long age=age(now,runner.optLong("last_seen_unix_ms"));
        if("unreachable".equals(field(runner,"connection"))||age>=60)return new RunnerWork(List.of("Runner nicht erreichbar"));
        if(!"online".equals(field(runner,"connection"))||age>=30)return new RunnerWork(List.of("Wartet auf Runner-Rückmeldung"));
        List<String> lines=new ArrayList<>(),readFailures=new ArrayList<>(),deliveryFailures=new ArrayList<>();
        for(JSONObject issue:records(runner.optJSONArray("issues"))){
            String message=field(issue,"message"),detail=field(issue,"operation")+": "+message;
            if(isResultDeliveryIssue(issue))deliveryFailures.add(detail);
            else if(automaticallyRetried(issue)&&(message.equals("OpenCode read transport unavailable")
                ||message.endsWith(": OpenCode read transport unavailable")))readFailures.add(detail);
            else if(automaticallyRetried(issue))lines.add("Automatischer Wiederholungsversuch folgt. · "+detail);
            else lines.add("Fehlerhaft · "+detail);
        }
        if(!deliveryFailures.isEmpty())lines.add(0,RESULT_DELIVERY_PENDING+"\n"+RESULT_DELIVERY_NOTICE);
        if(!readFailures.isEmpty())lines.add(0,OPENCODE_READ_NOTICE);
        if(runner.optBoolean("release_running"))lines.add("Release läuft");
        if(syncing(runner))lines.add("Sync läuft");
        JSONObject work=snapshot.optJSONObject("runner_work");
        if(work!=null){
            for(JSONObject row:records(work.optJSONArray(id)))lines.add(workLabel(row));
        }else if(needsLegacyWork(snapshot,id,now)){
            JSONArray fallback=snapshot.optJSONArray("_legacy_runner_work");
            if(fallback!=null){
                for(JSONObject row:records(fallback))lines.add(workLabel(row));
                if(fallback.length()<running(snapshot,id)||(fallback.length()==0&&snapshot.optJSONObject("runner_activity")==null))
                    lines.add("Für die vollständige Auftragsliste ist ein Factory-Server-Update erforderlich.");
            }else if(snapshot.has("_legacy_runner_error"))lines.add("Agentenaufträge konnten nicht geladen werden: "+field(snapshot,"_legacy_runner_error"));
            else lines.add("Laufende Agentenaufträge werden geladen …");
        }
        return new RunnerWork(lines.isEmpty()?List.of("Keine laufenden Tätigkeiten."):lines,readFailures,deliveryFailures);
    }

    private static String workLabel(JSONObject work){
        String kind=field(work,"kind");
        String label=switch(kind){
            case "run_agent" -> switch(field(work,"role")){
                case "merger","approved-publication" -> "Integrator";
                case "orchestrator","orchestrator-question","orchestrator-memory" -> "Orchestrator";
                case "memorizer" -> "Memorizer";
                case "supervisor" -> "Supervisor";
                case "reviewer" -> "Reviewer";
                case "implementer" -> "Implementierung";
                case "direct" -> "Chat";
                case "release-agent" -> "Projekt-Engineer";
                default -> "OpenCode";
            };
            case "prepare_workspace" -> "Workspace wird vorbereitet";
            case "checkpoint","review_checkpoint" -> "Arbeitsstand wird gespeichert";
            case "integrate_review" -> "Review wird integriert";
            case "target_git" -> "Zielbranch wird abgeglichen";
            default -> kind;
        };
        List<String> parts=new ArrayList<>();parts.add(label);
        for(String key:List.of("project","intent_key","title")){
            String value=field(work,key);if(!value.isBlank())parts.add(value);
        }
        return String.join(" · ",parts);
    }

    private static boolean trackable(IntentFlow flow,JSONObject command){
        String id=field(command,"id"), root=IntentFlow.root(command);
        String streamId=field(command,"stream_id");
        JSONObject stream=flow.find("streams",streamId);
        return !"check_open_code".equals(field(command,"kind"))&&
            flow.list("session_closures").stream().noneMatch(c->root.equals(field(c,"root_command_id")))&&
            flow.list("runtime_terminations").stream().noneMatch(t->id.equals(field(t,"command_id")))&&
            flow.list("controls").stream().noneMatch(c->streamId.equals(field(c,"stream_id"))&&!"released".equals(field(c,"state")))&&
            (stream==null||(!stream.has("runner_id")||field(stream,"runner_id").equals(field(command,"runner_id")))&&
                stream.optLong("ownership_epoch")==command.optLong("ownership_epoch"))&&
            (!"run_agent".equals(field(command,"kind"))||flow.list("commands").stream().noneMatch(c->
                "run_agent".equals(field(c,"kind"))&&root.equals(IntentFlow.root(c))&&
                    c.optLong("created_unix_ms")>command.optLong("created_unix_ms")));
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
                if(!trackable(flow,command))continue;
                String phase=IntentFlow.phase(command);
                boolean waiting="accepted".equals(state)&&List.of("","starting","running","waiting_input").contains(phase)
                    &&questions.getOrDefault(field(command,"id"),false);
                if("accepted".equals(state)&&!waiting&&!List.of("","starting","running","finalizing").contains(phase))continue;
                total.add(state,waiting);
                perRunner.computeIfAbsent(field(command,"runner_id"),id->new Activity()).add(state,waiting);
            }
        }

        List<Node> result=new ArrayList<>();
        result.add(new Node(Kind.SERVER,"Factory-Server",R.drawable.ic_hard_drives,connection,connectionColor,connectionColor,
            resourceFacts(List.of(base,version(field(snapshot,"server_version"),protocol),
                compatibility(protocol,Api.PROTOCOL_VERSION,online),total.text()),
                snapshot.optJSONObject("server_resources"),online),0,false,"",
                online&&total.hasCommands()?total.text():""));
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

    private static boolean syncing(JSONObject runner){
        JSONObject aggregate=runner.optJSONObject("project_sync"),projects=runner.optJSONObject("project_sync_status");
        if(aggregate!=null&&aggregate.optBoolean("syncing"))return true;
        if(projects!=null)for(var keys=projects.keys();keys.hasNext();){
            JSONObject state=projects.optJSONObject(keys.next());
            if(state!=null&&state.optBoolean("syncing"))return true;
        }
        return false;
    }

    static boolean isResultDeliveryIssue(JSONObject issue){
        if(issue.has("retrying")&&!issue.isNull("retrying")&&!issue.optBoolean("retrying"))return false;
        String operation=field(issue,"operation");
        return operation.startsWith("Result delivery ")
            ||operation.startsWith("Command ")&&field(issue,"message").startsWith(
                "Uploading snapshot bundle for command "+operation.substring("Command ".length())+": ");
    }

    static boolean automaticallyRetried(JSONObject issue){
        if(issue.has("retrying")&&!issue.isNull("retrying"))return issue.optBoolean("retrying");
        String message=field(issue,"message");
        return isResultDeliveryIssue(issue)||field(issue,"operation").startsWith("Command ")
            ||message.equals("OpenCode read transport unavailable")
            ||message.endsWith(": OpenCode read transport unavailable")
            ||List.of("Original input cleanup","Agent session deletion","Direct cleanup","Input file cleanup",
                "Session archive import","Runner maintenance").contains(field(issue,"operation"));
    }

    private static Node runner(JSONObject runner,Activity activity,boolean online,long now){
        long observed=runner.optLong("last_seen_unix_ms");
        long age=age(now,observed);
        String connection=field(runner,"connection");
        boolean fresh=online&&"online".equals(connection)&&age<30;
        boolean unreachable="unreachable".equals(connection)||observed>0&&age>=60;
        String workspaceError=field(runner.optJSONObject("resources"),"workspace_error");
        boolean storageBlocked=fresh&&!workspaceError.isEmpty();
        var issues=records(runner.optJSONArray("issues"));
        boolean faulty=fresh&&issues.stream().anyMatch(issue->!automaticallyRetried(issue));
        boolean deliveryPending=fresh&&issues.stream().anyMatch(Infrastructure::isResultDeliveryIssue);
        boolean retryPending=fresh&&issues.stream().anyMatch(Infrastructure::automaticallyRetried);
        int color=!online?MUTED:storageBlocked||faulty?RED:retryPending?AMBER:fresh?GREEN:unreachable?RED:AMBER;
        String status=!online?"Stand veraltet":storageBlocked?"Arbeitsbereich nicht verfügbar":faulty?"Fehlerhaft":deliveryPending?RESULT_DELIVERY_PENDING:retryPending?"Automatischer Wiederholungsversuch folgt.":fresh?"Online":unreachable?"Nicht erreichbar":"Wartet auf Runner-Rückmeldung";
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
        boolean releasing=runner.optBoolean("release_running"),syncing=syncing(runner);
        List<String> work=new ArrayList<>();
        if(releasing)work.add("Release läuft");
        if(activity!=null&&activity.hasCommands())work.add(activity.text());
        String headerActivity=String.join(" · ",work);
        if(!headerActivity.isEmpty()&&!fresh)headerActivity+=" (letzter Stand)";
        List<String> infrastructureWork=new ArrayList<>(work);
        if(syncing)infrastructureWork.add("Sync läuft");
        if(infrastructureWork.isEmpty())infrastructureWork.add("Leerlauf");
        String workText=String.join(" · ",infrastructureWork)+(fresh?"":" (letzter Stand)");
        return new Node(Kind.RUNNER,runner.optString("name","Runner"),R.drawable.ic_cpu,status,color,
             fresh&&!faulty&&!storageBlocked&&!deliveryPending&&"unsupported".equals(field(opencode,"status"))?AMBER:color,
            resourceFacts(List.of(address(runner,fresh),location,version(field(runner,"version"),-1),
                storageBlocked?workspaceError:"OpenCode: "+(fresh?runtime:"Stand veraltet")+(runtimeVersion.isEmpty()?"":" · "+runtimeVersion),
                     workText),runner.optJSONObject("resources"),fresh),
                 observed,fresh&&(releasing||syncing||activity!=null&&activity.active>0),field(runner,"id"),headerActivity);
    }

    static List<String> resourceFacts(List<String> facts,JSONObject usage,boolean online){
        if(usage==null)return facts;
        List<String> result=new ArrayList<>(facts);
        if(!online){result.add("RAM: Stand veraltet");return result;}
        long total=usage.optLong("process_memory_bytes",-1);
        long own=usage.isNull("own_process_memory_bytes")?-1:usage.optLong("own_process_memory_bytes",-1);
        if(total<0||own>total){result.add("RAM: nicht verfügbar");return result;}
        result.add("CPU "+cpuText(usage,"process_cpu_percent")+" · Host "+cpuText(usage,"host_cpu_percent"));
        result.add(String.format(java.util.Locale.ROOT,"RAM %.0f MiB",total/(1024.0*1024)));
        result.add("Host-RAM: "+memoryValue(usage,"host_memory_used_bytes")+" / "+
            memoryValue(usage,"host_memory_total_bytes"));
        return result;
    }

    private static String cpuText(JSONObject usage,String field){
        return usage.isNull(field)?"—":String.format(java.util.Locale.ROOT,"%.0f %%",usage.optDouble(field));
    }

    private static String memoryValue(JSONObject usage,String field){
        return usage.isNull(field)?"—":memoryText(usage.optLong(field));
    }

    private static String memoryText(long bytes){
        return bytes>=1024L*1024*1024
            ?String.format(java.util.Locale.ROOT,"%.1f GiB",bytes/(1024.0*1024*1024))
            :String.format(java.util.Locale.ROOT,"%.0f MiB",bytes/(1024.0*1024));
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
        boolean hasCommands(){return active>0||waiting>0||queued>0;}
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
