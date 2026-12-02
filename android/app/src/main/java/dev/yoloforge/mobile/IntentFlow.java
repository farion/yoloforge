package dev.yoloforge.mobile;

import java.util.*;
import org.json.*;
import static dev.yoloforge.mobile.FactoryStyle.*;

/** Mobile projection of the Factory snapshot used by Overview, Intents and OpenCode. */
final class IntentFlow {
    static final int ROUTING=0, EXECUTION=1, VALIDATION=2, RESULT=3;
    static final int CURRENT=0, DRAFT=1, ARCHIVE=2;
    static final long COMPLETED_MS=120_000;
    private static final String PUBLICATION_PREPARED="[yoloforge:publication-prepared]";
    private static final String SNAPSHOT_RETRY="Review-Snapshot wird automatisch erneut gesichert.";
    private static final String INTEGRATION_RETRY="Geprüftes Ergebnis wird automatisch erneut integriert.";
    private static final String CHECKOUT_BLOCKED="Merge blockiert: Zielbranch ist mit überlappenden lokalen Änderungen ausgecheckt.";
    static final String DISCUSSION_OPEN_NOTE="Diskussion offen";
    static final String DISCUSSION_INPUT="Diskussion: Antwort benötigt";
    static final String DISCUSSION_HANDOFF="Diskussion: Übergabe ausstehend";
    private final JSONObject snapshot;
    private final Map<String,Map<String,JSONObject>> indexes=new HashMap<>();

    IntentFlow(JSONObject snapshot){this.snapshot=snapshot==null?new JSONObject():snapshot;}
    List<JSONObject> list(String key){return records(snapshot.optJSONArray(key));}
    static List<JSONObject> records(JSONArray array){
        List<JSONObject> result=new ArrayList<>();
        if(array!=null)for(int i=0;i<array.length();i++){JSONObject item=array.optJSONObject(i);if(item!=null)result.add(item);}
        return result;
    }
    JSONObject find(String table,String id){
        if(id.isEmpty())return null;
        return indexes.computeIfAbsent(table,key->{
            Map<String,JSONObject> result=new LinkedHashMap<>();
            for(JSONObject value:list(key))result.put(value.optString("id"),value);
            return result;
        }).get(id);
    }
    static String field(JSONObject object,String key){return object==null||object.isNull(key)?"":object.optString(key);}
    static String visibleRoutingNote(JSONObject ticket){
        String note=field(ticket,"routing_note");
        return DISCUSSION_OPEN_NOTE.equals(note)||"Entwurf — noch nicht freigegeben".equals(note)?"":note;
    }
    static JSONObject child(JSONObject object,String key){return object==null?null:object.optJSONObject(key);}
    static JSONObject spec(JSONObject command){return child(command,"agent_spec");}
    static String role(JSONObject command){return field(spec(command),"role");}
    static String root(JSONObject command){
        String root=field(child(spec(command),"continuation"),"root_command_id");
        return root.isEmpty()?field(command,"id"):root;
    }
    static String runRole(JSONObject command){
        return switch(role(command)){
            case "orchestrator","orchestrator-question" -> "Orchestrator";
            case "reviewer" -> "Reviewer";
            case "merger" -> field(spec(command),"prompt").startsWith("factory_direct_merge=")?"Git Merge":"Merger";
            case "approved-publication" -> "Git Merge";
            case "direct" -> "Direct";
            case "release-agent" -> "Release-Agent";
            default -> "Implementer";
        };
    }
    static boolean agent(JSONObject command){return "run_agent".equals(field(command,"kind"));}
    static boolean live(JSONObject command){return Arrays.asList("pending","accepted").contains(field(command,"state"));}
    static String phase(JSONObject command){return field(child(command,"agent_progress"),"phase");}
    private static JSONObject result(JSONObject command){return child(child(command,"result"),"agent");}
    private static boolean readOnly(JSONObject command){return spec(command)!=null&&spec(command).optBoolean("read_only");}

