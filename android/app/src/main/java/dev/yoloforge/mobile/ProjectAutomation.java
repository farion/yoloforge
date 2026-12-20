package dev.yoloforge.mobile;

import org.json.JSONArray;
import org.json.JSONObject;
import java.util.ArrayList;
import java.util.Collection;
import java.util.Comparator;
import java.util.List;
import java.util.LinkedHashMap;
import java.util.Map;
import java.util.Set;
import java.util.HashSet;

/** Presentation of server-owned automation facts; never infers success from prose. */
final class ProjectAutomation {
    static final String MERGER_CAPABILITY="factory-owned-merger-v1";
    /** First read is a snapshot, not a new event (also after process restart). */
    static boolean newCleanupError(String previous,String error){
        return previous!=null&&!error.isEmpty()&&!error.equals(previous);
    }
    static boolean mergerPrompt(String path){return path.matches("/v1/projects/[^/]+/merger/prompt");}
    static boolean mergerRetry(String path){return path.matches("/v1/projects/[^/]+/merger/retry");}
    static String blocker(String code){
        return switch(code){
            case "" -> "";
            case "server_upgrade" -> "Factory und App für den Integrator gemeinsam aktualisieren.";
            case "workspace_failed" -> "Der Integrator-Arbeitsbereich konnte nicht vorbereitet werden.";
            case "prompt_unconfirmed" -> "Der Prompt ist bisher weder im OpenCode-Verlauf noch in der Inbox sichtbar.";
            case "legacy_takeover_required", "worker_missing" -> "Die Factory wartet auf die Übernahme des bestehenden Integrators. Arbeitsstand und Verlauf bleiben erhalten.";
            case "model_missing" -> "Integrator-Modell oder Zugang nicht bereit. Prüfe Default-Modelle und Provider in den Desktop-Settings.";
            case "factory_state" -> "Prüfe zuerst den Factory-Stand unter Synchronisierung.";
            case "paused" -> "Projekt pausiert. Setze die Verarbeitung im Projektmenü fort.";
            case "busy" -> "Der Integrator wartet auf seinen Arbeitsbereich oder einen freien Merge-Slot.";
            case "agent_failed" -> "Die Factory setzt die Konfliktlösung nach einer kurzen Wartezeit automatisch fort. Arbeitsstand und Verlauf bleiben erhalten.";
            case "execution_idle" -> "OpenCode ist inaktiv. Die Factory wartet auf das Turn-Ergebnis.";
            case "opencode_unavailable" -> "Die Factory erreicht OpenCode nicht. Ein automatischer Wiederholungsversuch folgt.";
            case "archive_failed" -> "Der Integrator-Verlauf konnte nicht gespeichert werden. Prüfe Factory-Speicher und Log.";
            case "git_failed" -> "Git-Integration fehlgeschlagen. Prüfe Factory-Log und Git-Speicher. Ein automatischer Wiederholungsversuch folgt.";
            case "validation_failed" -> "Validierung fehlgeschlagen";
            default -> "Integrator meldet: "+code;
        };
    }
    static final class TimelineEntry {
        final String kind;
        final JSONObject value;
        final long time;
        final String key;
        TimelineEntry(String kind,JSONObject value,long time){this(kind,value,time,"");}
        TimelineEntry(String kind,JSONObject value,long time,String key){this.kind=kind;this.value=value;this.time=time;this.key=key;}
    }
    static final class Task {
        final String key;
        JSONObject metadata;
        final Map<String,TimelineEntry> steps=new LinkedHashMap<>();
        final Map<String,ConversationHistory.Message> messages=new LinkedHashMap<>();
        Task(String key){this.key=key;}
        Map<String,List<ConversationHistory.Message>> agentMessages(){
            Map<String,List<ConversationHistory.Message>> jobs=new LinkedHashMap<>();
            for(var row:messages.values())
                jobs.computeIfAbsent(row.source(),key->new ArrayList<>()).add(row);
            jobs.replaceAll((source,rows)->ConversationHistory.orderedWindow(List.of(rows)));
            return jobs;
        }
        List<ConversationHistory.Message> orderedMessages(){
            List<ConversationHistory.Message> rows=new ArrayList<>();
            agentMessages().values().forEach(rows::addAll);
            return rows;
        }
        boolean complete(){return metadata!=null&&"integrated".equals(IntentFlow.child(metadata,"progress").optString("status"));}
        String title(){
            if(metadata==null){
                for(TimelineEntry step:steps.values())
                    if("validations".equals(step.kind))return validationTitle("",step.value.optLong("integration"));
                if(!steps.isEmpty()&&"git_operations".equals(steps.values().iterator().next().kind))
                    return "Sync durchführen";
                if(key.startsWith("integration/"))return "Integration #"+key.substring(12)+" verarbeiten";
                return "Integrator-Auftrag";
            }
            String title=IntentFlow.field(metadata,"title");
            String source=metadata.optString("source");
            String name=IntentFlow.field(metadata,"source_name");
            if(name.isEmpty())name=source.substring(source.indexOf('/')+1);
            String intentKey=IntentFlow.field(metadata,"intent_key");
            String validation=IntentFlow.child(metadata,"progress").optString("validation_state");
            if("queued".equals(validation)||"running".equals(validation))
                return validationTitle(intentKey,metadata.optLong("integration"));
            if(source.startsWith("release/"))
                return "Release-Ergebnis integrieren · #"+metadata.optLong("integration");
            if(!title.isEmpty()||!intentKey.isEmpty())return (intentKey.isEmpty()?"Intent":intentKey)+" „"+title+"“ integrieren";
            if(source.startsWith("desktop/")||source.startsWith("personal/")||source.startsWith("merger/"))
                return ("conflict".equals(IntentFlow.child(metadata,"progress").optString("status"))?"Sync reparieren":"Sync durchführen")+" · "+name+" · #"+metadata.optLong("integration");
            return "Intents integrieren";
        }
        String current(){
            if(metadata==null)return "";
            JSONObject progress=IntentFlow.child(metadata,"progress");
            String code=IntentFlow.field(progress,"blocker");
            if(!code.isEmpty())return blocker(code);
            if(repairing())return progress.optBoolean("working")?"Validierungsfehler beheben":"Wartet auf den Integrator";
            String status=integrationStatus(progress);
            String commit=IntentFlow.field(progress,"commit");
            return complete()?commit.substring(0,Math.min(12,commit.length())):status;
        }
        boolean repairing(){return metadata!=null&&"conflict".equals(IntentFlow.child(metadata,"progress").optString("status"))
            &&steps.values().stream().filter(e->"validations".equals(e.kind))
                 .max(Comparator.comparingLong(e->e.time)).map(ProjectAutomation::stepFailed).orElse(false);}
        boolean waiting(){
            return metadata!=null&&!complete()
                &&IntentFlow.field(IntentFlow.child(metadata,"progress"),"blocker").isEmpty()
                &&!IntentFlow.child(metadata,"progress").optBoolean("working");
        }
    }
    private static String validationTitle(String intentKey,long integration){
        return intentKey.isEmpty()?"Integration #"+integration+" validieren":intentKey+" für die Integration validieren";
    }
    static List<ConversationHistory.Message> ownedMessages(JSONObject view,List<ConversationHistory.Message> messages){
        Set<String> commands=new HashSet<>();
        for(JSONObject task:IntentFlow.records(view.optJSONArray("tasks"))){
            JSONArray ids=task.optJSONArray("commands");
            if(ids!=null)for(int i=0;i<ids.length();i++)commands.add(ids.optString(i));
        }
        return messages.stream().filter(message->commands.contains(message.source()))
            .collect(java.util.stream.Collectors.toList());
    }

