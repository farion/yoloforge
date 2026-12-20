package dev.yoloforge.mobile;

import java.io.BufferedReader;
import java.io.InputStreamReader;
import java.net.HttpURLConnection;
import java.nio.charset.StandardCharsets;
import org.json.JSONObject;

/** Foreground snapshot invalidation, separate from background question notifications. */
final class SnapshotEvents implements AutoCloseable {
    private volatile boolean closed;
    private volatile HttpURLConnection connection;
    private final Thread thread;

    private volatile long cursor;
    private volatile boolean connected;

    SnapshotEvents(Api api,long cursor,Runnable changed){
        this(api,cursor,changed,id->{});
    }
    SnapshotEvents(Api api,long cursor,Runnable changed,java.util.function.Consumer<String> statisticsChanged){
        this.cursor=cursor;
        thread=new Thread(()->listen(api,changed,statisticsChanged),"yoloforge-snapshot-events");
        thread.start();
    }

    long cursor(){return cursor;}
    boolean connected(){return connected;}

    private void listen(Api api,Runnable changed,java.util.function.Consumer<String> statisticsChanged){
        long delay=1000;
        boolean reconnect=false;
        while(!closed){
            try{
                HttpURLConnection stream=api.open("/v1/desktop/events/stream");
                connection=stream;
                if(closed)return;
                stream.setReadTimeout(60000);
                stream.setRequestProperty("Last-Event-ID",Long.toString(cursor));
                int status=stream.getResponseCode();
                if(status==401||status==403||status==404||status==405)return;
                if(status!=200)throw new java.io.IOException("Event stream unavailable");
                connected=true;
                if(reconnect){changed.run();statisticsChanged.accept("");}
                reconnect=true;delay=1000;
                try(var reader=new BufferedReader(new InputStreamReader(stream.getInputStream(),StandardCharsets.UTF_8))){
                    StringBuilder data=new StringBuilder();
                    for(String line;!closed&&(line=reader.readLine())!=null;){
                        if(line.isEmpty()&&data.length()>0){
                            JSONObject event=new JSONObject(data.toString());
                            long sequence=event.getLong("sequence");
                            if(sequence>cursor){
                                cursor=sequence;
                                if("statistics.updated".equals(event.optString("kind")))statisticsChanged.accept(event.optString("aggregate_id"));
                                else changed.run();
                            }
                            data.setLength(0);
                        }else if(line.startsWith("data:")){
                            if(data.length()>0)data.append('\n');
                            data.append(line.startsWith("data: ")?line.substring(6):line.substring(5));
                            if(data.length()>8*1024*1024)throw new java.io.IOException("Event too large");
                        }
                    }
                }
            }catch(Exception ignored){
                // Never log event payloads or credentials.
            }finally{
                connected=false;
                HttpURLConnection stream=connection;
                connection=null;
                if(stream!=null)stream.disconnect();
            }
            if(!closed)try{Thread.sleep(delay);}catch(InterruptedException ignored){return;}
            delay=Math.min(30000,delay*2);
        }
    }

    @Override public void close(){
        closed=true;
        thread.interrupt();
        HttpURLConnection stream=connection;
        if(stream!=null)new Thread(stream::disconnect,"yoloforge-event-disconnect").start();
    }
}
