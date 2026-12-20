package dev.yoloforge.mobile;

import java.util.*;
import org.json.JSONObject;

/** A recent conversation window, with independent forward and backward cursors. */
final class ConversationHistory {
    record Message(String source, JSONObject value, long sequence, long position,long capturedMs) {
        Message(String source,JSONObject value,long sequence,long position){this(source,value,sequence,position,0);}
    }
    record Page(List<Message> messages, boolean hasOlder, boolean confirmedEmpty,
                Map<String,TranscriptPrompt.Metadata> prompts) {
        Page(List<Message> messages,boolean hasOlder,boolean confirmedEmpty){this(messages,hasOlder,confirmedEmpty,Map.of());}
    }
    private record Window(long sequence, long before, boolean complete, List<Message> messages) {}
    private record Older(String id, long before) {}

    static boolean currentTurnEnded(List<Message> messages,String source){
        return currentTurnOutcome(messages,source)!=null;
    }

    static String currentTurnOutcome(List<Message> messages,String source){
        if(source.isEmpty())return null;
        long sequence=Long.MIN_VALUE;String outcome=null;
        for(Message message:messages){
            if(!source.equals(message.source())||message.sequence()<sequence)continue;
            JSONObject row=message.value();
            String type=row.optString("type",row.optString("role"));
            if("user".equals(type)){sequence=message.sequence();outcome=null;}
            else if("idle".equals(type)&&Set.of("error","failed","succeeded","interrupted").contains(row.optString("outcome"))){
                sequence=message.sequence();outcome=row.optString("outcome");
            }
        }
        return outcome;
    }

    static List<String> sources(IntentFlow flow, JSONObject run) {
        return sources(flow,run,null);
    }

    static List<String> sources(IntentFlow flow,JSONObject run,JSONObject ticket) {
        return sources(flow,run,ticket,ticket!=null&&IntentFlow.RunPhase.of(run)==IntentFlow.RunPhase.MERGER);
    }

    static List<String> sources(IntentFlow flow,JSONObject run,JSONObject ticket,boolean integrator) {
        // A project Integrator can reuse an OpenCode session across Intents.
        JSONObject timeline=integrator&&ticket!=null?flow.integrationTimeline(ticket):null;
        if(timeline!=null){
            Set<String> sources=new LinkedHashSet<>();
            for(JSONObject task:IntentFlow.records(timeline.optJSONArray("tasks"))){
                var commands=task.optJSONArray("commands");
                if(commands!=null)for(int i=0;i<commands.length();i++)sources.add(commands.optString(i));
            }
            return new ArrayList<>(sources);
        }
        if(integrator)return ticket==null?List.of():flow.runs(ticket).stream()
            .filter(c->IntentFlow.RunPhase.of(c)==IntentFlow.RunPhase.MERGER)
            .map(c->c.optString("id")).collect(java.util.stream.Collectors.toList());
        if(!IntentFlow.agent(run))return List.of();
        String selected=run.optString("id");
        Set<String> owned=ticket!=null&&IntentFlow.RunPhase.of(run)==IntentFlow.RunPhase.ORCHESTRATOR
            ?new HashSet<>(flow.runs(ticket).stream().map(command->command.optString("id"))
                .collect(java.util.stream.Collectors.toList())):null;
        List<String> ids=new ArrayList<>();
        for(JSONObject command:flow.sessionRuns(IntentFlow.root(run))){
            String id=command.optString("id");
            if(owned==null||owned.contains(id)||selected.equals(id))ids.add(id);
            if(selected.equals(id))return ids;
        }
        return List.of(selected);
    }

    static final class Reader {
        private final boolean readPrompts;
        private final Map<String,TranscriptPrompt.Metadata> promptCache=new HashMap<>();
        private final Map<String,Window> cache=new HashMap<>();
        // Excerpts have no archive cursor. Keep them out of archive delta merges.
        private final Map<String,List<Message>> emptyWindowExcerpts=new HashMap<>();
        private List<String> sources=List.of();
        private String liveSource="";
        private List<Message> liveTail=List.of();

        Reader(){this(false);}
        Reader(boolean readPrompts){this.readPrompts=readPrompts;}

        boolean finalScanComplete(String source){
            Window window=cache.get(source);
            return window!=null&&window.complete();
        }

        Page read(Api client,List<String> sources,boolean force,String active)throws Exception{
            return read(client,sources,force,active,false);
        }