    /** Insertion-ordered presentation cache. Updates replace facts, never parent rows. */
    static final class TaskList {
        final Map<String,Task> tasks=new LinkedHashMap<>();
        final Map<String,String> commands=new LinkedHashMap<>();
        long clearedThrough;
        List<Task> update(JSONObject view,List<TimelineEntry> entries,List<ConversationHistory.Message> messages){
            long cleared=view.optLong("cleared_through_ms");
            if(cleared<clearedThrough)return new ArrayList<>(tasks.values());
            if(cleared>clearedThrough){
                tasks.clear();commands.clear();clearedThrough=cleared;
            }
            List<JSONObject> metadataRows=IntentFlow.records(view.optJSONArray("tasks"));
            for(JSONObject metadata:metadataRows){
                String key="integration/"+metadata.optLong("integration");
                JSONArray ids=metadata.optJSONArray("commands");
                if(ids!=null)for(int i=0;i<ids.length();i++)commands.put(ids.optString(i),key);
            }
            Map<String,Task> owned=new LinkedHashMap<>();
            for(Task previous:tasks.values()){
                String key=previous.key.startsWith("command/")?commands.getOrDefault(previous.key.substring(8),previous.key):previous.key;
                Task task=owned.computeIfAbsent(key,Task::new);
                if(previous.metadata!=null)task.metadata=previous.metadata;
                task.steps.putAll(previous.steps);task.messages.putAll(previous.messages);
            }
            tasks.clear();tasks.putAll(owned);
            for(JSONObject metadata:metadataRows)
                tasks.computeIfAbsent("integration/"+metadata.optLong("integration"),Task::new).metadata=metadata;
            // Older servers still provide their current integration, but no job ownership.
            JSONObject progress=integrationProgress(view);
            if(progress!=null&&metadataRows.stream().noneMatch(m->m.optLong("integration")==progress.optLong("integration"))){
                try{JSONObject metadata=new JSONObject().put("integration",progress.optLong("integration")).put("progress",progress);
                    tasks.computeIfAbsent("integration/"+progress.optLong("integration"),Task::new).metadata=metadata;
                }catch(org.json.JSONException impossible){throw new IllegalStateException(impossible);}
            }
            for(TimelineEntry entry:entries){
                String step=entry.kind+"/"+entry.value.optString("id",entry.value.optString("sequence",entry.key));
                String key=!entry.value.isNull("integration")?"integration/"+entry.value.optLong("integration"):
                    "git_operations".equals(entry.kind)?(!entry.value.isNull("batch")?"git-batch/"+entry.value.optLong("batch"):"sync/legacy"):"step/"+step;
                tasks.computeIfAbsent(key,Task::new).steps.put(step,entry);
            }
            for(var message:messages){
                String key=commands.getOrDefault(message.source(),"command/"+message.source());
                String id=message.source()+"/"+message.value().optString("id",Long.toString(message.sequence()));
                tasks.computeIfAbsent(key,Task::new).messages.put(id,message);
            }
            return new ArrayList<>(tasks.values());
        }
    }
    static boolean stepDone(TimelineEntry entry){
        return !"validations".equals(entry.kind)||!entry.value.isNull("finished_ms");
    }
    static boolean stepFailed(TimelineEntry entry){
        return switch(entry.kind){
            case "validations" -> List.of("failed","script_error").contains(entry.value.optString("state"));
            case "git_operations" -> entry.value.optBoolean("spawn_failed")||entry.value.optInt("exit_code",-1)!=0;
            case "integration_events" -> List.of("conflict","target_blocked").contains(entry.value.optString("step"));
            default -> false;
        };
    }
    static List<TimelineEntry> engineerTimeline(JSONObject view) {
        List<TimelineEntry> entries=timeline(view);
        entries.removeIf(entry->switch(entry.kind){
            case "handoffs" -> !engineerHandoff(entry.value);
            case "history" -> IntentFlow.records(view.optJSONArray("handoffs")).stream().noneMatch(handoff->
                engineerHandoff(handoff)&&entry.value.optString("id").equals(handoff.optString("release")));
            default -> true;
        });
        return entries;
    }
    private static boolean engineerHandoff(JSONObject handoff) {
        return "engineer_release".equals(handoff.optString("reason"))
            && !handoff.isNull("release") && handoff.isNull("integration");
    }
    static List<TimelineEntry> timeline(JSONObject view) {
        List<TimelineEntry> entries=new ArrayList<>();
        for(String kind:new String[]{"git_operations","validations","integration_events","handoffs","history"}){
            JSONArray values=view.optJSONArray(kind);
            if(values==null)continue;
            for(int i=0;i<values.length();i++){
                JSONObject value=values.optJSONObject(i);if(value==null)continue;
                if("history".equals(kind)&&entries.stream().noneMatch(entry->"handoffs".equals(entry.kind)
                    &&"engineer_release".equals(entry.value.optString("reason"))
                    &&value.optString("id").equals(entry.value.optString("release"))))continue;
                long time=value.optLong(switch(kind){
                    case "integration_events","handoffs" -> "at_ms";
                    case "history" -> "started_unix_ms";
                    default -> "started_ms";
                });
                if("validations".equals(kind))time=value.optLong("queued_ms",time);
                entries.add(new TimelineEntry(kind,value,time));
                if("validations".equals(kind)&&List.of("failed","script_error").contains(value.optString("state"))&&!value.isNull("finished_ms")
                    &&List.of("repair_product","repair_scripts","repair_integration").contains(value.optString("next_action")))
                    entries.add(new TimelineEntry("validation_handoff",value,value.optLong("finished_ms")));
            }
        }
        sort(entries);
        return entries;
    }
    static List<TimelineEntry> intentTimeline(JSONObject integration,Collection<JSONObject> log){
        List<TimelineEntry> entries=new ArrayList<>();
        if(integration!=null){
            List<JSONObject> steps=IntentFlow.records(integration.optJSONArray("steps"));
            for(int i=0;i<steps.size();i++){
                JSONObject step=steps.get(i);
                entries.add(new TimelineEntry("intent_step",step,step.optLong("at_ms"),
                    IntentFlow.field(IntentFlow.child(integration,"progress"),"integration")+"/"+i+"/"+step.optLong("at_ms")));
            }
        }
        for(JSONObject entry:log)entries.add(new TimelineEntry("intent_log",entry,entry.optLong("created_unix_ms")));
        sort(entries);
        return entries;
    }
    private static void sort(List<TimelineEntry> entries){
        entries.sort(Comparator.comparingLong((TimelineEntry entry)->entry.time)
            .thenComparingInt(entry->switch(entry.kind){case "handoffs","intent_log" -> 1;case "validation_handoff" -> 3;default -> 2;})
            .thenComparingLong(entry->switch(entry.kind){
                case "git_operations","integration_events","handoffs","intent_log" -> entry.value.optLong("sequence");
                case "validations","validation_handoff" -> entry.value.optLong("integration");
                default -> 0;
            })
            .thenComparingInt(entry->switch(entry.kind){
                case "git_operations" -> 0; case "integration_events" -> 1;
                case "validations" -> 3; case "validation_handoff" -> 4;
                case "handoffs" -> 5; case "history" -> 6; default -> 7;
            })
            .thenComparing(entry->"native_script".equals(entry.kind)?entry.key:entry.value.optString("id")));
    }
    static List<TimelineEntry> withNativeScripts(List<TimelineEntry> factory,List<ConversationHistory.Message> rows){
        List<TimelineEntry> entries=new ArrayList<>(factory);
        for(var row:rows){
            if(!"assistant".equals(row.value().optString("type",row.value().optString("role"))))continue;
            JSONArray parts=OpenCodeTranscript.nativeParts(row.value());
            if(parts==null)continue;
            for(int i=0;i<parts.length();i++){
                JSONObject part=parts.optJSONObject(i);
                if(scriptCommand(part).isEmpty())continue;
                long time=timestamp(IntentFlow.child(part,"state"),"start",messageTime(row));
                entries.add(new TimelineEntry("native_script",part,time,row.value().optString("id",row.source()+"/"+row.position())+"/"+i));
            }
        }
        sort(entries);
        return entries;
    }
    static String scriptCommand(JSONObject tool){
        if(tool==null||!List.of("tool","tool-call","tool_call","tool-result","tool_result").contains(tool.optString("type"))
            ||!List.of("bash","shell").contains(tool.optString("tool",tool.optString("name"))))return "";
        JSONObject state=tool.optJSONObject("state");
        String status=toolStatus(tool);
        if("pending".equals(status)&&timestamp(state,"start",-1)<0)return "";
        Object input=state==null?null:state.opt("input");
        if(input==null||input==JSONObject.NULL)input=tool.opt("input");
        String command=input instanceof JSONObject object?IntentFlow.field(object,"command"):input instanceof String s?s:"";
        for(String segment:command.split("[;|&\n]")){
            String[] words=segment.trim().split("\\s+");
            String executable=unquote(words[0]);
            if(List.of("bash","sh","/bin/bash","/bin/sh").contains(executable)){
                executable="";
                for(int i=1;i<words.length;i++)if(!words[i].startsWith("-")){executable=unquote(words[i]);break;}
            }
            if(List.of(".factory/validate.sh","./.factory/validate.sh",".factory/release.sh","./.factory/release.sh").contains(executable))return command;
        }
        return "";
    }
    private static String unquote(String word){return word.replaceAll("^[\"']+|[\"']+$","");}
    static String toolStatus(JSONObject tool){
        JSONObject details=tool.optJSONObject("state");
        if(details!=null&&details.opt("status") instanceof String status&&!status.trim().isEmpty())return status;
        return tool.opt("status") instanceof String status&&!status.trim().isEmpty()?status:"";
    }
    static boolean toolRunning(JSONObject tool){
        String status=toolStatus(tool);
        return "running".equals(status)||"streaming".equals(status);
    }
    static String nativeScriptStatus(JSONObject tool){
        String state=toolStatus(tool);
        return switch(state){
            case "running","streaming" -> status("running");
            case "pending" -> "Noch nicht gestartet";
            case "completed","success" -> status("succeeded");
            case "failed","error" -> status("failed");
            default -> state;
        };
    }
    static String scriptCaption(JSONObject tool){
        String command=scriptCommand(tool);
        String first=command.split("\\r\\n|\\r|\\n",2)[0];
        if(first.length()>100)return first.substring(0,100)+"…";
        return command.equals(first)?first:first+"…";
    }
    static long messageTime(ConversationHistory.Message message){
        JSONObject value=message.value();
        return timestamp(value,"created",timestamp(value.optJSONObject("info"),"created",message.capturedMs()));
    }
    static List<ConversationHistory.Message> chronological(Collection<ConversationHistory.Message> messages){
        List<ConversationHistory.Message> result=new ArrayList<>(messages);
        result.sort(Comparator.comparingLong(ProjectAutomation::messageTime)
            .thenComparing(ConversationHistory.Message::source).thenComparingLong(ConversationHistory.Message::sequence));
        return result;
    }
    private static long timestamp(JSONObject value,String field,long fallback){
        JSONObject time=value==null?null:value.optJSONObject("time");
        return time==null?fallback:time.optLong(field,fallback);
    }
    static String handoff(String reason){
        return switch(reason){
            case "release_failed" -> "Factory → Integrator: Fehlgeschlagenes Release untersuchen.";
            case "engineer_release" -> "Projekt-Engineer → Factory: Release-Skript ausführen.";
            case "script_changes" -> "Projekt-Engineer → Factory: Skriptänderungen integrieren und validieren.";
            case "script_conflict" -> "Project Engineer → Integrator: Konflikt beim Integrieren der Skriptänderungen auflösen.";
            case "validation_retry" -> "Projekt-Engineer → Factory: Validierung nach der Diagnose erneut ausführen.";
            case "product_repair" -> "Factory → Integrator: Fehlgeschlagene Validierung reparieren.";
            case "validation_failed" -> "Factory → Integrator: Fehlgeschlagene Validierung reparieren.";
            default -> reason;
        };
    }
    static String status(String state) {
        return switch(state) {
            case "queued" -> "Wartet auf Runner";
            case "running" -> "In Ausführung";
            case "succeeded" -> "Erfolgreich";
            case "interrupted" -> "Wird erneut ausgeführt";
            case "failed", "script_error" -> "Fehlgeschlagen";
            default -> state;
        };
    }
    static String action(String action) {
        return switch(action) {
            case "waiting_runner" -> "Wartet auf geeigneten Projekt-Runner";
            case "running" -> "Validierung läuft";
            case "validated" -> "Validierung erfolgreich";
            case "rechecked" -> "Durch neueren Validierungslauf ersetzt";
            case "repair_product" -> "Integrator repariert die fehlgeschlagene Validierung";
            case "repair_integration" -> "Integrator integriert die Skriptreparatur";
            case "repair_scripts" -> "Integrator repariert die fehlgeschlagene Validierung";
            case "runner_reconnect" -> "Runner-Verbindung unterbrochen; Validierung wird erneut ausgeführt";
            case "validation_failed" -> "Validierung fehlgeschlagen";
            case "diagnosing" -> "Wartet auf den Integrator";
            default -> action;
        };
    }
    static int color(String state) {
        return switch(state) {
            case "succeeded" -> FactoryStyle.GREEN;
            case "failed", "script_error" -> FactoryStyle.RED;
            case "running" -> FactoryStyle.BLUE;
            default -> FactoryStyle.AMBER;
        };
    }
    static String details(JSONObject run) {
        return "$ bash .factory/validate.sh\nCommit: "+run.optString("commit")+
            "\nRunner: "+IntentFlow.field(run,"runner")+
            "\n"+(run.isNull("finished_ms")?"Laufend oder wartend":(run.optLong("finished_ms")-run.optLong("started_ms"))+" ms")+
            " · Exit: "+(run.isNull("exit_code")?"—":run.optInt("exit_code"))+
            "\n"+action(run.optString("next_action"))+"\n\n"+run.optString("log");
    }
    static JSONObject validationToOpen(JSONObject view,long integration){
        List<JSONObject> runs=orderedValidations(view.optJSONArray("validations"));
        for(int i=runs.size()-1;i>=0;i--){
            JSONObject run=runs.get(i);
            if(run.optLong("integration",-1)==integration)return run;
        }
        return null;
    }
    static String gitStatus(JSONObject operation){
        if(operation.optBoolean("spawn_failed"))return "Git konnte nicht gestartet werden.";
        if(operation.isNull("exit_code"))return "Durch Signal beendet";
        int exit=operation.optInt("exit_code");
        JSONArray args=operation.optJSONArray("arguments");
        if(exit==1&&args!=null&&"merge-base".equals(args.optString("-c".equals(args.optString(0))?6:0))){
            for(int i=0;i<args.length();i++)if("--is-ancestor".equals(args.optString(i)))return "Kein Vorfahr (Exit 1)";
        }
        return exit==0?"Erfolgreich":"Exit "+exit;
    }
    static String gitDetails(JSONObject operation){
        List<String> arguments=new ArrayList<>();
        JSONArray values=operation.optJSONArray("arguments");
        if(values!=null)for(int i=0;i<values.length();i++){
            String value=values.optString(i);
            arguments.add(value.matches("[A-Za-z0-9/._=:\\-]+")?value:"'"+value.replace("'","'\\''")+"'");
        }
        long duration=Math.max(0,operation.optLong("finished_ms")-operation.optLong("started_ms"));
        return "$ git "+String.join(" ",arguments)+"\n"+operation.optString("directory")+"\n"+gitStatus(operation)+" · "+duration+" ms";
    }
    static String gitLog(JSONObject result,String missing,String empty,String truncated){
        StringBuilder text=new StringBuilder(gitDetails(IntentFlow.child(result,"operation")));
        String stdout=IntentFlow.field(result,"stdout"),stderr=IntentFlow.field(result,"stderr");
        if(result.isNull("stdout")&&result.isNull("stderr"))text.append("\n\n").append(missing);
        else if(stdout.isEmpty()&&stderr.isEmpty())text.append("\n\n").append(empty);
        else{
            if(!stdout.isEmpty())text.append("\n\nstdout:\n").append(stdout);
            if(!stderr.isEmpty())text.append("\n\nstderr:\n").append(stderr);
        }
        if(result.optBoolean("truncated"))text.append("\n… ").append(truncated);
        return text.toString();
    }
    static JSONObject integrationProgress(JSONObject view){
        JSONObject progress=view.optJSONObject("integration_progress");
        if(progress==null||!"integrated".equals(progress.optString("status")))return progress;
        JSONArray events=view.optJSONArray("integration_events");
        if(events!=null)for(int i=0;i<events.length();i++){
            JSONObject item=events.optJSONObject(i);
            if(item!=null&&item.optLong("integration",-1)==progress.optLong("integration")&&"factory_merged".equals(item.optString("step")))return null;
        }
        return progress;
    }
    static String integrationStatus(JSONObject progress){
        return switch(progress.optString("status")){
            case "integrated" -> "Im Factory-Stand übernommen";
            case "proposed" -> switch(progress.optString("validation_state")){
                case "running" -> "Validierung läuft";
                case "queued" -> "Validierung wartet auf geeigneten Projekt-Runner";
                case "succeeded" -> "Validiert · wartet auf Übernahme in den Factory-Stand";
                case "failed","script_error" -> "Validierung fehlgeschlagen";
                case "interrupted" -> "Validierung unterbrochen · wartet auf Wiederholung";
                default -> progress.optBoolean("working")?"Validierung läuft":"Integrationskandidat wartet auf erfolgreiche Validierung";
            };
            case "queued" -> progress.optBoolean("working")?"Factory führt den Git Merge aus":"Wartet auf Git Merge";
            case "conflict" -> progress.optBoolean("working")?"Factory arbeitet am Git-Konflikt":"Wartet auf Bearbeitung des Git-Konflikts";
            default -> progress.optString("status");
        };
    }
    static String intentIntegrationCommand(String state,boolean submission){
        return submission?switch(state){
            case "pending" -> "Übergabe des geprüften Stands eingereiht";
            case "accepted" -> "Geprüfter Stand wird an die Factory übergeben";
            case "succeeded" -> "Übergabe des geprüften Stands abgeschlossen";
            case "failed" -> "Übergabe des geprüften Stands fehlgeschlagen";
            default -> state;
        }:switch(state){
            case "pending" -> "Integrator-Agent eingereiht";
            case "accepted" -> "Integrator-Agent läuft";
            case "succeeded" -> "Integrator-Agent hat seinen Lauf abgeschlossen";
            case "failed" -> "Integrator-Agent fehlgeschlagen";
            default -> state;
        };
    }
    static String intentIntegrationStep(JSONObject step){
        String state=step.optString("state");
        return switch(step.optString("kind")){
            case "git" -> "Git "+step.optString("operation")+" · "+(step.optBoolean("spawn_failed")
                ?"Git konnte nicht gestartet werden.":step.isNull("exit_code")?"Durch Signal beendet":
                    step.optInt("exit_code")==0?"Erfolgreich":"Fehlgeschlagen (Exit "+step.optInt("exit_code")+")");
            case "conflict" -> "Git-Konflikt erkannt";
            case "agent" -> intentIntegrationCommand(state,false);
            case "candidate" -> "Integrator hat die Reparatur zur Validierung übergeben";
            case "validation" -> "Integrationsvalidierung · "+switch(state){
                case "queued" -> "Wartet auf Runner";
                case "running" -> "In Ausführung";
                case "succeeded" -> "Erfolgreich";
                case "interrupted" -> "Wird erneut ausgeführt";
                case "failed","script_error" -> "Fehlgeschlagen";
                default -> state;
            };
            case "integrated" -> "Im Factory-Stand übernommen";
            default -> step.toString();
        };
    }
    static int intentIntegrationResult(String intentState,JSONObject integration){
        // Only the Intent state can say that acceptance was opened.
        JSONObject progress=IntentFlow.child(integration,"progress");
        return switch(intentState){
            case "target_main_confirmed" -> R.string.integration_result_handed_to_acceptance;
            case "waiting_acceptance" -> R.string.intent_result_handed_to_acceptance;
            case "accepted" -> R.string.integration_result_accepted;
            case "cancelled" -> R.string.integration_result_cancelled;
            default -> "integrated".equals(IntentFlow.field(progress,"status"))&&IntentFlow.field(progress,"blocker").isEmpty()
                ?R.string.integration_result_integrated:0;
        };
    }
    static String intentLog(JSONObject row,String fallback){
        String log=IntentFlow.field(row,"log");
        if(!log.isBlank())return log;
        String commit=IntentFlow.field(row,"commit");
        return commit.isEmpty()?fallback:commit;
    }
    static String intentIntegrationStatus(JSONObject integration){
        JSONObject progress=integration.optJSONObject("progress");
        if(progress==null)return "";
        List<JSONObject> steps=IntentFlow.records(integration.optJSONArray("steps"));
        String blocked=IntentFlow.field(progress,"blocker");
        if(!blocked.isEmpty())return blocker(blocked);
        if("conflict".equals(progress.optString("status")))for(int i=steps.size()-1;i>=0;i--){
            JSONObject step=steps.get(i);
            if(!"validation".equals(step.optString("kind")))continue;
            if(List.of("failed","script_error").contains(step.optString("state"))
                &&IntentFlow.field(step,"commit").equals(IntentFlow.field(progress,"commit")))
                return progress.optBoolean("working")?"Integrator repariert die fehlgeschlagene Validierung":"Wartet auf den Integrator";
            break;
        }
        return integrationStatus(progress);
    }
    static List<JSONObject> orderedValidations(JSONArray values) {
        List<JSONObject> rows=new ArrayList<>();
        if(values!=null)for(int i=0;i<values.length();i++)if(values.optJSONObject(i)!=null)rows.add(values.optJSONObject(i));
        rows.sort(Comparator.comparingLong(row->row.optLong("started_ms")));
        return rows;
    }
}
