package dev.yoloforge.mobile;

import java.util.*;
import org.json.*;
import static dev.yoloforge.mobile.FactoryStyle.*;

/** Mobile projection of the Factory snapshot used by Overview, Intents and OpenCode. */
final class IntentFlow {
    static boolean intentClarification(JSONObject question,JSONObject ticket){
        if(ticket==null||!"pending".equals(field(question,"state")))return false;
        JSONObject external=child(question,"external"),payload=child(external,"payload");
        String source=field(ticket,"execution_command");
        return field(external,"external_id").startsWith("intent-clarification-")
            &&field(ticket,"id").equals(field(payload,"ticket_id"))
            &&!source.isEmpty()&&source.equals(field(payload,"source_command_id"));
    }

    List<JSONObject> intentClarifications(JSONObject ticket){
        return list("questions").stream().filter(q->intentClarification(q,ticket)).collect(java.util.stream.Collectors.toList());
    }
    static final int ROUTING=0, EXECUTION=1, VALIDATION=2, RESULT=3;
    static final int CURRENT=0, DRAFT=1, ARCHIVE=2;
    private static final String PUBLICATION_PREPARED="[yoloforge:publication-prepared]";
    static final String DISCUSSION_OPEN_NOTE="Diskussion offen";
    private final JSONObject snapshot;
    private final Map<String,Map<String,JSONObject>> indexes=new HashMap<>();

    IntentFlow(JSONObject snapshot){
        this.snapshot=snapshot==null?new JSONObject():snapshot;
    }
    static IntentState state(JSONObject ticket){
        try{return IntentState.parse(field(ticket,"status"));}
        catch(IllegalArgumentException unknown){throw new IncompatibleServer();}
    }
    static boolean permits(JSONObject ticket,String action){return ticket!=null&&state(ticket).permits(action);}
    String deleteBlocker(JSONObject ticket,boolean online,String pending){
        if(ticket==null)return "Kein Intent ausgewählt.";
        if(!online)return "Keine Verbindung zur Factory.";
        if(!supports("delete-intent-v2"))return "Die Factory-Version unterstützt diese Aktion noch nicht.";
        return pending;
    }

    static boolean composerProjectKnowledge(JSONObject saved){
        // A fresh composer opts in; legacy drafts without the field used to be off.
        return saved==null||saved.optBoolean("include_project_knowledge");
    }

    enum MilestoneStatus {
        INPUT(PURPLE,R.string.milestone_input), COMPLETE(GREEN,R.string.milestone_complete),
        NOT_NEEDED(GREEN,R.string.milestone_not_needed), WORKING(BLUE,R.string.milestone_working),
        OPEN(0xff808080,R.string.milestone_open);
        final int color,label;
        MilestoneStatus(int color,int label){this.color=color;this.label=label;}
    }
    static MilestoneStatus milestoneStatus(IntentState status,boolean working,int index){
        if(index==status.milestoneInput)return MilestoneStatus.INPUT;
        if(index==3&&status==IntentState.WaitingAcceptance)return MilestoneStatus.NOT_NEEDED;
        if(index<status.completedMilestones)return MilestoneStatus.COMPLETE;
        if(status.milestoneInput<0&&working&&index==status.completedMilestones)return MilestoneStatus.WORKING;
        return MilestoneStatus.OPEN;
    }
    boolean milestoneWorking(JSONObject ticket){
        IntentState status=state(ticket);
        if(status!=IntentState.IntegrationQueued)return status.milestoneWorking;
        JSONObject assigned=find("commands",field(ticket,"execution_command"));
        String role=role(assigned);
        return "accepted".equals(field(assigned,"state"))
            &&("merger".equals(role)||"approved-publication".equals(role));
    }
    static boolean discussionIntent(JSONObject ticket){return ticket!=null&&state(ticket).code.startsWith("discussion_")&&state(ticket)!=IntentState.DiscussionClosed;}
    static String lifecycle(JSONObject ticket){return state(ticket).lifecycle;}
    static String listPreview(String prompt){
        StringJoiner preview=new StringJoiner("\n");
        for(String line:prompt.split("\\r?\\n"))
            if(line.codePoints().anyMatch(c->!Character.isWhitespace(c)&&!Character.isSpaceChar(c)))preview.add(line);
        return preview.toString();
    }
    static final class IncompatibleServer extends IllegalArgumentException {
        IncompatibleServer(){super("Factory und Android-App aktualisieren: typisierte Intent-Zustände ("+IntentState.CAPABILITY+") erforderlich.");}
    }
    static void validate(JSONObject snapshot){
        if(snapshot==null||!contains(snapshot.optJSONArray("server_capabilities"),IntentState.CAPABILITY))throw new IncompatibleServer();
        JSONArray tickets=snapshot.optJSONArray("tickets");
        if(tickets!=null)for(int i=0;i<tickets.length();i++){
            JSONObject ticket=tickets.optJSONObject(i);
            if(ticket==null)throw new IncompatibleServer();
            state(ticket);
        }
    }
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