        Page read(Api client,List<String> sources,boolean force,String active,boolean multiRun)throws Exception{
            this.sources=sources;
            if(!liveSource.equals(active)&&!sources.contains(liveSource))liveTail=List.of();
            Exception failure=null;
            boolean needRecent=true;
            int additionalRuns=4;
            for(int i=sources.size()-1;i>=0;i--){
                checkCancelled();
                String id=sources.get(i);Window previous=cache.get(id);
                try{
                    if(previous==null){
                        if(needRecent||multiRun&&additionalRuns-->0)remember(client,id,latest(client,id));
                    }else if(force||!previous.complete()){
                        remember(client,id,force&&emptyArchive(previous)?latest(client,id):
                            previous.sequence()<0?excerpt(client,id):delta(client,id,previous));
                    }else if(emptyArchive(previous)&&!emptyWindowExcerpts.containsKey(id)){
                        remember(client,id,previous); // Retry a failed excerpt read even after the archive closes.
                    }
                }catch(InterruptedException cancelled){throw cancelled;}
                catch(Exception error){failure=error;}
                Window window=cache.get(id);
                // A continuation can finish without archiving a message of its own.
                if(window!=null&&(!visibleMessages(id,window).isEmpty()||window.before()>0))needRecent=false;
            }
            Window current=cache.get(active);
            // The lossless archive scans oldest first. Its cursor can lag the
            // current turn, so use the bounded newest sample as a temporary tail.
            if(!active.isEmpty()&&sources.contains(active)&&(current==null||
                !current.complete()&&current.sequence()>=0&&!emptyArchive(current))){
                checkCancelled();
                try{
                    List<Message> sample=excerpt(client,active).messages();
                    if(!active.equals(liveSource)||!sameExcerpt(sample,liveTail))liveTail=sample;
                    liveSource=active;
                }catch(Exception error){
                    checkCancelled();
                    if(!(error instanceof Api.HttpFailure http&&http.status==404))
                        android.util.Log.w("YoloForge","OpenCode live sample read failed",error);
                }
            }
            Window sampled=cache.get(liveSource);
            if(sampled!=null&&(sampled.complete()||emptyArchive(sampled)))liveTail=List.of();
            if(failure!=null&&cache.isEmpty()&&liveTail.isEmpty())throw failure;
            return page(client,failure==null);
        }

        private void remember(Api client,String id,Window window)throws Exception{
            cache.put(id,window);
            if(emptyArchive(window)){
                List<Message> sample;
                try{sample=excerpt(client,id).messages();}
                catch(Api.HttpFailure failure){if(failure.status!=404)throw failure;sample=List.of();}
                List<Message> previous=emptyWindowExcerpts.get(id);
                if(previous==null||!sameExcerpt(sample,previous))emptyWindowExcerpts.put(id,sample);
            }else emptyWindowExcerpts.remove(id);
        }

        private List<Message> visibleMessages(String id,Window window){
            return emptyWindowExcerpts.getOrDefault(id,window.messages());
        }

        // Keep row identity across unchanged polls so the viewport isn't rebuilt.
        private static boolean sameExcerpt(List<Message> left,List<Message> right){
            if(left.size()!=right.size())return false;
            for(int i=0;i<left.size();i++)
                if(!left.get(i).value().toString().equals(right.get(i).value().toString()))return false;
            return true;
        }

        Page older(Api client)throws Exception{
            Older target=older();
            if(target==null)return page(client,false);
            checkCancelled();
            String id=target.id();long before=target.before();
            if(before==0)remember(client,id,latest(client,id));
            else{
                Window previous=cache.get(id);
                JSONObject reply=client.request("GET",endpoint(id)+"&before="+before,null);
                long next=reply.optLong("next_before");
                if(next<0||next>=before)throw new IllegalStateException("Conversation cursor did not advance");
                cache.put(id,new Window(previous.sequence(),next,previous.complete(),
                    orderedWindow(List.of(messages(id,reply),previous.messages()))));
            }
            return page(client,false);
        }

        private Older older(){
            for(int i=sources.size()-1;i>=0;i--){
                String id=sources.get(i);Window window=cache.get(id);
                if(window==null)return i==sources.size()-1?null:new Older(id,0);
                if(window.before()>0)return new Older(id,window.before());
            }
            return null;
        }

