package dev.yoloforge.mobile;

import java.io.BufferedInputStream;
import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.net.InetAddress;
import java.net.ServerSocket;
import java.net.Socket;
import java.nio.charset.StandardCharsets;
import java.util.Locale;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.Executors;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.atomic.AtomicInteger;

import static org.junit.Assert.*;

/** Instrumentation-only loopback Factory. Tests release individual HTTP replies after probing the UI. */
final class DelayedFactory implements AutoCloseable {
    private record Reply(int status,String json) {}
    private final ServerSocket server=new ServerSocket(0,16,InetAddress.getByName("127.0.0.1"));
    private final java.util.concurrent.ExecutorService workers=Executors.newCachedThreadPool();
    private final Map<String,Reply> replies=new ConcurrentHashMap<>();
    private final Map<String,Gate> gates=new ConcurrentHashMap<>();
    private final Map<String,AtomicInteger> counts=new ConcurrentHashMap<>();
    private final java.util.Set<Socket> sockets=ConcurrentHashMap.newKeySet();
    private final java.util.concurrent.atomic.AtomicReference<Exception> error=new java.util.concurrent.atomic.AtomicReference<>();

    DelayedFactory() throws IOException {
        reply("GET /v1/health",200,"{}");
        workers.execute(()->{
            try {
                while(!server.isClosed()){
                    Socket socket=server.accept();sockets.add(socket);
                    workers.execute(()->respond(socket));
                }
            }catch(Exception e){if(!server.isClosed())error.compareAndSet(null,e);}
        });
    }

    String endpoint(){return "http://127.0.0.1:"+server.getLocalPort();}
    void reply(String route,int status,String json){replies.put(route,new Reply(status,json));}
    int count(String route){var count=counts.get(route);return count==null?0:count.get();}

    Gate hold(String route,int status,String json){
        Gate gate=new Gate(route,new Reply(status,json),count(route));
        assertNull("Already holding "+route,gates.putIfAbsent(route,gate));
        return gate;
    }

    final class Gate implements AutoCloseable {
        private final String route;
        private volatile Reply reply;
        private final int initialCount;
        private final CountDownLatch arrived=new CountDownLatch(1),release=new CountDownLatch(1);
        volatile String body;
        Gate(String route,Reply reply,int initialCount){this.route=route;this.reply=reply;this.initialCount=initialCount;}
        void await() throws InterruptedException {
            assertTrue("No request arrived for "+route,arrived.await(7,TimeUnit.SECONDS));
        }
        void assertSingleRequest(){assertEquals(route,initialCount+1,count(route));}
        void replyWith(int status,String json){reply=new Reply(status,json);}
        @Override public void close(){release.countDown();}
    }

    private static String line(BufferedInputStream input) throws IOException {
        ByteArrayOutputStream out=new ByteArrayOutputStream();
        for(int c;(c=input.read())!=-1;){
            if(c=='\n')return out.toString(StandardCharsets.UTF_8.name());
            if(c!='\r')out.write(c);
        }
        return null;
    }

    private void respond(Socket socket){
        try(socket){
            socket.setSoTimeout(5000);
            BufferedInputStream input=new BufferedInputStream(socket.getInputStream());
            String first=line(input);if(first==null)return;
            String[] request=first.split(" ",3);
            String route=request[0]+" "+request[1];
            int length=0;
            for(String header;(header=line(input))!=null&&!header.isEmpty();)
                if(header.toLowerCase(Locale.ROOT).startsWith("content-length:"))length=Integer.parseInt(header.substring(15).trim());
            String body=new String(input.readNBytes(length),StandardCharsets.UTF_8);
            // Navigation metadata shares the endpoint, not the foreground read's gate or counter.
            String scope=route;
            if(route.equals("POST "+Api.VIEW_PATH)){
                org.json.JSONObject query=new org.json.JSONObject(body);
                if("metadata".equals(query.optString("view"))&&query.has("navigation_project")&&query.length()==2)
                    scope=route+"#navigation";
            }
            counts.computeIfAbsent(scope,key->new AtomicInteger()).incrementAndGet();
            Gate gate=gates.remove(scope);
            Reply reply;
            if(gate!=null){
                gate.body=body;gate.arrived.countDown();
                if(!gate.release.await(16,TimeUnit.SECONDS))throw new IOException("Unreleased response: "+route);
                reply=gate.reply;
            }else reply=replies.getOrDefault(route,new Reply(404,"{}"));
            String json=reply.json;
            if(route.equals("POST "+Api.VIEW_PATH)&&reply.status==200){
                org.json.JSONObject value=new org.json.JSONObject(json);
                // Existing domain fixtures remain reusable; the wire contract is a ViewResponse.
                if(!value.has("snapshot"))json=new org.json.JSONObject().put("snapshot",value)
                    .put("rows",new org.json.JSONArray()).put("counts",new org.json.JSONArray())
                    .put("next",org.json.JSONObject.NULL).put("next_sequence",org.json.JSONObject.NULL).toString();
            }
            byte[] bytes=json.getBytes(StandardCharsets.UTF_8);
            var out=socket.getOutputStream();
            out.write(("HTTP/1.1 "+reply.status+" Fixture\r\nContent-Type: application/json\r\nContent-Length: "+bytes.length+"\r\nConnection: close\r\n\r\n").getBytes(StandardCharsets.UTF_8));
            out.write(bytes);out.flush();
        }catch(Exception e){if(!server.isClosed())error.compareAndSet(null,e);}
        finally{sockets.remove(socket);}
    }

    @Override public void close() throws Exception {
        server.close();
        for(Socket socket:sockets)socket.close();
        workers.shutdownNow();
        assertNull("Loopback Factory failed",error.get());
    }
}
