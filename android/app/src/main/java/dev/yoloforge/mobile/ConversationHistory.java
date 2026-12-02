package dev.yoloforge.mobile;

import java.util.*;
import org.json.JSONObject;

/** A recent conversation window, with independent forward and backward cursors. */
final class ConversationHistory {
    record Message(String source, JSONObject value, long sequence, long created) {}
    record Page(List<Message> messages, boolean hasOlder) {}
    private record Window(long sequence, long before, boolean complete, List<Message> messages) {}
    private record Older(String id, long before) {}

    static List<String> sources(IntentFlow flow, JSONObject run) {
        if(!IntentFlow.agent(run))return List.of();
        String selected=run.optString("id");
        List<String> ids=new ArrayList<>();
        for(JSONObject command:flow.sessionRuns(IntentFlow.root(run))){
            String id=command.optString("id");ids.add(id);
            if(selected.equals(id))return ids;
        }
        return List.of(selected);
    }

    static final class Reader {
        private final Map<String,Window> cache=new HashMap<>();
        private List<String> sources=List.of();

        Page read(Api client,List<String> sources,boolean force)throws Exception{
            this.sources=sources;
            boolean needRecent=true;
            for(int i=sources.size()-1;i>=0;i--){
                checkCancelled();
                String id=sources.get(i);Window previous=cache.get(id),window=previous;
                if(previous==null){
                    // A continuation can finish without archiving a message of its own.
                    if(needRecent)window=latest(client,id);
                }else if(force||!previous.complete()){
                    window=force&&previous.sequence()==0?latest(client,id):
                        previous.sequence()<0?excerptWindow(client,id):delta(client,id,previous);
                }
                if(window!=null){
                    cache.put(id,window);
                    if(!window.messages().isEmpty()||window.before()>0)needRecent=false;
                }
            }
            return page();
        }

        Page older(Api client)throws Exception{
            Older target=older();
            if(target==null)return page();
            checkCancelled();
            String id=target.id();long before=target.before();
            if(before==0)cache.put(id,latest(client,id));
            else{
                Window previous=cache.get(id);
                JSONObject reply=client.request("GET",endpoint(id)+"&before="+before,null);
                long next=reply.optLong("next_before");
                if(next<0||next>=before)throw new IllegalStateException("Conversation cursor did not advance");
                cache.put(id,new Window(previous.sequence(),next,previous.complete(),
                    ordered(List.of(messages(id,reply),previous.messages()))));
            }
            return page();
        }

        private Older older(){
            for(int i=sources.size()-1;i>=0;i--){
                String id=sources.get(i);Window window=cache.get(id);
                if(window==null)return i==sources.size()-1?null:new Older(id,0);
                if(window.before()>0)return new Older(id,window.before());
            }
            return null;
        }

        private Page page(){
            List<List<Message>> batches=new ArrayList<>();
            for(String id:sources){Window window=cache.get(id);if(window!=null)batches.add(window.messages());}
            return new Page(ordered(batches),older()!=null);
        }
    }

    private static String path(String id){return "/v1/commands/"+id;}
    private static String endpoint(String id){return path(id)+"/archive/window?conversation=true";}

    private static Window latest(Api client,String id)throws Exception{
        JSONObject page;
        try{page=client.optionalObject(endpoint(id));}
        catch(Api.HttpFailure failure){if(failure.status!=404)throw failure;page=null;}
        if(page==null)return excerptWindow(client,id);
        long sequence=page.optLong("next_after",page.optLong("latest_sequence")),before=page.optLong("next_before");
        List<Message> rows=messages(id,page);
        // An empty archive does not imply the Factory has no saved transcript excerpt.
        if(rows.isEmpty()&&sequence==0&&before==0)rows=excerpt(client,id);
        return new Window(sequence,before,complete(page),rows);
    }

    private static Window delta(Api client,String id,Window previous)throws Exception{
        long cursor=previous.sequence();
        List<Message> changes=new ArrayList<>();
        Set<String> loaded=new HashSet<>();
        for(Message message:previous.messages())loaded.add(message.value().optString("id"));
        while(true){
            checkCancelled();
            JSONObject page=client.request("GET",endpoint(id)+"&after="+cursor,null);
            JSONObject positions=page.optJSONObject("positions");
            for(Message row:messages(id,page)){
                long position=positions==null?row.sequence():positions.optLong(Long.toString(row.sequence()),row.sequence());
                if(position>=previous.before()||loaded.contains(row.value().optString("id")))changes.add(row);
            }
            long next=page.getLong("next_after");
            if(next<cursor||page.optBoolean("more_newer")&&next==cursor)throw new IllegalStateException("Conversation cursor did not advance");
            if(!page.optBoolean("more_newer")){
                // Sequence zero held at most an excerpt, not rows to merge into the full archive.
                List<Message> rows=changes.isEmpty()?previous.messages():ordered(List.of(
                    previous.sequence()==0?List.of():previous.messages(),changes));
                return new Window(next,previous.before(),complete(page)&&next>=page.optLong("latest_sequence"),
                    rows);
            }
            cursor=next;
        }
    }

    private static boolean complete(JSONObject page){
        JSONObject status=page.optJSONObject("status");
        return status!=null&&status.optBoolean("final_scan_complete");
    }

    // Older servers cannot page backwards. Use their bounded recent excerpt
    // instead of replaying the complete archive from its first revision.
    private static Window excerptWindow(Api client,String id)throws Exception{
        return new Window(-1,0,false,excerpt(client,id));
    }

    private static List<Message> excerpt(Api client,String id)throws Exception{
        List<Message> all=new ArrayList<>();
        JSONObject excerpt;
        try{excerpt=client.optionalObject(path(id)+"/excerpt");}
        catch(Api.HttpFailure failure){if(failure.status!=404)throw failure;return all;}
        for(JSONObject value:IntentFlow.records(excerpt==null?null:excerpt.optJSONArray("messages")))
            all.add(message(id,value,all.size(),0));
        return all;
    }

    private static List<Message> messages(String id,JSONObject page){
        List<Message> all=new ArrayList<>();
        for(JSONObject entry:IntentFlow.records(page.optJSONArray("entries"))){
            JSONObject value=entry.optJSONObject("message");
            if(value!=null)all.add(message(id,value,entry.optLong("sequence"),entry.optLong("captured_unix_ms")));
        }
        return all;
    }

    private static Message message(String id,JSONObject value,long sequence,long captured){
        value.remove(ArchiveContent.KEY);
        JSONObject time=value.optJSONObject("time");
        return new Message(id,value,sequence,time==null?captured:time.optLong("created",captured));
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
                rows.set(position,new Message(first.source(),row.value(),row.sequence(),first.created()));
            }
        }
        rows.sort(Comparator.comparingLong(Message::created)); // stable for equal timestamps
        return rows;
    }
}