        private Page page(Api client,boolean readSucceeded)throws InterruptedException{
            List<List<Message>> batches=new ArrayList<>();
            for(String id:sources){Window window=cache.get(id);if(window!=null)batches.add(visibleMessages(id,window));}
            List<Message> rows=ordered(batches);
            if(!liveTail.isEmpty()&&sources.contains(liveSource)){
                Map<String,Integer> ids=new HashMap<>();
                for(int i=0;i<rows.size();i++)ids.put(rows.get(i).value().optString("id"),i);
                int start=liveTail.size();
                while(start>0&&!ids.containsKey(liveTail.get(start-1).value().optString("id")))start--;
                if(start>0){
                    Message sample=liveTail.get(start-1);
                    int i=ids.get(sample.value().optString("id"));
                    Message row=rows.get(i);
                    if(extendsPlainAssistantText(row.value(),sample.value()))
                          rows.set(i,new Message(row.source(),sample.value(),row.sequence(),row.position(),row.capturedMs()));
                }
                rows.addAll(liveTail.subList(start,liveTail.size()));
            }
            boolean hasOlder=older()!=null;
            return new Page(rows,hasOlder,readSucceeded&&!sources.isEmpty()&&!hasOlder&&rows.isEmpty(),
                readPrompts?promptDetails(client,rows):Map.of());
        }

        private Map<String,TranscriptPrompt.Metadata> promptDetails(Api client,List<Message> rows)throws InterruptedException{
            Map<String,String> owners=new HashMap<>();
            for(String source:sources)owners.put(TranscriptPrompt.messageId(source),source);
            Map<String,TranscriptPrompt.Metadata> visible=new HashMap<>();
            for(Message row:rows){
                JSONObject message=row.value();
                if(!"user".equals(message.optString("type",message.optString("role",message.optString("kind")))))continue;
                String id=message.optString("id"),owner=owners.get(id);
                if(owner==null)continue; // Native user messages need no Factory metadata.
                checkCancelled();
                if(!promptCache.containsKey(owner))try{
                    JSONObject context=client.optionalObject(path(owner)+"/execution-context");
                    JSONObject command=context==null?null:context.optJSONObject("command");
                    if(owner.equals(IntentFlow.field(command,"id")))
                        promptCache.put(owner,TranscriptPrompt.Metadata.from(IntentFlow.spec(command)));
                    else if(context==null)promptCache.put(owner,null);
                }catch(Exception failure){
                    checkCancelled();
                    if(failure instanceof Api.HttpFailure http&&http.status==404)promptCache.put(owner,null);
                    else android.util.Log.w("YoloForge","OpenCode prompt metadata read failed",failure);
                }
                TranscriptPrompt.Metadata prompt=promptCache.get(owner);
                if(prompt!=null)visible.put(id,prompt);
            }
            return Map.copyOf(visible);
        }
    }

    private static boolean emptyArchive(Window window){
        return window.sequence()==0&&window.before()==0&&window.messages().isEmpty();
    }

    // Keep lossless tool parts and attachment metadata. Only extend a plain,
    // unfinished response when the excerpt demonstrably continues its text.
    private static boolean extendsPlainAssistantText(JSONObject archived,JSONObject sample){
        if(!"assistant".equals(archived.optString("type",archived.optString("role")))||!archived.isNull("error"))return false;
        JSONObject time=archived.optJSONObject("time");
        if(time!=null&&!time.isNull("completed"))return false;
        if(!archived.isNull("files")||!archived.isNull(ArchiveContent.KEY))return false;
        String old=OpenCodeTranscript.plainAssistantText(archived), newer=sample.optString("text").trim();
        return !old.isBlank()&&newer.length()>old.length()&&newer.startsWith(old)&&!newer.contains("\n[Tool:");
    }

    private static String path(String id){return "/v1/commands/"+id;}
    private static String endpoint(String id){return path(id)+"/archive/window?conversation=true";}

    private static Window latest(Api client,String id)throws Exception{
        JSONObject page;
        try{page=client.optionalObject(endpoint(id));}
        catch(Api.HttpFailure failure){if(failure.status!=404)throw failure;page=null;}
        if(page==null)return excerpt(client,id);
        return new Window(page.optLong("next_after",page.optLong("latest_sequence")),page.optLong("next_before"),complete(page),messages(id,page));
    }

