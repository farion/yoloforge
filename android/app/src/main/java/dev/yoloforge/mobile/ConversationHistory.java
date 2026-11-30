package dev.yoloforge.mobile;

import java.util.*;
import org.json.JSONObject;

/** Reads the full conversation, not the raw stream of archive revisions. */
final class ConversationHistory {
    record Message(String source, JSONObject value, long sequence, long created) {}
    private record Window(long sequence, boolean complete, List<Message> messages) {}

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

    private static List<Message> read(Api client,List<String> sources,Map<String,Window> cache,boolean force)throws Exception{
        List<List<Message>> batches=new ArrayList<>();
        for(String id:sources){
            checkCancelled();
            Window previous=cache.get(id);
            Window current=!force&&previous!=null&&previous.complete()?previous:window(client,id,previous);
            cache.put(id,current);
            batches.add(current.messages());
        }
        return ordered(batches);
    }

    static final class Reader {
        private final Map<String,Window> cache=new HashMap<>();
        List<Message> read(Api client,List<String> sources,boolean force)throws Exception{
            return ConversationHistory.read(client,sources,cache,force);
        }
    }

    private static Window window(Api client,String id,Window previous)throws Exception{
        String path="/v1/commands/"+id;
        String endpoint=path+"/archive/window?conversation=true";
        JSONObject page;
        try{page=client.optionalObject(endpoint);}
        catch(Api.HttpFailure failure){if(failure.status!=404)throw failure;page=null;}
        if(page==null)return legacy(client,id,path);
        long sequence=page.optLong("latest_sequence",-1);
        boolean complete=complete(page);
        if(sequence>=0&&previous!=null&&previous.sequence()==sequence)
            return new Window(sequence,complete,previous.messages());
        // Update an already loaded long conversation without re-reading all
        // older pages for every streaming edit. A raw delta can contain revisions.
        if(previous!=null&&previous.sequence()>=0&&sequence>previous.sequence()&&page.optLong("next_before")>0)
            return delta(client,id,endpoint,previous);
        Deque<List<Message>> pages=new ArrayDeque<>();
        long before=0;
        while(true){
            pages.addFirst(messages(id,page));
            long next=page.optLong("next_before");
            if(next<=0)break;
            if(before>0&&next>=before)throw new IllegalStateException("Conversation cursor did not advance");
            before=next;
            checkCancelled();
            page=client.request("GET",endpoint+"&before="+before,null);
        }
        List<Message> all=new ArrayList<>();
        pages.forEach(all::addAll);
        return new Window(sequence,complete,all);
    }

    private static Window delta(Api client,String id,String endpoint,Window previous)throws Exception{
        long cursor=previous.sequence();
        List<Message> changes=new ArrayList<>();
        while(true){
            checkCancelled();
            JSONObject page=client.request("GET",endpoint+"&after="+cursor,null);
            changes.addAll(messages(id,page));
            long next=page.getLong("next_after");
            if(!page.optBoolean("more_newer"))
                return new Window(next,complete(page),ordered(List.of(previous.messages(),changes)));
            if(next<=cursor)throw new IllegalStateException("Conversation cursor did not advance");
            cursor=next;
        }
    }

    private static boolean complete(JSONObject page){
        JSONObject status=page.optJSONObject("status");
        return status!=null&&status.optBoolean("final_scan_complete");
    }

    private static Window legacy(Api client,String id,String path)throws Exception{
        List<Message> all=new ArrayList<>();
        JSONObject page;
        try{page=client.optionalObject(path+"/archive?after=0");}
        catch(Api.HttpFailure failure){if(failure.status!=404)throw failure;page=null;}
        JSONObject status=IntentFlow.child(page,"status");
        long revision=status==null?0:status.optLong("revision"),after=0;
        boolean complete=page!=null&&complete(page);
        while(page!=null&&page.getJSONArray("entries").length()>0){
            all.addAll(messages(id,page));
            long next=page.getLong("next_after");
            if(next<=after)throw new IllegalStateException("Archive cursor did not advance");
            after=next;
            checkCancelled();
            page=client.request("GET",path+"/archive?after="+after+"&through_revision="+revision,null);
        }
        if(after==0){
            JSONObject excerpt=client.optionalObject(path+"/excerpt");
            for(JSONObject value:IntentFlow.records(excerpt==null?null:excerpt.optJSONArray("messages")))
                all.add(message(id,value,all.size(),0));
        }
        return new Window(-1,complete,all);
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