    JSONObject command(JSONObject ticket){
        JSONObject assigned=find("commands",field(ticket,"execution_command"));
        if(assigned!=null)return assigned;
        List<JSONObject> commands=list("commands");
        for(int i=commands.size()-1;i>=0;i--)if(sameStream(commands.get(i),ticket))return commands.get(i);
        return null;
    }
    private boolean sameStream(JSONObject command,JSONObject ticket){
        JSONObject stream=find("streams",field(command,"stream_id"));
        return stream!=null&&field(ticket,"project_id").equals(field(stream,"project_id"))
            && contains(stream.optJSONArray("ticket_ids"),field(ticket,"id"));
    }
    static boolean contains(JSONArray array,String key){
        if(array!=null)for(int i=0;i<array.length();i++)if(key.equals(array.optString(i)))return true;
        return false;
    }
    boolean supports(String capability){return contains(snapshot.optJSONArray("server_capabilities"),capability);}
    boolean manual(String root){return contains(snapshot.optJSONArray("manual_sessions"),root);}
    JSONObject deferredManualTurn(String root){
        for(JSONObject command:list("deferred_manual_turns"))if(root.equals(root(command)))return command;
        return null;
    }
    boolean editable(JSONObject ticket){return ticket.optBoolean("draft")||contains(snapshot.optJSONArray("editable_tasks"),field(ticket,"id"));}
    List<JSONObject> sessionRuns(String root){
        List<JSONObject> runs=list("commands");
        runs.removeIf(c->!agent(c)||!root.equals(root(c)));
        runs.sort(Comparator.comparingLong(c->c.optLong("created_unix_ms")));
        return runs;
    }
    JSONObject latestRun(String root){
        List<JSONObject> runs=sessionRuns(root);
        return runs.isEmpty()?null:runs.get(runs.size()-1);
    }
    boolean idle(String root){return !promptBlocked(root)&&sessionRuns(root).stream().noneMatch(IntentFlow::live);}
    boolean nativePromptQueue(JSONObject command){
        String capability="session-prompt-queue-v1";
        JSONObject runner=find("runners",field(command,"runner_id")), spec=spec(command);
        return agent(command)&&"accepted".equals(field(command,"state"))
            &&List.of("running","waiting_input").contains(phase(command))
            &&spec!=null&&(spec.optBoolean("manual_turn")||spec.optBoolean("discussion")||manual(root(command))
                ||List.of("direct","release-agent").contains(role(command)))
            &&supports(capability)&&runner!=null&&contains(runner.optJSONArray("capabilities"),capability)
            &&(discussion(command)?discussionQuestionBlocker(command)==null:!promptBlocked(root(command)));
    }
    JSONObject sessionIntent(String root){
        for(JSONObject ticket:list("tickets"))if(root.equals(root(command(ticket))))return ticket;
        return null;
    }
    boolean promptBlocked(String root){
        Set<String> ids=new HashSet<>();for(JSONObject c:sessionRuns(root))ids.add(field(c,"id"));
        return list("questions").stream().anyMatch(q->(ids.contains(field(q,"command_id"))||("ses_factory_"+root.replace("-","")).equals(field(q,"session_id")))
            &&(MainActivity.questionOpen(q)||answerQueued(q)||"unknown".equals(field(q,"state"))));
    }
    String discussionQuestionBlocker(JSONObject run){
        // The Factory checks questions on the assigned turn, not the whole transcript.
        // An unknown delivery only blocks another prompt while that turn is still accepted.
        List<JSONObject> questions=questions(run);
        if(questions.stream().anyMatch(MainActivity::questionOpen))return "Beantworte zuerst die offene Frage in dieser Session.";
        if(questions.stream().anyMatch(IntentFlow::answerQueued))return "Warte, bis OpenCode die gespeicherte Antwort verarbeitet hat.";
        if(questions.stream().anyMatch(q->"pending".equals(field(q,"state"))))return "Warte, bis die Factory die offene Frage verarbeitet hat.";
        if(questions.stream().anyMatch(q->unknownActiveAnswer(run,q)))return "Die Zustellung der letzten Antwort ist noch ungeklärt.";
        return null;
    }
    private static boolean unknownActiveAnswer(JSONObject run,JSONObject question){
        return "accepted".equals(field(run,"state"))&&"unknown".equals(field(question,"state"));
    }
    boolean canAssign(JSONObject command){
        if(!agent(command)||readOnly(command)||Arrays.asList("merger","direct","release-agent","approved-publication").contains(role(command)))return false;
        String root=root(command),stream=field(command,"stream_id");
        if(list("session_closures").stream().anyMatch(c->root.equals(field(c,"root_command_id")))
            ||list("draft_resets").stream().anyMatch(c->root.equals(field(c,"root_id"))))return false;
        for(JSONObject c:list("runtime_terminations"))if(root.equals(root(find("commands",field(c,"command_id")))))return false;
        return list("commands").stream().noneMatch(c->stream.equals(field(c,"stream_id"))&&"merger".equals(role(c))
            &&(!field(spec(c),"prompt").startsWith("factory_direct_merge=")
                ||field(result(c),"summary").startsWith("[yoloforge:publication-confirmed]")));
    }
    boolean canTakeOver(JSONObject ticket,JSONObject command){
        if(ticket==null||!canAssign(command)||!"Implementer".equals(runRole(command))
            ||!field(command,"id").equals(field(ticket,"execution_command"))
            ||!Arrays.asList("in_progress","validating","rework_queued","blocked").contains(field(ticket,"status"))
            ||INTEGRATION_RETRY.equals(field(ticket,"routing_note"))||"Diskussion offen".equals(field(ticket,"routing_note")))return false;
        List<JSONObject> commands=list("commands");
        for(int i=commands.size()-1;i>=0;i--){
            JSONObject candidate=commands.get(i);
            if(!field(command,"stream_id").equals(field(candidate,"stream_id")))continue;
            if(!field(command,"id").equals(field(candidate,"id")))return false;
            break;
        }
        JSONObject setup=child(child(command,"workspace_spec"),"setup");
        String source=field(setup,"repository_source");
        return spec(command)!=null&&(spec(command).optBoolean("defer_publication")||setup!=null
            &&field(setup,"repository_path").isEmpty()&&(source.equals("factory:managed")||source.startsWith("/")
                ||source.startsWith("\\\\")||source.matches("^[A-Za-z]:[/\\\\].*")));
    }
    static boolean hasReviewSnapshot(JSONObject command){
        return "succeeded".equals(field(command,"state"))&&field(result(command),"summary").split("\\r?\\n",2)[0]
            .equals(PUBLICATION_PREPARED);
    }
    boolean canReturnToDraft(JSONObject ticket,JSONObject problem,JSONObject command){
        String capability="intent-draft-reset-v1", mergerCapability="intent-merger-draft-reset-v1";
        if(!supports(capability)||!agent(command)||!field(problem,"command_id").equals(field(command,"id"))
            ||!role(command).isEmpty()||readOnly(command)||child(child(command,"workspace_spec"),"target_git")!=null)return false;
        String phase=field(result(command),"phase");
        if(!"failed".equals(phase)&&!("succeeded".equals(phase)&&publicationBlocked(command)))return false;
        JSONObject runner=runner(command);if(runner==null||!contains(runner.optJSONArray("capabilities"),capability))return false;
        boolean laterMerger=false, after=false;
        for(JSONObject c:list("commands")){
            if(after&&field(command,"stream_id").equals(field(c,"stream_id"))&&"merger".equals(role(c)))laterMerger=true;
            if(field(command,"id").equals(field(c,"id")))after=true;
        }
        return !laterMerger||supports(mergerCapability)&&contains(runner.optJSONArray("capabilities"),mergerCapability);
    }
    static boolean retryable(JSONObject t,JSONObject c){
        return t!=null&&!t.optBoolean("draft")&&Arrays.asList("in_progress","blocked").contains(field(t,"status"))
            &&!"merger".equals(role(c))&&("failed".equals(field(c,"state"))
                &&Arrays.asList("prepare_workspace","run_agent","target_git").contains(field(c,"kind"))
                ||agent(c)&&"succeeded".equals(field(c,"state"))&&"Reviewer: Validierung blockiert".equals(field(t,"routing_note")));
    }
    JSONObject routing(JSONObject ticket){
        JSONObject run=find("commands",field(snapshot.optJSONObject("intent_routing_commands"),field(ticket,"id")));
        return run!=null&&field(ticket,"project_id").equals(field(find("streams",field(run,"stream_id")),"project_id"))?run:null;
    }
    List<JSONObject> runs(JSONObject ticket){
        JSONObject routing=routing(ticket);
        List<JSONObject> runs=new ArrayList<>();
        for(JSONObject run:list("commands"))if(agent(run)&&(run==routing
            || field(run,"id").equals(field(ticket,"execution_command"))
            || field(ticket,"id").equals(field(spec(run),"review_of"))
            || Arrays.asList("Implementer","Merger","Git Merge").contains(runRole(run))&&sameStream(run,ticket)))runs.add(run);
        runs.sort(Comparator.comparingLong((JSONObject run)->run.optLong("created_unix_ms")).thenComparing(run->field(run,"id")));
        return runs;
    }
    static boolean discussion(JSONObject run){
        JSONObject spec=spec(run);
        return spec!=null&&spec.optBoolean("discussion");
    }
    record DiscussionInboxEntry(JSONObject command,JSONObject ticket,boolean open){}
    List<DiscussionInboxEntry> inboxDiscussions(String projectId){
        Set<String> roots=new HashSet<>();
        Set<String> waiting=new HashSet<>();
        for(JSONObject question:list("questions")){
            if("automation pending".equals(field(question,"orchestration_note")))continue;
            JSONObject run=find("commands",field(question,"command_id"));
            if(!discussion(run))continue;
            roots.add(root(run));
            if(MainActivity.questionOpen(question))waiting.add(field(run,"id"));
        }
        for(JSONObject ticket:list("tickets"))
            if(DISCUSSION_OPEN_NOTE.equals(field(ticket,"routing_note"))&&DISCUSSION_HANDOFF.equals(discussionStatus(ticket)))
                roots.add(root(command(ticket)));
        List<JSONObject> runs=list("commands");
        List<JSONObject> tickets=list("tickets");
        List<JSONObject> closures=list("session_closures"), terminations=list("runtime_terminations");
        List<DiscussionInboxEntry> entries=new ArrayList<>();
        for(int i=runs.size()-1;i>=0;i--){
            JSONObject run=runs.get(i);
            String root=root(run),id=field(run,"id");
            if(!discussion(run)||!roots.remove(root))continue;
            JSONObject stream=find("streams",field(run,"stream_id"));
            String project=field(stream,"project_id");
            if(find("projects",project)==null||(projectId!=null&&!projectId.equals(project)))continue;
            JSONObject ticket=tickets.stream().filter(t->project.equals(field(t,"project_id"))
                &&id.equals(field(t,"execution_command"))).findFirst().orElse(null);
            if(ticket==null){
                JSONArray ids=stream==null?null:stream.optJSONArray("ticket_ids");
                if(ids!=null&&ids.length()==1)ticket=find("tickets",ids.optString(0));
            }
            boolean open=ticket!=null&&!ticket.optBoolean("draft")&&"in_progress".equals(field(ticket,"status"))
                &&DISCUSSION_OPEN_NOTE.equals(field(ticket,"routing_note"))&&id.equals(field(ticket,"execution_command"))
                &&("accepted".equals(field(run,"state"))&&!"finalizing".equals(phase(run))&&waiting.contains(id)
                    ||DISCUSSION_HANDOFF.equals(discussionStatus(ticket)))
                &&closures.stream().noneMatch(c->root.equals(field(c,"root_command_id")))
                &&terminations.stream().noneMatch(t->id.equals(field(t,"command_id"))&&"stopped".equals(field(t,"state")));
            entries.add(new DiscussionInboxEntry(run,ticket,open));
        }
        return entries;
    }
    private static boolean sessionStage(JSONObject run){return discussion(run)||"Implementer".equals(runRole(run));}
    private static boolean mergerStage(JSONObject run){return "Merger".equals(runRole(run));}
    record RunChoice(JSONObject run,String label){
        boolean matches(JSONObject selected){
            return sessionStage(run)&&sessionStage(selected)
                ? discussion(run)==discussion(selected)&&root(run).equals(root(selected))
                : mergerStage(run)&&mergerStage(selected)?root(run).equals(root(selected))
                : field(run,"id").equals(field(selected,"id"));
        }
        String selectedLabel(){return sessionStage(run)||mergerStage(run)?label:runRole(run);}
    }
    List<RunChoice> runChoices(JSONObject ticket){
        Map<String,JSONObject> sessions=new LinkedHashMap<>();
        for(JSONObject run:runs(ticket)){
            String key=discussion(run)?"discussion:"+root(run)
                : sessionStage(run)?"implementation:"+root(run)
                : mergerStage(run)?"merger:"+root(run):field(run,"id");
            // Keep the first chronological slot, but open its latest conversation turn.
            sessions.put(key,run);
        }
        Map<String,Integer> attempts=new HashMap<>();
        List<RunChoice> choices=new ArrayList<>();
        for(JSONObject run:sessions.values()){
            String stage=runRole(run);
            String label=discussion(run)?"Diskussion":"Git Merge".equals(stage)?stage:
                (sessionStage(run)?"Implementierung – Versuch ":mergerStage(run)?"Merger Versuch ":stage+" · Versuch ")
                    +attempts.merge(stage,1,Integer::sum);
            choices.add(new RunChoice(run,label));
        }
        return choices;
    }
    private JSONObject publicationSource(JSONObject command){
        String stream=field(command,"stream_id");
        Set<String> seen=new HashSet<>();
        while(command!=null&&seen.add(field(command,"id"))){
            String prompt=field(spec(command),"prompt");
            String parent;
            if("merger".equals(role(command))){
                String line=prompt.split("\n",2)[0];
                if(line.startsWith("factory_direct_merge="))parent=line.substring("factory_direct_merge=".length());
                else if(line.startsWith("factory_merge_parent="))parent=line.substring("factory_merge_parent=".length());
                else return null;
            }else if("approved-publication".equals(role(command)))parent=prompt;
            else return agent(command)&&!readOnly(command)?command:null;
            command=find("commands",parent);
            if(!stream.equals(field(command,"stream_id")))return null;
        }
        return null;
    }
    JSONObject currentRun(JSONObject ticket){
        if(ticket.optBoolean("draft"))return null;
        String status=field(ticket,"status");
        if("validating".equals(status)){
            List<JSONObject> runs=runs(ticket);
            for(int i=runs.size()-1;i>=0;i--){JSONObject c=runs.get(i);if("reviewer".equals(role(c))&&live(c))return c;}
        }
        JSONObject route=routing(ticket);
        if(agent(route)&&!Arrays.asList("done","cancelled").contains(status))return route;
        JSONObject command=command(ticket);
        if(Arrays.asList("backlog","ready").contains(status)&&ticket.isNull("execution_command")&&ticket.isNull("requested_session"))return route;
        if(agent(command)&&"merger".equals(role(command))&&!Arrays.asList("done","cancelled").contains(status)
            &&!field(spec(command),"prompt").startsWith("factory_direct_merge="))return command;
        JSONObject source=publicationSource(command);
        if(source!=null)return source;
        return agent(command)?command:agent(route)?route:null;
    }