    private static Window delta(Api client,String id,Window previous)throws Exception{
        long cursor=previous.sequence();
        List<Message> changes=new ArrayList<>();
        Set<String> loaded=new HashSet<>();
        for(Message message:previous.messages())loaded.add(message.value().optString("id"));
        while(true){
            checkCancelled();
            JSONObject page=client.request("GET",endpoint(id)+"&after="+cursor,null);
                for(Message row:messages(id,page)){
                    if(row.position()>=previous.before()||loaded.contains(row.value().optString("id")))changes.add(row);
            }
            long next=page.getLong("next_after");
            if(next<cursor||page.optBoolean("more_newer")&&next==cursor)throw new IllegalStateException("Conversation cursor did not advance");
            if(!page.optBoolean("more_newer"))
                return new Window(next,previous.before(),complete(page)&&next>=page.optLong("latest_sequence"),
                    changes.isEmpty()?previous.messages():orderedWindow(List.of(previous.messages(),changes)));
            cursor=next;
        }
    }

    private static boolean complete(JSONObject page){
        JSONObject status=page.optJSONObject("status");
        return status!=null&&status.optBoolean("final_scan_complete");
    }

    // Older servers cannot page backwards. Use their bounded recent excerpt
    // instead of replaying the complete archive from its first revision.
    private static Window excerpt(Api client,String id)throws Exception{
        List<Message> all=new ArrayList<>();
        JSONObject excerpt=client.optionalObject(path(id)+"/excerpt");
        for(JSONObject value:IntentFlow.records(excerpt==null?null:excerpt.optJSONArray("messages")))
            all.add(message(id,value,all.size(),all.size()));
        return new Window(-1,0,false,all);
    }

    private static List<Message> messages(String id,JSONObject page){
        List<Message> all=new ArrayList<>();
        JSONObject positions=page.optJSONObject("positions");
        for(JSONObject entry:IntentFlow.records(page.optJSONArray("entries"))){
            JSONObject value=entry.optJSONObject("message");
            long sequence=entry.optLong("sequence");
            if(value!=null){
                value.remove(ArchiveContent.KEY);
                all.add(new Message(id,value,sequence,positions==null?sequence:positions.optLong(Long.toString(sequence),sequence),entry.optLong("captured_unix_ms")));
            }
        }
        return all;
    }

    private static Message message(String id,JSONObject value,long sequence,long position){
        value.remove(ArchiveContent.KEY);
        return new Message(id,value,sequence,position);
    }

    private static void checkCancelled()throws InterruptedException{
        if(Thread.currentThread().isInterrupted())throw new InterruptedException("Conversation view closed");
    }

    static List<Message> ordered(List<List<Message>> batches){
        List<Message> rows=new ArrayList<>();
        Map<String,Integer> positions=new HashMap<>();
        for(List<Message> batch:batches)for(Message row:batch){
            String id=row.value().optString("id");
            if(id.isEmpty()){rows.add(row);continue;}
            Integer position=positions.putIfAbsent(id,rows.size());
            if(position==null)rows.add(row);
            else if(row.sequence()>=rows.get(position).sequence()){
                Message first=rows.get(position);
                // New commands can archive the same native messages. Keep the
                // original command's prompt metadata and the conversation position.
                rows.set(position,new Message(first.source(),row.value(),row.sequence(),
                     first.source().equals(row.source())?Math.min(first.position(),row.position()):first.position(),row.capturedMs()));
            }
        }
        return rows;
    }

    static List<Message> orderedWindow(List<List<Message>> batches){
        List<Message> rows=ordered(batches);
        // Delta pages arrive in revision order; the archive supplies the original slot.
        rows.sort(Comparator.comparingLong(Message::position));
        return rows;
    }

    private static double created(JSONObject message){
        JSONObject time=message.optJSONObject("time");
        return time!=null&&time.opt("created") instanceof Number value?value.doubleValue():Double.NaN;
    }

    // Archive positions reflect first capture, which can lag behind a reply.
    // Keep the correction in the display list, not the paged archive window.
    static List<Message> placeDirectPrompts(List<Message> messages){
        List<Message> rows=new ArrayList<>(messages);
        for(int index=0;index<rows.size();index++){
            Message prompt=rows.get(index);
            JSONObject value=prompt.value();
            if(!"user".equals(value.optString("type"))||!value.optString("id").startsWith("msg_factory_"))continue;
            double time=created(value);
            if(!Double.isFinite(time)||time<=0)continue;
            int position=index;
            for(int previous=index-1;previous>=0;previous--){
                JSONObject row=rows.get(previous).value();
                double start=created(row);
                if(!Double.isFinite(start)||start<=time)break;
                String type=row.optString("type");
                if("assistant".equals(type))position=previous;
                else if(!"idle".equals(type))break;
            }
            if(position!=index){rows.remove(index);rows.add(position,prompt);}
        }
        return rows;
    }
}