    String directTitle(JSONObject direct){
        if(direct.optBoolean("release_agent"))return "Projekt-Engineer";
        String root=field(direct,"root_command_id");
        if(root.isEmpty())return "Chat";
        String title=field(snapshot.optJSONObject("session_titles"),"ses_factory_"+root.replace("-","")).trim();
        return title.isEmpty()||title.equals("Factory "+root)?"Chat":title;
    }
    static String visibleRoutingNote(JSONObject ticket){
        String note=field(ticket,"routing_note");
        return DISCUSSION_OPEN_NOTE.equals(note)||"Entwurf — noch nicht freigegeben".equals(note)?"":note;
    }
    static boolean intentHasBlocker(JSONObject ticket){
        if(ticket==null)return false;
        IntentState status=state(ticket);
        return "error".equals(status.pillStatus())||status==IntentState.RecoveryQueued||status==IntentState.ValidationExhausted||status==IntentState.MergerExhausted;
    }
    String intentBlockerDetail(JSONObject ticket){
        if(!intentHasBlocker(ticket))return "";
        // Do not attribute a previous failure in a reused session to this Intent.
        JSONObject command=find("commands",field(ticket,"execution_command"));
        if("failed".equals(field(command,"state"))){
            JSONObject output=child(command,"result");
            String summary=field(result(command),"summary");
            if(!summary.isBlank())return summary;
            for(String key:List.of("workspace_error","checkpoint_error","review_error")){
                String error=field(output,key);
                if(!error.isBlank())return error;
            }
            if(output!=null&&Boolean.FALSE.equals(output.opt("git_succeeded"))){
                String error=field(output,"git_summary");
                if(!error.isBlank())return error;
            }
        }
        String note=visibleRoutingNote(ticket);
        return note.isBlank()?"":note;
    }
    String statusDescription(JSONObject ticket){
        IntentState status=state(ticket);
        if(status.permits("accept")||"done".equals(status.lifecycle))return status.explanation(true);
        String detail=visibleRoutingNote(ticket);
        if(detail.isBlank())detail=intentBlockerDetail(ticket);
        if(detail.isBlank()){
            JSONObject command=find("commands",field(ticket,"execution_command"));
            if("validating".equals(status.lifecycle)){
                for(JSONObject candidate:list("commands"))
                    if(field(ticket,"id").equals(field(spec(candidate),"review_of")))command=candidate;
            }
            JSONObject progress=child(command,"agent_progress");
            if(List.of("starting","unknown","failed","finalizing").contains(field(progress,"phase"))){
                String summary=field(progress,"summary");
                if(!summary.startsWith("direct-start:"))detail=summary;
            }
        }
        return (detail.isBlank()?status.explanation(true):detail).trim().replaceAll("\\s+"," ");
    }
    static JSONObject child(JSONObject object,String key){return object==null?null:object.optJSONObject(key);}
    static JSONObject spec(JSONObject command){return child(command,"agent_spec");}
    static String role(JSONObject command){return field(spec(command),"role");}
    static String factoryAgentName(String role){
        return switch(role){
            case "merger","approved-publication" -> "Integrator";
            case "orchestrator","orchestrator-question","orchestrator-memory" -> "Orchestrator";
            case "memorizer" -> "Memorizer";
            case "supervisor" -> "Supervisor";
            case "reviewer" -> "Reviewer";
            default -> "";
        };
    }
    static boolean orchestratorRole(String role){
        return switch(role){case "orchestrator","orchestrator-question","orchestrator-memory" -> true;default -> false;};
    }
    static String root(JSONObject command){
        String root=field(child(spec(command),"continuation"),"root_command_id");
        return root.isEmpty()?field(command,"id"):root;
    }
    static String valueAgentName(String role){
        return switch(role){
            case "implementer" -> "Implementer";
            case "reviewer" -> "Reviewer";
            case "merger","integrator" -> "Integrator";
            case "direct" -> "Chat";
            case "release-agent" -> "Projekt-Engineer";
            case "supervisor" -> "Supervisor";
            case "orchestrator","orchestrator-question" -> "Orchestrator";
            case "memorizer","orchestrator-memory" -> "Memorizer";
            default -> role;
        };
    }
    static String runRole(JSONObject command){
        return switch(role(command)){
            case "orchestrator","orchestrator-question" -> "Orchestrator";
            case "reviewer" -> "Reviewer";
            case "merger" -> field(spec(command),"prompt").startsWith("factory_direct_merge=")?"Git Merge":"Integrator";
            case "approved-publication" -> "Git Merge";
            case "supervisor" -> "Supervisor";
            case "memorizer","orchestrator-memory" -> "Memorizer";
            case "direct" -> "Chat";
            case "release-agent" -> "Projekt-Engineer";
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
    boolean editable(JSONObject ticket){return permits(ticket,"edit")&&(state(ticket)==IntentState.Draft||contains(snapshot.optJSONArray("editable_tasks"),field(ticket,"id")));}
    String actionBlocker(JSONObject ticket,IntentAction action){
        if(!supports(IntentState.CAPABILITY))return new IncompatibleServer().getMessage();
        if(!action.permittedBy(state(ticket)))return "Diese Aktion ist im aktuellen Intent-Zustand nicht erlaubt.";
        if(action==IntentAction.Accept)return null;
        if(state(ticket)==IntentState.Draft)return "Gib den Entwurf zuerst frei.";
        JSONObject execution=find("commands",field(ticket,"execution_command"));
        if(execution!=null){
            JSONObject deferred=deferredManualTurn(root(execution));
            if(deferred!=null&&"pending".equals(field(deferred,"state")))return "Ein Chat-Prompt wartet bereits auf den laufenden Turn.";
        }
        JSONObject requested=find("commands",field(ticket,"requested_session"));
        for(JSONObject run:list("commands"))if(live(run)&&(
            execution!=null&&field(execution,"stream_id").equals(field(run,"stream_id"))
            ||requested!=null&&field(requested,"stream_id").equals(field(run,"stream_id"))
            ||run==routing(ticket)||sameStream(run,ticket)||field(ticket,"id").equals(field(spec(run),"review_of"))))
            return "Für den Intent läuft noch ein Auftrag oder er ist bereits eingeplant.";
        if(execution==null&&!field(ticket,"execution_command").isEmpty()&&"in_progress".equals(lifecycle(ticket)))
            return "Für den Intent läuft noch ein Auftrag oder er ist bereits eingeplant.";
        JSONObject project=find("projects",field(ticket,"project_id"));
        if(action!=IntentAction.Requeue&&project!=null&&project.optBoolean("paused"))return "Setze zuerst das pausierte Projekt fort.";
        if(action==IntentAction.Validate||action==IntentAction.Merge){
            JSONObject source=publicationSource(execution);
            if(source==null||!"succeeded".equals(field(source,"state"))||readOnly(source)
                ||child(child(source,"workspace_spec"),"target_git")!=null
                ||!"succeeded".equals(field(result(source),"phase"))||field(result(source),"summary").trim().isEmpty())
                return "Kein abgeschlossener Arbeitsstand vorhanden. Starte zuerst die Implementierung.";
            if(source!=execution&&field(result(execution),"summary").startsWith("[yoloforge:publication-confirmed]"))
                return "Arbeitsstand bereits übernommen. Reihe den Intent neu ein.";
            boolean after=false;
            for(JSONObject run:list("commands")){
                if(after&&run!=execution&&field(source,"stream_id").equals(field(run,"stream_id"))
                    &&agent(run)&&!"merger".equals(role(run)))return "Ein neuerer Lauf hat den Arbeitsstand abgelöst. Starte die Implementierung erneut.";
                if(field(source,"id").equals(field(run,"id")))after=true;
            }
            if(questions(source).stream().anyMatch(q->MainActivity.questionOpen(q)||answerQueued(q)))
                return "Kläre zuerst die offenen Fragen oder reihe den Intent neu ein.";
            if(action==IntentAction.Merge&&(!hasReviewSnapshot(source)||field(result(source),"summary").contains("\n[yoloforge:no-git-changes]")
                ||child(child(source,"workspace_spec"),"setup")==null))
                return "Kein unveröffentlichter Git-Snapshot mit Änderungen vorhanden.";
        }
        return null;
    }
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
        return agent(command)&&live(command)
            &&List.of("","starting","running","waiting_input").contains(phase(command))
            &&spec!=null&&(spec.optBoolean("factory_handoff")||spec.optBoolean("manual_turn")||spec.optBoolean("discussion")||manual(root(command))
                ||List.of("direct","release-agent").contains(role(command)))
            &&supports(capability)&&runner!=null&&contains(runner.optJSONArray("capabilities"),capability)
            &&(discussion(command)?discussionQuestionBlocker(command)==null:!promptBlocked(root(command)));
    }
    JSONObject sessionIntent(String root){
        for(JSONObject ticket:list("tickets"))if(root.equals(root(command(ticket))))return ticket;
        for(JSONObject ticket:list("tickets"))if(permits(ticket,"implementation_prompt")
            &&!root.isEmpty()&&root.equals(root(currentRun(ticket))))return ticket;
        return null;
    }
    boolean promptBlocked(String root){
        return promptQuestionBlocker(latestRun(root))!=null;
    }
    String discussionQuestionBlocker(JSONObject run){
        return promptQuestionBlocker(run);
    }
    String promptQuestionBlocker(JSONObject run){
        // The Factory checks questions on the assigned turn, not the whole transcript.
        // An unknown delivery only blocks another prompt while that turn is still accepted.
        List<JSONObject> questions=questions(run);
        questions.removeIf(IntentFlow::factoryHandoff);
        if(questions.stream().anyMatch(MainActivity::questionOpen))return "Beantworte zuerst die offene Frage in dieser Session.";
        if(questions.stream().anyMatch(IntentFlow::answerQueued))return "Warte, bis OpenCode die gespeicherte Antwort verarbeitet hat.";
        if(questions.stream().anyMatch(q->"pending".equals(field(q,"state"))))return "Warte, bis die Factory die offene Frage verarbeitet hat.";
        if(questions.stream().anyMatch(q->unknownActiveAnswer(run,q)))return "OpenCode hat den Empfang der gespeicherten Antwort nicht bestätigt.";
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
            ||!permits(ticket,"manual")||discussionIntent(ticket)||blocksImplementationPrompt(ticket))return false;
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
    static boolean blocksImplementationPrompt(JSONObject ticket){
        return ticket!=null&&"Validation".equals(state(ticket).column)&&!"recovery_queued".equals(state(ticket).lifecycle);
    }
    static boolean canRestartImplementation(JSONObject ticket,JSONObject run){
        return permits(ticket,"implementation_prompt")&&agent(run)&&spec(run)!=null&&List.of("","implementer").contains(role(run))
            &&!discussion(run)&&!readOnly(run);
    }
    static boolean hasReviewSnapshot(JSONObject command){
        return "succeeded".equals(field(command,"state"))&&field(result(command),"summary").split("\\r?\\n",2)[0]
            .equals(PUBLICATION_PREPARED);
    }
    boolean canReturnToDraft(JSONObject ticket,JSONObject problem,JSONObject command){
        String capability="intent-draft-reset-v1", mergerCapability="intent-merger-draft-reset-v1";
        if(!permits(ticket,"retry")||!supports(capability)||!agent(command)||!field(problem,"command_id").equals(field(command,"id"))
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
        return permits(t,"retry")&&c!=null;
    }
    JSONObject routing(JSONObject ticket){
        JSONObject run=find("commands",field(snapshot.optJSONObject("intent_routing_commands"),field(ticket,"id")));
        return run!=null&&field(ticket,"project_id").equals(field(find("streams",field(run,"stream_id")),"project_id"))?run:null;
    }
    JSONObject integrationTimeline(JSONObject ticket){
        JSONObject context=snapshot.optJSONObject("_intent_context");
        return context!=null&&field(ticket,"id").equals(field(child(context,"intent"),"id"))
            ?child(child(context,"integration"),"timeline"):null;
    }
    List<JSONObject> runs(JSONObject ticket){
        JSONObject routing=routing(ticket);
        JSONObject context=snapshot.optJSONObject("_intent_context");
        Set<String> owned=new HashSet<>();
        if(context!=null&&field(ticket,"id").equals(field(child(context,"intent"),"id")))
            for(JSONObject run:records(context.optJSONArray("commands")))owned.add(field(run,"id"));
        List<JSONObject> runs=new ArrayList<>();
        for(JSONObject run:list("commands"))if(agent(run)&&(run==routing||owned.contains(field(run,"id"))
            || field(run,"id").equals(field(ticket,"execution_command"))
            || field(ticket,"id").equals(field(spec(run),"review_of"))
            || Arrays.asList("Implementer","Integrator","Git Merge").contains(runRole(run))&&sameStream(run,ticket)))runs.add(run);
        runs.sort(Comparator.comparingLong((JSONObject run)->run.optLong("created_unix_ms")).thenComparing(run->field(run,"id")));
        return runs;
    }
    static boolean discussion(JSONObject run){
        JSONObject spec=spec(run);
        return spec!=null&&spec.optBoolean("discussion");
    }
    private static boolean sessionStage(JSONObject run){return discussion(run)||"Implementer".equals(runRole(run));}
    private static boolean reviewerStage(JSONObject run){return "Reviewer".equals(runRole(run));}
    private static boolean mergerStage(JSONObject run){return "Integrator".equals(runRole(run));}
    record RunChoice(JSONObject run,String label){
        boolean matches(JSONObject selected){
            return sessionStage(run)&&sessionStage(selected)
                ? discussion(run)==discussion(selected)&&root(run).equals(root(selected))
                : reviewerStage(run)&&reviewerStage(selected)?root(run).equals(root(selected))
                : field(run,"id").equals(field(selected,"id"));
        }
        String selectedLabel(){return sessionStage(run)||mergerStage(run)?label:runRole(run);}
    }
    List<RunChoice> runChoices(JSONObject ticket){
        Map<String,JSONObject> sessions=new LinkedHashMap<>();
        for(JSONObject run:runs(ticket)){
            String key=discussion(run)?"discussion:"+root(run)
                : sessionStage(run)?"implementation:"+root(run)
                : reviewerStage(run)?"reviewer:"+root(run):field(run,"id");
            // Keep the first chronological slot, but open its latest conversation turn.
            sessions.put(key,run);
        }
        Map<String,Integer> attempts=new HashMap<>();
        List<RunChoice> choices=new ArrayList<>();
        for(JSONObject run:sessions.values()){
            String stage=runRole(run);
            String label=discussion(run)?"Diskussion":sessionStage(run)?"Implementierung":
                reviewerStage(run)||"Git Merge".equals(stage)?stage:
                (mergerStage(run)?"Integrator Versuch ":stage+" · Versuch ")
                    +attempts.merge(stage,1,Integer::sum);
            choices.add(new RunChoice(run,label));
        }
        return choices;
    }
    enum RunPhase {
        ORCHESTRATOR("Orchestrator"), IMPLEMENTER("Implementer"), REVIEW("Review"), MERGER("Integrator");
        final String label;
        RunPhase(String label){this.label=label;}
        static RunPhase of(JSONObject run){
            if(orchestratorRole(role(run)))return ORCHESTRATOR;
            return switch(runRole(run)){
                case "Reviewer","Supervisor" -> REVIEW;
                case "Git Merge","Integrator" -> MERGER;
                default -> IMPLEMENTER;
            };
        }
        boolean primary(JSONObject run){
            return switch(this){
                case ORCHESTRATOR -> "Orchestrator".equals(runRole(run));
                case IMPLEMENTER -> "Implementer".equals(runRole(run))&&!discussion(run);
                case REVIEW -> reviewerStage(run);
                case MERGER -> false; // Open the latest integration run, regardless of how it was executed.
            };
        }
    }
    record PhaseTab(RunPhase phase,List<RunChoice> attempts){
        RunChoice shown(JSONObject current){
            if(attempts.isEmpty())return null;
            for(RunChoice attempt:attempts)if(attempt.matches(current))return attempt;
            for(int i=attempts.size()-1;i>=0;i--)if(phase.primary(attempts.get(i).run()))return attempts.get(i);
            return attempts.get(attempts.size()-1);
        }
    }
    enum PhaseStatus {
        WORKING(R.drawable.ic_gear_six,BLUE,R.string.phase_working),
        ACCEPTANCE(R.drawable.ic_check_circle,PURPLE,R.string.phase_acceptance),
        FINISHED(R.drawable.ic_check_circle,GREEN,R.string.phase_finished),
        APPROVED(R.drawable.ic_check_circle,GREEN,R.string.phase_approved),
        NOT_APPROVED(R.drawable.ic_x,RED,R.string.phase_not_approved),
        FAILED(R.drawable.ic_x,RED,R.string.phase_failed),
        QUESTION(R.drawable.ic_question,PURPLE,R.string.phase_question),
        PAUSED(R.drawable.ic_pause,AMBER,R.string.phase_paused),
        QUEUED(R.string.phase_queued),
        WAITING_RUNNER(R.string.phase_waiting_runner),
        WAITING_REVIEW(R.string.phase_waiting_review),
        WAITING_INTEGRATION(R.string.phase_waiting_integration),
        BLOCKED(R.drawable.ic_warning_circle,RED,R.string.phase_blocked),
        IDLE(0,MUTED,R.string.phase_idle);
        final int icon,color,label;
        PhaseStatus(int waitingLabel){this(R.drawable.ic_clock,AMBER,waitingLabel);}
        PhaseStatus(int icon,int color,int label){this.icon=icon;this.color=color;this.label=label;}
    }
    PhaseStatus headerActivity(JSONObject ticket,boolean online,java.util.function.Predicate<JSONObject> turnEnded){
        JSONObject run=currentRun(ticket);
        if(run==null||!online)return PhaseStatus.IDLE;
        // A finished routing run is not the current agent once execution is assigned.
        if(orchestratorRole(role(run))&&!live(run)){
            JSONObject assigned=find("commands",field(ticket,"execution_command"));
            if(agent(assigned))run=assigned;
        }
        RunPhase phase=RunPhase.of(run);
        JSONObject current=run;
        return phaseTabs(ticket).stream().filter(tab->tab.phase()==phase).findFirst()
            .map(tab->{
                RunChoice shown=tab.shown(current);
                return phaseStatus(ticket,tab,shown==null?null:shown.run(),online,turnEnded);
            })
            .orElse(PhaseStatus.IDLE);
    }
    PhaseStatus phaseStatus(JSONObject ticket,PhaseTab tab,JSONObject shown,boolean online,java.util.function.Predicate<JSONObject> turnEnded){
        String state=field(shown,"state"),status=sessionStatus(shown);
        boolean implementer=tab.phase()==RunPhase.IMPLEMENTER;
        if(implementer&&("Braucht Antwort".equals(status)||"accepted".equals(state)
            &&"waiting_input".equals(phase(shown))&&questions(shown).isEmpty()
            &&"Wird fortgesetzt".equals(status)))return PhaseStatus.QUESTION;
        JSONObject context=child(snapshot,"_intent_context");
        if(!field(ticket,"id").equals(field(child(context,"intent"),"id")))context=null;
        if(tab.phase()==RunPhase.MERGER){
            // Intent state takes precedence over separately polled integration data.
            PhaseStatus intentStatus=field(ticket,"status").isEmpty()?null:switch(state(ticket)){
                case TargetMainConfirmed,WaitingAcceptance -> PhaseStatus.ACCEPTANCE;
                case Accepted,Done -> PhaseStatus.FINISHED;
                case IntegrationQueued -> PhaseStatus.WAITING_INTEGRATION;
                case IntegrationRetry,IntegrationAgentMerge,IntegrationCheckoutBlocked,IntegrationCheckoutResume,TargetMainPending ->
                    online?PhaseStatus.WORKING:PhaseStatus.IDLE;
                case MergerExhausted,LegacyFactoryConfirmed -> PhaseStatus.QUESTION;
                case Cancelled -> PhaseStatus.IDLE;
                default -> null;
            };
            if(intentStatus!=null)return intentStatus;
            JSONObject progress=child(child(context,"integration"),"progress");
            if(progress!=null){
                if("integrated".equals(field(progress,"status")))return PhaseStatus.FINISHED;
                if(online&&progress.optBoolean("working"))return PhaseStatus.WORKING;
                if(!field(progress,"blocker").isEmpty())return PhaseStatus.BLOCKED;
                return PhaseStatus.WAITING_INTEGRATION;
            }
        }
        if(shown==null)return PhaseStatus.IDLE;
        if(online&&implementer&&"accepted".equals(state)&&!runnerOffline(shown)
            &&!List.of("Pausiert","OpenCode-Turn pausiert").contains(status)){
            String shared=field(sessionState(shown),"kind");
            if(!shared.isEmpty())return switch(shared){
                case "needs_input" -> PhaseStatus.QUESTION;
                case "delivering","waiting_turn","retry" -> PhaseStatus.WAITING_RUNNER;
                case "failed" -> PhaseStatus.FAILED;
                case "idle" -> PhaseStatus.IDLE;
                case "paused" -> PhaseStatus.PAUSED;
                default -> PhaseStatus.WORKING;
            };
        }
        if(online&&tab.attempts().stream().map(RunChoice::run).anyMatch(c->working(c)
            &&("finalizing".equals(phase(c))||!turnEnded.test(c))))return PhaseStatus.WORKING;
        if(tab.phase()==RunPhase.REVIEW){
            JSONObject outcomes=child(context,"review_outcomes");
            return switch(field(outcomes,field(shown,"id"))){
                case "approved" -> PhaseStatus.APPROVED;
                case "not_approved" -> PhaseStatus.NOT_APPROVED;
                default -> "failed".equals(state)?PhaseStatus.FAILED:
                    "succeeded".equals(state)&&reviewerStage(shown)?PhaseStatus.WAITING_REVIEW:PhaseStatus.IDLE;
            };
        }
        if(publicationBlocked(shown))return PhaseStatus.BLOCKED;
        if("succeeded".equals(state))return PhaseStatus.FINISHED;
        if("failed".equals(state))return PhaseStatus.FAILED;
        if(implementer){
            if(List.of("Pausiert","OpenCode-Turn pausiert").contains(status)||"interrupted".equals(phase(shown)))return PhaseStatus.PAUSED;
            if(runnerOffline(shown))return PhaseStatus.WAITING_RUNNER;
            if("pending".equals(state))return PhaseStatus.QUEUED;
        }
        return PhaseStatus.IDLE;
    }
    List<PhaseTab> phaseTabs(JSONObject ticket){
        List<RunChoice> choices=runChoices(ticket);
        List<PhaseTab> tabs=new ArrayList<>();
        for(RunPhase phase:RunPhase.values()){
            List<RunChoice> attempts=choices.stream().filter(choice->RunPhase.of(choice.run())==phase)
                .collect(java.util.stream.Collectors.toList());
            tabs.add(new PhaseTab(phase,attempts));
        }
        return tabs;
    }
    PhaseTab integrationTab(JSONObject ticket){
        return phaseTabs(ticket).stream().filter(tab->tab.phase()==RunPhase.MERGER&&!tab.attempts().isEmpty()).findFirst().orElse(null);
    }
    boolean hasIntegration(JSONObject ticket){
        JSONObject context=child(snapshot,"_intent_context");
        return ticket!=null&&(integrationTab(ticket)!=null||field(ticket,"id").equals(field(child(context,"intent"),"id"))
            &&child(context,"integration")!=null);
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
    JSONObject overviewActivityRun(JSONObject ticket){
        if(permits(ticket,"accept"))return null;
        JSONObject activity=overviewIntegrationActivity(ticket);
        if(activity!=null)return find("commands",field(activity,"command"));
        return permits(ticket,"accept")?null:currentRun(ticket);
    }
    JSONObject overviewIntegrationActivity(JSONObject ticket){
        return child(child(snapshot,"intent_integration_activity"),field(ticket,"id"));
    }
    List<String> overviewGitCommands(JSONObject ticket){
        JSONObject activity=overviewIntegrationActivity(ticket);
        if(activity==null||!field(activity,"command").isEmpty()||permits(ticket,"accept"))return List.of();
        JSONArray commands=activity.optJSONArray("git_commands");
        List<String> result=new ArrayList<>();
        if(commands!=null)for(int i=Math.max(0,commands.length()-3);i<commands.length();i++)
            if(!commands.optString(i).isBlank())result.add(commands.optString(i));
        return result;
    }
    JSONObject currentRun(JSONObject ticket){
        if(state(ticket)==IntentState.Draft)return null;
        String status=lifecycle(ticket);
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
        if(agent(command))return command;
        if(agent(route))return route;
        List<JSONObject> related=runs(ticket);
        return related.isEmpty()?null:related.get(related.size()-1);
    }

    JSONObject runner(JSONObject command){return find("runners",field(command,"runner_id"));}
    String cardRunnerId(JSONObject ticket,JSONObject assigned){
        String selected=field(ticket,"requested_runner");
        // Naming/MCP analysis may run elsewhere; it does not choose placement.
        if("Orchestrator".equals(state(ticket).column)&&!selected.isEmpty())return selected;
        String actual=field(assigned,"runner_id");
        if(actual.isEmpty())actual=field(find("streams",field(assigned,"stream_id")),"runner_id");
        return actual.isEmpty()?selected:actual;
    }
    boolean problemOpen(JSONObject problem){
        if(problem==null)return false;
        JSONObject ticket=find("tickets",field(problem,"ticket_id"));
        if(ticket==null||find("projects",field(ticket,"project_id"))==null)return false;
        IntentState intent=state(ticket);
        if(intent==IntentState.Draft||!intent.requiresAttention()&&intent!=IntentState.RecoveryQueued)return false;
        String status=intent.lifecycle,command=field(problem,"command_id");
        for(JSONObject reset:list("draft_resets"))
            if(field(problem,"ticket_id").equals(field(reset,"ticket_id"))&&command.equals(field(reset,"command_id")))return false;
        return command.equals(field(ticket,"execution_command"))&&("recovery_queued".equals(status)||"in_progress".equals(status))
            ||"reassign_session".equals(field(problem,"solution"))&&("backlog".equals(status)||"ready".equals(status))
                &&ticket.isNull("execution_command")&&command.equals(field(ticket,"requested_session"));
    }
    boolean runnerOffline(JSONObject command){return live(command)&&"unreachable".equals(field(runner(command),"connection"));}
    List<JSONObject> questions(JSONObject command){
        List<JSONObject> result=new ArrayList<>();
        if(command!=null)for(JSONObject q:list("questions"))if(field(command,"id").equals(field(q,"command_id")))result.add(q);
        return result;
    }
    static boolean factoryHandoff(JSONObject q){
        if(q==null)return false;
        JSONObject external=q.optJSONObject("external");
        JSONObject payload=external==null?null:external.optJSONObject("payload");
        return external!=null&&"permission".equals(external.optString("kind"))
            &&payload!=null&&"factory_handoff".equals(payload.optString("action"));
    }
    static int factoryHandoffStatus(JSONObject q){
        JSONObject answer=q.optJSONObject("answer");
        if(answer!=null&&"reject".equals(answer.optString("decision")))return R.string.open_code_handoff_postponed;
        return switch(field(q,"state")){
            case "answer_queued" -> R.string.open_code_handoff_confirming;
            case "answered" -> R.string.open_code_handoff_requested;
            case "rejected" -> R.string.open_code_handoff_retrying;
            default -> R.string.open_code_handoff_processing;
        };
    }
    static boolean answerQueued(JSONObject q){return !factoryHandoff(q)&&"answer_queued".equals(field(q,"state"));}
    static boolean factoryHandoffTransferred(JSONObject command,List<JSONObject> commands){
        String id=field(command,"id");
        return !id.isEmpty()&&commands.stream().anyMatch(next->"reviewer".equals(role(next))
            &&id.equals(field(spec(next),"review_source")));
    }
    static String factoryHandoffReceipt(android.content.Context context,JSONObject q,JSONObject command,boolean transferred){
        JSONObject answer=child(q,"answer"),spec=spec(command);
        if(answer!=null&&"reject".equals(field(answer,"decision")))
            return context.getString(factoryHandoffStatus(q));
        String target=spec==null?null:switch(field(spec,"role")){
            case "", "implementer" -> "Reviewer";
            default -> null;
        };
        if(target==null)return context.getString(factoryHandoffStatus(q));
        return context.getString(switch(field(command,"state")){
            case "succeeded" -> transferred?R.string.open_code_handoff_to:R.string.open_code_handoff_preparing;
            case "failed" -> R.string.open_code_handoff_failed;
            default -> R.string.open_code_handoff_preparing;
        },target);
    }
    boolean needsAnswer(JSONObject command){return !"finalizing".equals(phase(command))
        &&(questions(command).stream().anyMatch(MainActivity::questionOpen)
            ||"accepted".equals(field(command,"state"))&&"waiting_input".equals(phase(command))
                &&(List.of("direct","release-agent").contains(role(command))
                    ||spec(command)!=null&&spec(command).optBoolean("manual_turn")));}
    private static boolean publicationBlocked(JSONObject command){
        String summary=field(result(command),"summary");
        return summary.startsWith("[yoloforge:publication-conflict]")||summary.startsWith("[yoloforge:publication-blocked]")
            ||summary.contains("Ergebnis im Arbeitsbereich erhalten; automatische Uebernahme in den Projektordner blockiert:");
    }
    int bucket(JSONObject ticket){
        IntentState state=state(ticket);
        if(state==IntentState.Draft)return DRAFT;
        if(state.permits("accept"))return CURRENT;
        return "done".equals(state.lifecycle)||"cancelled".equals(state.lifecycle)?ARCHIVE:CURRENT;
    }
    int intentMenuDraftCount(String project,boolean online,JSONObject navigation){
        if(!online||project==null)return 0;
        if(project.equals(field(navigation,"project_id")))
            return navigation.optInt("drafts");
        if(supports("indexed-desktop-reads-v1"))return 0;
        int drafts=0;
        for(JSONObject ticket:list("tickets"))
            if(project.equals(field(ticket,"project_id"))&&bucket(ticket)==DRAFT)drafts++;
        return drafts;
    }
    int stage(JSONObject ticket){
        return switch(state(ticket).column){
            case "Orchestrator" -> ROUTING;
            case "Implementer" -> EXECUTION;
            case "Validation" -> VALIDATION;
            case "Completed" -> permits(ticket,"accept")?RESULT:-1;
            default -> -1;
        };
    }
    void sortOverviewLane(int stage,List<JSONObject> tickets){
        Comparator<JSONObject> createdOrder=Comparator.comparingLong((JSONObject t)->t.optLong("created_unix_ms"))
            .thenComparing(t->t.optString("id"));
        // Match the server page order so older results cannot jump ahead on refill.
        if(stage==RESULT)tickets.sort(createdOrder.reversed());
        else tickets.sort(Comparator.comparingInt(this::overviewOrder)
            .thenComparing(Comparator.comparingInt((JSONObject t)->t.optInt("priority")).reversed())
            .thenComparing(createdOrder));
    }
    private int overviewOrder(JSONObject ticket){
        // Same activity/attention groups as the desktop overview's Card sort key.
        IntentState state=state(ticket);
        boolean waiting=state.requiresAttention()&&(state.permits("answer")||state.permits("implement"));
        boolean failure=!waiting&&state.requiresAttention()&&List.of("warning","error").contains(state.tone());
        JSONObject run=currentRun(ticket);
        boolean active=!"Hidden".equals(state.column)&&!waiting&&!failure&&"accepted".equals(field(run,"state"));
        boolean analyzing=analyzing(ticket);
        boolean running=active&&agent(run)&&List.of("Wird gestartet","In Bearbeitung","Wird fortgesetzt","Wird abgeschlossen")
            .contains(sessionStatus(run));
        int group=waiting?0:failure?1:active||analyzing?2:3;
        return (running||analyzing||waiting?0:4)+group;
    }
    boolean working(JSONObject c){return "accepted".equals(field(c,"state"))&&"online".equals(field(runner(c),"connection"))
        && (phase(c).isEmpty()||Arrays.asList("starting","running","finalizing").contains(phase(c)))
        &&Arrays.asList("In Bearbeitung","Wird gestartet","Wird abgeschlossen").contains(sessionStatus(c));}
    String sessionStatus(JSONObject c){
        return sessionStatus(c,spec(c)!=null&&spec(c).optBoolean("discussion"));
    }
    String conversationStatus(JSONObject run,JSONObject ticket){
        JSONObject intent=conversationIntent(run,ticket);
        return intent==null?sessionStatus(run):status(intent);
    }
    int conversationColor(JSONObject run,JSONObject ticket){
        JSONObject intent=conversationIntent(run,ticket);
        return intent==null?pillColor(sessionStatus(run)):intentColor(intent);
    }
    private JSONObject conversationIntent(JSONObject run,JSONObject ticket){
        // Sessions can be opened from the session list without an explicit Intent.
        if(ticket==null&&discussion(run)){
            JSONObject owner=sessionIntent(root(run));
            if(discussionIntent(owner))ticket=owner;
        }
        if(run!=null&&discussionIntent(ticket)
            &&!root(run).equals(root(command(ticket))))return null;
        return ticket;
    }
    record DirectActivity(String label,boolean working,boolean failed) {
        DirectActivity(String label,boolean working){this(label,working,false);}
        int color(){return failed?RED:working?BLUE:label.startsWith("Wartet auf ")?AMBER:switch(label){
            case "Eingabe nötig","Deine Antwort erforderlich","Freigabe erforderlich" -> PURPLE;
            case "Projekt pausiert" -> AMBER;
            case "Prompt wartet auf den aktuellen Turn","In Warteschlange" -> AMBER;
            case "Keine Verbindung zur Factory.","Warte auf Runner-Verbindung …" -> AMBER;
            case "Bereit" -> GREEN;
            default -> pillColor(label);
        };}
    }

    static DirectActivity acceptedPromptActivity(DirectActivity current,boolean awaitingExecution){
        // A durable prompt receipt can precede its command in the scoped read.
        // An older completed turn must not make that accepted prompt look ready.
        return awaitingExecution&&"Bereit".equals(current.label())
            ?new DirectActivity("Antwort wird vorbereitet …",true):current;
    }

    private DirectActivity inputActivity(JSONObject run){
        boolean approval=questions(run).stream().anyMatch(q->!factoryHandoff(q)
            &&List.of("pending","rejected").contains(field(q,"state"))
            &&"permission".equals(field(child(q,"external"),"kind")));
        return new DirectActivity(approval?"Freigabe erforderlich":"Deine Antwort erforderlich",false);
    }

    static boolean directOpen(JSONObject direct){return direct!=null&&!"archived".equals(field(direct,"state"));}
    boolean directPromptQueue(JSONObject direct){return directOpen(direct)&&supports(direct.optBoolean("release_agent")
        ?"engineer-prompt-queue-v1":"direct-prompt-queue-v1");}

    enum DirectsAttention {
        IDLE(0,BLUE,"Bereit"), WORKING(R.drawable.ic_gear_six,BLUE,"Arbeitende Sessions"),
        WORKING_NEEDS_INPUT(R.drawable.ic_gear_six,PURPLE,"Eingabe nötig"),
        NEEDS_INPUT(R.drawable.ic_question,PURPLE,"Eingabe nötig");
        final int icon,color;
        final String hint;
        DirectsAttention(int icon,int color,String hint){this.icon=icon;this.color=color;this.hint=hint;}
    }

    DirectsAttention directsAttention(String project,boolean online,JSONObject navigation){
        if(!online||project==null)return DirectsAttention.IDLE;
        boolean indexed=supports("indexed-desktop-reads-v1");
        if(indexed||navigation!=null){
            if(!project.equals(field(navigation,"project_id")))return DirectsAttention.IDLE;
            // Older navigation responses only contain counts. Full snapshots
            // still carry the chat status; indexed pages cannot summarize it.
            if(indexed||!field(navigation,"directs_attention").isEmpty()){
                return switch(field(navigation,"directs_attention")){
                    case "working" -> DirectsAttention.WORKING;
                    case "needs_input" -> DirectsAttention.NEEDS_INPUT;
                    case "working_needs_input" -> DirectsAttention.WORKING_NEEDS_INPUT;
                    default -> DirectsAttention.IDLE;
                };
            }
        }
        boolean working=false,needsInput=false;
        for(JSONObject direct:list("directs")){
            if(!project.equals(field(direct,"project_id"))||!directOpen(direct)||direct.optBoolean("release_agent"))continue;
            var status=directActivity(direct,find("commands",field(direct,"current_command_id")),true,false,false);
            needsInput|=status.color()==PURPLE;
            working|=status.working();
        }
        return working?(needsInput?DirectsAttention.WORKING_NEEDS_INPUT:DirectsAttention.WORKING)
            :(needsInput?DirectsAttention.NEEDS_INPUT:DirectsAttention.IDLE);
    }

    int directsMenuCount(String project,boolean online,JSONObject navigation){
        if(project==null||directsAttention(project,online,navigation).icon!=0)return 0;
        if(supports("indexed-desktop-reads-v1"))
            return project.equals(field(navigation,"project_id"))?navigation.optInt("directs_open",0):0;
        int count=0;
        for(JSONObject direct:list("directs"))
            if(project.equals(field(direct,"project_id"))&&directOpen(direct)&&!direct.optBoolean("release_agent"))count++;
        return count;
    }

    DirectActivity directActivity(JSONObject direct,JSONObject run,boolean online,boolean sending,boolean ended){
        return directActivity(direct,run,online,sending,ended,null);
    }

    DirectActivity directActivity(JSONObject direct,JSONObject run,boolean online,boolean sending,boolean ended,String outcome){
        if(!online)return new DirectActivity("Keine Verbindung zur Factory.",false);
        if("archived".equals(field(direct,"state")))return new DirectActivity("Archiviert",false);
        if(sending)return new DirectActivity("Wird gesendet …",true);
        if(direct.optBoolean("decision_pending"))return inputActivity(run);
        JSONObject queueWait=child(direct,"queue_wait");
        switch(field(queueWait,"kind")){
            case "publication": return new DirectActivity("Wartet auf Git-Übernahme",false);
            case "paused": return new DirectActivity("Projekt pausiert",false);
            case "admission": return new DirectActivity("Antwort wird vorbereitet …",true);
            case "current_turn":
                if(List.of("needs_input","retry","finalizing","recovering").contains(field(sessionState(run),"kind"))){
                    DirectActivity current=interactiveActivity(run);
                    if(current!=null)return current;
                }
                return new DirectActivity("Antwort wird vorbereitet …",true);
            case "retry": return new DirectActivity("Automatischer Wiederholungsversuch: "+field(queueWait,"detail"),false,true);
        }
        if(field(direct,"current_command_id").isEmpty())return new DirectActivity("Bereit",false);
        String state=field(run,"state");
        JSONObject project=find("projects",field(direct,"project_id"));
        if("pending".equals(state)&&project!=null&&project.optBoolean("paused"))return new DirectActivity("Projekt pausiert",false);
        if(run==null){
            if(direct.optBoolean("preparation_failed"))return new DirectActivity("Fehlgeschlagen",false);
            JSONObject runner=find("runners",field(child(direct,"selection"),"runner_id"));
            if("unreachable".equals(field(runner,"connection")))return new DirectActivity("Warte auf Runner-Verbindung …",false);
            return new DirectActivity("Antwort wird vorbereitet …",true);
        }
        String failure=field(child(run,"result"),"workspace_error");
        if(failure.isBlank()&&"failed".equals(field(result(run),"phase")))failure=field(result(run),"summary");
        if(!failure.isBlank())return new DirectActivity(failure,false,true);
        if(direct.optBoolean("preparation_failed"))return new DirectActivity("Fehlgeschlagen",false);
        DirectActivity shared=interactiveActivity(run);
        if(shared!=null)return shared.working()&&runnerOffline(run)
            ?new DirectActivity("Warte auf Runner-Verbindung …",false):shared;
        String retrySummary=field(child(run,"agent_progress"),"summary");
        if("accepted".equals(state)&&"unknown".equals(phase(run))&&retrySummary.startsWith("Project Engineer:"))
            return new DirectActivity(retrySummary,false,true);
        String status=sessionStatus(run);
        if("Braucht Antwort".equals(status))return inputActivity(run);
        if("Fehlgeschlagen".equals(status))return new DirectActivity(status,false);
        if(runnerOffline(run))return new DirectActivity("Warte auf Runner-Verbindung …",false);
        if(!List.of("Wartet auf Start","Fertig","Wird gestartet","In Bearbeitung","Wird fortgesetzt","Wird abgeschlossen").contains(status))
            return new DirectActivity(status,false);
        if("pending".equals(state)){
            String summary=field(child(run,"agent_progress"),"summary");
            if(summary.startsWith("direct-start:runner_wait:"))
                return new DirectActivity(summary.substring("direct-start:runner_wait:".length()),false);
            return new DirectActivity("Antwort wird vorbereitet …",true);
        }
        if("prepare_workspace".equals(field(run,"kind"))&&"succeeded".equals(state))
            return new DirectActivity("Antwort wird vorbereitet …",true);
        if("accepted".equals(state)&&"waiting_input".equals(phase(run)))
            return inputActivity(run);
        if("succeeded".equals(state)||"succeeded".equals(phase(run)))return new DirectActivity("Bereit",false);
        DirectActivity promptWait="accepted".equals(state)?promptWait(run):null;
        if(promptWait!=null)return promptWait;
        String step="accepted".equals(state)&&"starting".equals(phase(run))?directStartupLabel(field(child(run,"agent_progress"),"summary")):null;
        return new DirectActivity(step!=null?step:directPromptReceived(run)?"Antwort entsteht …":"Antwort wird vorbereitet …",true);
    }

    private JSONObject sessionState(JSONObject run){
        return run==null?null:child(child(snapshot,"session_states"),field(run,"id"));
    }

    DirectActivity interactiveActivity(JSONObject run){
        JSONObject state=sessionState(run);
        if("preparing".equals(field(state,"kind"))&&"starting".equals(phase(run))){
            String label=directStartupLabel(field(child(run,"agent_progress"),"summary"));
            if(label!=null)return new DirectActivity(label,true);
        }
        return switch(field(state,"kind")){
            case "preparing","delivering","waiting_turn" -> new DirectActivity("Antwort wird vorbereitet …",true);
            case "working","finalizing" -> new DirectActivity("Antwort entsteht …",true);
            case "needs_input" -> inputActivity(run);
            case "recovering" -> new DirectActivity("Session wird wiederhergestellt",true);
            case "paused" -> new DirectActivity("Projekt pausiert",false);
            case "retry" -> new DirectActivity("Automatischer Wiederholungsversuch: "+field(state,"detail"),false,true);
            case "failed" -> new DirectActivity("Fehlgeschlagen",false,true);
            case "idle" -> new DirectActivity("Bereit",false);
            default -> null;
        };
    }

    private static DirectActivity promptWait(JSONObject run){
        if(!"starting".equals(phase(run)))return null;
        String summary=field(child(run,"agent_progress"),"summary");
        if("In Warteschlange".equals(summary))return new DirectActivity("Antwort wird vorbereitet …",true);
        if(List.of("Wartet auf Zustellung","Wartet auf den Prompt im OpenCode-Verlauf").contains(summary)
            ||summary.startsWith("direct-start:send:"))return new DirectActivity("Antwort wird vorbereitet …",true);
        return null;
    }

    private static String directStartupLabel(String summary){
        if(!summary.startsWith("direct-start:")){
            if(summary.startsWith("Wartet auf MCP: "))return "Warte auf MCP: "+summary.substring("Wartet auf MCP: ".length());
            return summary.isBlank()?null:summary;
        }
        String[] parts=summary.substring("direct-start:".length()).split(":",2);
        String detail=parts.length==2?parts[1]:"";
        return switch(parts[0]){
            case "clone" -> "Klone Repository";
            case "fetch" -> "Aktualisiere Git-Stand";
            case "init_repository" -> "Initialisiere Repository";
            case "worktree" -> "Lege Worktree an";
            case "harness" -> "Richte OpenCode-Konfiguration ein";
            case "runner" -> "Warte auf Runner";
            case "opencode" -> "Prüfe OpenCode";
            case "opencode_retry" -> "OpenCode nicht erreichbar – erneuter Versuch";
            case "session" -> "Erstelle Session";
            case "mcp" -> "Verbinde MCP: "+detail;
            case "mcp_wait" -> "Warte auf MCP: "+detail;
            case "send" -> "Sende Prompt an OpenCode";
            default -> summary;
        };
    }

    static boolean directPromptReceived(JSONObject command){
        return "run_agent".equals(field(command,"kind"))&&("succeeded".equals(field(command,"state"))
            ||"accepted".equals(field(command,"state"))
            &&List.of("running","waiting_input","finalizing","succeeded").contains(phase(command)));
    }

    String implementationStartupLabel(JSONObject ticket){
        IntentState status=state(ticket);
        if(!List.of(IntentState.ImplementationPreparing,IntentState.ImplementationStarting,IntentState.InProgress).contains(status))return null;
        JSONObject run=find("commands",field(ticket,"execution_command"));
        boolean workspace="prepare_workspace".equals(field(run,"kind"))&&status==IntentState.ImplementationPreparing;
        if(!workspace&&(!agent(run)||discussion(run)||!List.of("","implementer").contains(role(run))))return null;
        String base=sessionStatus(run);
        if("pending".equals(field(run,"state"))&&"Wartet auf Start".equals(base))return "Warte auf Runner";
        if(!"accepted".equals(field(run,"state"))||!"starting".equals(phase(run))||!"Wird gestartet".equals(base))return null;
        return directStartupLabel(field(child(run,"agent_progress"),"summary"));
    }

    private String sessionStatus(JSONObject c,boolean discussion){
        for(JSONObject closed:list("session_closures"))if(root(c).equals(field(closed,"root_command_id")))return "Session geschlossen";
        for(JSONObject stopped:list("runtime_terminations"))if(field(c,"id").equals(field(stopped,"command_id")))return switch(field(stopped,"state")){
            case "stopped" -> "Runtime beendet";
            case "requested" -> "Beendigung angefordert";
            default -> "Wartet auf Runner-Stopp";
        };
        for(JSONObject control:list("controls"))if(field(c,"stream_id").equals(field(control,"stream_id"))){
            String pause=switch(field(control,"state")){
                case "held_before_execution","frozen" -> "Pausiert";
                case "session_interrupted" -> "OpenCode-Turn pausiert";
                case "requested" -> "Pause angefordert – wartet auf Runner";
                case "interrupt_unverified" -> "Wartet auf Runner-Stopp";
                case "resume_requested" -> "Fortsetzung angefordert";
                default -> "";
            };
            if(!pause.isEmpty())return pause;
        }
        if(needsAnswer(c))return "Braucht Antwort";
        for(JSONObject ticket:list("tickets"))if(field(c,"id").equals(field(ticket,"execution_command"))){
            IntentState action=state(ticket);
            if(action.code.startsWith("execution_")||action==IntentState.DiscussionWaitingRunner
                ||action==IntentState.ImplementationWaitingRunner)return status(ticket);
        }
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
                    questions(c).stream().anyMatch(q->!factoryHandoff(q)&&"unknown".equals(field(q,"state")))?"OpenCode prüft die Antwortzustellung":
                    discussion&&questions(c).stream().noneMatch(q->"answered".equals(field(q,"state")))?"In Bearbeitung":"Wird fortgesetzt";
                case "failed","interrupted" -> "Fehlgeschlagen";
                case "unknown" -> "Wartet auf Runner-Rückmeldung";
                default -> "In Bearbeitung";
            };
            default -> "Offen";
        };
    }
    JSONObject implementationAfter(JSONObject ticket,long revision){
        if(ticket==null||ticket.optLong("revision",-1)<revision||discussionIntent(ticket))return null;
        JSONObject run=find("commands",field(ticket,"execution_command"));
        return agent(run)&&!discussion(run)&&!"pending".equals(field(run,"state"))&&"Implementer".equals(runRole(run))?run:null;
    }
    static String implementationFollowupStatus(JSONObject ticket,long revision){
        if(ticket==null||ticket.optLong("revision",-1)<revision||state(ticket)==IntentState.ImplementationQueued)
            return "Folgeprompt eingereiht. Warte auf die Implementer-Session …";
        String note=visibleRoutingNote(ticket);
        return state(ticket).label(true)+(note.isEmpty()||"Folgeprompt zur Umsetzung eingereiht.".equals(note)?"":"\n"+note);
    }
    static boolean analyzing(JSONObject ticket){
        if(ticket==null||ticket.isNull("prompt")||!field(ticket,"intent_title").isEmpty())return false;
        return switch(state(ticket)){
            case Backlog, Ready, DispatchPreparing, Dispatching -> true;
            default -> false;
        };
    }
    String status(JSONObject ticket){
        String startup=implementationStartupLabel(ticket);
        if(startup!=null)return startup;
        return analyzing(ticket)&&"working".equals(state(ticket).pillStatus())?"Analysiere Intent":state(ticket).label(true);
    }
    static boolean activityFinished(JSONObject command){
        return Set.of("succeeded","failed").contains(field(command,"state"));
    }
    static String activityStatus(JSONObject command){
        return switch(field(command,"state")){
            case "pending" -> "Wartet auf Start";
            case "succeeded" -> "Abgeschlossen";
            case "failed" -> "interrupted".equals(phase(command))?"Abgebrochen":"Fehlgeschlagen";
            default -> switch(phase(command)){
                case "unknown","interrupted","failed","waiting_input" -> "Automatische Wiederherstellung";
                case "starting" -> "Wird gestartet";
                case "finalizing","succeeded" -> "Wird abgeschlossen";
                case "" -> "Wartet auf Runner-Rückmeldung";
                default -> "In Bearbeitung";
            };
        };
    }
    static int activityColor(JSONObject command){
        if("succeeded".equals(field(command,"state")))return GREEN;
        if("failed".equals(field(command,"state")))return MUTED;
        return "pending".equals(field(command,"state"))||Set.of("","unknown","interrupted","failed","waiting_input").contains(phase(command))?AMBER:BLUE;
    }
    static int intentColor(JSONObject ticket){
        return stateColor(state(ticket));
    }
    private static int stateColor(IntentState state){
        return switch(state.pillStatus()){
            case "ready" -> GREEN;
            case "working" -> BLUE;
            case "technical" -> AMBER;
            case "user" -> PURPLE;
            case "error" -> RED;
            case "inactive" -> MUTED;
            default -> throw new IncompatibleServer();
        };
    }
    enum OverviewAttention {
        COMPLETED(GREEN,"Bereit"), WAITING_ACCEPTANCE(PURPLE,IntentState.WaitingAcceptance.de),
        WAITING(AMBER,"Intents warten auf Technik"), WORKING(BLUE,"Factory arbeitet"),
        QUESTIONS(PURPLE,"Antwort oder Entscheidung erforderlich"),
        BLOCKED(RED,"Fehler beheben");

        final int color;
        final String hint;
        OverviewAttention(int color,String hint){this.color=color;this.hint=hint;}
        int icon(){return this==WAITING?R.drawable.ic_gear_six:
            this==WAITING_ACCEPTANCE?R.drawable.ic_check_circle:statusIcon(color);}
    }
    OverviewAttention overviewAttention(String project){
        if(project==null||project.isEmpty())return null;
        JSONObject entry=child(child(snapshot,"_project_picker"),project);
        if(entry!=null)return indexedOverviewAttention(entry);
        JSONObject navigation=child(snapshot,"_navigation");
        if(navigation!=null&&project.equals(field(navigation,"project_id"))&&navigation.has("overview_waiting_acceptance")){
            return indexedOverviewAttention(navigation);
        }
        OverviewAttention attention=null;
        for(JSONObject ticket:list("tickets")){
            if(!project.equals(field(ticket,"project_id"))||stage(ticket)<0)continue;
            OverviewAttention candidate=switch(state(ticket).pillStatus()){
                case "error" -> OverviewAttention.BLOCKED;
                case "user" -> permits(ticket,"accept")?OverviewAttention.WAITING_ACCEPTANCE:OverviewAttention.QUESTIONS;
                case "working" -> OverviewAttention.WORKING;
                case "ready" -> OverviewAttention.COMPLETED;
                default -> OverviewAttention.WAITING;
            };
            if(attention==null||candidate.compareTo(attention)>0)attention=candidate;
        }
        return attention;
    }
    private static OverviewAttention indexedOverviewAttention(JSONObject entry){
        return switch(field(entry,"overview_attention")){
            case "completed" -> OverviewAttention.COMPLETED;
            case "waiting" -> OverviewAttention.WAITING;
            case "working" -> OverviewAttention.WORKING;
            case "questions" -> entry.optBoolean("overview_waiting_acceptance")?
                OverviewAttention.WAITING_ACCEPTANCE:OverviewAttention.QUESTIONS;
            case "blocked" -> OverviewAttention.BLOCKED;
            default -> null;
        };
    }
    // Technical execution/history/question labels are not canonical Intent state labels.
    static int color(String status){
        if(status.contains("blockiert")||status.equals("Blockiert")||status.contains("Fehlgeschlagen")||status.contains("unterstützt")||status.contains("nicht bestätigt"))return RED;
        if(status.startsWith("Wartet auf ")&&!status.equals("Wartet auf Abnahme")&&!status.equals("Wartet auf Eingabe")||
            status.startsWith("Antwort gespeichert")||Set.of("Wartend","Eingereiht","Orchestrator wartet",
                "Merger eingereiht","Git Merge eingereiht","Warten auf Session","Warten auf Merger").contains(status))return AMBER;
        if(status.contains("Entscheidung")||status.contains("Antwort")||status.contains("Abnahme")||
            Set.of("Offen","Eingabe nötig","Wartet auf Eingabe","Unbeantwortet","Teilweise beantwortet",
                "Diskussion: Umsetzung einreihen").contains(status))return PURPLE;
        if(status.contains("offline")||status.contains("pausiert"))return AMBER;
        if(status.equals("Fertig")||status.equals("Abgeschlossen"))return GREEN;
        if(status.equals("Entwurf")||status.equals("Abgebrochen"))return MUTED;
        return BLUE;
    }
    static int pillColor(String status){
        for(IntentState state:IntentState.values())
            if(state.de.equals(status)||state.en.equals(status))return stateColor(state);
        String value=status.toLowerCase(java.util.Locale.ROOT);
        if(value.contains("offline")||value.contains("deaktiviert")||value.contains("pausiert")||
            Set.of("Entwurf","Abgebrochen","Archiv","Archiviert","Geschlossen","Session geschlossen","Runtime beendet").contains(status))return MUTED;
        if(value.contains("fehlgeschlagen")||value.contains("blockiert")||value.contains("abgelehnt"))return RED;
        if(value.contains("wartet auf opencode")||value.contains("antwort gespeichert")||
            value.contains("wiederholung")||value.contains("eingereiht")||value.contains("wartet auf runner")||
            value.contains("wartet auf session")||value.contains("wartet auf start")||
            value.contains("orchestrator wartet")||value.contains("wartet auf laufzeit")||
            value.contains("wartet auf ausführungsumgebung")||value.contains("warte auf")||
            value.equals("wartend"))return AMBER;
        if(value.contains("antwort")||value.contains("entscheidung")||value.contains("abnahme")||value.contains("eingabe")||
            value.contains("einreichen")||value.equals("offen"))return PURPLE;
        return switch(status){
            case "Abgeschlossen", "Fertig", "Beantwortet", "Bereit", "Synchron", "Verbunden" -> GREEN;
            default -> BLUE;
        };
    }
    int attention(JSONObject t){
        IntentState state=state(t);
        if(state.requiresAttention())return state.permits("answer")||state.permits("implement")?0:1;
        if(analyzing(t)||"in_progress".equals(state.lifecycle))return 2;
        return 3;
    }
}