    JSONObject runner(JSONObject command){return find("runners",field(command,"runner_id"));}
    boolean runnerOffline(JSONObject command){return live(command)&&"unreachable".equals(field(runner(command),"connection"));}
    List<JSONObject> questions(JSONObject command){
        List<JSONObject> result=new ArrayList<>();
        if(command!=null)for(JSONObject q:list("questions"))if(field(command,"id").equals(field(q,"command_id")))result.add(q);
        return result;
    }
    static boolean answerQueued(JSONObject q){return "answer_queued".equals(field(q,"state"));}
    boolean needsAnswer(JSONObject command){return !"finalizing".equals(phase(command))&&questions(command).stream().anyMatch(MainActivity::questionOpen);}
    private static boolean publicationBlocked(JSONObject command){
        String summary=field(result(command),"summary");
        return summary.startsWith("[yoloforge:publication-conflict]")||summary.startsWith("[yoloforge:publication-blocked]")
            ||summary.contains("Ergebnis im Arbeitsbereich erhalten; automatische Uebernahme in den Projektordner blockiert:");
    }
    private static boolean publicationUnconfirmed(JSONObject command){
        if(!"succeeded".equals(field(command,"state"))||readOnly(command)||"direct".equals(role(command))||result(command)==null
            || child(child(command,"workspace_spec"),"setup")==null) return false;
        String summary=field(result(command),"summary");
        return !summary.startsWith("[yoloforge:publication-confirmed]")&&!summary.contains("\n\nErgebnis automatisch im Projektordner bereitgestellt: ");
    }
    int bucket(JSONObject ticket){
        String state=field(ticket,"status");
        if("cancelled".equals(state))return ARCHIVE;
        if(ticket.optBoolean("draft"))return DRAFT;
        JSONObject c=command(ticket);
        if("done".equals(state)&&("Diskussion abgeschlossen".equals(field(ticket,"routing_note"))
            ||"merger".equals(role(c))&&"failed".equals(field(c,"state"))))return ARCHIVE;
        if(Arrays.asList("blocked","validating","rework_queued").contains(state))return CURRENT;
        if(c==null)return "done".equals(state)?ARCHIVE:CURRENT;
        // A server-completed no-code result may have a review snapshot but needs no Git publication.
        boolean completedWithoutPublication="done".equals(state)&&field(result(c),"summary").startsWith(PUBLICATION_PREPARED);
        if(publicationBlocked(c)||!completedWithoutPublication&&publicationUnconfirmed(c))return CURRENT;
        boolean succeeded="succeeded".equals(field(c,"state"))&&(agent(c)&&!readOnly(c)
            &&"succeeded".equals(phase(c).isEmpty()?field(result(c),"phase"):phase(c))
            ||"target_git".equals(field(c,"kind"))&&child(c,"result")!=null&&child(c,"result").optBoolean("git_succeeded"));
        return succeeded&&questions(c).stream().allMatch(q->"answered".equals(field(q,"state")))?ARCHIVE:CURRENT;
    }
    int stage(JSONObject ticket,long now){
        if("cancelled".equals(field(ticket,"status")))return -1;
        if(bucket(ticket)==ARCHIVE){long updated=ticket.optLong("updated_unix_ms");return updated>0&&updated<=now&&now-updated<COMPLETED_MS?RESULT:-1;}
        if(ticket.optBoolean("draft"))return -1;
        JSONObject c=command(ticket);
        String state=field(ticket,"status"), note=field(ticket,"routing_note"), kind=field(c,"kind");
        if(DISCUSSION_OPEN_NOTE.equals(note))return EXECUTION;
        if(Arrays.asList("merger","approved-publication","reviewer").contains(role(c))||"review_checkpoint".equals(kind)
            ||"validating".equals(state)||"Reviewer: Validierung blockiert".equals(note)||INTEGRATION_RETRY.equals(note))return VALIDATION;
        if(SNAPSHOT_RETRY.equals(note))return EXECUTION;
        if("rework_queued".equals(state)||"prepare_workspace".equals(kind))return ROUTING;
        if(needsAnswer(c)||failed(ticket,c)&&c!=null)return EXECUTION;
        if(Arrays.asList("review","done").contains(state)&&!publicationUnconfirmed(c))return -1;
        return (c!=null&&!"pending".equals(field(c,"state"))||c==null&&"in_progress".equals(state))?EXECUTION:ROUTING;
    }
    private static boolean failed(JSONObject t,JSONObject c){return "blocked".equals(field(t,"status"))||"failed".equals(field(c,"state"))
        ||Arrays.asList("failed","interrupted").contains(phase(c))||publicationBlocked(c);}
    boolean working(JSONObject c){return "accepted".equals(field(c,"state"))&&"online".equals(field(runner(c),"connection"))
        && (phase(c).isEmpty()||Arrays.asList("starting","running","finalizing").contains(phase(c)))
        &&Arrays.asList("In Bearbeitung","Wird gestartet","Wird abgeschlossen").contains(sessionStatus(c));}
    String sessionStatus(JSONObject c){
        return sessionStatus(c,spec(c)!=null&&spec(c).optBoolean("discussion"));
    }
    String conversationStatus(JSONObject run,JSONObject ticket){
        // Sessions can be opened from the session list without an explicit Intent.
        if(ticket==null&&discussion(run)){
            JSONObject owner=sessionIntent(root(run));
            if(DISCUSSION_OPEN_NOTE.equals(field(owner,"routing_note")))ticket=owner;
        }
        if(run!=null&&DISCUSSION_OPEN_NOTE.equals(field(ticket,"routing_note"))
            &&!root(run).equals(root(command(ticket))))return sessionStatus(run);
        return ticket==null?sessionStatus(run):status(ticket);
    }
    private String sessionStatus(JSONObject c,boolean discussion){
        for(JSONObject closed:list("session_closures"))if(root(c).equals(field(closed,"root_command_id")))return "Session geschlossen";
        for(JSONObject stopped:list("runtime_terminations"))if(field(c,"id").equals(field(stopped,"command_id")))return switch(field(stopped,"state")){
            case "stopped" -> "Runtime beendet";
            case "requested" -> "Beendigung angefordert";
            default -> "Beendigung ungeklärt";
        };
        for(JSONObject control:list("controls"))if(field(c,"stream_id").equals(field(control,"stream_id"))){
            String pause=switch(field(control,"state")){
                case "held_before_execution","frozen" -> "Pausiert";
                case "session_interrupted" -> "OpenCode unterbrochen – Prozessstopp nicht nachgewiesen";
                case "requested" -> "Pause angefordert – wartet auf Runner";
                case "interrupt_unverified" -> "Stopp nicht nachgewiesen – Runner-Verbindung prüfen";
                case "resume_requested" -> "Fortsetzung angefordert";
                default -> "";
            };
            if(!pause.isEmpty())return pause;
        }
        if(needsAnswer(c))return "Braucht Antwort";
        if(runnerOffline(c))return "Runner offline";
        if(publicationBlocked(c))return "Übernahme blockiert";
        return switch(field(c,"state")){
            case "failed" -> "Fehlgeschlagen";
            case "succeeded" -> "Fertig";
            case "pending" -> "Wartet auf Start";
            case "accepted" -> switch(phase(c)){
                case "starting" -> "Wird gestartet";
                case "finalizing" -> "Wird abgeschlossen";
                case "waiting_input" -> questions(c).stream().anyMatch(IntentFlow::answerQueued)?"Antwort gespeichert – wartet auf OpenCode":
                    questions(c).stream().anyMatch(q->"unknown".equals(field(q,"state")))?"Zustellung ungeklärt":
                    discussion&&questions(c).stream().noneMatch(q->"answered".equals(field(q,"state")))?"In Bearbeitung":"Wird fortgesetzt";
                case "failed","interrupted" -> "Fehlgeschlagen";
                default -> "In Bearbeitung";
            };
            default -> "Offen";
        };
    }
    private String discussionStatus(JSONObject ticket){
        // A queued restart may still share a stream with older turns. Only the assigned turn counts.
        JSONObject command=find("commands",field(ticket,"execution_command"));
        JSONObject project=find("projects",field(ticket,"project_id"));
        if(command==null)return project!=null&&project.optBoolean("paused")?"Projekt pausiert":"Eingereiht";
        if(runnerOffline(command))return "Runner offline";
        String state=field(command,"state");
        if("failed".equals(state))return "Fehlgeschlagen";
        if(needsAnswer(command))return DISCUSSION_INPUT;
        List<JSONObject> questions=questions(command);
        if(questions.stream().anyMatch(q->unknownActiveAnswer(command,q)))return "Zustellung ungeklärt";
        if(questions.stream().anyMatch(IntentFlow::answerQueued))return "Antwort gespeichert – wartet auf OpenCode";
        if("prepare_workspace".equals(field(command,"kind")))return "Wird vorbereitet";
        if("pending".equals(state)&&project!=null&&project.optBoolean("paused"))return "Projekt pausiert";
        String status=sessionStatus(command,true);
        return agent(command)&&"Fertig".equals(status)?DISCUSSION_HANDOFF:status;
    }
    JSONObject implementationAfter(JSONObject ticket,long revision){
        if(ticket==null||ticket.optLong("revision",-1)<revision||DISCUSSION_OPEN_NOTE.equals(field(ticket,"routing_note")))return null;
        JSONObject run=find("commands",field(ticket,"execution_command"));
        return agent(run)&&!discussion(run)&&!"pending".equals(field(run,"state"))&&"Implementer".equals(runRole(run))?run:null;
    }
    String status(JSONObject ticket){
        String state=field(ticket,"status"),note=field(ticket,"routing_note");
        JSONObject command=command(ticket), route=routing(ticket), current=currentRun(ticket);
        if("cancelled".equals(state))return "Abgebrochen";
        if(CHECKOUT_BLOCKED.equals(note))return "Merge blockiert: lokale Änderungen";
        if(ticket.optBoolean("draft"))return "Entwurf";
        if(DISCUSSION_OPEN_NOTE.equals(note))return discussionStatus(ticket);
        if("done".equals(state)&&bucket(ticket)==ARCHIVE)return "Abgeschlossen";
        if(live(current)&&Arrays.asList("Orchestrator","Reviewer").contains(runRole(current)))return runRole(current)+" · "+sessionStatus(current);
        if(runnerOffline(route))return "Orchestrator · Runner offline";
        if("merger".equals(role(command))&&"pending".equals(field(command,"state"))){
            JSONObject runner=runner(command);
            String step=runRole(command);
            if(!"online".equals(field(runner,"connection")))return step+" wartet auf Runner";
            JSONArray caps=runner.optJSONArray("capabilities");
            if(field(spec(command),"prompt").contains("\nfactory_merge_recovery=workspace-preflight")&&!contains(caps,"merger-recovery-v1"))
                return "Merger-Wiederaufnahme braucht einen neueren Runner";
            return contains(caps,"merger-v1")?step+" eingereiht":"Runner unterstützt "+step+" nicht";
        }
        if(needsAnswer(command))return "Braucht Antwort";
        if(runnerOffline(command))return "Runner offline";
        if(SNAPSHOT_RETRY.equals(note))return "Review-Snapshot wird erneut gesichert";
        if(INTEGRATION_RETRY.equals(note))return "Integration wird erneut versucht";
        if("Reviewer: Validierung blockiert".equals(note))return "Validierung blockiert";
        if("rework_queued".equals(state))return "Nacharbeit hat Vorrang";
        if(publicationBlocked(command)||publicationUnconfirmed(command))return sessionStatus(command);
        if(failed(ticket,command))return "failed".equals(field(command,"state"))?"Fehlgeschlagen":"Blockiert";
        if("merger".equals(role(command)))return runRole(command)+": "+sessionStatus(command);
        if("approved-publication".equals(role(command)))return "Übernahme: "+sessionStatus(command);
        if("validating".equals(state))return "In Validierung";
        JSONObject project=find("projects",field(ticket,"project_id"));
        if((command==null||"pending".equals(field(command,"state")))&&project!=null&&project.optBoolean("paused"))return "Projekt pausiert";
        if(Arrays.asList("backlog","ready").contains(state)&&ticket.isNull("execution_command")){
            if(note.startsWith("Wartet auf erfolgreichen Abschluss")||note.startsWith("Session wartet")||note.startsWith("Fortsetzung wartet")
                ||note.startsWith("Orchestrator: vorhandene Session"))return "Wartet auf Session";
            if(note.startsWith("Wartet auf verfügbaren Runner"))return "Wartet auf Runner";
            if(note.startsWith("Orchestrator entscheidet"))return "Orchestrator prüft";
            if(note.startsWith("Orchestrator-Vorbereitung fehlgeschlagen")||note.startsWith("Orchestrator: Lauf fehlgeschlagen"))return "Wartet auf Wiederholung";
        }
        if("prepare_workspace".equals(field(command,"kind")))return "Wird vorbereitet";
        if(command!=null)return sessionStatus(command);
        return switch(state){case "review" -> "Fertig";case "in_progress" -> "In Bearbeitung";default -> "Eingereiht";};
    }
    static int color(String status){
        if(status.contains("blockiert")||status.equals("Blockiert")||status.contains("Fehlgeschlagen")||status.contains("unterstützt")||status.contains("nicht bestätigt"))return RED;
        if(status.equals(DISCUSSION_HANDOFF)||status.equals(DISCUSSION_INPUT)||status.contains("Antwort")||status.contains("offline")||status.contains("pausiert")||status.contains("ungeklärt"))return AMBER;
        if(status.equals("Fertig")||status.equals("Abgeschlossen"))return GREEN;
        if(status.equals("Entwurf")||status.equals("Abgebrochen"))return MUTED;
        return BLUE;
    }
    static int pillColor(String status){
        return switch(status){
            case "Abgeschlossen", "Abgebrochen", "Beantwortet", "Archiv", "Geschlossen", "Session geschlossen", "Runtime beendet" -> MUTED;
            default -> color(status);
        };
    }
    int attention(JSONObject t){
        JSONObject run=currentRun(t);
        if(needsAnswer(run)||needsAnswer(command(t))||DISCUSSION_HANDOFF.equals(status(t)))return 0;
        if(color(status(t))==RED)return 1;
        if(working(run)||working(command(t)))return 2;
        return 3;
    }
}
