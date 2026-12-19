package dev.yoloforge.mobile;

import java.io.BufferedReader;
import java.io.InputStreamReader;
import java.net.ServerSocket;
import java.net.InetAddress;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.List;
import java.util.concurrent.Executors;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Future;
import java.util.concurrent.TimeUnit;
import org.json.JSONObject;
import org.junit.Test;
import static org.junit.Assert.*;

public final class ApiEngineerTest {
    @Test public void failedEngineerPromptPreservesTheRequestAndAttachmentsForRetry() throws Exception {
        String path="/v1/directs/engineer/prompt";
        JSONObject body=new JSONObject("{\"request_id\":\"same-request\",\"prompt\":\"continue after exit code: 1\","
            +"\"selection\":null,\"images\":[],\"files\":[{\"name\":\"note.txt\",\"mime\":\"text/plain\",\"data\":\"dGVzdA==\"}]}");
        String original=body.toString();
        try(Server server=new Server(503,"{\"message\":\"Factory temporarily unavailable\"}",2)){
            for(int attempt=0;attempt<2;attempt++){
                try{
                    server.api().requestJson("POST",path,Outbox.requestBody("POST",path,Outbox.wireBody(path,body)));
                    fail("Expected transfer failure");
                }catch(Api.HttpFailure failure){
                    assertEquals(503,failure.status);
                    assertEquals("Factory temporarily unavailable",failure.getMessage());
                    assertFalse(Outbox.rejected(failure.status));
                }
                assertEquals(original,body.toString());
            }
            List<String> requests=server.requests.get(5,TimeUnit.SECONDS);
            assertEquals(2,requests.size());
            assertEquals(requests.get(0),requests.get(1));
            JSONObject sent=new JSONObject(requests.get(0).substring(("POST "+path+" HTTP/1.1:").length()));
            assertEquals("same-request",sent.getString("request_id"));
            assertEquals("note.txt",sent.getJSONArray("files").getJSONObject(0).getString("name"));
        }
    }

    @Test public void openingUsesABodylessPostAndReturnsTheCanonicalDirect() throws Exception {
        try(Server server=new Server(200,"{\"id\":\"canonical\",\"release_agent\":true}",1)){
            Api api=server.api();
            String path="/v1/projects/project/project-engineer";
            JSONObject pending=new JSONObject().put("request_id","local-key");
            JSONObject direct=(JSONObject)api.requestJson("POST",path,Outbox.requestBody("POST",path,pending));
            assertEquals("canonical",direct.getString("id"));
            assertEquals(List.of("POST "+path+" HTTP/1.1:"),server.requests.get(5,TimeUnit.SECONDS));
            assertEquals("local-key",pending.getString("request_id"));
        }
    }

    @Test public void openingReportsTheFactoryRejectionInsteadOfOnlyHttp400() throws Exception {
        for(String message:new String[]{"Projekt kann nicht geöffnet werden.","","not JSON"}){
            try(Server server=new Server(400,"not JSON".equals(message)?message:"{\"message\":\""+message+"\"}",2)){
                Api api=server.api();
                for(String route:new String[]{"project-engineer","release-agent"}){
                    try{
                        api.request("POST","/v1/projects/project/"+route,null);
                        fail("Expected the Factory rejection");
                    }catch(Api.HttpFailure failure){
                        assertEquals(400,failure.status);
                        assertEquals(message.isEmpty()||"not JSON".equals(message)?"Factory HTTP 400":message,failure.getMessage());
                    }
                }
                assertEquals(2,server.requests.get(5,TimeUnit.SECONDS).size());
            }
        }
    }

    /** A bounded HTTP fixture, not a Factory service. */
    private static final class Server implements AutoCloseable {
        final ServerSocket socket;
        final ExecutorService worker=Executors.newSingleThreadExecutor();
        final Future<List<String>> requests;
        Server(int status,String body,int count)throws Exception{
            socket=new ServerSocket(0,1,InetAddress.getByName("127.0.0.1"));
            socket.setSoTimeout(5000);
            requests=worker.submit(()->{
                List<String> received=new ArrayList<>();
                for(int i=0;i<count;i++)try(var client=socket.accept()){
                    client.setSoTimeout(5000);
                    var input=new BufferedReader(new InputStreamReader(client.getInputStream(),StandardCharsets.UTF_8));
                    String start=input.readLine(),line;int length=0;
                    while((line=input.readLine())!=null&&!line.isEmpty()){
                        if(line.toLowerCase(java.util.Locale.ROOT).startsWith("content-length:"))
                            length=Integer.parseInt(line.substring("content-length:".length()).trim());
                    }
                    StringBuilder payload=new StringBuilder();
                    for(int j=0;j<length;j++)payload.append((char)input.read());
                    received.add(start+":"+payload);
                    byte[] bytes=body.getBytes(StandardCharsets.UTF_8);
                    var output=client.getOutputStream();
                    output.write(("HTTP/1.1 "+status+" Result\r\nContent-Type: application/json\r\nContent-Length: "
                        +bytes.length+"\r\nConnection: close\r\n\r\n").getBytes(StandardCharsets.US_ASCII));
                    output.write(bytes);output.flush();
                }
                return received;
            });
        }
        Api api()throws Exception{return new Api("http://127.0.0.1:"+socket.getLocalPort(),null);}
        @Override public void close()throws java.io.IOException{
            socket.close();worker.shutdownNow();
        }
    }
}
